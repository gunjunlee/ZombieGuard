use secure_zombie_buddy::probe::{ProbeOptions, run_probe};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match ProbeOptions::from_args(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("szb-probe: {e}");
            return ExitCode::from(64);
        }
    };
    let report = run_probe(&opts);
    match serde_json::to_string_pretty(&report) {
        Ok(json) => println!("{json}"),
        Err(e) => {
            eprintln!("szb-probe: failed to serialize report: {e}");
            return ExitCode::from(70);
        }
    }
    let backend = std::env::var("SZB_SANDBOX_BACKEND").unwrap_or_default();
    let policy_hash = std::env::var("SZB_POLICY_SHA256").unwrap_or_default();
    match report.verify(&backend, &policy_hash) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("szb-probe: verification failed: {e:#}");
            ExitCode::from(1)
        }
    }
}
