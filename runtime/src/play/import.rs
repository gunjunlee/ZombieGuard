//! Copy selected local single-player worlds and preferences while the game is closed.
use super::{Profile, backups::copy_tree, directory, read_ini};
use crate::integrity::{is_reparse_or_symlink, open_regular, require_real_dir};
use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::{Path, PathBuf};

fn save_file(path: &Path) -> Result<bool> {
    // Regenerated debug dumps, not required by the game.
    if matches!(
        path.to_str(),
        Some("WorldDictionaryLog.lua" | "WorldDictionaryReadable.lua")
    ) || path.file_name().is_some_and(|n| n == ".DS_Store")
    {
        return Ok(false);
    }
    ensure!(
        matches!(
            path.extension().and_then(|x| x.to_str()),
            Some(
                "bin"
                    | "db"
                    | "db-journal"
                    | "db-shm"
                    | "db-wal"
                    | "ini"
                    | "txt"
                    | "png"
                    | "json"
                    | "dat"
            )
        ),
        "unexpected world file"
    );
    Ok(true)
}

fn world_dir(source: &Path, selection: &str) -> Result<PathBuf> {
    let (mode, name) = selection.split_once('/').context("missing game mode")?;
    ensure!(
        matches!(
            mode,
            "Rising" | "Outbreak" | "Apocalypse" | "Sandbox" | "Survivor" | "Builder" | "Challenge"
        ) && !name.is_empty()
            && !name.starts_with('.')
            && !(cfg!(windows) && (name.contains(':') || name.ends_with([' ', '.'])))
            && !name.contains(['/', '\\'])
            && !name.chars().any(char::is_control),
        "invalid world"
    );
    let saves = require_real_dir(&source.join("Saves"), "local saves")?;
    let from = require_real_dir(&saves.join(mode), "local game mode")?.join(name);
    require_real_dir(&from, "local world")?;
    for marker in ["map_ver.bin", "players.db"] {
        ensure!(
            open_regular(&from.join(marker))?.metadata()?.len() > 0,
            "incomplete world"
        );
    }
    Ok(from)
}

fn copy_world(from: &Path, fresh: &Path, copied: &mut dyn FnMut(u64)) -> Result<()> {
    let mode = from
        .parent()
        .and_then(Path::file_name)
        .context("missing mode")?;
    let name = from
        .file_name()
        .and_then(|n| n.to_str())
        .context("missing world")?;
    let dest = directory(&fresh.join("Saves").join(mode))?;
    let mut path = dest.join(name);
    let mut index = 2;
    while path.try_exists()? {
        path = dest.join(format!("{name} ({index})"));
        index += 1;
    }
    copy_tree(from, &path, save_file, copied)?;
    Ok(())
}

pub(super) const IMPORT_SETTINGS: &[&str] = &[
    "options.ini",
    "sounds.ini",
    "screenresolution.ini",
    "Lua/keysB42.ini",
    "Lua/ModOptions.ini",
    "Lua/screenresolution.ini",
];

fn settings_files(source: &Path) -> Result<Vec<(&'static str, Vec<u8>)>> {
    let mut files = Vec::new();
    for &name in IMPORT_SETTINGS {
        let path = source.join(name);
        if name.starts_with("Lua/") {
            let lua = source.join("Lua");
            if !lua.try_exists()? {
                continue;
            }
            require_real_dir(&lua, "local settings")?;
        }
        if let Some(bytes) = read_ini(&path)?
            && !bytes.is_empty()
        {
            files.push((name, bytes));
        }
    }
    ensure!(!files.is_empty(), "no local settings");
    Ok(files)
}

// Count only the files that will actually be copied. Never follow a link
// while measuring. The copy itself still checks each opened file.
fn tree_bytes(root: &Path, include: impl Fn(&Path) -> Result<bool>) -> Result<u64> {
    let mut dirs = vec![root.to_owned()];
    let mut bytes = 0u64;
    while let Some(dir) = dirs.pop() {
        let meta = fs::symlink_metadata(&dir)?;
        ensure!(
            meta.is_dir() && !is_reparse_or_symlink(&meta),
            "invalid save folder"
        );
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let meta = entry.metadata()?;
            ensure!(!is_reparse_or_symlink(&meta), "linked save entry");
            if meta.is_dir() {
                dirs.push(path);
            } else if include(path.strip_prefix(root)?)? {
                ensure!(meta.is_file(), "invalid save file");
                bytes = bytes.checked_add(meta.len()).context("save too large")?;
            }
        }
    }
    Ok(bytes)
}

impl Profile {
    pub fn import(&self, settings: bool, worlds: &[String]) -> Result<String> {
        self.import_with_progress(settings, worlds, |_, _| {})
    }

