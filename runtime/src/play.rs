//! Persistent data for interactive games. The JVM home, mods and approval store stay temporary.
use crate::integrity::{open_regular, require_real_dir};
use anyhow::{Context, Result, ensure};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod backups;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod import;

const SHARED: &[&str] = &["Lua", "mod_storage", "joypads", "Sandbox Presets"];
const SETTINGS: &[&str] = &[
    "options.ini",
    "latestSave.ini",
    "sounds.ini",
    "screenresolution.ini",
    "viewpoint.properties",
    "viewpoint-live.properties",
];
const MAX_INI: u64 = 1024 * 1024;

pub struct Profile {
    root: PathBuf,
    worlds: PathBuf,
    _lock: File,
    pub(crate) writable: Vec<PathBuf>,
}

fn directory(path: &Path) -> Result<PathBuf> {
    let builder = &mut fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(e) = builder.create(path)
        && e.kind() != ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    require_real_dir(path, "ZombieGuard profile")
}

fn read_ini(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    let file = open_regular(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(file.metadata()?.nlink() == 1, "linked settings");
    }
    let mut data = Vec::new();
    file.take(MAX_INI + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= MAX_INI, "oversized game settings");
    Ok(Some(data))
}

impl Profile {
    pub fn open(multiplayer: bool) -> Result<Self> {
        let home = std::env::home_dir().context("user home unavailable")?;
        Self::at(&home, multiplayer)
    }

    fn at(home: &Path, multiplayer: bool) -> Result<Self> {
        ensure!(home.is_absolute(), "invalid user home");
        let base = directory(&home.join(".zombieguard"))?;
        let root = directory(&base.join("profile"))?;
        let path = base.join("play.lock");
        let lock = match File::create_new(&path) {
            Ok(lock) => lock,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => open_regular(&path)?,
            Err(e) => return Err(e.into()),
        };
        lock.try_lock().context("profile in use")?;
        let worlds = if multiplayer {
            directory(&root.join("multiplayer"))?
        } else {
            root.clone()
        };
        let mut writable = vec![directory(&worlds.join("Saves"))?];
        for name in SHARED {
            writable.push(directory(&root.join(name))?);
        }
        Ok(Self {
            root,
            worlds,
            _lock: lock,
            writable,
        })
    }

    fn settings_dir(&self, name: &str) -> &Path {
        if name == "latestSave.ini" {
            &self.worlds
        } else {
            &self.root
        }
    }

    // Large saves are written in place, including autosaves. No recursive host copy on exit.
    pub fn attach(&self, cache: &Path) -> Result<()> {
        for dir in &self.writable {
            let link = cache.join(dir.file_name().context("missing directory name")?);
            #[cfg(unix)]
            std::os::unix::fs::symlink(dir, link)?;
            #[cfg(windows)]
            std::os::windows::fs::symlink_dir(dir, link)?;
        }
        for name in SETTINGS {
            if let Some(data) = read_ini(&self.settings_dir(name).join(name))? {
                File::create_new(cache.join(name))?.write_all(&data)?;
            }
        }
        Ok(())
    }

    pub fn active_mods(&self) -> Result<Vec<String>> {
        let data = read_ini(&self.worlds.join("active-mods.txt"))?.unwrap_or_default();
        Ok(std::str::from_utf8(&data)?
            .lines()
            .map(str::to_owned)
            .collect())
    }

    pub fn clear_mods(&self) -> Result<()> {
        for name in ["active-mods.txt", "multiplayer/active-mods.txt"] {
            let path = self.root.join(name);
            let parent = path.parent().unwrap();
            if parent.try_exists()? && require_real_dir(parent, "profile")? == parent {
                match fs::remove_file(path) {
                    Err(e) if e.kind() == ErrorKind::NotFound => (),
                    result => result?,
                }
            }
        }
        Ok(())
    }

