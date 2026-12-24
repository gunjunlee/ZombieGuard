//! Probe each workload with its actual grants before launch.
#[cfg(windows)]
mod appcontainer;
pub mod scan;
#[cfg(windows)]
pub fn spawn(req: ContainerRequest) -> Result<appcontainer::Child> {
    appcontainer::spawn(req)
        .map_err(|err| {
            // Keep the stage and code readable through legacy PowerShell encodings.
            let Some(code) = err
                .downcast_ref::<std::io::Error>()
                .and_then(std::io::Error::raw_os_error)
            else {
                return err;
            };
            let mut stages: Vec<_> = err.chain().map(ToString::to_string).collect();
            stages.pop();
            stages.push(format!("Win32 error {code}"));
            anyhow::anyhow!("{}", stages.join(": "))
        })
        .context("Windows AppContainer launch")
}
#[cfg(not(windows))]
pub fn spawn(req: ContainerRequest) -> Result<v1::MxcProcess> {
    Ok(v1::spawn(req, Default::default())?)
}

#[cfg(not(windows))]
pub fn capture(request: ContainerRequest) -> Result<v1::ExecutionResult> {
    Ok(v1::run(request, Default::default())?)
}
#[cfg(windows)]
pub fn capture(request: ContainerRequest) -> Result<v1::ExecutionResult> {
    use std::io::Read;
    fn collect(
        stream: impl Read + Send + 'static,
    ) -> std::thread::JoinHandle<std::io::Result<Vec<u8>>> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stream
                .take(4 * 1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
        })
    }
    let mut child = spawn(request)?;
    let out = collect(child.take_stdout().context("no stdout")?);
    let err = collect(child.take_stderr().context("no stderr")?);
    let outcome = child.wait()?;
    let stdout = out
        .join()
        .map_err(|_| anyhow::anyhow!("stdout interrupted"))??;
    let stderr = err
        .join()
        .map_err(|_| anyhow::anyhow!("stderr interrupted"))??;
    ensure!(
        stdout.len() <= 4 * 1024 * 1024 && stderr.len() <= 4 * 1024 * 1024,
        "sandbox output exceeded limit"
    );
    Ok(v1::ExecutionResult {
        outcome,
        stdout,
        stderr,
        warnings: vec![],
        output_metadata: None,
    })
}

fn profile_key(base: &Path) -> String {
    crate::integrity::sha256_bytes(base.as_os_str().as_encoded_bytes())
}
pub fn private_game_dir(path: &Path, base: &Path, writable: bool) -> Result<()> {
    #[cfg(windows)]
    {
        appcontainer::profile_dir(path, &profile_key(base), writable)
    }
    #[cfg(not(windows))]
    {
        let _ = (base, writable);
        Ok(std::fs::create_dir(path)?)
    }
}

#[cfg(windows)]
pub(crate) fn has_write_grant(path: &Path, base: &Path) -> Result<bool> {
    appcontainer::has_write_grant(path, &profile_key(base))
}

pub const fn appcontainer_mode() -> bool {
    cfg!(windows)
}

use crate::multiplayer::Session;
use crate::probe::{ProbeOptions, ProbeReport};
use anyhow::{Context, Result, bail, ensure};
use mxc_sdk::v1::policy::{
    ClipboardPolicy, FilesystemPolicy, NetworkAction, NetworkEgressPolicy, NetworkIngressPolicy,
    NetworkPolicy, UiPolicy,
};
use mxc_sdk::v1::{self, ContainerRequest, Containment, WaitResult};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

#[cfg(windows)]
pub fn platform_support() -> Platform {
    // Actual availability is verified by creating a fresh lowbox and running the probe.
    Platform {
        supported: true,
        reason: None,
    }
}
#[cfg(not(windows))]
pub fn platform_support() -> Platform {
    let support = v1::platform_support();
    Platform {
        supported: support.is_supported,
        reason: support.reason,
    }
}

pub struct Platform {
    pub supported: bool,
    pub reason: Option<String>,
}

fn policy_backend(jvm: bool) -> &'static str {
    if cfg!(windows) && jvm {
        "windows-appcontainer"
    } else {
        backend_name()
    }
}

pub fn backend_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "mxc-seatbelt",
        "windows" => "windows-lpac",
        "linux" => "mxc-bubblewrap",
        _ => "unsupported",
    }
}

