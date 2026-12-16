//! Closed-game backups live outside all writable game paths. Keep the profile lock throughout.
use super::{MAX_INI, Profile, directory, import::IMPORT_SETTINGS, read_ini};
use crate::integrity::sha256_bytes;
use crate::integrity::{is_reparse_or_symlink, open_regular, require_real_dir};
use anyhow::{Result, ensure};
#[cfg(unix)]
use rustix::fs::{CWD, RenameFlags, renameat_with};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::time::SystemTime;

// Hash sorted paths, types, lengths and bytes as we copy. A missing file (including
// an entire world), partial copy or damaged backup must never replace the profile.
pub(super) fn copy_tree(
    source: &Path,
    dest: &Path,
    include: impl Fn(&Path) -> Result<bool>,
    copied: &mut dyn FnMut(u64),
) -> Result<String> {
    require_real_dir(source, "save data")?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    let mut dirs = vec![source.to_owned()];
    while let Some(dir) = dirs.pop() {
        let before = fs::symlink_metadata(&dir)?;
        ensure!(
            before.is_dir() && !is_reparse_or_symlink(&before),
            "invalid save folder"
        );
        fs::create_dir(dest.join(dir.strip_prefix(source)?))?;
        let mut entries = fs::read_dir(&dir)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_unstable_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let relative = path.strip_prefix(source)?;
            let metadata = entry.metadata()?;
            ensure!(!is_reparse_or_symlink(&metadata), "linked save entry");
            let directory = metadata.is_dir();
            if !directory && !include(relative)? {
                continue;
            }
            hash.update(relative.as_os_str().as_encoded_bytes());
            hash.update([0, directory as u8]);
            if directory {
                dirs.push(path);
                continue;
            }
            let mut input = open_regular(&path)?;
            let meta = input.metadata()?;
            super::check_links(&input)?;
            let mut output = File::create_new(dest.join(relative))?;
            hash.update(meta.len().to_le_bytes());
            let mut remaining = meta.len();
            while remaining > 0 {
                let n = remaining.min(buf.len() as u64) as usize;
                input.read_exact(&mut buf[..n])?;
                output.write_all(&buf[..n])?;
                hash.update(&buf[..n]);
                remaining -= n as u64;
                copied(n as u64);
            }
            ensure!(
                input.metadata()?.len() == meta.len()
                    && input.metadata()?.modified()? == meta.modified()?,
                "save changed during backup"
            );
        }
        ensure!(
            before.modified()? == fs::symlink_metadata(&dir)?.modified()?,
            "save folder changed during copy"
        );
    }
    Ok(hex::encode(hash.finalize()))
}

pub(super) fn replace_directory(live: &Path, fresh: &Path) -> Result<()> {
    #[cfg(unix)]
    renameat_with(CWD, live, CWD, fresh, RenameFlags::EXCHANGE)?;
    #[cfg(windows)]
    super::staged_swap(live, fresh)?;
    Ok(())
}

type Settings = BTreeMap<String, Option<Vec<u8>>>;

fn replace_ini(path: &Path, data: Option<&[u8]>) -> Result<()> {
    if let Some(bytes) = data {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        file.write_all(bytes)?;
        file.persist(path)?;
    } else if path.try_exists()? {
        fs::remove_file(path)?;
    }
    Ok(())
}

impl Profile {
    fn backups(&self) -> Result<std::path::PathBuf> {
        directory(&self.root.with_file_name("backups"))
    }

    pub(super) fn replace_profile(&self, fresh: &Path) -> Result<()> {
        replace_directory(&self.root, fresh)
    }

    pub fn backup(&self) -> Result<String> {
        self.backup_with_progress(&mut |_| {})
    }

    pub(super) fn backup_with_progress(&self, copied: &mut dyn FnMut(u64)) -> Result<String> {
        let backups = self.backups()?;
        let pending = tempfile::tempdir_in(&backups)?;
        let hash = copy_tree(
            &self.root,
            &pending.path().join("profile"),
            |_| Ok(true),
            copied,
        )?;
        self.commit_backup(pending, hash, "")
    }

    fn commit_backup(
        &self,
        pending: tempfile::TempDir,
        hash: String,
        suffix: &str,
    ) -> Result<String> {
        let backups = self.backups()?;
        fs::write(pending.path().join("sha256"), hash)?;
        let mut id = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_micros()
            .to_string();
        id.push_str(suffix);
        #[cfg(windows)]
        fs::rename(pending.path(), backups.join(&id))?;
        #[cfg(unix)]
        renameat_with(
            CWD,
            pending.path(),
            CWD,
            backups.join(&id),
            RenameFlags::NOREPLACE,
        )?;
        Ok(id)
    }

