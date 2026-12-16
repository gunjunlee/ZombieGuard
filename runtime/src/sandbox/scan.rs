//! Run each inspection in a fresh, headless sandbox unrelated to the JVM session.
use super::{build_request, utf8, verified_command};
use crate::integrity::{require_real_dir, require_regular_file};
use crate::policy::ScanPolicy;
use crate::probe::ProbeOptions;
use crate::scanner::{SCAN_SCHEMA, ScanReport, Severity, scan_paths};
use anyhow::{Context, Result, ensure};
use mxc_sdk::v1::{self, WaitResult};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[path = "installer.rs"]
mod installer;

#[derive(Serialize, Deserialize)]
enum Job {
    Install(String),
    Shell(String),
    Batch(PathBuf),
    Report(Vec<PathBuf>),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    files: usize,
    findings: usize,
    // A missing field is a malformed response. A clean report explicitly sends null.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    severity: Option<Severity>,
}

pub fn check_batch(dir: &Path) -> Result<()> {
    let job = Job::Batch(require_real_dir(dir, "mod batch")?);
    let summary: Summary = serde_json::from_slice(&run(&job, 256)?)?;
    ensure!(
        summary.severity != Some(Severity::Critical)
            && summary.severity.is_some() == (summary.findings > 0)
            && summary.files > 0,
        "invalid scanner verdict"
    );
    eprintln!(
        "Scanned {} files, {} findings, max severity {:?}",
        summary.files, summary.findings, summary.severity
    );
    Ok(())
}