/// Build the command line for a POSIX shell or Windows CreateProcess context.
/// MXC takes a single `commandLine` string; we quote every argument so data
/// cannot become shell syntax.
pub fn quote_command(argv: &[String]) -> Result<String> {
    if argv.is_empty() {
        bail!("empty command");
    }
    let mut out = String::new();
    for (i, arg) in argv.iter().enumerate() {
        if arg.contains('\0') {
            bail!("command argument contains NUL byte");
        }
        if i > 0 {
            out.push(' ');
        }
        #[cfg(windows)]
        {
            // Windows CreateProcess quoting.
            out.push('"');
            let mut backslashes = 0usize;
            for ch in arg.chars() {
                match ch {
                    '\\' => backslashes += 1,
                    '"' => {
                        out.push_str(&"\\".repeat(backslashes * 2 + 1));
                        out.push('"');
                        backslashes = 0;
                    }
                    c => {
                        out.push_str(&"\\".repeat(backslashes));
                        out.push(c);
                        backslashes = 0;
                    }
                }
            }
            out.push_str(&"\\".repeat(backslashes * 2));
            out.push('"');
        }
        #[cfg(not(windows))]
        {
            // POSIX single-quote quoting; safe for /bin/sh -c.
            out.push('\'');
            out.push_str(&arg.replace('\'', "'\\''"));
            out.push('\'');
        }
    }
    Ok(out)
}

