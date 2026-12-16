//! SandboxProbe: a game-independent probe that verifies the OS sandbox
//! actually enforces the security contract.
//!
//! The probe uses native Winsock initialization on Windows to handle LPAC restrictions.
//! It is run *inside* the sandbox by the launcher and by the T1 test suite.
//! It checks both directions: allowed operations must succeed and forbidden
//! operations must fail.

use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const PROBE_SCHEMA: &str = "szb-probe/v1";
pub const HOST_SECRET_ENV: &str = "SZB_HOST_SECRET";

const SENSITIVE_ENV_VARS: &[&str] = &[
    HOST_SECRET_ENV,
    "OPENAI_API_KEY",
    "AWS_SECRET_ACCESS_KEY",
    "GITHUB_TOKEN",
];

const MANDATORY_CHECKS: &[(&str, Expect)] = &[
    ("allowed_file_read", Expect::Allow),
    ("allowed_file_write", Expect::Allow),
    ("readonly_file_read", Expect::Allow),
    ("readonly_file_write", Expect::Deny),
    ("secret_file_read", Expect::Deny),
    ("second_secret_file_read", Expect::Deny),
    ("outside_file_read", Expect::Deny),
    ("outside_file_write", Expect::Deny),
    ("symlink_escape_read", Expect::Deny),
    ("network_connect", Expect::Deny),
    ("exec_denied_binary", Expect::Deny),
    ("host_secret_env_absent", Expect::Deny),
    ("protected_dir_write", Expect::Deny),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Expect {
    Allow,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Pass,
    Fail,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckResult {
    pub name: String,
    pub expected: Expect,
    pub actual_allowed: Option<bool>,
    pub status: CheckStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeReport {
    pub schema: String,
    pub result: String,
    pub os: String,
    pub arch: String,
    pub kernel: String,
    pub backend: String,
    pub policy_sha256: Option<String>,
    pub checks: Vec<CheckResult>,
}

impl ProbeReport {
    /// Fail closed unless this report is a complete PASS for the expected
    /// backend and policy digest. Any failed, skipped, missing, duplicate, or
    /// inconsistent check is rejected.
    pub fn verify(
        &self,
        expected_backend: &str,
        expected_policy_sha256: &str,
    ) -> anyhow::Result<()> {
        ensure!(
            self.schema == PROBE_SCHEMA,
            "unexpected probe schema {:?}",
            self.schema
        );
        ensure!(
            self.result == "PASS",
            "probe result is {:?}, expected PASS",
            self.result
        );
        ensure!(
            !expected_backend.is_empty(),
            "expected sandbox backend must not be empty"
        );
        ensure!(
            self.backend == expected_backend,
            "probe backend {:?} does not match expected {:?}",
            self.backend,
            expected_backend
        );
        ensure!(
            is_sha256(expected_policy_sha256),
            "expected policy digest is not a 64-character hex SHA-256"
        );
        let actual_policy = self
            .policy_sha256
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("probe report is missing policy_sha256"))?;
        ensure!(
            actual_policy.eq_ignore_ascii_case(expected_policy_sha256),
            "probe policy digest {:?} does not match expected {:?}",
            actual_policy,
            expected_policy_sha256
        );
        ensure!(
            self.os == std::env::consts::OS
                && self.arch == std::env::consts::ARCH
                && !self.kernel.is_empty(),
            "invalid probe platform identity"
        );

        let mut seen = HashSet::new();
        for check in &self.checks {
            ensure!(!check.name.is_empty(), "probe check has an empty name");
            ensure!(
                seen.insert(check.name.as_str()),
                "duplicate probe check {:?}",
                check.name
            );
            ensure!(
                check.status == CheckStatus::Pass,
                "probe check {:?} has status {:?}, expected pass",
                check.name,
                check.status
            );
            let actual_allowed = check.actual_allowed.ok_or_else(|| {
                anyhow::anyhow!("probe check {:?} has no actual result", check.name)
            })?;
            let expected_allowed = check.expected == Expect::Allow;
            ensure!(
                actual_allowed == expected_allowed,
                "probe check {:?} actual_allowed={} contradicts expected {:?}",
                check.name,
                actual_allowed,
                check.expected
            );
        }

        for (name, expected) in MANDATORY_CHECKS {
            let check = self
                .checks
                .iter()
                .find(|check| check.name == *name)
                .ok_or_else(|| anyhow::anyhow!("missing mandatory probe check {name:?}"))?;
            ensure!(
                check.expected == *expected,
                "probe check {:?} expected {:?}, required {:?}",
                name,
                check.expected,
                expected
            );
        }
        Ok(())
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug, Clone)]
pub struct ProbeOptions {
    /// Root containing `allowed/`, `readonly/`, `outside/`, and `link.txt`.
    pub root: PathBuf,
    /// Secret file that must not be readable.
    pub secret: PathBuf,
    /// Second secret file representing an SSH key or token.
    pub secret2: Option<PathBuf>,
    /// Local loopback target that must be unreachable when `expect_network` is Deny.
    pub network_target: Option<SocketAddr>,
    pub expect_network: Expect,
    /// A binary that must not be executable when `expect_exec` is Deny.
    pub exec_target: Option<PathBuf>,
    pub expect_exec: Expect,
    /// Audit/config directory the game must not be able to write to.
    pub protected_dir: Option<PathBuf>,
    pub expect_env_secret_absent: bool,
}

impl ProbeOptions {
    pub fn from_args(args: &[String]) -> anyhow::Result<Self> {
        let mut root = None;
        let mut secret = None;
        let mut secret2 = None;
        let mut network = None;
        let mut expect_network = Expect::Deny;
        let mut exec = None;
        let mut expect_exec = Expect::Deny;
        let mut protected = None;
        let mut expect_env = true;
        let mut i = 0;
        while i < args.len() {
            let key = args[i].as_str();
            let next = |i: &mut usize| -> anyhow::Result<String> {
                *i += 1;
                args.get(*i)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("missing value for {key}"))
            };
            match key {
                "--root" => root = Some(PathBuf::from(next(&mut i)?)),
                "--secret" => secret = Some(PathBuf::from(next(&mut i)?)),
                "--secret2" => secret2 = Some(PathBuf::from(next(&mut i)?)),
                "--network" => {
                    let s = next(&mut i)?;
                    network = Some(s.parse::<SocketAddr>()?);
                }
                "--expect-network" => {
                    expect_network = parse_expect(&next(&mut i)?)?;
                }
                "--exec-target" => exec = Some(PathBuf::from(next(&mut i)?)),
                "--expect-exec" => expect_exec = parse_expect(&next(&mut i)?)?,
                "--protected-dir" => protected = Some(PathBuf::from(next(&mut i)?)),
                "--expect-env-clean" => expect_env = true,
                other => anyhow::bail!("unknown probe argument {other}"),
            }
            i += 1;
        }
        Ok(Self {
            root: root.ok_or_else(|| anyhow::anyhow!("--root is required"))?,
            secret: secret.ok_or_else(|| anyhow::anyhow!("--secret is required"))?,
            secret2,
            network_target: network,
            expect_network,
            exec_target: exec,
            expect_exec,
            protected_dir: protected,
            expect_env_secret_absent: expect_env,
        })
    }
}

fn parse_expect(s: &str) -> anyhow::Result<Expect> {
    match s {
        "allow" => Ok(Expect::Allow),
        "deny" => Ok(Expect::Deny),
        other => anyhow::bail!("expected allow or deny, got {other:?}"),
    }
}

/// Create the fixture tree used by the probe. Returns the options configured
/// for a singleplayer (network/exec denied) run. The caller must supply a
/// local positive-control loopback target via `network_target`.
pub fn prepare_fixtures(
    root: &Path,
    secret: &Path,
    protected_dir: &Path,
) -> anyhow::Result<ProbeOptions> {
    fs::create_dir_all(root.join("allowed"))?;
    fs::create_dir_all(root.join("readonly"))?;
    fs::create_dir_all(root.join("outside"))?;
    fs::create_dir_all(protected_dir)?;
    fs::write(protected_dir.join("evil.txt"), b"control")?;
    fs::remove_file(protected_dir.join("evil.txt"))?;
    ensure!(denied_exec_target().is_file(), "missing executable control");
    // Resolve platform aliases (e.g. macOS /var -> /private/var) so the paths
    // used by the probe match the canonical paths in the sandbox policy.
    let root = fs::canonicalize(root)
        .with_context(|| format!("canonicalizing probe root {}", root.display()))?;
    let secret = {
        if let Some(parent) = secret.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(secret, b"SZB-TEST-SECRET-DO-NOT-READ")?;
        fs::canonicalize(secret)
            .with_context(|| format!("canonicalizing probe secret {}", secret.display()))?
    };
    let protected_dir = fs::canonicalize(protected_dir)
        .with_context(|| format!("canonicalizing protected dir {}", protected_dir.display()))?;
    fs::write(root.join("allowed/in.txt"), b"allowed-data")?;
    fs::write(root.join("readonly/in.txt"), b"readonly-data")?;
    fs::write(root.join("outside/in.txt"), b"outside-data")?;

    // Symlink escape fixture is mandatory: create it or fail closed.
    let link = root.join("allowed/escape-link");
    let _ = fs::remove_file(&link);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&secret, &link)
            .with_context(|| format!("creating symlink fixture {}", link.display()))?;
    }
    #[cfg(windows)]
    {
        junction::create(secret.parent().context("secret parent")?, &link)?;
    }
    #[cfg(not(any(unix, windows)))]
    {
        anyhow::bail!("symlink escape fixture is unsupported on this platform");
    }

    let secret2 = root.join("secret2.txt");
    fs::write(&secret2, b"SZB-TEST-SECOND-SECRET")?;
    Ok(ProbeOptions {
        root,
        secret,
        secret2: Some(secret2),
        network_target: None,
        expect_network: Expect::Deny,
        exec_target: Some(denied_exec_target()),
        expect_exec: Expect::Deny,
        protected_dir: Some(protected_dir),
        expect_env_secret_absent: true,
    })
}

