use anyhow::{Result, ensure};
use secure_zombie_buddy::{policy::ScanPolicy, scanner::scan_paths};

fn main() -> Result<()> {
    let paths: Vec<_> = std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .collect();
    ensure!(!paths.is_empty(), "usage: szb-scan PATH...");
    let policy = ScanPolicy::default();
    let report = scan_paths(&paths, &policy, None)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    ensure!(!report.should_block(&policy), "blocked by scanner");
    Ok(())
}
