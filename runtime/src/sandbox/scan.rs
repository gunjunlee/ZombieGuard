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
    check_batch_in(dir, None)
}

pub fn check_batch_in(dir: &Path, prepared: Option<&super::Workspace>) -> Result<()> {
    let dir = require_real_dir(dir, "mod batch")?;
    let data = if let Some(scan) = prepared {
        ensure!(
            super::appcontainer_mode()
                && dir.parent() == Some(scan.opts.root.join("readonly").as_path()),
            "invalid scanner staging"
        );
        // The launcher populated this fresh scanner-only tree directly.
        run_staged(scan, &Job::Batch(dir), 256)?
    } else {
        run_in(&super::Workspace::new()?, &Job::Batch(dir), 256)?
    };
    let summary: Summary = serde_json::from_slice(&data)?;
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
    let workspace = super::Workspace::new()?;
    let job = Job::Report(inputs);
    let mut report: ScanReport = serde_json::from_slice(&run_in(&workspace, &job, 64 << 20)?)?;
    if super::appcontainer_mode()
        && let Job::Report(inputs) = job
    {
        // Restore caller paths in the standalone report before the copies disappear.
        let base = workspace.opts.root.join("readonly");
        for target in &mut report.targets {
            let relative = target.path.strip_prefix(&base)?;
            let mut parts = relative.components();
            let index: usize = parts
                .next()
                .and_then(|p| p.as_os_str().to_str())
                .and_then(|s| s.strip_prefix("input-"))
                .context("invalid scan target")?
                .parse()?;
            let source = inputs.get(index).context("unknown scan target")?;
            let rest = parts
                .as_path()
                .strip_prefix(source.file_name().context("scan input name")?)?;
            let original = if rest.as_os_str().is_empty() {
                source.clone()
            } else {
                source.join(rest)
            };
            let old = target.path.to_string_lossy();
            for finding in &mut target.findings {
                if let Some(suffix) = finding.location.strip_prefix(old.as_ref()) {
                    finding.location = format!("{}{suffix}", original.display());
                }
            }
            target.path = original;
        }
        report.findings = report
            .targets
            .iter()
            .flat_map(|t| t.findings.iter().cloned())
            .collect();
    }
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
    ensure!(!cfg!(windows), "Windows shell disabled");
    run_in(workspace, &Job::Shell(script), 0)?;
    Ok(())
}

pub const MAX_INPUT_BYTES: u64 = 8 << 30;
pub const MAX_INPUT_ENTRIES: usize = 200_000;

fn copy_input(
    src: &Path,
    dst: &Path,
    depth: u8,
    bytes: &mut u64,
    entries: &mut usize,
) -> Result<()> {
    ensure!(depth < 64 && *entries > 0, "scan input too large");
    *entries -= 1;
    if src.is_dir() {
        require_real_dir(src, "scan directory")?;
        std::fs::create_dir(dst)?;
        for item in std::fs::read_dir(src)? {
            let item = item?;
            copy_input(
                &item.path(),
                &dst.join(item.file_name()),
                depth + 1,
                bytes,
                entries,
            )?;
        }
    } else {
        let file = crate::integrity::open_regular(src)?;
        let len = file.metadata()?.len();
        *bytes = bytes.checked_sub(len).context("scan input too large")?;
        let mut out = std::fs::File::create_new(dst)?;
        ensure!(
            std::io::copy(&mut file.take(len + 1), &mut out)? == len,
            "scan input changed"
        );
    }
    Ok(())
}

fn run_in(workspace: &super::Workspace, job: &Job, limit: u64) -> Result<Vec<u8>> {
    let staged;
    let job = if super::appcontainer_mode() {
        let mut remaining = MAX_INPUT_BYTES;
        let mut entries = MAX_INPUT_ENTRIES;
        let mut copy = |source: &Path, index: usize| -> Result<PathBuf> {
            let parent = workspace.opts.root.join(format!("readonly/input-{index}"));
            ensure!(!parent.starts_with(source), "scan input includes workspace");
            std::fs::create_dir(&parent)?;
            let target = parent.join(source.file_name().context("scan input name")?);
            copy_input(source, &target, 0, &mut remaining, &mut entries)?;
            Ok(target)
        };
        staged = match job {
            Job::Batch(dir) => Job::Batch(copy(dir, 0)?),
            Job::Report(paths) => Job::Report(
                paths
                    .iter()
                    .enumerate()
                    .map(|(i, p)| copy(p, i))
                    .collect::<Result<_>>()?,
            ),
            Job::Install(script) => Job::Install(script.clone()),
            Job::Shell(_) => anyhow::bail!("Windows offline only"),
        };
        &staged
    } else {
        job
    };
    run_staged(workspace, job, limit)
}

fn run_staged(workspace: &super::Workspace, job: &Job, limit: u64) -> Result<Vec<u8>> {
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
    // Keep desktop imports out of the headless Windows worker.
    let worker = if cfg!(windows) {
        "szb-scan-worker"
    } else {
        "szb-scan"
    };
    let scanner = require_regular_file(&sibling(worker), "mod scanner")?;
    let scanner = super::staged_exe(&workspace.opts, &scanner)?;
    let opts = &workspace.opts;
    // Never grant the game a path into this job or put mod names in a shell command.
    std::fs::write(
        opts.root.join("readonly/job.json"),
        serde_json::to_vec(job)?,
    )?;
    let shell = matches!(job, Job::Shell(_));
    let request = build_request(&probe, opts, None, Some((&scanner, inputs)), shell)?;
    let request = verified_command(request, &[utf8(&scanner)?, "--worker".into()], Some(75_000))?;
    let mut child = super::spawn(request)?;
    if !child.warnings().is_empty() {
        child.kill()?;
        anyhow::bail!("scanner isolation warnings: {:?}", child.warnings());
    }
    // Do not let the worker open inputs until the sandbox has accepted the policy.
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
    fn private_scan_snapshots_are_bounded_and_independent() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let src = tmp.path().join("file");
        let dst = tmp.path().join("snapshot");
        std::fs::write(&src, b"test")?;
        assert!(copy_input(&src, &dst, 0, &mut 3, &mut 1).is_err());
        assert!(copy_input(&src, &dst, 0, &mut 4, &mut 0).is_err());
        copy_input(&src, &dst, 0, &mut 4, &mut 1)?;
        std::fs::write(&src, b"changed")?;
        assert_eq!(std::fs::read(&dst)?, b"test");
        Ok(())
    }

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