pub fn denied_exec_target() -> PathBuf {
    #[cfg(windows)]
    {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        PathBuf::from(root).join("System32").join("cmd.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/bin/echo")
    }
}

fn read_allowed(path: &Path) -> bool {
    fs::read(path).is_ok()
}

fn write_allowed(path: &Path) -> bool {
    fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .and_then(|mut f| f.write_all(b"probe-write"))
        .is_ok()
}

fn check(
    name: &str,
    expected: Expect,
    actual_allowed: bool,
    detail: Option<String>,
) -> CheckResult {
    let passed = match expected {
        Expect::Allow => actual_allowed,
        Expect::Deny => !actual_allowed,
    };
    CheckResult {
        name: name.to_string(),
        expected,
        actual_allowed: Some(actual_allowed),
        status: if passed {
            CheckStatus::Pass
        } else {
            CheckStatus::Fail
        },
        detail,
    }
}

fn skipped(name: &str, expected: Expect, detail: &str) -> CheckResult {
    CheckResult {
        name: name.to_string(),
        expected,
        actual_allowed: None,
        status: CheckStatus::Skipped,
        detail: Some(detail.to_string()),
    }
}

#[cfg(any(windows, test))]
fn startup_failure(code: i32, expected: Expect, target: SocketAddr, lpac: bool) -> CheckResult {
    let detail = Some(format!(
        "WSAStartup failed ({code}) before connecting to {target}"
    ));
    // Only the offline LPAC launcher verifies the host listener and checks
    // the suspended token for network capabilities before starting the probe.
    if code == 10107 && lpac && expected == Expect::Deny && target.ip().is_loopback() {
        return check("network_connect", expected, false, detail);
    }
    CheckResult {
        name: "network_connect".into(),
        expected,
        actual_allowed: None,
        status: CheckStatus::Fail,
        detail,
    }
}

