//! Single entry point for the game and licensed tests.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use anyhow::{Context, Result, bail, ensure};
use mxc_sdk::v1::{self, WaitResult};
use secure_zombie_buddy::{
    discover::{GameInstall, discover_game},
    integrity::{open_regular, require_real_dir, require_regular_file, sha256_bytes, sha256_file},
    multiplayer::Session,
    play::{self, Profile},
    sandbox::{self, GameAccess, jvm_path, scan::check_batch},
};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[path = "szb-launch/catalog.rs"]
mod catalog;
#[path = "szb-launch/environment.rs"]
mod environment;
#[path = "szb-launch/installed.rs"]
mod installed;

const UPSTREAM_WORKSHOP_ID: u64 = 3619862853;
const MAX_WORKSHOP_CONFIG_BYTES: u64 = 4096;
const MAX_AGENT_BYTES: u64 = 256 * 1024 * 1024;

fn agent_options(allow_unsigned: bool) -> String {
    format!("policy=prompt,allow_unsigned_mods={allow_unsigned},prop_prefix=zb")
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum PackageConfig {
    Workshop {
        publishedfileid: u64,
        agent_sha256: String,
    },
    Local {
        local: bool,
        agent_sha256: String,
    },
}

impl PackageConfig {
    fn agent_sha256(&self) -> &str {
        match self {
            Self::Workshop { agent_sha256, .. } | Self::Local { agent_sha256, .. } => agent_sha256,
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match launch(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            #[cfg(windows)]
            if args.is_empty() || args.first().is_some_and(|arg| arg == "steam") {
                startup_error(&format!("{error:#}"));
            }
            eprintln!("ZombieGuard blocked: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn startup_error(reason: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_SETFOREGROUND, MessageBoxW,
    };
    let hint = if reason.contains("SZB_GAME_DIR")
        || reason.contains("steamapps") && reason.contains("game install")
    {
        "Steam 설정 → 저장 공간에서 Project Zomboid 설치 폴더와 드라이브 연결을 확인하세요.\nCheck the game library in Steam Settings → Storage."
    } else if reason.contains("launcher UI") {
        "ZIP 전체를 새 폴더에 풀고 다시 실행하세요.\nExtract the entire ZIP into a new folder."
    } else if reason.contains("ASCII") || reason.contains("Windows JVM path") {
        "앱을 영문 경로에 풀어 실행하세요.\nExtract the app to an ASCII-only path."
    } else {
        "Steam에서 게임 파일 무결성을 확인하세요.\nVerify the game files in Steam."
    };
    let message: Vec<_> = format!("{hint}\n\n{reason}\0").encode_utf16().collect();
    // SAFETY: both strings are NUL terminated and live throughout this synchronous call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            windows_sys::w!("ZombieGuard"),
            MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

fn game_for_java(staging: &Path) -> Result<GameInstall> {
    let mut game = discover_game()?;
    // Java canonicalizes native-library names, expanding Windows short paths.
    // Keep the same bundled runtime at an ASCII location for this process only.
    if cfg!(windows) && !game.java.as_os_str().as_encoded_bytes().is_ascii() {
        let source = require_real_dir(&game.root.join("jre64"), "bundled runtime")?;
        let dest = staging.join("jre64");
        ensure!(!dest.starts_with(&source), "invalid JVM staging directory");
        let mut budget = ModBudget::default();
        budget.check_space(staging)?;
        snapshot(&source, &dest, 0, &mut budget).context("cannot stage bundled Java")?;
        let java = require_regular_file(&dest.join("bin/java.exe"), "staged Java")?;
        ensure!(
            sha256_file(&java)? == sha256_file(&game.java)?,
            "bundled Java changed"
        );
        game.java = java;
    }
    Ok(game)
}

// This is a startup hint only. Play verifies the staged bytes again.
fn package_status(root: &Path, config_path: &Path) -> Result<&'static str> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let (agent, config) = resolve_agent(root, config_path)?;
    let mut input = open_regular(&agent)?.take(MAX_AGENT_BYTES + 1);
    let mut hash = Sha256::new();
    let size = std::io::copy(&mut input, &mut hash)?;
    if size > MAX_AGENT_BYTES || hex::encode(hash.finalize()) != config.agent_sha256() {
        return Ok("mismatch");
    }
    Ok(match config {
        PackageConfig::Workshop { .. } => "matched",
        PackageConfig::Local { .. } => "local",
    })
}

fn package_file(exe: &Path, name: &str) -> PathBuf {
    if cfg!(target_os = "macos")
        && let Some(bin) = exe.parent()
        && bin.ends_with("Contents/MacOS")
    {
        return bin.with_file_name("Resources").join(name);
    }
    exe.with_file_name(name)
}

fn launcher(steam: bool) -> Result<u8> {
    let exe = std::env::current_exe()?;
    let ui = require_regular_file(&package_file(&exe, "launcher-ui.jar"), "launcher UI")?;
    let expected =
        option_env!("SZB_UI_SHA256").context("Build the GUI with scripts/build-launcher.sh")?;
    ensure!(sha256_file(&ui)? == expected, "launcher UI hash mismatch");
    #[cfg(windows)]
    let temp = tempfile::tempdir()?;
    #[cfg(windows)]
    let game = game_for_java(&temp.path().canonicalize()?)?;
    #[cfg(not(windows))]
    let game = discover_game()?;
    let status =
        package_status(&game.root, &package_file(&exe, "workshop.json")).unwrap_or("unavailable");
    let version = include_str!("../../../java/VERSION").trim();
    // The trusted desktop process has no game or Workshop classes on its classpath.
    let mut cmd = std::process::Command::new(jvm_path(&game.java)?);
    cmd.current_dir(ui.parent().context("missing UI directory")?)
        .args([
            "-Xmx192m",
            "-Dapple.awt.application.name=ZombieGuard",
            &format!("-Dzombieguard.version={version}"),
            &format!("-Dzombieguard.package={status}"),
            &format!("-Dzombieguard.lpac={}", sandbox::appcontainer_mode()),
            "-jar",
        ])
        .arg(jvm_path(&ui)?)
        .arg(jvm_path(&exe)?)
        .arg(jvm_path(steam_library(&game.root)?)?)
        .arg(game.steam_build_id.as_deref().unwrap_or_default());
    if steam {
        cmd.arg("steam");
    }
    #[cfg(target_os = "linux")]
    {
        // Keep the desktop language while making Java paths work in a C locale.
        if matches!(std::env::var("LC_ALL").as_deref(), Ok("C" | "POSIX")) {
            cmd.env_remove("LC_ALL");
        }
        cmd.env("LC_CTYPE", "C.UTF-8");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW for java.exe
    }
    for key in [
        // Steam's overlay has crashed the launcher's Metal-backed Swing window.
        #[cfg(target_os = "macos")]
        "DYLD_INSERT_LIBRARIES",
        "CLASSPATH",
        "JAVA_TOOL_OPTIONS",
        "JDK_JAVA_OPTIONS",
        "_JAVA_OPTIONS",
    ] {
        cmd.env_remove(key);
    }
    // Keep Steam's tracked PID on the process that handles the macOS Quit event.
    #[cfg(unix)]
    if steam {
        use std::os::unix::process::CommandExt;
        return Err(cmd.exec().into());
    }
    #[cfg(windows)]
    {
        use std::io::Read;
        let mut child = cmd
            .stderr(std::process::Stdio::piped())
            .spawn()
            .context("starting the bundled JVM")?;
        let mut stderr = child.stderr.take().context("launcher diagnostics")?;
        let mut detail = Vec::new();
        stderr.by_ref().take(2048).read_to_end(&mut detail)?;
        std::io::copy(&mut stderr, &mut std::io::sink())?;
        let status = child.wait()?;
        ensure!(
            status.success(),
            "Java launcher: {status}\n{}",
            String::from_utf8_lossy(&detail)
        );
        Ok(0)
    }
    #[cfg(not(windows))]
    Ok(if cmd.status()?.success() { 0 } else { 1 })
}

fn parse_args(args: &[String]) -> Result<(&str, &[String], bool)> {
    let (mode, inputs) = args.split_first().context("expected a command")?;
    let mode = mode.as_str();
    let (inputs, allow_unsigned) = match (mode, inputs) {
        ("play-ui" | "multiplayer-ui", [flag, rest @ ..]) if flag == "--allow-unsigned-mods" => {
            (rest, true)
        }
        _ => (inputs, false),
    };
    let plain_inputs = || inputs.iter().all(|input| !input.starts_with('-'));
    match mode {
        // Steam appends the original game command. Never run it or import its flags.
        "steam" => return Ok((mode, &[], false)),
        "backup" if inputs.is_empty() => {}
        "restore" if inputs.len() == 1 && plain_inputs() => {}
        "import"
            if matches!(
                inputs.first().map(String::as_str),
                Some("settings" | "worlds")
            ) && plain_inputs() => {}
        "ready" | "discover" | "probe" | "clear-mods" if inputs.is_empty() => {}
        "install-mods" if plain_inputs() => {}
        "reset-environment" | "delete-profile" if inputs.is_empty() => {}
        "copy-profile"
            if inputs.len() >= 2
                && inputs[1..]
                    .iter()
                    .all(|s| matches!(s.as_str(), "environment" | "settings" | "saves")) => {}
        "rename-profile" | "shell" | "remove-step" | "install-script" | "copy-mods"
            if inputs.len() == 1 && plain_inputs() => {}
        "run" | "smoke" if !inputs.is_empty() && plain_inputs() => {}
        "test" if inputs.len() == 2 && plain_inputs() => {}
        "play" | "play-smoke" if plain_inputs() => {}
        "multiplayer" if !inputs.is_empty() && plain_inputs() => {}
        "play-ui" if inputs.len() >= 2 && plain_inputs() => {}
        "multiplayer-ui" if inputs.len() >= 3 && plain_inputs() => {}
        "render-test" if inputs.len() == 1 && plain_inputs() => {}
        _ => bail!(
            "usage: szb-launch steam %command% | [play|multiplayer IPv4[:PORT]|play-smoke] [MOD_DIR ...] | ready | discover | probe | backup | restore ID | import (settings|worlds) [MODE/WORLD ...] | render-test FIXTURE | (run|smoke) AGENT.jar [MOD_DIR ...] | test AGENT.jar SUITE_DIR"
        ),
    }
    Ok((mode, inputs, allow_unsigned))
}

fn launch(args: &[String]) -> Result<u8> {
    if args.is_empty() {
        return launcher(false);
    }
    let (key, args) = match args {
        [flag, key, rest @ ..] if flag == "--profile" => (Some(key.as_str()), rest),
        _ => (None, args),
    };
    let (mode, inputs, allow_unsigned) = parse_args(args)?;
    if key.is_some() {
        ensure!(
            matches!(
                mode,
                "install-mods"
                    | "shell"
                    | "rename-profile"
                    | "delete-profile"
                    | "remove-step"
                    | "install-script"
                    | "copy-profile"
                    | "reset-environment"
                    | "copy-mods"
                    | "clear-mods"
                    | "backup"
                    | "restore"
                    | "import"
                    | "play"
                    | "play-ui"
                    | "multiplayer"
                    | "multiplayer-ui"
                    | "run"
            ),
            "unsupported profile action"
        );
    }
    if sandbox::appcontainer_mode() && matches!(mode, "multiplayer" | "multiplayer-ui" | "shell") {
        eprintln!("BLOCKED: Windows offline only");
        return Ok(78);
    }
    if mode == "steam" {
        return launcher(true);
    }
    if matches!(
        mode,
        "shell"
            | "install-script"
            | "copy-profile"
            | "reset-environment"
            | "rename-profile"
            | "delete-profile"
            | "remove-step"
    ) {
        ensure!(key.is_some(), "choose a profile first");
        let profile = Profile::open_for(key, false)?;
        match mode {
            "copy-profile" => environment::copy_profile(&profile, inputs)?,
            "install-script" | "shell" => {
                environment::install(&profile, Path::new(&inputs[0]), mode == "shell")?
            }
            "remove-step" => environment::remove(&profile, inputs[0].parse()?)?,
            "rename-profile" => profile.rename(&inputs[0])?,
            "delete-profile" => profile.delete()?,
            _ => environment::reset(&profile)?,
        }
        return Ok(0);
    }
    if matches!(mode, "install-mods" | "copy-mods" | "clear-mods") {
        ensure!(
            key.is_some() || mode == "clear-mods",
            "choose a profile first"
        );
        let profile = Profile::open_for(key, false)?;
        if key.is_some() {
            let from = (mode == "copy-mods").then(|| inputs[0].as_str());
            installed::install(&profile, inputs, from)?;
        }
        if mode == "clear-mods" {
            profile.clear_mods()?;
        }
        return Ok(0);
    }
    // Start watching before staging mods. A cancelled launch must not start a game later.
    let stop = matches!(mode, "play-ui" | "multiplayer-ui").then(|| {
        std::thread::spawn(|| {
            let _ = std::io::Read::read(&mut std::io::stdin(), &mut [0u8]);
        })
    });
    if matches!(mode, "backup" | "restore" | "import") {
        let profile = if (mode == "import" && inputs == ["settings"])
            || (mode == "restore" && inputs[0].ends_with("-settings"))
        {
            Profile::open_settings(key)?
        } else {
            Profile::open_for(key, false)?
        };
        let id = match mode {
            "restore" => profile.restore(&inputs[0])?,
            "import" => profile.import_with_progress(
                inputs[0] == "settings",
                &inputs[1..],
                |phase, percent| {
                    use std::io::Write;
                    let _ = writeln!(std::io::stderr(), "ZG_PROGRESS {phase} {percent}");
                },
            )?,
            _ => profile.backup()?,
        };
        println!("{id}");
        return Ok(0);
    }
    if mode == "discover" {
        println!("{}", serde_json::to_string_pretty(&discover_game()?)?);
        return Ok(0);
    }
    let platform = sandbox::platform_support();
    if !platform.supported {
        eprintln!(
            "BLOCKED: {}",
            platform.reason.as_deref().unwrap_or("sandbox unavailable")
        );
        return Ok(78);
    }
    let probe = std::env::current_exe()?
        .with_file_name(format!("szb-probe{}", std::env::consts::EXE_SUFFIX));
    let probe = require_regular_file(&probe, "companion sandbox probe")?;
    let workspace = sandbox::Workspace::new()?;
    let opts = &workspace.opts;
    let staging = opts.root.join("readonly");
    let mut request = if mode == "probe" {
        sandbox::request(&probe, opts, None)?
    } else {
        let mut game = if sandbox::appcontainer_mode() {
            discover_game()?
        } else {
            game_for_java(&staging)?
        };
        let multiplayer = matches!(mode, "multiplayer" | "multiplayer-ui");
        let packaged = multiplayer
            || matches!(
                mode,
                "ready" | "play" | "play-ui" | "play-smoke" | "render-test"
            );
        let smoke = matches!(mode, "smoke" | "play-smoke");
        let run_mode = multiplayer || matches!(mode, "run" | "play" | "play-ui");
        let (agent, config) = if packaged {
            let exe = std::env::current_exe()?;
            let (agent, config) = resolve_agent(&game.root, &package_file(&exe, "workshop.json"))?;
            (agent, Some(config))
        } else {
            (
                require_regular_file(Path::new(&inputs[0]), "agent JAR")?,
                None,
            )
        };
        let home = opts.root.join("allowed");
        let jar = install_agent(
            &staging,
            &agent,
            config.as_ref().map(PackageConfig::agent_sha256),
        )
        .context(if matches!(config, Some(PackageConfig::Local { .. })) {
            "local agent JAR verification failed"
        } else {
            "agent JAR verification failed"
        })?;
        // Fail before preparing the Windows game cache or scanning Workshop.
        // The final JVM probe still checks the actual profile and grants.
        if mode == "ready" || (sandbox::appcontainer_mode() && mode == "play-ui") {
            let access = GameAccess {
                java: &game.java,
                readonly: if sandbox::appcontainer_mode() {
                    &[]
                } else {
                    std::slice::from_ref(&game.root)
                },
                cwd: if sandbox::appcontainer_mode() {
                    &staging
                } else {
                    &game.working_dir
                },
                gui: true,
                profile: None,
                session: None,
            };
            let mut request = sandbox::request(&probe, opts, Some(&access))?;
            let hash = sha256_bytes(format!("{request:?}").as_bytes());
            sandbox::verify(&mut request, &hash)?;
            if mode == "ready" {
                println!("ready");
                return Ok(0);
            }
        }
        let mut access = vec![game.root.clone()];
        let (heap, display, inputs) = if stop.is_some() {
            let (heap, display) = launch_settings(&inputs[0], &inputs[1])?;
            (heap, display, &inputs[2..])
        } else {
            (6144, None, inputs)
        };
        let mut agent_opts = agent_options(allow_unsigned);
        if stop.is_some() {
            agent_opts.push_str(",launcher_stop");
        }
        let (session, inputs) = if multiplayer {
            let session = Session::new(&inputs[0]).context("cannot set up multiplayer")?;
            agent_opts.push_str(&session.agent_args());
            (Some(session), &inputs[1..])
        } else {
            (None, inputs)
        };
        let mut mod_inputs = if packaged { inputs } else { &inputs[1..] };
        let mut profile = None;
        let mut installed_paths;
        let mut extras = Vec::new();
        let _instance = if let Some(id) = key {
            ensure!(
                mod_inputs.is_empty(),
                "unexpected external mods for named profile"
            );
            let store = Profile::open_for(Some(id), multiplayer)?;
            installed_paths = installed::paths(&store)?;
            let temp = environment::activate(
                &store,
                &mut game,
                &mut extras,
                &mut installed_paths,
                &mut access,
            )?;
            mod_inputs = &installed_paths;
            profile = Some(store);
            Some(temp)
        } else {
            None
        };
        // Validate external mods before creating the default persistent profile.
        let mut catalog = catalog::Catalog::new(sandbox::scan::check_batch_in);
        let staged_ids = if mode == "test" {
            Vec::new()
        } else {
            stage_mods(&staging.join("mods"), mod_inputs, &mut catalog.budget)?
        };
        if sandbox::appcontainer_mode() && key.is_none() {
            let store = Profile::open(false)?;
            environment::offline_default(&store, &mut game, &mut access)?;
            profile = Some(store);
        }
        let mut argv = jvm_args(&game, &home, heap)?;
        if cfg!(windows) && mode == "play-smoke" {
            argv.push("-Xlog:os=info:stdout".into());
            argv.push("-Dorg.lwjgl.util.Debug=true".into());
        }
        argv.extend(extras);
        let mut classpath = vec![PathBuf::from(jvm_path(&game.main_jar)?)];
        let zomboid = home.join("Zomboid");
        let main = if mode == "test" {
            let suite = require_real_dir(Path::new(&inputs[1]), "test suite")?;
            ensure!(
                suite.join("PatchedSuite.class").is_file(),
                "missing test suite"
            );
            let suite = if sandbox::appcontainer_mode() {
                let dest = staging.join("suite");
                snapshot(&suite, &dest, 0, &mut ModBudget::default())?;
                dest
            } else {
                suite
            };
            access.push(suite.clone());
            let suite = PathBuf::from(jvm_path(&suite)?);
            classpath.extend([suite.clone(), suite.join("deps/*")]);
            let patches = require_regular_file(&suite.join("testpatches.jar"), "test patches")?;
            agent_opts.push_str(&format!(
                ",patches_jar={}:me.zed_0xff.zombie_buddy.testpatches",
                jvm_path(&patches)?
            ));
            "PatchedSuite"
        } else {
            let mut ids = staged_ids;
            fs::create_dir(&zomboid)?;
            if run_mode {
                let store = match profile.take() {
                    Some(store) => store,
                    None => Profile::open(multiplayer).context("cannot open play profile")?,
                };
                store
                    .attach(&zomboid)
                    .context("cannot restore play profile")?;
                if stop.is_some() && key.is_none() {
                    let user = std::env::home_dir().context("user home unavailable")?;
                    catalog.discover(
                        &user,
                        steam_library(&game.root)?,
                        &staging.join("mods"),
                        &ids,
                    )?;
                    if staging.join("catalog.txt").is_file() {
                        agent_opts.push_str(",mod_catalog");
                        catalog.restore(&mut ids, &store.active_mods()?);
                    }
                }
                profile = Some(store);
            }
            let mods = zomboid.join("mods");
            fs::create_dir(&mods)?;
            let mut list = String::from("VERSION = 1,\n\nmods\n{\n    mod = ZombieBuddy,\n");
            for id in &ids {
                list.push_str(&format!("    mod = {id},\n"));
            }
            list.push_str("}\n\nmaps\n{\n}\n");
            fs::write(mods.join("default.txt"), list)?;
            fs::write(mods.join("reset-mods-42_00.txt"), "")?;
            for entry in fs::read_dir(staging.join("mods"))? {
                let entry = entry?;
                let link = mods.join(entry.file_name());
                #[cfg(unix)]
                std::os::unix::fs::symlink(entry.path(), link)?;
                #[cfg(windows)]
                junction::create(entry.path(), link)?;
            }
            let options = zomboid.join("options.ini");
            if let Some(settings) = display {
                play::set_display(&options, &settings)?;
            } else if (smoke || mode == "render-test" || cfg!(target_os = "macos"))
                && !options.try_exists()?
            {
                fs::write(options, "fullScreen=false\nwidth=1280\nheight=720\n")?;
            }
            if smoke {
                agent_opts.push_str(",exit_after_game_init");
            }
            "zombie.gameStates.MainScreenState"
        };
        argv.push(format!("-javaagent:{}={agent_opts}", jvm_path(&jar)?));
        argv.extend([
            "-cp".to_owned(),
            std::env::join_paths(classpath)?
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid classpath"))?,
            main.to_owned(),
        ]);
        let game_access = GameAccess {
            java: &game.java,
            readonly: &access,
            cwd: &game.working_dir,
            gui: mode != "test",
            profile: profile.as_ref(),
            session: session.as_ref(),
        };
        let timeout = if run_mode { None } else { Some(120_000) };
        let req = sandbox::verified_jvm(&probe, opts, &game_access, &argv, timeout)?;
        let interactive = stop.is_some();
        let start = || run(req, mode, stop, &mut catalog, &opts.root);
        #[cfg(target_os = "macos")]
        let start = || match &session {
            Some(mp) => mp.run(start),
            None => start(),
        };
        let code = start()?;
        if code == 0
            && run_mode
            && let Some(store) = profile
        {
            if interactive && key.is_none() {
                store.save_active_mods(&zomboid, |id| catalog.loaded(id))?;
            }
            store
                .finish(&zomboid)
                .context("cannot save play settings")?;
        }
        return Ok(code);
    };
    let hash = sha256_bytes(format!("{request:?}").as_bytes());
    let report = sandbox::verify(&mut request, &hash)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(0)
}

// Only fixed choices from the desktop UI can reach the game.
fn launch_settings(memory: &str, display: &str) -> Result<(u32, Option<String>)> {
    let gb = memory.parse::<u32>().context("invalid memory setting")?;
    ensure!(
        (2..=32).contains(&gb) && gb.to_string() == memory,
        "invalid memory setting"
    );
    let screen = match display {
        "auto" => None,
        "fullscreen" => Some("fullScreen=true\n".into()),
        "1280x720" | "1600x900" | "1920x1080" => {
            let (width, height) = display.split_once('x').context("invalid display size")?;
            Some(format!(
                "fullScreen=false\nwidth={width}\nheight={height}\n"
            ))
        }
        _ => bail!("invalid display setting"),
    };
    Ok((gb * 1024, screen))
}

fn jvm_args(game: &GameInstall, home: &Path, heap: u32) -> Result<Vec<String>> {
    let mut libraries = jvm_path(&game.native_dir)?;
    if cfg!(target_os = "linux") {
        let root = jvm_path(&game.working_dir)?;
        ensure!(!root.contains(':'), "invalid Java library path");
        if root != libraries {
            libraries = format!("{root}:{libraries}");
        }
    }
    let mut argv = vec![
        jvm_path(&game.java)?,
        "-Djava.awt.headless=true".into(),
        "-XX:+DisableAttachMechanism".into(),
        "-XX:-EnableDynamicAgentLoading".into(),
        "--enable-native-access=ALL-UNNAMED".into(),
        "--add-exports=java.base/jdk.internal.misc=ALL-UNNAMED".into(),
        "-Dzomboid.steam=0".into(),
        "-XX:-CreateCoredumpOnCrash".into(),
        format!("-Xmx{heap}m"),
        "-XX:+UseZGC".into(),
        format!("-Djava.library.path={libraries}"),
        format!("-Duser.home={}", jvm_path(home)?),
        format!("-Djava.io.tmpdir={}", jvm_path(home)?),
    ];
    if cfg!(target_os = "macos") {
        argv.push("-XstartOnFirstThread".into());
    }
    Ok(argv)
}

fn read_package_config(path: &Path) -> Result<PackageConfig> {
    use std::io::Read;
    let path = require_regular_file(path, "workshop.json")?;
    let file = open_regular(&path)?;
    let size = file.metadata()?.len();
    ensure!(
        size > 0 && size <= MAX_WORKSHOP_CONFIG_BYTES,
        "workshop.json is empty or too large"
    );
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(size + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == size,
        "workshop.json changed while reading"
    );
    let config: PackageConfig = serde_json::from_slice(&bytes).context("invalid workshop.json")?;
    match config {
        PackageConfig::Workshop {
            publishedfileid: 0 | UPSTREAM_WORKSHOP_ID,
            ..
        } => bail!("unsupported Workshop item id"),
        PackageConfig::Local { local: false, .. } => bail!("invalid local workshop.json"),
        _ => {}
    }
    ensure!(
        is_lower_sha256(config.agent_sha256()),
        "invalid agent_sha256"
    );
    Ok(config)
}

fn resolve_agent(game_root: &Path, config_path: &Path) -> Result<(PathBuf, PackageConfig)> {
    let config = read_package_config(config_path)?;
    let agent = match &config {
        PackageConfig::Workshop {
            publishedfileid, ..
        } => workshop_agent(game_root, *publishedfileid)?,
        PackageConfig::Local { .. } => require_regular_file(
            &config_path.with_file_name("ZombieBuddy.jar"),
            "local agent JAR",
        )?,
    };
    Ok((agent, config))
}

fn is_lower_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn steam_library(game_root: &Path) -> Result<&Path> {
    game_root
        .ancestors()
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("steamapps"))
        })
        .context("game install is not under steamapps")
}

fn workshop_agent(game_root: &Path, id: u64) -> Result<PathBuf> {
    ensure!(
        id != 0 && id != UPSTREAM_WORKSHOP_ID,
        "unsupported Workshop item id"
    );
    let mut current = require_real_dir(steam_library(game_root)?, "Steam library")?;
    let id = id.to_string();
    for part in [
        "workshop",
        "content",
        "108600",
        id.as_str(),
        "mods",
        "ZombieBuddy",
        "libs",
    ] {
        current = require_real_dir(&current.join(part), "Steam Workshop directory")?;
    }
    require_regular_file(&current.join("ZombieBuddy.jar"), "Steam Workshop agent JAR")
}

fn copy_bounded(src: &Path, dst: &Path) -> Result<()> {
    use std::io::Read;
    let file = open_regular(src)?;
    let size = file.metadata()?.len();
    ensure!(
        size > 0 && size <= MAX_AGENT_BYTES,
        "agent JAR size is out of range"
    );
    let mut reader = file.take(size + 1);
    let mut target = fs::File::create_new(dst)?;
    ensure!(
        std::io::copy(&mut reader, &mut target)? == size,
        "agent JAR changed while staging"
    );
    Ok(())
}

fn install_agent(staging: &Path, agent: &Path, expected_sha256: Option<&str>) -> Result<PathBuf> {
    let zb = staging.join("mods/ZombieBuddy");
    fs::create_dir_all(zb.join("libs"))?;
    fs::create_dir(zb.join("42"))?;
    fs::write(zb.join("42/mod.info"), include_str!("../../../42/mod.info"))?;
    for (name, bytes) in [
        (
            "icon_beta_128.png",
            include_bytes!("../../../42/icon_beta_128.png").as_slice(),
        ),
        (
            "icon_beta_256.png",
            include_bytes!("../../../42/icon_beta_256.png").as_slice(),
        ),
    ] {
        fs::write(zb.join("42").join(name), bytes)?;
    }
    let lua = zb.join("42/media/lua/client");
    fs::create_dir_all(&lua)?;
    fs::write(
        lua.join("ZombieBuddy.lua"),
        include_str!("../../../42/media/lua/client/ZombieBuddy.lua"),
    )?;
    fs::write(
        lua.join("ZombieBuddy_Options.lua"),
        include_str!("../../../42/media/lua/client/ZombieBuddy_Options.lua"),
    )?;
    let common = zb.join("common/media/lua/shared/Translate/EN");
    fs::create_dir_all(&common)?;
    fs::write(
        common.join("UI.json"),
        include_bytes!("../../../common/media/lua/shared/Translate/EN/UI.json"),
    )?;
    let jar = zb.join("libs/ZombieBuddy.jar");
    copy_bounded(agent, &jar)?;
    if let Some(expected) = expected_sha256 {
        let actual = sha256_file(&jar)?;
        ensure!(actual == expected, "staged agent JAR hash mismatch");
    }
    Ok(jar)
}

// Bound the whole session, including pinned mods and later save-specific requests.
struct ModBudget {
    payload: u64,
    entries: usize,
    bytes: u64,
}

impl Default for ModBudget {
    fn default() -> Self {
        Self {
            payload: 0,
            entries: 500_000,
            bytes: 64 << 30,
        }
    }
}

impl ModBudget {
    fn check_space(&mut self, path: &Path) -> Result<()> {
        let free = free_bytes(path).context("cannot check mod storage")?;
        self.bytes = self.bytes.min(free / 2);
        Ok(())
    }

    fn entry(&mut self, size: u64) -> Result<()> {
        self.entries = self
            .entries
            .checked_sub(1)
            .context("too many mod entries")?;
        // Include a block per entry for directories and small-file overhead.
        self.bytes = self
            .bytes
            .checked_sub(size.saturating_add(4096))
            .context("mod storage limit")?;
        self.payload += size;
        Ok(())
    }
}

#[cfg(unix)]
fn free_bytes(path: &Path) -> Result<u64> {
    let stat = rustix::fs::statvfs(path)?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

#[cfg(windows)]
fn free_bytes(path: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let dir: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: dir is a live, nul-terminated path and free is writable for this call.
    if unsafe { GetDiskFreeSpaceExW(dir.as_ptr(), &mut free, null_mut(), null_mut()) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(free)
}

// Only a frozen, read-only snapshot of explicitly selected mods enters the sandbox.
fn stage_mods(mods: &Path, inputs: &[String], limits: &mut ModBudget) -> Result<Vec<String>> {
    if inputs.is_empty() {
        return Ok(Vec::new());
    }
    limits.check_space(mods)?;
    let mut ids = Vec::new();
    let batch = tempfile::tempdir_in(mods)?;
    for input in inputs {
        let src = require_real_dir(Path::new(input), "mod directory")?;
        ensure!(!mods.starts_with(&src), "invalid mod root");
        let dst = batch.path().join(src.file_name().context("mod name")?);
        snapshot(&src, &dst, 0, limits)?;
        let id = catalog::mod_id(&dst)?;
        ensure!(
            !ids.iter().any(|s: &String| s.eq_ignore_ascii_case(&id)),
            "duplicate mod ID"
        );
        ids.push(id);
    }
    check_batch(batch.path())?;
    publish_batch(batch.path(), mods)?;
    Ok(ids)
}

fn publish_batch(batch: &Path, mods: &Path) -> Result<()> {
    for item in fs::read_dir(batch)? {
        let item = item?;
        let dest = mods.join(item.file_name());
        ensure!(!dest.try_exists()?, "reserved mod folder name");
        fs::rename(item.path(), dest)?;
    }
    Ok(())
}

fn snapshot(src: &Path, dst: &Path, depth: u8, limits: &mut ModBudget) -> Result<()> {
    ensure!(depth < 48, "mod directory too deep");
    fs::create_dir(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let input = entry.path();
        let out = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            limits.entry(0)?;
            snapshot(
                &require_real_dir(&input, "mod subdirectory")?,
                &out,
                depth + 1,
                limits,
            )?;
        } else {
            let file = open_regular(&input)?;
            let size = file.metadata()?.len();
            limits.entry(size)?;
            let mut src = std::io::Read::take(file, size + 1);
            let mut target = fs::File::create_new(out)?;
            ensure!(
                std::io::copy(&mut src, &mut target)? == size,
                "mod changed while staging"
            );
        }
    }
    Ok(())
}

// JVM output is untrusted. Forward only bounded text offers, never commands or raw logs.
fn copy_offers(stream: impl std::io::Read, mut offer: impl FnMut(&str)) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader, Read};
    let mut input = BufReader::new(stream);
    let mut line = Vec::new();
    let mut last = None::<std::time::Instant>;
    loop {
        line.clear();
        if input.by_ref().take(43702).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if !line.ends_with(b"\n") {
            input.skip_until(b'\n')?;
            continue;
        }
        let Some(data) = line.strip_prefix(b"ZG_COPY ") else {
            continue;
        };
        let data = data.trim_ascii_end();
        if !data.is_empty()
            && data.len() <= 43692
            && data
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(b))
            && last.is_none_or(|at| at.elapsed().as_millis() >= 250)
        {
            last = Some(std::time::Instant::now());
            offer(std::str::from_utf8(data).expect("ASCII"));
        }
    }
}

