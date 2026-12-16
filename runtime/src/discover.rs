//! Only the bundled JVM is eligible. Never resolve Java from PATH.
use crate::integrity::{require_real_dir, require_regular_file, sha256_file};
use anyhow::{Result, bail, ensure};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
pub struct GameInstall {
    pub root: PathBuf,
    pub java: PathBuf,
    pub main_jar: PathBuf,
    pub working_dir: PathBuf,
    pub native_dir: PathBuf,
    pub steam_build_id: Option<String>,
    pub main_jar_sha256: String,
}

pub fn discover_game() -> Result<GameInstall> {
    if let Some(path) = std::env::var_os("SZB_GAME_DIR") {
        return inspect(Path::new(&path));
    }
    #[cfg(windows)]
    let roots = {
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};
        let mut roots = Vec::new();
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam")
            && let Ok(path) = key.get_value::<std::ffi::OsString, _>("SteamPath")
        {
            roots.push(PathBuf::from(path));
        }
        if let Some(dir) = std::env::var_os("ProgramFiles(x86)") {
            roots.push(PathBuf::from(dir).join("Steam"));
        }
        roots
    };
    #[cfg(not(windows))]
    let home =
        PathBuf::from(std::env::var_os("HOME").ok_or_else(|| anyhow::anyhow!("missing HOME"))?);
    #[cfg(target_os = "macos")]
    let roots = [home.join("Library/Application Support/Steam")];
    #[cfg(target_os = "linux")]
    let roots = [
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];
    discover_in(&roots)
}

fn game_root(library: &Path) -> PathBuf {
    let path = library.join("steamapps/common/ProjectZomboid");
    #[cfg(target_os = "macos")]
    let path = path.join("Project Zomboid.app/Contents");
    path
}

fn local_library(path: &Path) -> bool {
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
    {
        return false;
    }
    path.is_absolute()
        && !path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
}