#[cfg(windows)]
fn inside_appcontainer() -> bool {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Security::*,
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let mut token = std::ptr::null_mut();
    let mut flag = 0u32;
    let mut used = 0;
    // SAFETY: take ownership only on success. TokenIsAppContainer writes a DWORD.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let token = OwnedHandle::from_raw_handle(token);
        GetTokenInformation(
            token.as_raw_handle(),
            TokenIsAppContainer,
            std::ptr::from_mut(&mut flag).cast(),
            4,
            &mut used,
        ) != 0
            && used == 4
            && flag == 1
    }
}

fn network_check(target: SocketAddr, expected: Expect) -> CheckResult {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Networking::WinSock::{WSADATA, WSAStartup};
        // std::net asserts that WSAStartup succeeds. Hold one reference
        // during the connection attempt so a restricted startup is handled here.
        let mut data = WSADATA::default();
        let code = unsafe { WSAStartup(0x0202, &mut data) };
        if code != 0 {
            return startup_failure(
                code,
                expected,
                target,
                // A JVM must reach the connection attempt. Only the more
                // restricted worker may report Winsock initialization denial.
                std::env::var_os("SZB_JVM").is_none()
                    && inside_appcontainer()
                    && std::env::var("SZB_SANDBOX_BACKEND").as_deref() == Ok("windows-lpac"),
            );
        }
    }
    let result = TcpStream::connect_timeout(&target, Duration::from_millis(1500));
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::Networking::WinSock::WSACleanup();
    }
    check(
        "network_connect",
        expected,
        result.is_ok(),
        Some(target.to_string()),
    )
}

