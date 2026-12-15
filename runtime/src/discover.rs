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
    let root = match std::env::var_os("SZB_GAME_DIR") {
        Some(path) => PathBuf::from(path),
        None => {
            #[cfg(target_os = "macos")]
            let path = PathBuf::from(std::env::var("HOME")?).join("Library/Application Support/Steam/steamapps/common/ProjectZomboid/Project Zomboid.app/Contents");
            #[cfg(target_os = "linux")]
            let path = PathBuf::from(std::env::var("HOME")?)
                .join(".local/share/Steam/steamapps/common/ProjectZomboid");
            #[cfg(windows)]
            let path = PathBuf::from(std::env::var("ProgramFiles(x86)")?)
                .join("Steam/steamapps/common/ProjectZomboid");
            path
        }
    };
    inspect(&root)
}

fn inspect(root: &Path) -> Result<GameInstall> {
    let root = require_real_dir(root, "game install (set SZB_GAME_DIR)")?;
    let (java, jar, natives) = match std::env::consts::OS {
        "macos" => (
            if cfg!(target_arch = "aarch64") {
                "PlugIns/jre-aarch64/Contents/Home/bin/java"
            } else {
                "PlugIns/jre-x86_64/Contents/Home/bin/java"
            },
            "Java/projectzomboid.jar",
            "Java",
        ),
        "windows" => ("jre64/bin/java.exe", "projectzomboid.jar", "win64"),
        "linux" => ("jre64/bin/java", "projectzomboid.jar", "linux64"),
        _ => bail!("unsupported platform"),
    };
    let java = require_regular_file(&root.join(java), "bundled JVM")?;
    let main_jar = require_regular_file(&root.join(jar), "game JAR")?;
    let native_dir = require_real_dir(&root.join(natives), "native libraries")?;
    for path in [&java, &main_jar, &native_dir] {
        ensure!(path.starts_with(&root), "game path outside installation");
    }
    let working_dir = if cfg!(target_os = "macos") {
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