#[cfg(target_os = "macos")]
fn scheme_quote(path: &Path) -> String {
    let s = path.to_string_lossy();
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[cfg(target_os = "macos")]
fn profile(
    readonly: &[PathBuf],
    inputs: &[PathBuf],
    writable: &[PathBuf],
    executables: &[PathBuf],
    gui: bool,
    session: Option<&Session>,
) -> String {
    use std::fmt::Write as _;
    let mut p = String::new();
    p.push_str("(version 1)\n(deny default)\n");
    p.push_str("(deny nvram*)\n(deny process-info*)\n(deny file-link)\n");
    p.push_str("(allow process-fork)\n(allow signal (target same-sandbox))\n(allow sysctl-read)\n");

    // MXC's runner always launches /bin/sh -c; on macOS /bin/sh may re-exec
    // /bin/bash. Only explicit shell jobs add installer utilities to this list.
    p.push_str("(allow process-exec (literal \"/bin/sh\") (literal \"/bin/bash\"))\n");
    for path in executables {
        let _ = writeln!(p, "(allow process-exec (literal {}))", scheme_quote(path));
    }
    // Basic Mach services required for process startup.
    p.push_str("(allow mach-lookup\n");
    for name in [
        "com.apple.system.notification_center",
        "com.apple.system.logger",
        "com.apple.distributed_notifications@Uv3",
        "com.apple.CoreServices.coreservicesd",
        "com.apple.FSEvents",
    ] {
        let _ = writeln!(p, "    (global-name \"{name}\")");
    }
    p.push_str(")\n");
    // Self process info only (no inspection of other processes).
    p.push_str("(allow process-info-pidinfo process-info-pidfdinfo process-info-pidfileportinfo process-info-setcontrol process-info-dirtycontrol process-info-rusage process-info-ledger (target self))\n");

    // Read-only system locations needed by dyld, the JVM, and the game.
    p.push_str("(allow file-read* file-map-executable\n");
    for path in [
        "/bin",
        "/sbin",
        "/usr/bin",
        "/usr/sbin",
        "/usr/lib",
        "/usr/libexec",
        "/usr/share",
        "/System",
        "/Library/Fonts",
        "/private/etc/localtime",
        "/private/var/db/timezone",
        "/private/var/db/dyld",
        "/private/var/select",
    ] {
        let _ = writeln!(p, "    (subpath \"{path}\")");
    }
    p.push_str(")\n");
    // dyld and the JVM call realpath on their own executable during startup.
    // Permit stat only on exact ancestors. MXC's shell also opens the root directory.
    p.push_str("(allow file-read-data (literal \"/\"))\n");
    for dir in readonly
        .iter()
        .chain(inputs)
        .chain(writable)
        .flat_map(|p| p.ancestors().skip(1))
        .collect::<std::collections::BTreeSet<_>>()
    {
        let _ = writeln!(
            p,
            "(allow file-read-metadata (literal {}))",
            scheme_quote(dir)
        );
    }
    p.push_str(
        "(allow file-read-metadata (literal \"/etc\") (literal \"/var\") (literal \"/tmp\"))\n",
    );
    p.push_str("(allow file-read* file-write* (literal \"/dev/null\") (literal \"/dev/zero\") (literal \"/dev/random\") (literal \"/dev/urandom\"))\n");

    // GUI: allow WindowServer/LaunchServices mach lookups only when the game
    // needs a window. Clipboard and input injection stay denied below.
    if gui {
        p.push_str("(allow mach-lookup\n");
        for name in [
            "com.apple.windowserver.active",
            "com.apple.windowserver.session",
            "com.apple.CARenderServer", // A GLFW window can otherwise stay 0x0 in WindowServer.
            "com.apple.coreservices.launchservicesd",
            "com.apple.windowmanager.server",
            "com.apple.dock.server", // Miniaturize and restore the game window.
            "com.apple.dock.fullscreen",
            "com.apple.fonts",
            "com.apple.FontObjectsServer",
            "com.apple.audio.AudioComponentPrefs",
            "com.apple.audio.AudioComponentRegistrar",
            "com.apple.audio.AudioSession",
            "com.apple.audio.audiohald",
            "com.apple.audio.coreaudiod",
            "com.apple.cfprefsd.daemon",
            "com.apple.cfprefsd.agent",
            "com.apple.tsm.uiserver",
            "com.apple.hiservices-xpcservice",
            "com.apple.MTLCompilerService",
            "com.apple.metal",
            "com.apple.coreservices.quarantine-resolver",
            "com.apple.inputmethodkit.launchagent",
            "com.apple.inputmethodkit.launcher",
            "com.apple.inputmethodkit.getxpcendpoint",
            "com.apple.touchbarserver.mig",
            "com.apple.window_proxies",
        ] {
            let _ = writeln!(p, "    (global-name \"{name}\")");
        }
        p.push_str(")\n");
        // Receive input-source switches on the per-process Text Services Manager port.
        p.push_str("(allow mach-register (local-name \"com.apple.tsm.portname\"))\n");
        // Window buffers use POSIX shared memory. HID clients receive no grants.

        p.push_str(
            "(allow ipc-posix-shm-read-data ipc-posix-shm-write-data ipc-posix-shm-write-create)\n",
        );
        // OpenGL on Metal needs a drawable framebuffer for glValidateProgram.
        p.push_str("(allow iokit-open (iokit-user-client-class \"IOGPUSurfaceMTL\"))\n");
        p.push_str("(allow iokit-open (iokit-user-client-class \"IOGPUGLDrawableUserClient\") (iokit-user-client-class \"AGXDeviceUserClient\") (iokit-user-client-class \"AGXSharedUserClient\") (iokit-user-client-class \"IOSurfaceRootUserClient\") (iokit-user-client-class \"IOAccelerator\") (iokit-user-client-class \"IOAccelSharedUserClient\") (iokit-user-client-class \"IOAccelContext2\"))\n");
        p.push_str("(allow user-preference-read (preference-domain \"net.java.openjdk.java\" \"com.apple.java.util.prefs\" \"com.apple.HIToolbox\"))\n");
    }

    for path in readonly {
        let _ = writeln!(
            p,
            "(allow file-read* file-map-executable (subpath {}))",
            scheme_quote(path)
        );
    }
    // Untrusted scanner inputs are data, including native libraries.
    for path in inputs {
        let _ = writeln!(p, "(allow file-read* (subpath {}))", scheme_quote(path));
    }
    for path in writable {
        let _ = writeln!(
            p,
            "(allow file-read* file-write* (subpath {}))",
            scheme_quote(path)
        );
    }

    p.push_str(
        "(deny network*)\n(deny mach-lookup (global-name-prefix \"com.apple.pasteboard.\"))\n",
    );
    if let Some(mp) = session {
        let port = mp.client_port;
        let relay = mp.relay_port();
        // No external destinations. RakNet self-tests locally, then uses the relay.
        let _ = writeln!(
            p,
            "(allow network-bind network-inbound (local udp \"localhost:{port}\"))"
        );
        let _ = writeln!(
            p,
            "(allow network-outbound (remote udp \"localhost:{port}\") (remote udp \"localhost:{relay}\"))"
        );
    }
    p
}

pub fn utf8(path: &Path) -> Result<String> {
    let value = path.to_str().context("path is not UTF-8")?;
    ensure!(!value.chars().any(char::is_control), "invalid path");
    // HotSpot builds paths relative to its executable. Passing the verbatim
    // Windows prefix can break discovery of lib/modules. Require the DOS spelling
    // to resolve to the *same* file before giving it to either MXC or the JVM.
    #[cfg(windows)]
    if let Some(dos) = value.strip_prefix(r"\\?\") {
        ensure!(
            dos.as_bytes().get(1) == Some(&b':') && Path::new(dos).canonicalize()? == path,
            "ambiguous or non-local Windows path"
        );
        return Ok(dos.into());
    }
    Ok(value.into())
}

/// Windows java.exe resolves its runtime and arguments through narrow strings.
/// Use an ASCII spelling only if the OS confirms it names the exact same file.
pub fn jvm_path(path: &Path) -> Result<String> {
    let value = utf8(path)?;
    #[cfg(windows)]
    if !value.is_ascii() {
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
        let wide: Vec<_> = value.encode_utf16().chain([0]).collect();
        let mut buf = vec![0_u16; 32768];
        // SAFETY: wide is NUL-terminated and buf holds the specified number of UTF-16 units.
        let n = unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) }
            as usize;
        ensure!(n > 0 && n < buf.len(), "Windows JVM path unavailable");
        let short = String::from_utf16(&buf[..n])?;
        ensure!(
            short.is_ascii() && Path::new(&short).canonicalize()? == path.canonicalize()?,
            "Windows JVM requires an unambiguous ASCII path"
        );
        return Ok(short);
    }
    Ok(value)
}

