//! File integrity and path-safety helpers.

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// SHA-256 of a file, streamed so large JARs do not need to fit in memory.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Refuse symlinks, junctions, and other reparse points where a trusted file is
/// expected. Returns the canonical path on success.
pub fn require_regular_file(path: &Path, what: &str) -> Result<PathBuf> {
    let meta = std::fs::symlink_metadata(path)
        .with_context(|| format!("inspecting {what} {}", path.display()))?;
    if is_reparse_or_symlink(&meta) {
        bail!(
            "{what} {} must not be a symlink or reparse point",
            path.display()
        );
    }
    if !meta.file_type().is_file() {
        bail!("{what} {} is not a regular file", path.display());
    }
    std::fs::canonicalize(path).with_context(|| format!("resolving {what} {}", path.display()))
}

/// Refuse symlinks/junctions for directories that must stay inside a trusted
/// tree.
pub fn require_real_dir(path: &Path, what: &str) -> Result<PathBuf> {
    let meta = std::fs::symlink_metadata(path)
        .with_context(|| format!("inspecting {what} {}", path.display()))?;
    if is_reparse_or_symlink(&meta) {
        bail!(
            "{what} {} must not be a symlink or reparse point",
            path.display()
        );
    }
    if !meta.file_type().is_dir() {
        bail!("{what} {} is not a directory", path.display());
    }
    std::fs::canonicalize(path).with_context(|| format!("resolving {what} {}", path.display()))
}

fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Write a file atomically with restrictive permissions where supported.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("file")
    ));
    {
        let mut f = File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        f.write_all(bytes)?;
        f.sync_all().ok();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).ok();
    }
    std::fs::rename(&tmp, path).with_context(|| format!("renaming into {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_known_bytes() {
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_as_regular_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("real.txt");
        std::fs::write(&target, b"x").unwrap();
        let link = dir.path().join("link.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(require_regular_file(&link, "test file").is_err());
        assert!(require_regular_file(&target, "test file").is_ok());
    }
}
