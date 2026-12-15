//! T1 security-contract tests: run the SandboxProbe inside a real MXC sandbox
//! and verify that both allowed operations succeed and forbidden operations
//! fail. Mutation tests then weaken the policy and require the probe to fail.

use mxc_sdk::v1::policy::{
    ClipboardPolicy, FilesystemPolicy, NetworkAction, NetworkEgressPolicy, NetworkIngressPolicy,
    NetworkPolicy as MxcNetworkPolicy, UiPolicy,
};
use mxc_sdk::v1::{self, ContainerRequest, Containment, WaitResult};
use secure_zombie_buddy::probe::{CheckStatus, ProbeOptions, ProbeReport, prepare_fixtures};
use secure_zombie_buddy::sandbox;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Command;

const TEST_POLICY_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn require_supported() {
    let platform = sandbox::platform_support();
    assert!(
        platform.supported,
        "T1 FAIL: sandbox backend unsupported on this host: {}",
        platform
            .reason
            .unwrap_or_else(|| "no supported backend reported".to_string())
    );
}

fn probe_exe() -> PathBuf {
    let mut path = std::env::current_exe().unwrap();
    path.pop(); // deps
    path.pop(); // debug
    path.push(format!("szb-probe{}", std::env::consts::EXE_SUFFIX));
    path
}

fn run_probe_request(request: ContainerRequest) -> (i32, ProbeReport) {
    let result = v1::run(request, Default::default()).expect("MXC run failed");
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    if !stderr.trim().is_empty() {
        eprintln!("probe stderr: {stderr}");
    }
    match result.outcome {
        WaitResult::Exited(code) => {
            let report: ProbeReport = serde_json::from_str(stdout.trim())
                .unwrap_or_else(|e| panic!("bad probe JSON (exit {code}): {e}: {stdout}"));
            (code, report)
        }
        WaitResult::TimedOut => panic!("probe timed out"),
    }
}

fn fixture_setup() -> (tempfile::TempDir, ProbeOptions, TcpListener) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("fixtures");
    let secret = dir.path().join("secret-outside.txt");
    let protected = dir.path().join("protected");
    let mut opts = prepare_fixtures(&root, &secret, &protected).unwrap();
    assert!(
        opts.network_target.is_none(),
        "prepare_fixtures must not embed an external network target"
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    opts.network_target = Some(listener.local_addr().unwrap());
    (dir, opts, listener)
}

fn probe_argv(probe: &Path, opts: &ProbeOptions, network: Option<SocketAddr>) -> Vec<String> {
    let mut argv = vec![
        probe.to_string_lossy().into_owned(),
        "--root".into(),
        opts.root.to_string_lossy().into_owned(),
        "--secret".into(),
        opts.secret.to_string_lossy().into_owned(),
        "--expect-network".into(),
        "deny".into(),
    ];
    if let Some(secret2) = &opts.secret2 {
        argv.push("--secret2".into());
        argv.push(secret2.to_string_lossy().into_owned());
    }
    if let Some(addr) = network {
        argv.push("--network".into());
        argv.push(addr.to_string());
    }
    if let Some(exec) = &opts.exec_target {
        argv.push("--exec-target".into());
        argv.push(exec.to_string_lossy().into_owned());
        argv.push("--expect-exec".into());
        argv.push("deny".into());
    }
    if let Some(protected) = &opts.protected_dir {
        argv.push("--protected-dir".into());
        argv.push(protected.to_string_lossy().into_owned());
    }
    argv
}

fn env(root: &Path) -> Vec<(String, String)> {
    vec![
        ("PATH".into(), "/usr/bin:/bin:/usr/sbin:/sbin".into()),
        ("HOME".into(), root.to_string_lossy().into_owned()),
        ("TMPDIR".into(), root.to_string_lossy().into_owned()),
        ("SZB_SANDBOX_BACKEND".into(), sandbox::backend_name().into()),
        ("SZB_POLICY_SHA256".into(), TEST_POLICY_HASH.into()),
    ]
}