fn probe_command(probe_exe: &Path, opts: &ProbeOptions) -> Result<String> {
    let root = &opts.root;
    let secret = &opts.secret;
    let secret2 = opts.secret2.as_ref();
    let exec_target = opts.exec_target.as_ref();
    let protected_dir = opts.protected_dir.as_ref();
    let mut argv = vec![
        utf8(probe_exe)?,
        "--root".into(),
        root.to_string_lossy().into_owned(),
        "--secret".into(),
        secret.to_string_lossy().into_owned(),
        "--expect-network".into(),
        if opts.expect_network == crate::probe::Expect::Deny {
            "deny".into()
        } else {
            "allow".into()
        },
    ];
    if let Some(secret2) = secret2 {
        argv.push("--secret2".into());
        argv.push(secret2.to_string_lossy().into_owned());
    }
    if let Some(target) = opts.network_target {
        argv.push("--network".into());
        argv.push(target.to_string());
    }
    if let Some(exec) = exec_target {
        argv.push("--exec-target".into());
        argv.push(exec.to_string_lossy().into_owned());
        argv.push("--expect-exec".into());
        argv.push(if opts.expect_exec == crate::probe::Expect::Deny {
            "deny".into()
        } else {
            "allow".into()
        });
    }
    if let Some(protected) = protected_dir {
        argv.push("--protected-dir".into());
        argv.push(protected.to_string_lossy().into_owned());
    }

    quote_command(&argv)
}

/// Keep the private tree and the network denial control alive for the entire job.
pub struct Workspace {
    pub opts: ProbeOptions,
    #[cfg(windows)]
    _profile: appcontainer::Profile,
    #[cfg(windows)]
    _escape_link: std::fs::File,
    _temp: tempfile::TempDir,
    _listener: TcpListener,
}

impl Workspace {
    pub fn new() -> Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("ZombieBuddy-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let temp = builder.tempdir()?;
        let base = temp.path().canonicalize()?;
        #[cfg(windows)]
        let profile = appcontainer::Profile::new(&base.join("fixtures"))
            .context("Windows AppContainer setup")?;
        let mut opts = crate::probe::prepare_fixtures(
            &base.join("fixtures"),
            &base.join("secret"),
            &base.join("protected"),
        )?;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let target = listener.local_addr()?;
        #[cfg(windows)]
        std::net::TcpStream::connect_timeout(&target, std::time::Duration::from_millis(1500))
            .context("Cannot verify loopback connection outside isolation")?;
        opts.network_target = Some(target);
        Ok(Self {
            #[cfg(windows)]
            _escape_link: crate::probe::pin_escape_link(&opts)
                .context("validating probe junction")?,
            opts,
            #[cfg(windows)]
            _profile: profile,
            _temp: temp,
            _listener: listener,
        })
    }
}