    pub fn import_with_progress(
        &self,
        settings: bool,
        worlds: &[String],
        mut report: impl FnMut(&str, u8),
    ) -> Result<String> {
        ensure!(settings || !worlds.is_empty(), "nothing selected");
        let base = self.root.parent().unwrap();
        let source = require_real_dir(&self.storage.with_file_name("Zomboid"), "local game")?;
        let worlds = worlds
            .iter()
            .map(|w| world_dir(&source, w))
            .collect::<Result<Vec<_>>>()?;
        let files = if settings {
            settings_files(&source)?
        } else {
            Vec::new()
        };
        if worlds.is_empty() {
            report("settings-backup", 0);
            let next = files
                .into_iter()
                .map(|(name, data)| (name.to_owned(), Some(data)))
                .collect();
            let undo = self.apply_settings(next, || report("settings", 50))?;
            report("finish", 99);
            return Ok(undo);
        }
        // The current profile goes into both the working copy and the undo backup.
        let mut total = 2 * u128::from(tree_bytes(&self.root, |_| Ok(true))?);
        for world in &worlds {
            total += u128::from(tree_bytes(world, save_file)?);
        }
        for (_, data) in &files {
            total += data.len() as u128;
        }
        let mut done = 0u128;
        let mut last = None;
        let mut advance = |phase: &'static str, n: u64| {
            done += u128::from(n);
            let percent = (done * 100 / total.max(1)).min(99) as u8;
            if last != Some((phase, percent)) {
                report(phase, percent);
                last = Some((phase, percent));
            }
        };
        let pending = tempfile::tempdir_in(base)?;
        let fresh = pending.path().join("profile");
        copy_tree(&self.root, &fresh, |_| Ok(true), &mut |n| {
            advance("profile", n)
        })?;
        for (name, bytes) in files {
            fs::write(fresh.join(name), &bytes)?;
            advance("settings", bytes.len() as u64);
        }
        for world in worlds {
            copy_world(&world, &fresh, &mut |n| advance("worlds", n))?;
        }
        let undo = self.backup_with_progress(&mut |n| advance("backup", n))?;
        advance("finish", 0);
        ensure!(done == total, "save changed during import");
        self.replace_profile(&fresh)?;
        Ok(undo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(home: &Path) -> Result<std::path::PathBuf> {
        let path = home.join("Zomboid/Saves/Sandbox/내 월드");
        fs::create_dir_all(path.join("map"))?;
        for name in [
            "map_ver.bin",
            "players.db",
            "map/1.bin",
            "WorldDictionaryLog.lua",
        ] {
            fs::write(path.join(name), "data")?;
        }
        Ok(path)
    }

    #[test]
    fn progress_counts_copy_and_backup_bytes_but_reserves_completion() -> Result<()> {
        let home = tempfile::tempdir()?;
        let p = Profile::at(home.path(), false)?;
        let path = world(home.path())?;
        let chunk = 128 * 1024;
        fs::write(path.join("map/1.bin"), vec![0; 4 * chunk])?;
        fs::write(p.root.join("options.ini"), vec![1; chunk])?;
        fs::write(home.path().join("Zomboid/options.ini"), vec![2; chunk])?;
        let mut events = Vec::new();
        p.import_with_progress(true, &["Sandbox/내 월드".into()], |phase, percent| {
            events.push((phase.to_owned(), percent));
        })?;
        assert_eq!(events[0], ("profile".into(), 14));
        assert_eq!(events[1], ("settings".into(), 28));
        assert!(events.windows(2).all(|w| w[0] != w[1] && w[0].1 <= w[1].1));
        assert!(
            events
                .iter()
                .any(|(phase, n)| phase == "worlds" && *n == 42)
        );
        assert!(events.ends_with(&[("backup".into(), 99), ("finish".into(), 99)]));
        Ok(())
    }

    #[test]
    fn changed_source_size_prevents_import() -> Result<()> {
        let home = tempfile::tempdir()?;
        let p = Profile::at(home.path(), false)?;
        let path = world(home.path())?;
        fs::write(p.root.join("options.ini"), "volume=1")?;
        let result = p.import_with_progress(false, &["Sandbox/내 월드".into()], |phase, _| {
            if phase == "profile" {
                fs::write(path.join("map/1.bin"), "changed").unwrap();
            }
        });
        assert!(result.unwrap_err().to_string().contains("save changed"));
        assert!(!p.root.join("Saves/Sandbox").exists());
        Ok(())
    }

    #[test]
    fn named_import_reads_the_original_home_and_restores_only_its_own_data() -> Result<()> {
        let home = tempfile::tempdir()?;
        let key = "a".repeat(32);
        fs::create_dir_all(home.path().join(".zombieguard/profiles").join(&key))?;
        let source = world(home.path())?;
        let profile = Profile::scoped(home.path(), Some(&key), false)?;
        let undo = profile.import(false, &["Sandbox/내 월드".to_string()])?;
        let copy = profile.root.join("Saves/Sandbox/내 월드/players.db");
        assert_eq!(fs::read(&copy)?, b"data");
        profile.restore(&undo)?;
        assert!(!copy.exists());
        assert!(source.join("players.db").is_file());
        assert!(!home.path().join(".zombieguard/profile").exists());
        Ok(())
    }

    #[test]
    fn import_both_preserves_originals_and_is_reversible() -> Result<()> {
        let home = tempfile::tempdir()?;
        let p = Profile::at(home.path(), false)?;
        let original = world(home.path())?;
        let settings = home.path().join("Zomboid");
        fs::create_dir(settings.join("Lua"))?;
        fs::write(settings.join("options.ini"), "volume=5")?;
        fs::write(settings.join("Lua/keysB42.ini"), "Forward=key:17")?;
        fs::write(settings.join("Lua/other.lua"), "ignored")?;
        fs::write(p.root.join("options.ini"), "volume=1")?;
        let selected = ["Sandbox/내 월드".to_string()];
        p.import(false, &selected)?;
        assert_eq!(fs::read(p.root.join("options.ini"))?, b"volume=1");
        let undo = p.import(true, &selected)?;
        let copy = p.root.join("Saves/Sandbox/내 월드 (2)");
        assert_eq!(fs::read(copy.join("map/1.bin"))?, b"data");
        assert!(!copy.join("WorldDictionaryLog.lua").exists());
        assert_eq!(fs::read(p.root.join("options.ini"))?, b"volume=5");
        assert_eq!(fs::read(p.root.join("Lua/keysB42.ini"))?, b"Forward=key:17");
        assert!(!p.root.join("Lua/other.lua").exists());
        fs::write(copy.join("players.db"), "updated")?;
        assert_eq!(fs::read(original.join("players.db"))?, b"data");
        p.restore(&undo)?;
        assert!(!copy.exists());
        assert!(p.root.join("Saves/Sandbox/내 월드/players.db").exists());
        assert_eq!(fs::read(p.root.join("options.ini"))?, b"volume=1");
        Ok(())
    }

    #[test]
    fn settings_and_undo_never_visit_saves() -> Result<()> {
        let home = tempfile::tempdir()?;
        let p = Profile::locked(home.path(), None, false, true)?;
        let src = home.path().join("Zomboid");
        fs::create_dir_all(src.join("Lua"))?;
        fs::write(src.join("options.ini"), "volume=5")?;
        fs::write(src.join("Lua/keysB42.ini"), "Forward=key:17")?;
        fs::write(p.root.join("options.ini"), "volume=1")?;
        let saves = p.root.join("Saves");
        assert!(!saves.exists());
        fs::create_dir(&saves)?;
        fs::write(saves.join("players.db"), "untouched")?;
        fs::hard_link(saves.join("players.db"), saves.join("linked.db"))?;
        let mut phases = Vec::new();
        let undo = p.import_with_progress(true, &[], |phase, _| phases.push(phase.to_owned()))?;
        assert_eq!(phases, ["settings-backup", "settings", "finish"]);
        assert!(undo.ends_with("-settings"));
        fs::write(saves.join("players.db"), "played")?;
        fs::write(p.root.join("sounds.ini"), "new")?;
        let redo = p.restore(&undo)?;
        assert!(!p.root.join("Lua/keysB42.ini").exists());
        assert_eq!(fs::read(p.root.join("options.ini"))?, b"volume=1");
        p.restore(&redo)?;
        assert_eq!(fs::read(p.root.join("options.ini"))?, b"volume=5");
        assert_eq!(fs::read(p.root.join("sounds.ini"))?, b"new");
        assert_eq!(fs::read(saves.join("linked.db"))?, b"played");
        let saved = p.base().join("backups").join(&undo);
        fs::write(saved.join("settings.json"), "{}")?;
        assert!(p.restore(&undo).is_err());
        assert_eq!(fs::read(p.root.join("options.ini"))?, b"volume=5");
        Ok(())
    }

    #[test]
    fn invalid_import_leaves_no_partial_changes() -> Result<()> {
        let home = tempfile::tempdir()?;
        let p = Profile::at(home.path(), false)?;
        let original = world(home.path())?;
        fs::write(home.path().join("Zomboid/options.ini"), "volume=8")?;
        for name in [
            "Sandbox/..",
            "Sandbox/sub/dir",
            "Multiplayer/abc",
            "/tmp",
            "Sandbox/",
        ] {
            assert!(p.import(false, &[name.into()]).is_err());
        }
        let selected = ["Sandbox/내 월드".to_string()];
        let bad = original.join("extra.bin");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(original.join("players.db"), &bad)?;
            assert!(p.import(true, &selected).is_err());
            fs::remove_file(&bad)?;
        }
        fs::hard_link(original.join("players.db"), &bad)?;
        assert!(p.import(true, &selected).is_err());
        fs::remove_file(&bad)?;
        fs::write(original.join("arbitrary.lua"), "code")?;
        assert!(p.import(true, &selected).is_err());
        assert!(!p.root.join("options.ini").exists());
        assert!(!p.root.join("Saves/Sandbox").exists());
        assert!(!p.root.with_file_name("backups").exists());
        Ok(())
    }
}