    // Record only the touched preferences, including which ones did not exist.
    pub(super) fn apply_settings(&self, next: Settings, ready: impl FnOnce()) -> Result<String> {
        ensure!(!next.is_empty(), "damaged backup");
        require_real_dir(&self.root.join("Lua"), "profile settings")?;
        let mut old = Settings::new();
        for (name, bytes) in &next {
            ensure!(
                IMPORT_SETTINGS.contains(&name.as_str())
                    && bytes.as_ref().is_none_or(|b| b.len() as u64 <= MAX_INI),
                "damaged backup"
            );
            old.insert(name.clone(), read_ini(&self.root.join(name))?);
        }
        let pending = tempfile::tempdir_in(self.backups()?)?;
        let bytes = serde_json::to_vec(&old)?;
        fs::write(pending.path().join("settings.json"), &bytes)?;
        let undo = self.commit_backup(pending, sha256_bytes(&bytes), "-settings")?;
        ready();
        for (name, bytes) in &next {
            if let Err(err) = replace_ini(&self.root.join(name), bytes.as_deref()) {
                for (key, prior) in old.range(..name.clone()).rev() {
                    replace_ini(&self.root.join(key), prior.as_deref())?;
                }
                return Err(err);
            }
        }
        Ok(undo)
    }

    pub fn restore(&self, id: &str) -> Result<String> {
        let stamp = id.strip_suffix("-settings").unwrap_or(id);
        ensure!(
            stamp.len() == 16 && stamp.bytes().all(|c| c.is_ascii_digit()),
            "invalid backup"
        );
        let backups = self.backups()?;
        let saved = require_real_dir(&backups.join(id), "backup")?;
        let mut expected = String::new();
        open_regular(&saved.join("sha256"))?
            .take(65)
            .read_to_string(&mut expected)?;
        if stamp != id {
            let limit = MAX_INI * 4 * IMPORT_SETTINGS.len() as u64 + 1024;
            let mut bytes = Vec::new();
            open_regular(&saved.join("settings.json"))?
                .take(limit + 1)
                .read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() as u64 <= limit && sha256_bytes(&bytes) == expected,
                "damaged backup"
            );
            return self.apply_settings(serde_json::from_slice(&bytes)?, || {});
        }
        let pending = tempfile::tempdir_in(&backups)?;
        let restored = pending.path().join("profile");
        ensure!(
            copy_tree(&saved.join("profile"), &restored, |_| Ok(true), &mut |_| {})? == expected,
            "damaged backup"
        );
        let undo = self.backup()?;
        self.replace_profile(&restored)?;
        Ok(undo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    #[test]
    fn restore_preserves_both_versions_and_excludes_launcher_files() -> Result<()> {
        let home = tempfile::tempdir()?;
        let p = Profile::at(home.path(), true)?;
        let world = p.worlds.join("Saves/월드");
        fs::write(&world, vec![7; 200_000])?;
        fs::write(p.root.join("options.ini"), "volume=2")?;
        let first = p.backup()?;
        assert!(
            !p.writable
                .iter()
                .any(|path| p.backups().unwrap().starts_with(path))
        );
        drop(p);
        let p = Profile::at(home.path(), false)?;
        fs::write(&world, "next")?;
        fs::write(p.root.join("Saves/solo"), "solo")?;
        fs::write(p.root.join("options.ini"), "volume=4")?;
        let prefs = p.root.with_file_name("launcher.properties");
        fs::write(&prefs, "untouched")?;
        let undo = p.restore(&first)?;
        assert_eq!(fs::read(&world)?, vec![7; 200_000]);
        assert!(!p.root.join("Saves/solo").exists());
        assert_eq!(fs::read_to_string(p.root.join("options.ini"))?, "volume=2");
        p.restore(&undo)?;
        assert_eq!(fs::read_to_string(world)?, "next");
        assert_eq!(fs::read_to_string(p.root.join("Saves/solo"))?, "solo");
        assert_eq!(fs::read_to_string(prefs)?, "untouched");
        Ok(())
    }

    #[test]
    fn damaged_or_linked_data_never_replaces_saves() -> Result<()> {
        let home = tempfile::tempdir()?;
        let p = Profile::at(home.path(), false)?;
        let save = p.root.join("Saves/a");
        fs::write(&save, "old")?;
        let id = p.backup()?;
        fs::write(&save, "new")?;
        let copy = p.backups()?.join(&id).join("profile/Saves/a");
        fs::write(&copy, "bad")?;
        assert!(p.restore(&id).is_err());
        fs::remove_file(&copy)?;
        assert!(p.restore(&id).is_err());
        #[cfg(unix)]
        symlink(&save, &copy)?;
        #[cfg(windows)]
        fs::hard_link(&save, &copy)?;
        assert!(p.restore(&id).is_err());
        assert!(p.restore("../profile").is_err());
        #[cfg(windows)]
        fs::hard_link(&save, p.root.join("Lua/link"))?;
        #[cfg(unix)]
        symlink(home.path(), p.root.join("Lua/link"))?;
        assert!(p.backup().is_err());
        assert_eq!(fs::read_dir(p.backups()?)?.count(), 1);
        assert_eq!(fs::read_to_string(save)?, "new");
        Ok(())
    }
}