fn vdf_paths(text: &str) -> impl Iterator<Item = PathBuf> + '_ {
    text.lines().filter_map(|line| {
        let value = line.trim().strip_prefix("\"path\"")?.trim();
        let path = value.strip_prefix('"')?.strip_suffix('"')?;
        if path.contains('"') || path.chars().any(char::is_control) {
            return None;
        }
        Some(PathBuf::from(path.replace(r"\\", r"\")))
    })
}

fn discover_in(roots: &[PathBuf]) -> Result<GameInstall> {
    use std::io::Read;
    let mut libraries = Vec::new();
    for root in roots.iter().filter(|p| local_library(p)) {
        libraries.push(root.clone());
        for name in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
            let Ok(file) = crate::integrity::open_regular(&root.join(name)) else {
                continue;
            };
            let mut text = String::new();
            if file.take(1024 * 1024).read_to_string(&mut text).is_ok() {
                libraries.extend(vdf_paths(&text).filter(|p| local_library(p)));
            }
        }
    }
    let mut incomplete = None;
    for library in libraries {
        let root = game_root(&library);
        // A registered secondary library must also contain Steam's record for this game.
        if !root.is_dir()
            || (!roots.contains(&library)
                && require_regular_file(
                    &library.join("steamapps/appmanifest_108600.acf"),
                    "Steam manifest",
                )
                .is_err())
        {
            continue;
        }
        match inspect(&root) {
            Ok(game) => return Ok(game),
            Err(error) => {
                incomplete.get_or_insert(error);
            }
        }
    }
    if let Some(error) = incomplete {
        return Err(error);
    }
    bail!("Project Zomboid was not found in Steam libraries (set SZB_GAME_DIR)")
}

fn inspect(root: &Path) -> Result<GameInstall> {
    inspect_layout(root, std::env::consts::OS)
}

fn inspect_layout(root: &Path, os: &str) -> Result<GameInstall> {
    let root = require_real_dir(root, "game install (set SZB_GAME_DIR)")?;
    let root = if os == "linux"
        && !root.join("projectzomboid.jar").try_exists()?
        && root.join("projectzomboid").try_exists()?
    {
        require_real_dir(&root.join("projectzomboid"), "Linux game directory")?
    } else {
        root
    };
    let (java, jar, natives) = match os {
        "macos" => (
            if cfg!(target_arch = "aarch64") {
                "PlugIns/jre-aarch64/Contents/Home/bin/java"
            } else {
                "PlugIns/jre-x86_64/Contents/Home/bin/java"
            },
            "Java/projectzomboid.jar",
            "Java",
        ),
        // Windows ships the DLLs alongside projectzomboid.jar.
        "windows" => ("jre64/bin/java.exe", "projectzomboid.jar", ""),
        "linux" => {
            let natives = if root.join("natives").try_exists()? {
                "natives"
            } else if root.join("linux64").try_exists()? {
                "linux64"
            } else {
                ""
            };
            ("jre64/bin/java", "projectzomboid.jar", natives)
        }
        _ => bail!("unsupported platform"),
    };
    let java = require_regular_file(&root.join(java), "bundled JVM")?;
    let main_jar = require_regular_file(&root.join(jar), "game JAR")?;
    let native_dir = require_real_dir(&root.join(natives), "native libraries")?;
    for path in [&java, &main_jar, &native_dir] {
        ensure!(path.starts_with(&root), "game path outside installation");
    }
    let working_dir = if os == "macos" {
        native_dir.clone()
    } else {
        root.clone()
    };
    ensure!(working_dir.join("media").is_dir(), "game media missing");
    Ok(GameInstall {
        java,
        working_dir,
        native_dir,
        steam_build_id: find_steam_build_id(&root),
        main_jar_sha256: sha256_file(&main_jar)?,
        main_jar,
        root,
    })
}

/// Read the Steam build id from `steamapps/appmanifest_108600.acf` near the
/// game installation. Returns None for GOG/non-Steam installs.
pub fn find_steam_build_id(game_root: &Path) -> Option<String> {
    let mut cur = Some(game_root);
    for _ in 0..8 {
        let dir = cur?;
        for rel in ["appmanifest_108600.acf", "steamapps/appmanifest_108600.acf"] {
            let manifest = dir.join(rel);
            if let Ok(text) = std::fs::read_to_string(&manifest)
                && let Some(id) = parse_acf_build_id(&text)
            {
                return Some(id);
            }
        }
        cur = dir.parent();
    }
    None
}

pub fn parse_acf_build_id(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("\"buildid\"") {
            let rest = rest.trim();
            let value = rest.trim_matches('"');
            if !value.is_empty() && value.chars().all(|c| c.is_ascii_digit()) {
                return Some(value.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_steam_layout_and_native_directories() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("projectzomboid");
        std::fs::create_dir_all(root.join("jre64/bin"))?;
        std::fs::create_dir(root.join("media"))?;
        for name in ["jre64/bin/java", "projectzomboid.jar"] {
            std::fs::write(root.join(name), "fixture")?;
        }
        for dir in ["", "linux64", "natives"] {
            std::fs::create_dir_all(root.join(dir))?;
            for path in [tmp.path(), root.as_path()] {
                let game = inspect_layout(path, "linux")?;
                assert_eq!(game.working_dir, root.canonicalize()?);
                assert_eq!(game.native_dir, root.join(dir).canonicalize()?);
            }
        }
        Ok(())
    }

    #[test]
    fn windows_dlls_live_next_to_the_game_jar() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp
            .path()
            .join("SteamLibrary/steamapps/common/ProjectZomboid");
        std::fs::create_dir_all(root.join("jre64/bin"))?;
        std::fs::create_dir(root.join("media"))?;
        for name in ["jre64/bin/java.exe", "projectzomboid.jar", "Lighting64.dll"] {
            std::fs::write(root.join(name), "fixture")?;
        }
        let game = inspect_layout(&root, "windows")?;
        assert_eq!(game.native_dir, root.canonicalize()?);
        assert_eq!(game.working_dir, game.native_dir);
        assert!(!root.join("win64").exists());
        Ok(())
    }

    #[test]
    fn parses_steam_drive_paths() {
        let paths: Vec<_> = vdf_paths(
            r#"
            "path"    "D:\\SteamLibrary"
            "label"   "unrelated"
            "path"    "E:\\게임 폴더\\Steam"
            "path"    "unclosed
        "#,
        )
        .collect();
        assert_eq!(
            paths,
            [
                PathBuf::from(r"D:\SteamLibrary"),
                PathBuf::from(r"E:\게임 폴더\Steam")
            ]
        );
        assert!(!local_library(Path::new("relative/Steam")));
        #[cfg(windows)]
        assert!(!local_library(Path::new(r"\\host\share")));
    }

    #[test]
    fn finds_game_on_registered_secondary_drive() -> Result<()> {
        use std::fs;
        let tmp = tempfile::tempdir()?;
        let primary = tmp.path().join("Steam");
        let library = tmp.path().join("게임 SteamLibrary");
        let root = game_root(&library);
        fs::create_dir_all(primary.join("steamapps"))?;
        fs::create_dir_all(game_root(&primary))?; // Incomplete old installation.
        let (java, native, work) = match std::env::consts::OS {
            "macos" => (
                if cfg!(target_arch = "aarch64") {
                    "PlugIns/jre-aarch64/Contents/Home/bin/java"
                } else {
                    "PlugIns/jre-x86_64/Contents/Home/bin/java"
                },
                "Java",
                root.join("Java"),
            ),
            "windows" => ("jre64/bin/java.exe", "", root.clone()),
            _ => ("jre64/bin/java", "linux64", root.clone()),
        };
        fs::create_dir_all(root.join(native))?;
        fs::create_dir_all(work.join("media"))?;
        fs::create_dir_all(root.join(java).parent().unwrap())?;
        fs::write(root.join(java), "test")?;
        fs::write(work.join("projectzomboid.jar"), "test")?;
        let path = library.to_string_lossy().replace('\\', r"\\");
        fs::write(
            primary.join("steamapps/libraryfolders.vdf"),
            format!("\"path\"\t\"{path}\"\r\n"),
        )?;
        let roots = [primary];
        assert!(discover_in(&roots).is_err());
        fs::write(
            library.join("steamapps/appmanifest_108600.acf"),
            "\"buildid\" \"12345\"\n",
        )?;
        let game = discover_in(&roots)?;
        assert_eq!(game.root, root.canonicalize()?);
        assert_eq!(game.steam_build_id.as_deref(), Some("12345"));
        Ok(())
    }

    #[test]
    fn parses_steam_build_id() {
        let acf = r#"
"AppState"
{
	"appid"		"108600"
	"buildid"		"17345678"
}
"#;
        assert_eq!(parse_acf_build_id(acf).as_deref(), Some("17345678"));
        assert_eq!(parse_acf_build_id("\"buildid\" \"\"\n"), None);
    }

    #[test]
    fn rejects_missing_bundled_jvm() {
        let dir = tempfile::tempdir().unwrap();
        assert!(inspect(dir.path()).is_err());
    }
}
