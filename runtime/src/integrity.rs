//! File integrity and path-safety helpers.

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::fs::{File, Metadata, OpenOptions};
use std::io::Read;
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

pub(crate) fn is_reparse_or_symlink(meta: &Metadata) -> bool {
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

/// Open a regular file without following a final symlink or reparse point.
/// The opened handle is re-validated so a check-then-open swap cannot redirect it.
pub fn open_regular(path: &Path) -> anyhow::Result<std::fs::File> {
    let meta = std::fs::symlink_metadata(path)
        .with_context(|| format!("inspecting regular file {}", path.display()))?;
    if is_reparse_or_symlink(&meta) {
        bail!(
            "regular file {} must not be a symlink or reparse point",
            path.display()
        );
    }
    if !meta.file_type().is_file() {
        bail!("{} is not a regular file", path.display());
    }

    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = opts
        .open(path)
        .with_context(|| format!("opening regular file {}", path.display()))?;
    let opened = file
        .metadata()
        .with_context(|| format!("inspecting opened regular file {}", path.display()))?;
    if is_reparse_or_symlink(&opened) || !opened.is_file() {
        bail!(
            "regular file {} changed or is not a regular file",
            path.display()
        );
    }
    Ok(file)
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
        assert!(open_regular(&link).is_err());
        assert!(open_regular(&target).is_ok());
        assert!(open_regular(dir.path()).is_err());
        assert!(open_regular(Path::new("/dev/null")).is_err());
    }
}