pub struct GameAccess<'a> {
    pub java: &'a Path,
    pub readonly: &'a [PathBuf],
    pub cwd: &'a Path,
    pub gui: bool,
    pub profile: Option<&'a crate::play::Profile>,
    pub session: Option<&'a Session>,
}

pub fn request(
    probe: &Path,
    opts: &ProbeOptions,
    game: Option<&GameAccess<'_>>,
) -> Result<ContainerRequest> {
    build_request(probe, opts, game, None, false)
}

fn staged_exe(opts: &ProbeOptions, exe: &Path) -> Result<PathBuf> {
    if !appcontainer_mode() {
        return Ok(exe.to_owned());
    }
    let dest = opts
        .root
        .join("readonly")
        .join(exe.file_name().context("missing executable name")?);
    if dest.try_exists()? {
        let file = crate::integrity::require_regular_file(&dest, "staged executable")?;
        ensure!(
            crate::integrity::sha256_file(exe)? == crate::integrity::sha256_file(&file)?,
            "staged executable changed"
        );
        return Ok(file);
    }
    let mut input = crate::integrity::open_regular(exe)?;
    let mut out = std::fs::File::create_new(&dest)?;
    std::io::copy(&mut input, &mut out)?;
    Ok(dest)
}

fn build_request(
    probe: &Path,
    opts: &ProbeOptions,
    game: Option<&GameAccess<'_>>,
    scanner: Option<(&Path, &[PathBuf])>,
    _shell: bool,
) -> Result<ContainerRequest> {
    ensure!(
        !appcontainer_mode() || (!_shell && game.is_none_or(|g| g.session.is_none())),
        "Windows offline only"
    );
    let probe = std::fs::canonicalize(probe)?;
    let probe = staged_exe(opts, &probe)?;
    let home = opts.root.join("allowed").canonicalize()?;
    let mut readonly = vec![opts.root.join("readonly").canonicalize()?, probe.clone()];
    let mut inputs = &[][..];
    if let Some((exe, paths)) = scanner {
        ensure!(game.is_none(), "scanner cannot share game grants");
        readonly.push(exe.to_owned());
        inputs = paths;
    }
    if let Some(g) = game {
        readonly.extend_from_slice(g.readonly);
    }
    for path in readonly.iter().chain(inputs) {
        ensure!(
            !opts.root.starts_with(path),
            "read grant covers private probe fixtures"
        );
    }
    let mut writable = vec![home.clone()];
    if let Some(data) = game.and_then(|g| g.profile) {
        writable.extend_from_slice(&data.writable);
    }
    let gui = game.is_some_and(|g| g.gui);
    // Windows java.exe initializes native controls even with AWT headless.
    // This grants no game profile or network session to a test JVM.
    let windows_test_java = cfg!(windows)
        && game.is_some_and(|g| {
            !g.gui && g.profile.is_none() && g.session.is_none() && g.java.ends_with("java.exe")
        });
    let session = game.and_then(|g| g.session);
    if let Some(mp) = session {
        ensure!(gui && mp.client_port >= 1024, "invalid multiplayer session");
    }
    let cwd = game.map_or(home.as_path(), |g| g.cwd);
    // SandboxGuard compares HOME with the JVM's -Duser.home spelling.
    let home_str = if game.is_some() {
        jvm_path(&home)?
    } else {
        utf8(&home)?
    };
    #[cfg(windows)]
    let path = format!(r"{}\System32", std::env::var("SystemRoot")?);
    #[cfg(unix)]
    let path = "/usr/bin:/bin".to_owned();
    let jvm = game.is_some_and(|g| g.java.ends_with("java.exe"));
    let mut env = vec![
        ("PATH".into(), path),
        // An empty Linux locale makes the JVM reject non-ASCII file names.
        #[cfg(target_os = "linux")]
        ("LC_CTYPE".into(), "C.UTF-8".into()),
        ("SZB_SANDBOX_BACKEND".into(), policy_backend(jvm).into()),
        ("SZB_SANDBOX_ACTIVE".into(), "1".into()),
    ];
    if appcontainer_mode()
        && let Some(profile) = game.and_then(|g| g.profile)
    {
        env.push(("SZB_PROFILE_CAP".into(), profile_key(profile.base())));
    }
    for key in ["HOME", "USERPROFILE", "TMPDIR", "TEMP", "TMP"] {
        env.push((key.into(), home_str.clone()));
    }
    #[cfg(windows)]
    {
        // A JVM and its preflight share the same capability set. Scanner and
        // installer requests never have GameAccess.
        if jvm {
            env.push(("SZB_JVM".into(), "1".into()));
        }
        env.push(("LOCALAPPDATA".into(), home_str.clone()));
        for key in ["SystemRoot", "windir"] {
            env.push((key.into(), std::env::var(key)?));
        }
    }
    #[cfg(target_os = "macos")]
    let containment = {
        let mut executables = vec![probe.clone()];
        if let Some(g) = game {
            executables.push(g.java.to_owned());
        }
        if let Some((exe, _)) = scanner {
            executables.push(exe.to_owned());
        }
        if _shell {
            for tool in [
                "/bin/cp",
                "/bin/mv",
                "/bin/rm",
                "/bin/mkdir",
                "/bin/rmdir",
                "/bin/cat",
                "/bin/ln",
                "/usr/bin/touch",
                "/usr/bin/dirname",
                "/usr/bin/basename",
                "/usr/bin/sed",
                "/usr/bin/awk",
                "/usr/bin/grep",
                "/usr/bin/cut",
                "/usr/bin/tr",
                "/bin/ls",
                "/bin/pwd",
            ] {
                executables.push(crate::integrity::require_regular_file(
                    Path::new(tool),
                    "installer utility",
                )?);
            }
        }
        let mut cfg = v1::configs::SeatbeltConfig::default();
        cfg.profile_override = Some(profile(
            &readonly,
            inputs,
            &writable,
            &executables,
            gui,
            session,
        ));
        Containment::Seatbelt(cfg)
    };
    #[cfg(not(target_os = "macos"))]
    let containment = Containment::Process;

    let mut denied = Vec::new();
    if let Some(dir) = &opts.protected_dir {
        denied.push(utf8(dir)?);
    }
    if let Some(exe) = &opts.exec_target {
        denied.push(utf8(&exe.canonicalize()?)?);
    }
    // On macOS profile_override is the effective policy. Seatbelt rejects
    // high-level port rules. Linux uses MXC port rules. Windows rejects multiplayer.
    let egress = NetworkEgressPolicy {
        default: Some(NetworkAction::Deny),
        #[cfg(not(target_os = "macos"))]
        allow: session.map(|mp| {
            use mxc_sdk::v1::policy::{
                NetworkPeerPolicy, NetworkPortPolicy, NetworkProtocol, NetworkRulePolicy,
            };
            let udp = |ip, port| NetworkRulePolicy {
                to: Some(vec![NetworkPeerPolicy::new(format!("{ip}/32"))]),
                ports: Some(vec![NetworkPortPolicy {
                    protocol: Some(NetworkProtocol::Udp),
                    port: Some(port),
                    end_port: None,
                }]),
            };
            vec![
                udp(*mp.server.ip(), mp.server.port()),
                udp(std::net::Ipv4Addr::LOCALHOST, mp.client_port),
            ]
        }),
        ..Default::default()
    };
    Ok(ContainerRequest {
        containment,
        filesystem: Some(FilesystemPolicy {
            readwrite_paths: writable.iter().map(|p| utf8(p)).collect::<Result<_>>()?,
            readonly_paths: readonly
                .iter()
                .chain(inputs)
                .map(|p| utf8(p))
                .collect::<Result<_>>()?,
            denied_paths: denied,
            clear_policy_on_exit: None,
        }),
        network: Some(NetworkPolicy {
            egress: Some(egress),
            ingress: Some(NetworkIngressPolicy {
                default: Some(NetworkAction::Deny),
                host_loopback: Some(NetworkAction::Deny),
            }),
            runtime_config: None,
        }),
        ui: Some(UiPolicy {
            disable: !(gui || windows_test_java),
            clipboard: ClipboardPolicy::None,
            allow_input_injection: false,
        }),
        working_directory: Some(utf8(cwd)?),
        environment: Some(env),
        inherit_default_environment: Some(false),
        timeout_ms: Some(30000),
        ..ContainerRequest::new(probe_command(&probe, opts)?)
    })
}

