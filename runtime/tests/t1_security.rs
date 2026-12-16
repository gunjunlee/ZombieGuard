//! T1 security-contract tests: run the SandboxProbe inside the platform sandbox
//! and verify that both allowed operations succeed and forbidden operations
//! fail. Mutation tests then weaken the policy and require the probe to fail.

use mxc_sdk::v1::policy::NetworkAction;
#[cfg(unix)]
use mxc_sdk::v1::{self, ContainerRequest, Containment, WaitResult};
use secure_zombie_buddy::probe::{CheckStatus, ProbeOptions, ProbeReport};
use secure_zombie_buddy::sandbox;
use std::net::SocketAddr;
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

#[cfg(unix)]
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

fn fixture_setup() -> (sandbox::Workspace, ProbeOptions) {
    let workspace = sandbox::Workspace::new().unwrap();
    let opts = workspace.opts.clone();
    (workspace, opts)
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

#[cfg(unix)]
fn high_level_request(
    probe: &Path,
    opts: &ProbeOptions,
    expose_secret: bool,
    allow_network: bool,
) -> ContainerRequest {
    let mut req = sandbox::request(probe, opts, None).unwrap();
    req.containment = Containment::Process;
    let fs = req.filesystem.as_mut().unwrap();
    // Deliberately grant execution by removing the executable restriction.
    let exe = opts.exec_target.as_ref().unwrap().canonicalize().unwrap();
    let exe = sandbox::utf8(&exe).unwrap();
    fs.denied_paths.retain(|p| *p != exe);
    if expose_secret {
        fs.readonly_paths.push(sandbox::utf8(&opts.secret).unwrap());
    }
    if allow_network {
        let policy = req.network.as_mut().unwrap();
        policy.egress.as_mut().unwrap().default = Some(NetworkAction::Allow);
        let ingress = policy.ingress.as_mut().unwrap();
        ingress.default = Some(NetworkAction::Allow);
        ingress.host_loopback = Some(NetworkAction::Allow);
    }
    req.environment
        .as_mut()
        .unwrap()
        .push(("SZB_POLICY_SHA256".into(), TEST_POLICY_HASH.into()));
    req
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
    let (_dir, opts) = fixture_setup();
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
fn windows_jvm_policy_preserves_file_and_network_limits() -> anyhow::Result<()> {
    use mxc_sdk::v1::policy::ClipboardPolicy;
    let (_dir, opts) = fixture_setup();
    let probe = probe_exe();
    let java = opts.root.join("readonly/bin/java.exe");
    let baseline = sandbox::request(&probe, &opts, None)?;
    assert!(baseline.ui.unwrap().disable);
    let files = baseline.filesystem.unwrap();
    for (exe, gui, disabled) in [
        (&probe, false, true),
        (&java, false, !cfg!(windows)),
        (&java, true, false),
    ] {
        let access = sandbox::GameAccess {
            java: exe,
            readonly: &[],
            cwd: &opts.root.join("allowed"),
            gui,
            profile: None,
            session: None,
        };
        let request = sandbox::request(&probe, &opts, Some(&access))?;
        assert_eq!(
            request
                .environment
                .as_ref()
                .unwrap()
                .iter()
                .any(|(k, v)| k == "SZB_JVM" && v == "1"),
            cfg!(windows) && exe == &java
        );
        let expected = if cfg!(windows) && exe == &java {
            "windows-appcontainer"
        } else {
            sandbox::backend_name()
        };
        assert!(
            request
                .environment
                .iter()
                .flatten()
                .any(|(k, v)| k == "SZB_SANDBOX_BACKEND" && v == expected)
        );
        let ui = request.ui.unwrap();
        assert_eq!(ui.disable, disabled);
        assert_eq!(ui.clipboard, ClipboardPolicy::None);
        assert!(!ui.allow_input_injection);
        let network = request.network.unwrap();
        let egress = network.egress.unwrap();
        assert_eq!(egress.default, Some(NetworkAction::Deny));
        assert!(egress.allow.is_none());
        assert_eq!(network.ingress.unwrap().default, Some(NetworkAction::Deny));
        let fs = request.filesystem.unwrap();
        assert_eq!(fs.readwrite_paths, files.readwrite_paths);
        assert_eq!(fs.readonly_paths, files.readonly_paths);
        assert_eq!(fs.denied_paths, files.denied_paths);
    }
    Ok(())
}

#[test]
fn rejects_read_grants_covering_probe_canaries() {
    let probe = probe_exe();
    let (_dir, opts) = fixture_setup();
    let access = sandbox::GameAccess {
        java: &probe,
        readonly: &[opts.root.parent().unwrap().to_owned()],
        cwd: &opts.root,
        gui: false,
        profile: None,
        session: None,
    };
    let err = sandbox::request(&probe, &opts, Some(&access)).unwrap_err();
    assert!(err.to_string().contains("private probe fixtures"));
}

#[cfg(target_os = "macos")]
#[test]
fn multiplayer_relay_allows_only_the_selected_peer() -> anyhow::Result<()> {
    use std::net::UdpSocket;
    let (_dir, opts) = fixture_setup();
    let server = UdpSocket::bind("127.0.0.1:16261")?;
    let other = UdpSocket::bind("127.0.0.1:16262")?;
    let mp = secure_zombie_buddy::multiplayer::Session::new("127.0.0.1:16261")?;
    let exe = std::env::current_exe()?.canonicalize()?;
    let access = sandbox::GameAccess {
        java: &exe,
        readonly: std::slice::from_ref(&exe),
        cwd: &opts.root.join("allowed"),
        gui: true,
        profile: None,
        session: Some(&mp),
    };
    let args = [
        sandbox::utf8(&exe)?,
        "--ignored".into(),
        "--exact".into(),
        "udp_client".into(),
    ];
    let mut req = sandbox::verified_jvm(&probe_exe(), &opts, &access, &args, Some(10000))?;
    req.environment.as_mut().unwrap().extend([
        (
            "TEST_CLIENT".into(),
            format!("127.0.0.1:{}", mp.client_port),
        ),
        (
            "TEST_RELAY".into(),
            format!("127.0.0.1:{}", mp.relay_port()),
        ),
    ]);
    server.set_read_timeout(Some(std::time::Duration::from_secs(6)))?;
    let peer = std::thread::spawn(move || -> std::io::Result<()> {
        let mut buf = [0];
        let (_, relay) = server.recv_from(&mut buf)?;
        assert_eq!(buf, *b"q");
        other.send_to(b"!", relay)?;
        server.send_to(b"r", relay)?;
        Ok(())
    });
    let result = mp.run(|| v1::run(req, Default::default()))?;
    assert!(
        matches!(result.outcome, WaitResult::Exited(0)),
        "{} {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(result.warnings.is_empty());
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
    peer.join().unwrap()?;
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "invoked inside MXC by multiplayer_relay_allows_only_the_selected_peer"]
fn udp_client() -> anyhow::Result<()> {
    let socket = std::net::UdpSocket::bind(std::env::var("TEST_CLIENT")?)?;
    socket.set_read_timeout(Some(std::time::Duration::from_secs(1)))?;
    socket.send_to(b"x", socket.local_addr()?)?;
    assert_eq!(socket.recv(&mut [0])?, 1);
    let relay: SocketAddr = std::env::var("TEST_RELAY")?.parse()?;
    socket.send_to(b"q", relay)?;
    let mut reply = [0];
    assert_eq!(socket.recv(&mut reply)?, 1);
    assert_eq!(reply, *b"r");
    // Even the selected destination cannot be contacted outside the relay.
    for port in [16261, 16262] {
        assert!(socket.send_to(b"x", ("127.0.0.1", port)).is_err());
    }
    // UDP connect performs a policy check without sending data.
    for port in [socket.local_addr()?.port(), relay.port(), 16261, 16262] {
        let err = socket.connect(("192.0.2.1", port)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn multiplayer_only_grants_exact_ipv4_peers() -> anyhow::Result<()> {
    use mxc_sdk::v1::policy::NetworkProtocol;
    let (_dir, opts) = fixture_setup();
    let probe = probe_exe();
    let mp = secure_zombie_buddy::multiplayer::Session::new("192.0.2.9:16262")?;
    let access = sandbox::GameAccess {
        java: &probe,
        readonly: &[],
        cwd: &opts.root.join("allowed"),
        gui: true,
        profile: None,
        session: Some(&mp),
    };
    let req = sandbox::request(&probe, &opts, Some(&access))?;
    let policy = req.network.unwrap().egress.unwrap();
    assert_eq!(policy.default, Some(NetworkAction::Deny));
    let rules = policy.allow.unwrap();
    assert_eq!(rules.len(), 2);
    for (rule, (ip, port)) in rules
        .iter()
        .zip([("192.0.2.9/32", 16262), ("127.0.0.1/32", mp.client_port)])
    {
        let [peer] = rule.to.as_deref().unwrap() else {
            panic!("unexpected peers")
        };
        let [target] = rule.ports.as_deref().unwrap() else {
            panic!("unexpected ports")
        };
        assert_eq!(peer.cidr, ip);
        assert_eq!(target.protocol, Some(NetworkProtocol::Udp));
        assert_eq!(target.port, Some(port));
        assert_eq!(target.end_port, None);
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn mutation_exposing_secret_is_detected() {
    require_supported();
    let probe = probe_exe();
    assert!(probe.is_file(), "probe binary missing: {}", probe.display());
    let (_dir, opts) = fixture_setup();
    let req = high_level_request(&probe, &opts, true, false);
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

#[cfg(unix)]
#[test]
fn mutation_allowing_network_is_detected() {
    require_supported();
    let probe = probe_exe();
    assert!(probe.is_file(), "probe binary missing: {}", probe.display());
    let (_dir, opts) = fixture_setup();
    #[cfg(not(target_os = "linux"))]
    let (code, report) = run_probe_request(high_level_request(&probe, &opts, false, true));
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

#[cfg(unix)]
#[test]
fn mutation_allowing_exec_is_detected() {
    require_supported();
    let probe = probe_exe();
    assert!(probe.is_file(), "probe binary missing: {}", probe.display());
    let (_dir, opts) = fixture_setup();
    // High-level MXC policy allows process-exec globally; the hardened custom
    // profile is what blocks it. The probe must notice the difference.
    let req = high_level_request(&probe, &opts, false, false);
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
    let (_dir, opts) = fixture_setup();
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

#[test]
fn scanner_never_parses_without_its_probe() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let scanner = tmp
        .path()
        .join(format!("szb-scan{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(env!("CARGO_BIN_EXE_szb-scan"), &scanner)?;
    let input = tmp.path().join("mod.lua");
    std::fs::write(&input, "return true")?;
    let result = Command::new(scanner).arg(input).output()?;
    assert!(!result.status.success(), "scan ran without the probe");
    assert!(result.stdout.is_empty());
    Ok(())
}

fn scan_worker() -> &'static str {
    if cfg!(windows) {
        env!("CARGO_BIN_EXE_szb-scan-worker")
    } else {
        env!("CARGO_BIN_EXE_szb-scan")
    }
}

#[test]
fn scanner_blocks_direct_worker_start() -> anyhow::Result<()> {
    let result = Command::new(scan_worker())
        .arg("--worker")
        .env_remove("SZB_SANDBOX_ACTIVE")
        .output()?;
    assert!(!result.status.success());
    assert!(
        result.stdout.is_empty(),
        "worker produced a report outside MXC"
    );
    Ok(())
}

#[test]
fn scanner_handles_readonly_inputs_and_rejects_bad_archives() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let file = root.join("모드 'one'.lua");
    let folder = root.join("two");
    std::fs::create_dir(&folder)?;
    std::fs::write(&file, "return true")?;
    std::fs::write(folder.join("data.txt"), "hello")?;
    let scan = || {
        Command::new(env!("CARGO_BIN_EXE_szb-scan"))
            .args([&file, &folder])
            .env("SZB_HOST_SECRET", "sentinel")
            .output()
    };
    let good = scan()?;
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&good.stdout)?;
    assert_eq!(report["result"], "CLEAN");
    assert_eq!(report["targets"].as_array().unwrap().len(), 2);
    std::fs::write(folder.join("bad.jar"), "invalid")?;
    let bad = scan()?;
    assert!(!bad.status.success());
    let rejected: serde_json::Value = serde_json::from_slice(&bad.stdout)?;
    assert_eq!(rejected["max_severity"], "critical");
    Ok(())
}

#[test]
fn scanner_rejects_a_grant_covering_its_own_sandbox() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    std::fs::write(tmp.path().join("file.lua"), "return true")?;
    let result = Command::new(env!("CARGO_BIN_EXE_szb-scan"))
        .env("TMPDIR", tmp.path())
        .env("TMP", tmp.path())
        .env("TEMP", tmp.path())
        .arg(tmp.path())
        .output()?;
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    Ok(())
}

#[test]
fn scanner_policy_denies_input_writes_sibling_reads_and_network() -> anyhow::Result<()> {
    use mxc_sdk::v1::policy::ClipboardPolicy;
    let (_dir, mut opts) = fixture_setup();
    let input = opts.root.join("readonly/batch");
    std::fs::create_dir(&input)?;
    let scanner = Path::new(scan_worker()).canonicalize()?;
    let probe = probe_exe().canonicalize()?;
    let mut req = sandbox::scan::request(&probe, &opts, &scanner, std::slice::from_ref(&input))?;
    #[cfg(windows)]
    let probe = opts.root.join("readonly/szb-probe.exe");
    let fs = req.filesystem.as_ref().unwrap();
    assert_eq!(
        fs.readwrite_paths,
        [sandbox::utf8(&opts.root.join("allowed"))?]
    );
    assert_eq!(
        fs.readonly_paths,
        [
            sandbox::utf8(&opts.root.join("readonly"))?,
            sandbox::utf8(&probe)?,
            sandbox::utf8(&scanner)?,
            sandbox::utf8(&input)?,
        ]
    );
    assert_eq!(req.inherit_default_environment, Some(false));
    assert!(
        !req.environment
            .as_ref()
            .unwrap()
            .iter()
            .any(|(k, _)| k == "SZB_JVM")
    );
    let ui = req.ui.as_ref().unwrap();
    assert!(ui.disable && !ui.allow_input_injection);
    assert_eq!(ui.clipboard, ClipboardPolicy::None);
    let egress = req.network.as_ref().unwrap().egress.as_ref().unwrap();
    assert_eq!(egress.default, Some(NetworkAction::Deny));
    assert!(egress.allow.is_none());
    // Exercise the read-only input itself without adding it to denied_paths.
    opts.protected_dir = Some(input.clone());
    req.command = sandbox::quote_command(&probe_argv(&probe, &opts, opts.network_target))?;
    sandbox::verify(&mut req, TEST_POLICY_HASH)?;
    assert!(!input.join("evil.txt").exists());
    Ok(())
}

#[cfg(windows)]
#[test]
fn jvm_probe_must_attempt_a_blocked_tcp_connection() -> anyhow::Result<()> {
    let (_workspace, opts) = fixture_setup();
    let access = sandbox::GameAccess {
        java: &opts.root.join("readonly/bin/java.exe"),
        readonly: &[],
        cwd: &opts.root.join("readonly"),
        gui: true,
        profile: None,
        session: None,
    };
    let mut request = sandbox::request(&probe_exe(), &opts, Some(&access))?;
    let report = sandbox::verify(&mut request, TEST_POLICY_HASH)?;
    let tcp = report
        .checks
        .iter()
        .find(|c| c.name == "network_connect")
        .unwrap();
    assert_eq!(tcp.actual_allowed, Some(false));
    assert_eq!(tcp.detail, opts.network_target.map(|addr| addr.to_string()));
    Ok(())
}

#[cfg(windows)]
#[test]
fn lpac_rejects_a_readable_secret_and_network_sessions() -> anyhow::Result<()> {
    let (_workspace, mut opts) = fixture_setup();
    let probe = probe_exe();
    let session = secure_zombie_buddy::multiplayer::Session::new("127.0.0.1:16261")?;
    let access = sandbox::GameAccess {
        java: &probe,
        readonly: &[],
        cwd: &opts.root,
        gui: true,
        profile: None,
        session: Some(&session),
    };
    assert!(sandbox::request(&probe, &opts, Some(&access)).is_err());
    // Use the actual LPAC file grants and intentionally misplace a canary.
    opts.secret2 = Some(opts.root.join("readonly/in.txt"));
    let mut req = sandbox::request(&probe, &opts, None)?;
    req.environment
        .as_mut()
        .unwrap()
        .push(("SZB_POLICY_SHA256".into(), TEST_POLICY_HASH.into()));
    let result = sandbox::capture(req)?;
    let report: ProbeReport = serde_json::from_slice(&result.stdout)?;
    assert!(
        fail_names(&report)
            .iter()
            .any(|n| n == "second_secret_file_read")
    );
    assert!(
        report
            .verify(sandbox::backend_name(), TEST_POLICY_HASH)
            .is_err()
    );
    Ok(())
}