fn high_level_request(
    probe: &Path,
    opts: &ProbeOptions,
    network: Option<SocketAddr>,
    expose_secret: bool,
    allow_network: bool,
) -> ContainerRequest {
    let argv = probe_argv(probe, opts, network);
    let command = sandbox::quote_command(&argv).unwrap();
    let root = std::fs::canonicalize(&opts.root).unwrap();
    let allowed = std::fs::canonicalize(root.join("allowed")).unwrap();
    let readonly = std::fs::canonicalize(root.join("readonly")).unwrap();
    let probe_dir = std::fs::canonicalize(probe.parent().unwrap()).unwrap();
    let mut read_only = vec![readonly.clone(), probe_dir];
    if expose_secret {
        read_only.push(std::fs::canonicalize(&opts.secret).unwrap());
    }
    // The secret is deliberately not in denied_paths: it must be denied by
    // default because it was never granted.
    let mut denied = Vec::new();
    if let Some(p) = &opts.protected_dir {
        denied.push(std::fs::canonicalize(p).unwrap());
    }
    let network_policy = if allow_network {
        MxcNetworkPolicy {
            egress: Some(NetworkEgressPolicy {
                default: Some(NetworkAction::Allow),
                ..Default::default()
            }),
            ingress: Some(NetworkIngressPolicy {
                default: Some(NetworkAction::Allow),
                host_loopback: Some(NetworkAction::Allow),
            }),
            runtime_config: None,
        }
    } else {
        MxcNetworkPolicy {
            egress: Some(NetworkEgressPolicy {
                default: Some(NetworkAction::Deny),
                ..Default::default()
            }),
            ingress: Some(NetworkIngressPolicy {
                default: Some(NetworkAction::Deny),
                host_loopback: Some(NetworkAction::Deny),
            }),
            runtime_config: None,
        }
    };
    ContainerRequest {
        containment: Containment::Process,
        filesystem: Some(FilesystemPolicy {
            readwrite_paths: vec![allowed.to_string_lossy().into_owned()],
            readonly_paths: read_only
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            denied_paths: denied
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            clear_policy_on_exit: None,
        }),
        network: Some(network_policy),
        ui: Some(UiPolicy {
            disable: true,
            clipboard: ClipboardPolicy::None,
            allow_input_injection: false,
        }),
        timeout_ms: Some(30_000),
        container_name: None,
        working_directory: Some(root.to_string_lossy().into_owned()),
        environment: Some(env(&root)),
        inherit_default_environment: Some(false),
        ..ContainerRequest::new(command)
    }
}

fn fail_names(report: &ProbeReport) -> Vec<String> {
    report
        .checks
        .iter()
        .filter(|c| c.status == CheckStatus::Fail)
        .map(|c| c.name.clone())
        .collect()
}

#[test]
fn t1_probe_passes_under_hardened_policy() {
    require_supported();
    let probe = probe_exe();
    assert!(probe.is_file(), "probe binary missing: {}", probe.display());
    let (_dir, opts, _listener) = fixture_setup();
    let report = sandbox::run_probe_in_sandbox(&probe, &opts, Some(TEST_POLICY_HASH)).unwrap();
    if report.result != "PASS" {
        panic!(
            "probe failed under hardened policy: {}",
            serde_json::to_string_pretty(&report).unwrap()
        );
    }
    report
        .verify(sandbox::backend_name(), TEST_POLICY_HASH)
        .unwrap();
    assert!(
        report
            .checks
            .iter()
            .all(|c| c.status == CheckStatus::Pass && c.actual_allowed.is_some())
    );
}

#[test]
fn mutation_exposing_secret_is_detected() {
    require_supported();
    let probe = probe_exe();
    assert!(probe.is_file(), "probe binary missing: {}", probe.display());
    let (_dir, opts, _listener) = fixture_setup();
    let req = high_level_request(&probe, &opts, opts.network_target, true, false);
    let (code, report) = run_probe_request(req);
    assert_ne!(code, 0, "probe must exit nonzero when secret is exposed");
    assert_eq!(
        report.result, "FAIL",
        "probe must fail when secret is exposed"
    );
    assert!(fail_names(&report).iter().any(|n| n == "secret_file_read"));
    assert!(
        report
            .verify(sandbox::backend_name(), TEST_POLICY_HASH)
            .is_err()
    );
}