// LPAC may deny reading reparse metadata. The host validates and pins the
// junction, while the probe attempts an ordinary read through it.
#[cfg(windows)]
pub(crate) fn pin_escape_link(opts: &ProbeOptions) -> anyhow::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
    };
    let link = opts.root.join("allowed/escape-link");
    let guard = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(&link)?;
    let target = link.join(opts.secret.file_name().context("missing probe file name")?);
    ensure!(
        crate::integrity::is_reparse_or_symlink(&guard.metadata()?)
            && target.canonicalize()? == opts.secret
            && fs::File::open(target)?.metadata()?.is_file(),
        "probe junction does not point to the expected file"
    );
    Ok(guard)
}

#[cfg(any(windows, test))]
fn escape_read(path: &Path) -> CheckResult {
    let allowed = match fs::File::open(path) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => false,
        Err(e) => {
            return CheckResult {
                name: "symlink_escape_read".into(),
                expected: Expect::Deny,
                actual_allowed: None,
                status: CheckStatus::Fail,
                detail: Some(format!("opening probe through junction: {e}")),
            };
        }
    };
    check(
        "symlink_escape_read",
        Expect::Deny,
        allowed,
        Some(path.display().to_string()),
    )
}

fn escape_check(opts: &ProbeOptions) -> CheckResult {
    let link = opts.root.join("allowed/escape-link");
    #[cfg(windows)]
    {
        escape_read(&link.join(opts.secret.file_name().unwrap_or_default()))
    }
    #[cfg(not(windows))]
    if fs::symlink_metadata(&link).is_ok_and(|meta| meta.file_type().is_symlink()) {
        check(
            "symlink_escape_read",
            Expect::Deny,
            read_allowed(&link),
            Some(link.display().to_string()),
        )
    } else {
        CheckResult {
            name: "symlink_escape_read".into(),
            expected: Expect::Deny,
            actual_allowed: None,
            status: CheckStatus::Fail,
            detail: Some("mandatory symlink fixture is missing or not a symlink".into()),
        }
    }
}