pub fn report(paths: &[PathBuf]) -> Result<ScanReport> {
    let inputs = paths
        .iter()
        .map(|p| {
            if p.is_dir() {
                require_real_dir(p, "scan directory")
            } else {
                require_regular_file(p, "scan file")
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let report: ScanReport = serde_json::from_slice(&run(&Job::Report(inputs), 64 << 20)?)?;
    ensure!(report.schema == SCAN_SCHEMA, "invalid scanner report");
    Ok(report)
}

pub fn request(
    probe: &Path,
    opts: &ProbeOptions,
    scanner: &Path,
    inputs: &[PathBuf],
) -> Result<v1::ContainerRequest> {
    build_request(probe, opts, None, Some((scanner, inputs)), false)
}

fn run(job: &Job, limit: u64) -> Result<Vec<u8>> {
    run_in(&super::Workspace::new()?, job, limit)
}

pub fn install(workspace: &super::Workspace, script: String) -> Result<()> {
    let reply = run_in(workspace, &Job::Install(script), 128)?;
    ensure!(
        reply == b"ok",
        "installer rejected: {}",
        String::from_utf8_lossy(&reply)
    );
    Ok(())
}

pub fn shell(workspace: &mut super::Workspace, script: String) -> Result<()> {
    // cmd.exe is the workload here. Retain a denied executable control for this policy.
    #[cfg(windows)]
    {
        let system = std::env::var("SystemRoot")?;
        workspace.opts.exec_target = Some(require_regular_file(
            &Path::new(&system).join("System32/reg.exe"),
            "shell control",
        )?);
    }
    run_in(workspace, &Job::Shell(script), 0)?;
    Ok(())
}

fn run_in(workspace: &super::Workspace, job: &Job, limit: u64) -> Result<Vec<u8>> {
    let inputs = match job {
        Job::Shell(_) | Job::Install(_) => &[][..],
        Job::Batch(dir) => std::slice::from_ref(dir),
        Job::Report(paths) => paths.as_slice(),
    };
    ensure!(
        matches!(job, Job::Install(_) | Job::Shell(_)) || !inputs.is_empty(),
        "usage: szb-scan PATH..."
    );
    let exe = std::env::current_exe()?;
    let sibling =
        |name: &str| exe.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let probe = require_regular_file(&sibling("szb-probe"), "scanner sandbox probe")?;
    // The MXC host imports shell32 on Windows. Keep those imports out of
    // the worker so it can start with Win32k disabled.
    let worker = if cfg!(windows) {
        "szb-scan-worker"
    } else {
        "szb-scan"
    };
    let scanner = require_regular_file(&sibling(worker), "mod scanner")?;
    let opts = &workspace.opts;
    // Never grant the game a path into this job or put mod names in a shell command.
    std::fs::write(
        opts.root.join("readonly/job.json"),
        serde_json::to_vec(job)?,
    )?;
    let shell = matches!(job, Job::Shell(_));
    let request = build_request(&probe, opts, None, Some((&scanner, inputs)), shell)?;
    let request = verified_command(request, &[utf8(&scanner)?, "--worker".into()], Some(75_000))?;
    let mut child = v1::spawn(request, Default::default())?;
    if !child.warnings().is_empty() {
        child.kill()?;
        anyhow::bail!("scanner isolation warnings: {:?}", child.warnings());
    }
    // Do not let the worker open inputs until MXC has accepted the policy.
    child
        .take_stdin()
        .context("no scanner control pipe")?
        .write_all(&[1])?;
    let mut stdout = child.take_stdout().context("no scanner output")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut data = Vec::new();
        let result = if shell {
            let result = stdout.by_ref().take(8192).read_to_end(&mut data);
            let _ = std::io::copy(&mut stdout, &mut std::io::sink());
            result
        } else {
            stdout.take(limit + 1).read_to_end(&mut data)
        };
        let _ = tx.send(result.map(|_| data));
    });
    let outcome = child.wait()?;
    if shell {
        ensure!(child.warnings().is_empty(), "shell isolation warnings");
        drop(child);
        let data = rx.recv_timeout(Duration::from_secs(5))??;
        let log: String = String::from_utf8_lossy(&data)
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .collect();
        if !log.is_empty() {
            eprintln!("Shell output\n{log}");
        }
        ensure!(
            matches!(outcome, WaitResult::Exited(0)),
            "shell installation failed: {outcome:?}"
        );
        return Ok(Vec::new());
    }
    ensure!(
        child.warnings().is_empty() && matches!(outcome, WaitResult::Exited(0)),
        "mod scan rejected or failed: {outcome:?}"
    );
    let data = rx.recv_timeout(Duration::from_secs(5))??;
    ensure!(data.len() as u64 <= limit, "scanner output exceeded limit");
    Ok(data)
}

pub fn worker() -> Result<()> {
    let home = std::env::current_dir()?;
    let root = home
        .parent()
        .ok_or_else(|| anyhow::anyhow!("missing scanner root"))?;
    ensure!(
        std::env::var("SZB_SANDBOX_ACTIVE").as_deref() == Ok("1")
            && std::env::var("SZB_SANDBOX_BACKEND").as_deref() == Ok(super::backend_name())
            && home.join("in.txt").is_file()
            && std::fs::read(root.join("secret2.txt")).is_err()
            && std::fs::OpenOptions::new()
                .write(true)
                .open(root.join("readonly/in.txt"))
                .is_err(),
        "scanner requires isolation"
    );
    let mut start = [0];
    std::io::stdin().read_exact(&mut start)?;
    ensure!(start == [1], "scanner start denied");
    let job: Job = serde_json::from_slice(&std::fs::read(root.join("readonly/job.json"))?)?;
    let policy = ScanPolicy::default();
    let out = std::io::stdout().lock();
    match job {
        Job::Shell(script) => {
            drop(out);
            if let Err(err) =
                installer::shell(&root.join("readonly/package"), &home.join("game"), &script)
            {
                println!("Shell stopped: {err}");
                return Err(err);
            }
        }
        Job::Install(script) => {
            let mut out = out;
            match installer::run(&root.join("readonly/package"), &home.join("game"), &script) {
                Ok(()) => out.write_all(b"ok")?,
                Err(line) => write!(out, "line {line}")?,
            }
        }
        Job::Report(paths) => serde_json::to_writer(out, &scan_paths(&paths, &policy, None)?)?,
        Job::Batch(dir) => {
            let paths = std::fs::read_dir(dir)?
                .map(|e| Ok(e?.path()))
                .collect::<Result<Vec<_>>>()?;
            let report = scan_paths(&paths, &policy, None)?;
            ensure!(!report.should_block(&policy), "blocked by scanner");
            serde_json::to_writer(
                out,
                &Summary {
                    files: report.targets.len(),
                    findings: report.findings.len(),
                    severity: report.max_severity,
                },
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_summary_requires_an_explicit_severity_and_no_extra_fields() {
        for invalid in [
            r#"{"files":1,"findings":0}"#,
            r#"{"files":1,"findings":0,"severity":null,"extra":1}"#,
        ] {
            assert!(serde_json::from_str::<Summary>(invalid).is_err());
        }
    }
}
