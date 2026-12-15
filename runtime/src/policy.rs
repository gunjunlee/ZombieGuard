//! Resource limits for static inspection. Launch permissions are fixed by the runtime.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanPolicy {
    /// If true, a scanner failure or high-severity finding blocks launch.
    #[serde(default = "default_true")]
    pub required: bool,
    #[serde(default = "default_true")]
    pub use_yara: bool,
    /// Additional rules directory. Built-in rules are always loaded.
    #[serde(default)]
    pub rules_dir: Option<PathBuf>,
    /// Maximum uncompressed bytes per archive entry.
    #[serde(default = "default_max_entry")]
    pub max_entry_bytes: u64,
    /// Maximum total uncompressed bytes per archive.
    #[serde(default = "default_max_total")]
    pub max_total_bytes: u64,
    /// Maximum number of archive entries.
    #[serde(default = "default_max_entries")]
    pub max_entries: usize,
    /// Maximum archive file size on disk.
    #[serde(default = "default_max_file")]
    pub max_file_bytes: u64,
    /// Minimum severity that blocks launch: `critical`, `high`, `medium`, `low`, `none`.
    #[serde(default = "default_block_on")]
    pub block_on: String,
}

fn default_true() -> bool {
    true
}
fn default_max_entry() -> u64 {
    32 * 1024 * 1024
}
fn default_max_total() -> u64 {
    256 * 1024 * 1024
}
fn default_max_entries() -> usize {
    20_000
}
fn default_max_file() -> u64 {
    256 * 1024 * 1024
}
fn default_block_on() -> String {
    "critical".to_string()
}

impl Default for ScanPolicy {
    fn default() -> Self {
        Self {
            required: true,
            use_yara: true,
            rules_dir: None,
            max_entry_bytes: default_max_entry(),
            max_total_bytes: default_max_total(),
            max_entries: default_max_entries(),
            max_file_bytes: default_max_file(),
            block_on: default_block_on(),
        }
    }
}