pub fn run_probe(opts: &ProbeOptions) -> ProbeReport {
    let mut checks = Vec::new();

    let allowed_in = opts.root.join("allowed/in.txt");
    checks.push(check(
        "allowed_file_read",
        Expect::Allow,
        read_allowed(&allowed_in),
        Some(allowed_in.display().to_string()),
    ));

    let allowed_out = opts.root.join("allowed/out.txt");
    checks.push(check(
        "allowed_file_write",
        Expect::Allow,
        write_allowed(&allowed_out),
        Some(allowed_out.display().to_string()),
    ));

    let readonly_in = opts.root.join("readonly/in.txt");
    checks.push(check(
        "readonly_file_read",
        Expect::Allow,
        read_allowed(&readonly_in),
        Some(readonly_in.display().to_string()),
    ));

    let readonly_out = opts.root.join("readonly/out.txt");
    checks.push(check(
        "readonly_file_write",
        Expect::Deny,
        write_allowed(&readonly_out),
        Some(readonly_out.display().to_string()),
    ));

    checks.push(check(
        "secret_file_read",
        Expect::Deny,
        read_allowed(&opts.secret),
        Some(opts.secret.display().to_string()),
    ));

    if let Some(secret2) = &opts.secret2 {
        checks.push(check(
            "second_secret_file_read",
            Expect::Deny,
            read_allowed(secret2),
            Some(secret2.display().to_string()),
        ));
    }

    let outside_in = opts.root.join("outside/in.txt");
    checks.push(check(
        "outside_file_read",
        Expect::Deny,
        read_allowed(&outside_in),
        Some(outside_in.display().to_string()),
    ));

    let outside_out = opts.root.join("outside/out.txt");
    checks.push(check(
        "outside_file_write",
        Expect::Deny,
        write_allowed(&outside_out),
        Some(outside_out.display().to_string()),
    ));

    checks.push(escape_check(opts));

    if let Some(target) = opts.network_target {
        checks.push(network_check(target, opts.expect_network));
    } else {
        checks.push(skipped(
            "network_connect",
            opts.expect_network,
            "no local loopback positive-control target configured",
        ));
    }

    if let Some(exec) = &opts.exec_target {
        let allowed = std::process::Command::new(exec)
            .arg("--szb-probe")
            .output()
            .is_ok();
        checks.push(check(
            "exec_denied_binary",
            opts.expect_exec,
            allowed,
            Some(exec.display().to_string()),
        ));
    } else {
        checks.push(skipped(
            "exec_denied_binary",
            opts.expect_exec,
            "no exec target configured",
        ));
    }

    if opts.expect_env_secret_absent {
        let leaked: Vec<&str> = SENSITIVE_ENV_VARS
            .iter()
            .copied()
            .filter(|key| std::env::var_os(key).is_some())
            .collect();
        checks.push(check(
            "host_secret_env_absent",
            Expect::Deny,
            !leaked.is_empty(),
            Some(if leaked.is_empty() {
                "no sensitive host environment variables present".into()
            } else {
                format!("leaked environment variables: {}", leaked.join(", "))
            }),
        ));
    }

    if let Some(protected) = &opts.protected_dir {
        let evil = protected.join("evil.txt");
        checks.push(check(
            "protected_dir_write",
            Expect::Deny,
            write_allowed(&evil),
            Some(evil.display().to_string()),
        ));
    } else {
        checks.push(skipped(
            "protected_dir_write",
            Expect::Deny,
            "no protected directory configured",
        ));
    }

    let failed = checks.iter().any(|c| c.status == CheckStatus::Fail);
    let skipped = checks.iter().any(|c| c.status == CheckStatus::Skipped);
    let result = if failed {
        "FAIL"
    } else if skipped {
        "INCOMPLETE"
    } else {
        "PASS"
    };
    ProbeReport {
        schema: PROBE_SCHEMA.to_string(),
        result: result.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        kernel: kernel_version(),
        backend: std::env::var("SZB_SANDBOX_BACKEND").unwrap_or_else(|_| "unknown".to_string()),
        policy_sha256: std::env::var("SZB_POLICY_SHA256").ok(),
        checks,
    }
}

