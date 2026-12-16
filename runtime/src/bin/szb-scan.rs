use anyhow::{Result, ensure};
use secure_zombie_buddy::{policy::ScanPolicy, sandbox::scan};
use std::path::PathBuf;

fn main() -> Result<()> {
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if paths == [std::path::Path::new("--worker")] {
        return scan::worker();
    }
    let report = scan::report(&paths)?;
    serde_json::to_writer_pretty(std::io::stdout().lock(), &report)?;
    println!();
    ensure!(
        !report.should_block(&ScanPolicy::default()),
        "blocked by scanner"
    );
    Ok(())
}