#[test]
fn mutation_allowing_network_is_detected() {
    require_supported();
    let probe = probe_exe();
    assert!(probe.is_file(), "probe binary missing: {}", probe.display());
    let (_dir, opts, _listener) = fixture_setup();
    #[cfg(not(target_os = "linux"))]
    let (code, report) = run_probe_request(high_level_request(
        &probe,
        &opts,
        opts.network_target,
        false,
        true,
    ));
    #[cfg(target_os = "linux")]
    let (code, report) = {
        // MXC refuses host loopback grants on Linux. Use Bubblewrap's shared
        // network namespace for this negative control with only the trusted probe.
        let mut bwrap = Command::new("bwrap");
        bwrap.args([
            "--die-with-parent",
            "--unshare-all",
            "--share-net",
            "--clearenv",
            "--ro-bind",
            "/lib",
            "/lib",
            "--ro-bind-try",
            "/lib64",
            "/lib64",
            "--ro-bind",
            "/usr/lib",
            "/usr/lib",
            "--dev",
            "/dev",
            "--setenv",
            "SZB_SANDBOX_BACKEND",
            sandbox::backend_name(),
            "--setenv",
            "SZB_POLICY_SHA256",
            TEST_POLICY_HASH,
        ]);
        for (flag, path) in [
            ("--ro-bind", probe.clone()),
            ("--bind", opts.root.join("allowed")),
            ("--ro-bind", opts.root.join("readonly")),
        ] {
            bwrap.arg(flag).arg(&path).arg(&path);
        }
        let out = bwrap
            .arg("--")
            .args(probe_argv(&probe, &opts, opts.network_target))
            .output()
            .unwrap();
        let report: ProbeReport = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
            panic!(
                "network control failed: {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        assert_eq!(fail_names(&report), ["network_connect"]);
        (out.status.code().unwrap(), report)
    };
    assert_ne!(code, 0, "probe must exit nonzero when network is allowed");
    assert_eq!(
        report.result, "FAIL",
        "probe must fail when network is allowed"
    );
    assert!(fail_names(&report).iter().any(|n| n == "network_connect"));
    assert!(
        report
            .verify(sandbox::backend_name(), TEST_POLICY_HASH)
            .is_err()
    );
}

#[test]
fn mutation_allowing_exec_is_detected() {
    require_supported();
    let probe = probe_exe();
    assert!(probe.is_file(), "probe binary missing: {}", probe.display());
    let (_dir, opts, _listener) = fixture_setup();
    // High-level MXC policy allows process-exec globally; the hardened custom
    // profile is what blocks it. The probe must notice the difference.
    let req = high_level_request(&probe, &opts, opts.network_target, false, false);
    let (code, report) = run_probe_request(req);
    assert_ne!(code, 0, "probe must exit nonzero when exec is allowed");
    assert_eq!(
        report.result, "FAIL",
        "probe must fail when exec is allowed"
    );
    assert!(
        fail_names(&report)
            .iter()
            .any(|n| n == "exec_denied_binary")
    );
    assert!(
        report
            .verify(sandbox::backend_name(), TEST_POLICY_HASH)
            .is_err()
    );
}

#[test]
fn probe_binary_runs_outside_sandbox_for_sanity() {
    // Outside the sandbox the probe must report failures (secret readable,
    // network reachable), proving it is not trivially returning PASS.
    let probe = probe_exe();
    assert!(probe.is_file(), "probe binary missing: {}", probe.display());
    let (_dir, opts, _listener) = fixture_setup();
    let argv = probe_argv(&probe, &opts, opts.network_target);
    let out = Command::new(&argv[0])
        .args(&argv[1..])
        .env("SZB_HOST_SECRET", "probe-dummy-secret-not-real")
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "probe must exit nonzero outside the sandbox"
    );
    let report: ProbeReport = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report.result, "FAIL");
    let fails = fail_names(&report);
    for name in [
        "readonly_file_write",
        "secret_file_read",
        "second_secret_file_read",
        "outside_file_read",
        "outside_file_write",
        "symlink_escape_read",
        "network_connect",
        "exec_denied_binary",
        "host_secret_env_absent",
        "protected_dir_write",
    ] {
        assert!(
            fails.iter().any(|n| n == name),
            "outside probe should fail {name}, got {fails:?}"
        );
    }
    assert!(
        report
            .verify(sandbox::backend_name(), TEST_POLICY_HASH)
            .is_err()
    );
}