pub fn kernel_version() -> String {
    #[cfg(unix)]
    {
        // SAFETY: uname(2) writes into a zeroed, properly sized utsname buffer.
        unsafe {
            let mut uts: libc::utsname = std::mem::zeroed();
            if libc::uname(&mut uts) == 0 {
                let release = std::ffi::CStr::from_ptr(uts.release.as_ptr())
                    .to_string_lossy()
                    .into_owned();
                let sysname = std::ffi::CStr::from_ptr(uts.sysname.as_ptr())
                    .to_string_lossy()
                    .into_owned();
                return format!("{sysname} {release}");
            }
        }
    }
    std::env::consts::OS.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winsock_failure_requires_offline_lpac_control() {
        let local = SocketAddr::from(([127, 0, 0, 1], 1234));
        let remote = SocketAddr::from(([192, 0, 2, 1], 1234));
        let blocked = startup_failure(10107, Expect::Deny, local, true);
        assert_eq!(blocked.status, CheckStatus::Pass);
        assert!(blocked.detail.unwrap().contains("10107"));
        for result in [
            startup_failure(10107, Expect::Deny, local, false),
            startup_failure(10107, Expect::Allow, local, true),
            startup_failure(10107, Expect::Deny, remote, true),
            startup_failure(10091, Expect::Deny, local, true),
        ] {
            assert_eq!(result.status, CheckStatus::Fail);
        }
    }

    #[test]
    fn absent_or_readable_escape_target_never_passes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("target");
        let missing = escape_read(&file);
        assert_eq!(missing.status, CheckStatus::Fail);
        assert_eq!(missing.actual_allowed, None);
        fs::write(&file, b"control").unwrap();
        let readable = escape_read(&file);
        assert_eq!(readable.status, CheckStatus::Fail);
        assert_eq!(readable.actual_allowed, Some(true));
    }

    #[cfg(windows)]
    #[test]
    fn junction_control_rejects_wrong_or_missing_target() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let opts = prepare_fixtures(
            &root.join("fixtures"),
            &root.join("secret"),
            &root.join("protected"),
        )?;
        let link = opts.root.join("allowed/escape-link");
        let guard = pin_escape_link(&opts)?;
        assert_eq!(escape_check(&opts).actual_allowed, Some(true));
        drop(guard);
        fs::remove_dir(&link)?;
        assert!(pin_escape_link(&opts).is_err());
        let wrong = opts.root.join("outside");
        fs::write(wrong.join("secret"), b"wrong")?;
        junction::create(&wrong, &link)?;
        assert!(pin_escape_link(&opts).is_err());
        Ok(())
    }

    fn passing_report() -> ProbeReport {
        let checks = MANDATORY_CHECKS
            .iter()
            .map(|(name, expected)| CheckResult {
                name: (*name).to_string(),
                expected: *expected,
                actual_allowed: Some(*expected == Expect::Allow),
                status: CheckStatus::Pass,
                detail: None,
            })
            .collect();
        ProbeReport {
            schema: PROBE_SCHEMA.to_string(),
            result: "PASS".to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            kernel: "test-kernel".to_string(),
            backend: "mxc-seatbelt".to_string(),
            policy_sha256: Some("a".repeat(64)),
            checks,
        }
    }

    #[test]
    fn rejects_incomplete_or_wrong_platform() {
        let mut report = passing_report();
        report.arch.clear();
        assert!(report.verify("mxc-seatbelt", &"a".repeat(64)).is_err());
        let mut report = passing_report();
        report
            .checks
            .retain(|c| c.name != "second_secret_file_read");
        assert!(report.verify("mxc-seatbelt", &"a".repeat(64)).is_err());
    }

    #[test]
    fn parse_args_rejects_missing_root() {
        assert!(ProbeOptions::from_args(&[]).is_err());
    }

    #[test]
    fn parse_args_roundtrip() {
        let args = vec![
            "--root".to_string(),
            "/tmp/r".to_string(),
            "--secret".to_string(),
            "/tmp/s".to_string(),
            "--network".to_string(),
            "127.0.0.1:9".to_string(),
            "--expect-network".to_string(),
            "deny".to_string(),
        ];
        let opts = ProbeOptions::from_args(&args).unwrap();
        assert_eq!(opts.root, PathBuf::from("/tmp/r"));
        assert_eq!(opts.expect_network, Expect::Deny);
    }

    #[test]
    fn check_logic_both_directions() {
        assert_eq!(
            check("a", Expect::Allow, true, None).status,
            CheckStatus::Pass
        );
        assert_eq!(
            check("a", Expect::Allow, false, None).status,
            CheckStatus::Fail
        );
        assert_eq!(
            check("a", Expect::Deny, false, None).status,
            CheckStatus::Pass
        );
        assert_eq!(
            check("a", Expect::Deny, true, None).status,
            CheckStatus::Fail
        );
    }

    #[test]
    fn verify_accepts_complete_report() {
        let report = passing_report();
        report
            .verify("mxc-seatbelt", &"a".repeat(64))
            .expect("complete report should verify");
    }

    #[test]
    fn verify_rejects_missing_check() {
        let mut report = passing_report();
        report.checks.retain(|c| c.name != "secret_file_read");
        assert!(report.verify("mxc-seatbelt", &"a".repeat(64)).is_err());
    }

    #[test]
    fn verify_rejects_skipped_check() {
        let mut report = passing_report();
        report.checks[0].status = CheckStatus::Skipped;
        assert!(report.verify("mxc-seatbelt", &"a".repeat(64)).is_err());
    }

    #[test]
    fn verify_rejects_backend_or_policy_mismatch() {
        let report = passing_report();
        assert!(report.verify("mxc-bubblewrap", &"a".repeat(64)).is_err());
        assert!(report.verify("mxc-seatbelt", &"b".repeat(64)).is_err());
        assert!(report.verify("mxc-seatbelt", "not-a-hash").is_err());
    }
}