    // The game owns default.txt. Only persist IDs that were actually staged this session.
    pub fn save_active_mods(&self, cache: &Path, loaded: impl Fn(&str) -> bool) -> Result<()> {
        let mods = cache.join("mods");
        ensure!(require_real_dir(&mods, "mods")? == mods, "moved mod folder");
        let Some(bytes) = read_ini(&mods.join("default.txt"))? else {
            return Ok(());
        };
        let mut selected = tempfile::NamedTempFile::new_in(&self.worlds)?;
        let mut seen = std::collections::HashSet::new();
        for line in std::str::from_utf8(&bytes)?.lines() {
            if let Some((key, value)) = line.split_once('=')
                && key.trim() == "mod"
            {
                let id = value
                    .trim()
                    .trim_end_matches(',')
                    .trim()
                    .trim_start_matches('\\');
                if seen.insert(id) && loaded(id) {
                    writeln!(selected, "{id}")?;
                }
            }
        }
        selected.persist(self.worlds.join("active-mods.txt"))?;
        Ok(())
    }

    pub fn finish(&self, cache: &Path) -> Result<()> {
        // The game controlled the temporary cache. Never follow a replacement directory or file.
        ensure!(
            require_real_dir(cache, "game cache")? == cache,
            "moved game cache"
        );
        for name in SETTINGS {
            let Some(data) = read_ini(&cache.join(name))? else {
                continue;
            };
            if data.is_empty() {
                continue;
            }
            let dir = self.settings_dir(name);
            let mut temp = tempfile::NamedTempFile::new_in(dir)?;
            temp.write_all(&data)?;
            temp.as_file().sync_all()?;
            temp.persist(dir.join(name))?;
        }
        Ok(())
    }
}