/// Probe the exact grants before starting the JVM.
/// The digest correlates this pair within one invocation, it is not attestation.
pub fn verified_jvm(
    probe: &Path,
    opts: &ProbeOptions,
    access: &GameAccess<'_>,
    argv: &[String],
    timeout_ms: Option<u32>,
) -> Result<ContainerRequest> {
    ensure!(
        argv.first() == Some(&jvm_path(access.java)?),
        "unexpected JVM executable"
    );
    verified_command(request(probe, opts, Some(access))?, argv, timeout_ms)
}

fn verified_command(
    mut req: ContainerRequest,
    argv: &[String],
    timeout_ms: Option<u32>,
) -> Result<ContainerRequest> {
    let mut check = req.clone();
    req.command = quote_command(argv)?;
    req.timeout_ms = timeout_ms;
    let hash = crate::integrity::sha256_bytes(format!("{req:?}").as_bytes());
    verify(&mut check, &hash)?;
    req.environment = check.environment;
    Ok(req)
}

pub fn verify(request: &mut ContainerRequest, digest: &str) -> Result<ProbeReport> {
    request
        .environment
        .as_mut()
        .context("missing environment")?
        .push(("SZB_POLICY_SHA256".into(), digest.into()));
    let result = capture(request.clone())?;
    ensure!(
        result.warnings.is_empty(),
        "sandbox policy warnings: {:?}",
        result.warnings
    );
    #[cfg(windows)]
    if let WaitResult::Exited(code) = result.outcome
        && code as u32 == 0xc0000142
    {
        let policy = if request.ui.as_ref().is_some_and(|ui| ui.disable) {
            "headless"
        } else {
            "game"
        };
        bail!(
            "Windows AppContainer sandbox self-test failed ({policy}, detached): STATUS_DLL_INIT_FAILED (0xC0000142)"
        );
    }
    ensure!(
        matches!(result.outcome, WaitResult::Exited(0)),
        "sandbox self-test failed ({:?}): {} {}",
        result.outcome,
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let report: ProbeReport = serde_json::from_slice(&result.stdout)?;
    let jvm = request
        .environment
        .iter()
        .flatten()
        .any(|(k, v)| k == "SZB_JVM" && v == "1");
    report.verify(policy_backend(jvm), digest)?;
    Ok(report)
}

pub fn run_probe_in_sandbox(
    probe: &Path,
    opts: &ProbeOptions,
    digest: Option<&str>,
) -> Result<ProbeReport> {
    verify(
        &mut request(probe, opts, None)?,
        digest.context("missing policy hash")?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn desktop_services_are_gui_only() {
        for gui in [false, true] {
            let policy = profile(&[], &[], &[], &[], gui, None);
            assert_eq!(policy.contains("\"IOGPUSurfaceMTL\""), gui);
            assert_eq!(policy.contains("\"com.apple.dock.server\""), gui);
            assert_eq!(policy.contains("\"com.apple.cfprefsd.agent\""), gui);
            assert_eq!(policy.contains("\"com.apple.HIToolbox\""), gui);
            assert_eq!(
                policy.contains("(local-name \"com.apple.tsm.portname\")"),
                gui
            );
            assert!(!policy.contains("(global-name \"com.apple.tsm.portname\")"));
            assert!(policy.contains("(deny network*)"));
            assert!(!policy.contains("(allow network-"));
            assert!(!policy.contains("IOHIDParamUserClient"));
        }
    }
    #[test]
    fn rejects_empty_or_nul() {
        assert!(quote_command(&[]).is_err());
        assert!(quote_command(&["a\0b".into()]).is_err());
    }
    #[cfg(windows)]
    #[test]
    fn windows_jvm_paths_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let dos = utf8(&path).unwrap();
        assert!(!dos.starts_with(r"\\?\"));
        assert_eq!(Path::new(&dos).canonicalize().unwrap(), path);
        assert!(utf8(Path::new(r"\\?\UNC\server\share")).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn quotes_posix() {
        assert_eq!(quote_command(&["a b'c".into()]).unwrap(), "'a b'\\''c'");
    }
}