#[test]
fn only_bounded_copy_offers() {
    let input = format!(
        "ZG_COPY bad!\n{}ZG_COPY eA==\nZG_COPY YQ==\r\nZG_COPY Yg==\n",
        "x".repeat(50000)
    );
    let mut got = Vec::new();
    copy_offers(input.as_bytes(), |data| got.push(data.to_owned())).unwrap();
    assert_eq!(got, ["YQ=="]);
}

fn run(
    request: v1::ContainerRequest,
    mode: &str,
    stop: Option<std::thread::JoinHandle<()>>,
    catalog: &mut catalog::Catalog,
    root: &Path,
) -> Result<u8> {
    use std::io::Read;
    use std::time::{Duration, Instant};

    if stop.as_ref().is_some_and(|s| s.is_finished()) {
        return Ok(130);
    }
    let mut child = sandbox::spawn(request)?;
    if !child.warnings().is_empty() {
        child.kill()?;
        bail!("MXC warnings: {:?}", child.warnings());
    }
    if let Some(cancel) = stop {
        // The agent sees EOF on Stop or if the supervisor itself disappears.
        let mut input = Some(child.take_stdin().context("missing game control pipe")?);
        let mut deadline = None;
        if let Some(stdout) = child.take_stdout() {
            std::thread::spawn(move || copy_offers(stdout, |data| eprintln!("ZG_COPY {data}")));
        }
        if let Some(mut stderr) = child.take_stderr() {
            std::thread::spawn(move || std::io::copy(&mut stderr, &mut std::io::sink()));
        }
        // Keep Stop responsive while a selected mod is being copied and inspected.
        return std::thread::scope(|scope| {
            let (_lifetime, done) = std::sync::mpsc::channel::<()>();
            let loading = scope.spawn(move || -> Result<()> {
                while matches!(
                    done.recv_timeout(Duration::from_millis(100)),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ) {
                    catalog
                        .service(root)
                        .context("cannot prepare selected mod")?;
                }
                Ok(())
            });
            loop {
                if loading.is_finished() {
                    child.kill()?;
                    loading
                        .join()
                        .map_err(|_| anyhow::anyhow!("mod check interrupted"))??;
                    bail!("mod check stopped");
                }
                if let Some(code) = child.try_wait()? {
                    #[cfg(windows)]
                    if code != 0 && deadline.is_none() {
                        eprintln!("ZG_GAME_EXIT {code}");
                    }
                    return Ok(u8::try_from(code)?);
                }
                if deadline.is_none() && cancel.is_finished() {
                    drop(input.take());
                    deadline = Some(Instant::now() + Duration::from_secs(15));
                }
                if deadline.is_some_and(|end| Instant::now() >= end) {
                    child.kill()?;
                    child.wait()?;
                    return Ok(130);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
    }
    if matches!(mode, "run" | "play" | "multiplayer") {
        #[cfg(debug_assertions)]
        if mode == "run" && std::env::var("SZB_TEST_MXC").as_deref() == Ok("1") {
            // CI runs a synthetic game. Report bounded startup errors only for this test.
            let (tx, rx) = std::sync::mpsc::channel();
            for mut stream in [child.take_stdout(), child.take_stderr()]
                .into_iter()
                .flatten()
            {
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let mut bytes = Vec::new();
                    let _ = stream.by_ref().take(4096).read_to_end(&mut bytes);
                    let _ = tx.send(bytes);
                    let _ = std::io::copy(&mut stream, &mut std::io::sink());
                });
            }
            drop(tx);
            let outcome = child.wait()?;
            drop(child);
            if !matches!(outcome, WaitResult::Exited(0)) {
                while let Ok(bytes) = rx.recv_timeout(Duration::from_secs(2)) {
                    eprintln!("Test JVM output {:?}", String::from_utf8_lossy(&bytes));
                }
                bail!("test JVM failed: {outcome:?}");
            }
            return Ok(0);
        }
        return match child.wait()? {
            WaitResult::Exited(code) => Ok(u8::try_from(code)?),
            _ => bail!("game timed out"),
        };
    }

    // Keep diagnostic stderr separate from stdout success markers.
    #[cfg(windows)]
    let errors = {
        let mut stream = child.take_stderr().context("missing JVM stderr")?;
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stream.by_ref().take(32768).read_to_end(&mut bytes)?;
            std::io::copy(&mut stream, &mut std::io::sink())?;
            Ok::<_, std::io::Error>(bytes)
        })
    };
    const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
    let stdout = child.take_stdout().context("missing JVM stdout")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(MAX_OUTPUT + 1).read_to_end(&mut bytes);
        let _ = tx.send(result.map(|_| bytes));
    });
    let outcome = child.wait()?;
    let bytes = rx.recv_timeout(std::time::Duration::from_secs(5))??;
    ensure!(
        bytes.len() as u64 <= MAX_OUTPUT,
        "JVM output exceeded 4 MiB"
    );
    let output = String::from_utf8_lossy(&bytes);
    for line in output.lines() {
        println!("{}", line.replace(char::is_control, ""));
    }
    // Some game startup failures exit with status 0 before the callback.
    // Diagnostic commands drain stderr even on a nominally successful exit.
    #[cfg(windows)]
    for line in String::from_utf8_lossy(
        &errors
            .join()
            .map_err(|_| anyhow::anyhow!("JVM diagnostics interrupted"))??,
    )
    .lines()
    {
        eprintln!("JVM stderr: {}", line.replace(char::is_control, ""));
    }
    ensure!(
        matches!(outcome, WaitResult::Exited(0)),
        "JVM failed: {outcome:?}"
    );
    ensure!(
        output.contains("SandboxGuard passed"),
        "agent failed to start"
    );
    if matches!(mode, "smoke" | "play-smoke") {
        ensure!(
            output.contains("Exiting after game init as requested"),
            "game init callback not observed"
        );
    }
    if mode == "render-test" {
        ensure!(
            !output.contains("A fatal error has been detected by the Java Runtime Environment"),
            "JVM crash during rendering or shutdown"
        );
        ensure!(
            output
                .lines()
                .filter(|line| line.ends_with("> SZB_RENDER frames=90"))
                .count()
                == 1
                && !output.contains("SceneShaderStore.defaultShader"),
            "first screen failed to render"
        );
        println!("ZombieGuard render-test passed after JVM exit");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_never_forwards_the_original_command() {
        for original in [
            "Project Zomboid.app",
            "C:\\Game Files\\ProjectZomboid64.exe",
            "restore",
        ] {
            let args = [
                "steam".into(),
                original.into(),
                "-javaagent:other.jar".into(),
                "multiplayer".into(),
                "192.0.2.1".into(),
            ];
            let (mode, rest, allow_unsigned) = parse_args(&args).unwrap();
            assert_eq!(mode, "steam");
            assert!(rest.is_empty());
            assert!(!allow_unsigned);
        }
    }
    #[test]
    fn unsigned_mods_need_explicit_ui_opt_in_and_still_prompt() {
        let flag = "--allow-unsigned-mods";
        for mode in ["play-ui", "multiplayer-ui"] {
            let mut args = vec![mode.to_string(), "6".into(), "auto".into()];
            if mode == "multiplayer-ui" {
                args.push("192.0.2.1".into());
            }
            let (_, _, default) = parse_args(&args).unwrap();
            assert_eq!(
                agent_options(default),
                "policy=prompt,allow_unsigned_mods=false,prop_prefix=zb"
            );
            args.insert(1, flag.into());
            let (_, rest, enabled) = parse_args(&args).unwrap();
            assert_eq!(rest, &args[2..]);
            assert_eq!(
                agent_options(enabled),
                "policy=prompt,allow_unsigned_mods=true,prop_prefix=zb"
            );
            args.push(flag.into());
            assert!(parse_args(&args).is_err());
        }
        for mode in ["play", "run", "multiplayer", "smoke", "play-smoke"] {
            assert!(parse_args(&[mode.into(), flag.into()]).is_err());
        }
        assert!(!parse_args(&["steam".into(), flag.into()]).unwrap().2);
    }

    #[test]
    fn no_launch_override() {
        for arg in ["--exec", "--no-probe", "--no-yara", "--policy", "--java"] {
            assert!(launch(&[arg.into()]).is_err());
        }
    }

    #[test]
    fn large_collections_share_a_bounded_session_budget() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut budget = ModBudget::default();
        for _ in 0..500 {
            budget.entry(11 << 20)?;
            for _ in 0..150 {
                budget.entry(100)?;
            }
        }
        let left = budget.bytes;
        budget.check_space(tmp.path())?;
        assert!(budget.bytes <= left);
        assert!(budget.entry(budget.bytes).is_err());
        budget.entries = 0;
        assert!(budget.entry(0).is_err());
        Ok(())
    }

    #[test]
    fn invalid_or_duplicate_mod_ids_block_staging() {
        for id in [
            "ZombieBuddy",
            "zombiebuddy",
            "bad,id",
            "bad}",
            "",
            "bad/dir",
            "first\nid=second",
            "bad#id",
            "bad\"id",
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let src = tmp.path().join("src");
            let dst = tmp.path().join("mods");
            fs::create_dir(&src).unwrap();
            fs::create_dir(&dst).unwrap();
            fs::write(src.join("mod.info"), format!("id={id}\n")).unwrap();
            let path = sandbox::utf8(&src).unwrap();
            assert!(stage_mods(&dst, &[path], &mut ModBudget::default()).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn no_mod_links() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir(&src).unwrap();
        std::os::unix::fs::symlink(tmp.path(), src.join("escape")).unwrap();
        assert!(snapshot(&src, &tmp.path().join("dst"), 0, &mut ModBudget::default()).is_err());
    }

    #[test]
    fn ui_never_guesses_workshop_locations() {
        assert!(steam_library(Path::new("games/ProjectZomboid")).is_err());
        assert_eq!(
            steam_library(Path::new("Games/SteamApps/common/PZ")).unwrap(),
            Path::new("Games/SteamApps")
        );
    }

    #[test]
    fn launcher_options_are_bounded() {
        assert!(parse_args(&["multiplayer".into()]).is_err());
        assert!(parse_args(&["multiplayer-ui".into(), "6".into(), "auto".into()]).is_err());
        for mode in ["play-ui", "multiplayer-ui"] {
            assert!(parse_args(&[mode.into()]).is_err());
            assert!(
                parse_args(&[mode.into(), "6".into(), "auto".into(), "--steam".into()]).is_err()
            );
        }
        assert_eq!(launch_settings("6", "auto").unwrap(), (6144, None));
        for gb in 2..=32 {
            assert_eq!(
                launch_settings(&gb.to_string(), "auto").unwrap(),
                (gb * 1024, None)
            );
        }
        for bad in [
            "",
            "0",
            "1",
            "33",
            "02",
            "+2",
            "-2",
            " 6",
            "6.5",
            "4294967296",
        ] {
            assert!(launch_settings(bad, "auto").is_err());
        }
        assert_eq!(
            launch_settings("8", "1600x900").unwrap(),
            (
                8192,
                Some("fullScreen=false\nwidth=1600\nheight=900\n".into())
            )
        );
        assert!(launch_settings("-javaagent:bad", "auto").is_err());
        assert!(launch_settings("4", "1280x720\nmore=true").is_err());
    }

    #[test]
    fn ready_requires_no_arguments() {
        assert_eq!(parse_args(&["ready".into()]).unwrap().0, "ready");
        assert!(parse_args(&["ready".into(), "extra".into()]).is_err());
    }

    fn workshop_fixture(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("steamapps/common/ProjectZomboid");
        let libs = tmp
            .path()
            .join("steamapps/workshop/content/108600/123/mods/ZombieBuddy/libs");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&libs).unwrap();
        fs::write(libs.join("ZombieBuddy.jar"), bytes).unwrap();
        (tmp, root)
    }

    #[test]
    fn package_config_validates_both_schemas_and_rejects_bad_metadata() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("workshop.json");
        assert!(read_package_config(&path).is_err());
        let good = format!(
            r#"{{"publishedfileid":123,"agent_sha256":"{}"}}"#,
            "a".repeat(64)
        );
        fs::write(&path, &good).unwrap();
        assert!(matches!(
            read_package_config(&path).unwrap(),
            PackageConfig::Workshop { .. }
        ));
        let local = format!(r#"{{"local":true,"agent_sha256":"{}"}}"#, "a".repeat(64));
        fs::write(&path, &local).unwrap();
        assert!(matches!(
            read_package_config(&path).unwrap(),
            PackageConfig::Local { .. }
        ));
        for body in [
            format!(
                r#"{{"publishedfileid":0,"agent_sha256":"{}"}}"#,
                "a".repeat(64)
            ),
            format!(
                r#"{{"publishedfileid":{UPSTREAM_WORKSHOP_ID},"agent_sha256":"{}"}}"#,
                "a".repeat(64)
            ),
            format!(
                r#"{{"publishedfileid":123,"agent_sha256":"{}"}}"#,
                "A".repeat(64)
            ),
            format!(
                r#"{{"publishedfileid":123,"agent_sha256":"{}","extra":1}}"#,
                "a".repeat(64)
            ),
            format!(r#"{{"local":false,"agent_sha256":"{}"}}"#, "a".repeat(64)),
            format!(
                r#"{{"local":true,"publishedfileid":0,"agent_sha256":"{}"}}"#,
                "a".repeat(64)
            ),
            r#"{"publishedfileid":123}"#.into(),
        ] {
            fs::write(&path, body).unwrap();
            assert!(read_package_config(&path).is_err());
        }
    }

    #[test]
    fn workshop_agent_stages_and_rejects_missing_or_mismatched_hash() {
        let bytes = b"synthetic workshop agent";
        let (tmp, root) = workshop_fixture(bytes);
        assert!(workshop_agent(&root, 999).is_err());
        let hash = sha256_bytes(bytes);
        let config_path = tmp.path().join("workshop.json");
        fs::write(
            &config_path,
            format!(r#"{{"publishedfileid":123,"agent_sha256":"{hash}"}}"#),
        )
        .unwrap();
        let (agent, config) = resolve_agent(&root, &config_path).unwrap();
        assert_eq!(package_status(&root, &config_path).unwrap(), "matched");
        let staging = tmp.path().join("staging");
        fs::create_dir(&staging).unwrap();
        let jar = install_agent(&staging, &agent, Some(config.agent_sha256())).unwrap();
        fs::write(&agent, b"changed").unwrap();
        assert_eq!(package_status(&root, &config_path).unwrap(), "mismatch");
        assert!(jar.is_file());
        assert!(
            staging
                .join("mods/ZombieBuddy/42/icon_beta_128.png")
                .is_file()
        );
        assert!(
            staging
                .join("mods/ZombieBuddy/common/media/lua/shared/Translate/EN/UI.json")
                .is_file()
        );
        let staging_bad = tmp.path().join("staging-bad");
        fs::create_dir(&staging_bad).unwrap();
        let error = install_agent(&staging_bad, &agent, Some(&"0".repeat(64))).unwrap_err();
        assert!(format!("{error:#}").contains("hash mismatch"));
    }

    #[test]
    fn local_package_uses_only_sibling_jar_and_checks_hash() {
        let bytes = b"local development agent";
        let (tmp, root) = workshop_fixture(b"workshop agent");
        let dev = tmp.path().join("dev");
        fs::create_dir(&dev).unwrap();
        let config_path = dev.join("workshop.json");
        let hash = sha256_bytes(bytes);
        fs::write(
            &config_path,
            format!(r#"{{"local":true,"agent_sha256":"{hash}"}}"#),
        )
        .unwrap();
        assert!(package_status(&root, &config_path).is_err());
        fs::write(dev.join("ZombieBuddy.jar"), bytes).unwrap();
        let (agent, config) = resolve_agent(&root, &config_path).unwrap();
        assert_eq!(agent, dev.join("ZombieBuddy.jar").canonicalize().unwrap());
        assert_eq!(package_status(&root, &config_path).unwrap(), "local");
        let staging = tmp.path().join("local-staging");
        fs::create_dir(&staging).unwrap();
        install_agent(&staging, &agent, Some(config.agent_sha256())).unwrap();
        let staging_bad = tmp.path().join("local-staging-bad");
        fs::create_dir(&staging_bad).unwrap();
        let error = install_agent(&staging_bad, &agent, Some(&"0".repeat(64))).unwrap_err();
        assert!(format!("{error:#}").contains("hash mismatch"));
    }

    #[cfg(unix)]
    #[test]
    fn workshop_agent_rejects_symlink_segments() {
        let tmp = tempfile::tempdir().unwrap();
        let steamapps = tmp.path().join("steamapps");
        let root = steamapps.join("common/ProjectZomboid");
        fs::create_dir_all(&root).unwrap();
        let real = tmp.path().join("real-workshop");
        fs::create_dir_all(real.join("content/108600/123/mods/ZombieBuddy/libs")).unwrap();
        fs::write(
            real.join("content/108600/123/mods/ZombieBuddy/libs/ZombieBuddy.jar"),
            b"x",
        )
        .unwrap();
        std::os::unix::fs::symlink(&real, steamapps.join("workshop")).unwrap();
        assert!(workshop_agent(&root, 123).is_err());
        fs::remove_file(steamapps.join("workshop")).unwrap();
        let libs = steamapps.join("workshop/content/108600/123/mods/ZombieBuddy/libs");
        fs::create_dir_all(&libs).unwrap();
        let real_jar = tmp.path().join("real.jar");
        fs::write(&real_jar, b"x").unwrap();
        std::os::unix::fs::symlink(&real_jar, libs.join("ZombieBuddy.jar")).unwrap();
        assert!(workshop_agent(&root, 123).is_err());
    }
}