// The game's options.ini also contains volume, language and the user's terms decision.
pub fn set_display(path: &Path, display: &str) -> Result<()> {
    let mut merged = Vec::new();
    if let Some(data) = read_ini(path)? {
        for line in data.split_inclusive(|c| *c == b'\n') {
            let key = line
                .split(|c| *c == b'=')
                .next()
                .unwrap_or_default()
                .trim_ascii();
            if !display.lines().any(|setting| {
                setting
                    .split_once('=')
                    .is_some_and(|(name, _)| key.eq_ignore_ascii_case(name.as_bytes()))
            }) {
                merged.extend_from_slice(line);
            }
        }
        if !merged.is_empty() && !merged.ends_with(b"\n") {
            merged.push(b'\n');
        }
    }
    merged.extend_from_slice(display.as_bytes());
    fs::write(path, merged)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_selection_is_scoped_and_reset_preserves_data() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let cache = root.join("test");
        fs::create_dir_all(cache.join("mods"))?;
        let mods = cache.join("mods/default.txt");
        fs::write(
            &mods,
            "mod = \\Sample,\nmod = other,\nmod = Sample,\nmap = test,\n",
        )?;
        let solo = Profile::at(&root, false)?;
        let save = solo.root.join("Saves/world");
        fs::write(&save, "unchanged")?;
        solo.save_active_mods(&cache, |id| id == "Sample")?;
        assert_eq!(solo.active_mods()?, ["Sample"]);
        drop(solo);
        let multi = Profile::at(&root, true)?;
        assert!(multi.active_mods()?.is_empty());
        multi.save_active_mods(&cache, |id| id == "other")?;
        assert_eq!(multi.active_mods()?, ["other"]);
        multi.clear_mods()?;
        assert!(multi.active_mods()?.is_empty());
        drop(multi);
        assert!(Profile::at(&root, false)?.active_mods()?.is_empty());
        assert_eq!(fs::read_to_string(save)?, "unchanged");
        Ok(())
    }

    #[test]
    fn autosaves_and_mod_settings_survive_abrupt_exit() -> Result<()> {
        let user = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let profile = Profile::at(user.path(), false)?;
        assert!(Profile::at(user.path(), true).is_err());
        assert!(!profile.writable.contains(&profile.root));
        let first = cache.path().canonicalize()?;
        profile.attach(&first)?;
        assert!(!first.join("options.ini").exists());
        let files = [
            "Saves/Sandbox/Example/players.db",
            "Lua/keysB42.ini",
            "Lua/ModOptions.ini",
            "joypads/pad.config",
            "mod_storage/Mod/config.txt",
        ];
        for name in files {
            let path = first.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, name)?;
        }
        drop(cache);
        // Directories survive even if the game exits without a normal settings flush.
        assert!(profile.root.join(files[0]).exists());
        drop(profile);
        let fresh = tempfile::tempdir()?;
        let profile = Profile::at(user.path(), false)?;
        let next = fresh.path().canonicalize()?;
        profile.attach(&next)?;
        for name in files {
            assert_eq!(fs::read_to_string(next.join(name))?, name);
        }
        Ok(())
    }

    #[test]
    fn multiplayer_cannot_see_solo_worlds_or_continue_pointer() -> Result<()> {
        let user = tempfile::tempdir()?;
        let solo = Profile::at(user.path(), false)?;
        let saves = solo.root.join("Saves");
        fs::write(saves.join("world"), "solo")?;
        fs::write(solo.root.join("latestSave.ini"), "World\nSandbox\n")?;
        fs::write(solo.root.join("options.ini"), "soundVolume=3")?;
        drop(solo);
        let online = Profile::at(user.path(), true)?;
        let temp = tempfile::tempdir()?;
        let dir = temp.path().canonicalize()?;
        online.attach(&dir)?;
        assert!(!online.writable.iter().any(|p| saves.starts_with(p)));
        assert!(!dir.join("Saves/world").exists());
        assert!(!dir.join("latestSave.ini").exists());
        assert_eq!(
            fs::read_to_string(dir.join("options.ini"))?,
            "soundVolume=3"
        );
        fs::write(dir.join("Saves/world"), "online")?;
        fs::write(dir.join("latestSave.ini"), "Server")?;
        online.finish(&dir)?;
        assert_eq!(fs::read_to_string(saves.join("world"))?, "solo");
        assert_eq!(
            fs::read_to_string(online.root.join("latestSave.ini"))?,
            "World\nSandbox\n"
        );
        Ok(())
    }

    #[test]
    fn options_round_trip_without_replacing_consent_or_volume() -> Result<()> {
        let user = tempfile::tempdir()?;
        let profile = Profile::at(user.path(), false)?;
        let temp = tempfile::tempdir()?;
        let first = temp.path().canonicalize()?;
        profile.attach(&first)?;
        fs::write(first.join("options.ini"), b"fullScreen=true\r\nwidth=800\r\nheight=600\r\nsoundVolume=6\r\ntermsOfServiceVersion=17\r\n")?;
        fs::write(first.join("latestSave.ini"), "World\nSandbox\n")?;
        fs::write(first.join("sounds.ini"), "sound=1")?;
        fs::write(first.join("mod_approvals.json"), "not trusted")?;
        profile.finish(&first)?;
        let second = tempfile::tempdir()?;
        profile.attach(second.path())?;
        let options = second.path().join("options.ini");
        set_display(&options, "fullScreen=false\nwidth=1280\nheight=720\n")?;
        assert_eq!(
            fs::read_to_string(options)?,
            "soundVolume=6\r\ntermsOfServiceVersion=17\r\nfullScreen=false\nwidth=1280\nheight=720\n"
        );
        assert_eq!(
            fs::read_to_string(second.path().join("latestSave.ini"))?,
            "World\nSandbox\n"
        );
        assert_eq!(
            fs::read_to_string(second.path().join("sounds.ini"))?,
            "sound=1"
        );
        assert!(!second.path().join("mod_approvals.json").exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuse_links_and_preserve_previous_settings() -> Result<()> {
        use std::os::unix::fs::symlink;
        let user = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let first = cache.path().canonicalize()?;
        let profile = Profile::at(user.path(), false)?;
        fs::write(profile.root.join("options.ini"), "previous")?;
        symlink("/etc/hosts", first.join("options.ini"))?;
        assert!(profile.finish(&first).is_err());
        assert_eq!(
            fs::read_to_string(profile.root.join("options.ini"))?,
            "previous"
        );
        fs::remove_dir(profile.root.join("Saves"))?;
        symlink(&first, profile.root.join("Saves"))?;
        drop(profile);
        assert!(Profile::at(user.path(), false).is_err());
        Ok(())
    }
}
