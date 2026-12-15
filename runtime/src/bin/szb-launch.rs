//! Single offline entry point for the game and licensed tests.
use anyhow::{Context, Result, bail, ensure};
use mxc_sdk::v1::{self, WaitResult};
use secure_zombie_buddy::{
    discover::{GameInstall, discover_game},
    integrity::{open_regular, require_real_dir, require_regular_file, sha256_bytes},
    policy::ScanPolicy,
    probe::prepare_fixtures,
    sandbox::{self, GameAccess, quote_command, utf8},
    scanner::scan_paths,
};
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::ExitCode,
};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match launch(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("ZombieBuddy blocked: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn launch(args: &[String]) -> Result<u8> {
    let (mode, inputs) = args
        .split_first()
        .context("expected discover, probe, smoke, run or test")?;
    match mode.as_str() {
        "discover" if inputs.is_empty() => {
            println!("{}", serde_json::to_string_pretty(&discover_game()?)?);
            return Ok(0);
        }
        "probe" if inputs.is_empty() => (),
        "run" | "smoke" if !inputs.is_empty() => (),
        "test" if inputs.len() == 2 => (),
        _ => bail!(
            "usage: szb-launch discover | probe | (run|smoke) AGENT.jar [MOD_DIR ...] | test AGENT.jar SUITE_DIR"
        ),
    }
    let platform = sandbox::platform_support();
    if !platform.supported {
        eprintln!("BLOCKED: {:?}", platform.reason);
        return Ok(78);
    }
    let probe = std::env::current_exe()?
        .with_file_name(format!("szb-probe{}", std::env::consts::EXE_SUFFIX));
    let probe = require_regular_file(&probe, "companion sandbox probe")?;
    let temp = tempfile::Builder::new().prefix("ZombieBuddy-").tempdir()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700))?;
    }
    let base = temp.path().canonicalize()?;
    let mut opts = prepare_fixtures(
        &base.join("fixtures"),
        &base.join("secret"),
        &base.join("protected"),
    )?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    opts.network_target = Some(listener.local_addr()?);
    let mut request = if mode == "probe" {
        sandbox::request(&probe, &opts, None)?
    } else {
        let game = discover_game()?;
        let agent = require_regular_file(Path::new(&inputs[0]), "agent JAR")?;
        let home = opts.root.join("allowed");
        let staging = opts.root.join("readonly");
        let jar = install_agent(&staging, &agent)?;
        let mut access = vec![game.root.clone()];
        let mut argv = jvm_args(&game, &home)?;
        let mut agent_opts = String::from("policy=prompt,prop_prefix=zb");
        let mut classpath = vec![game.main_jar.clone()];
        let main = if mode == "test" {
            let suite = require_real_dir(Path::new(&inputs[1]), "test suite")?;
            ensure!(
                suite.join("PatchedSuite.class").is_file(),
                "missing test suite"
            );
            access.push(suite.clone());
            classpath.extend([suite.clone(), suite.join("deps/*")]);
            let patches = require_regular_file(&suite.join("testpatches.jar"), "test patches")?;
            agent_opts.push_str(&format!(
                ",patches_jar={}:me.zed_0xff.zombie_buddy.testpatches",
                utf8(&patches)?
            ));
            "PatchedSuite"
        } else {
            let ids = stage_mods(&staging.join("mods"), &inputs[1..])?;
            let zomboid = home.join("Zomboid");
            fs::create_dir(&zomboid)?;
            let mods = zomboid.join("mods");
            fs::create_dir(&mods)?;
            if !ids.is_empty() {
                let mut list = String::from("VERSION = 1,\n\nmods\n{\n    mod = ZombieBuddy,\n");
                for id in &ids {
                    list.push_str(&format!("    mod = {id},\n"));
                }
                list.push_str("}\n\nmaps\n{\n}\n");
                fs::write(mods.join("default.txt"), list)?;
                fs::write(mods.join("reset-mods-42_00.txt"), "")?;
            }
            for entry in fs::read_dir(staging.join("mods"))? {
                let entry = entry?;
                let link = mods.join(entry.file_name());
                #[cfg(unix)]
                std::os::unix::fs::symlink(entry.path(), link)?;
                #[cfg(windows)]
                std::os::windows::fs::symlink_dir(entry.path(), link)?;
            }
            if mode == "smoke" {
                fs::write(
                    zomboid.join("options.ini"),
                    "fullscreen=false\nwidth=1280\nheight=720\n",
                )?;
                agent_opts.push_str(",exit_after_game_init");
            }
            "zombie.gameStates.MainScreenState"
        };
        argv.push(format!("-javaagent:{}={agent_opts}", utf8(&jar)?));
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
        };
        let mut req = sandbox::request(&probe, &opts, Some(&game_access))?;
        let mut check = req.clone();
        req.command = quote_command(&argv)?;
        req.timeout_ms = if mode == "run" { None } else { Some(120_000) };
        // Bind the preflight to this launch, including the final command and timeout.
        // The identifier correlates local requests. It is not an attestation.
        let hash = sha256_bytes(format!("{req:?}").as_bytes());
        sandbox::verify(&mut check, &hash)?;
        req.environment = check.environment;
        if mode == "run" {
            eprintln!("Experimental session. Saves are temporary and removed at exit.");
        }
        return run(req, mode);
    };
    let hash = sha256_bytes(format!("{request:?}").as_bytes());
    let report = sandbox::verify(&mut request, &hash)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(0)
}

fn jvm_args(game: &GameInstall, home: &Path) -> Result<Vec<String>> {
    let mut argv = vec![
        utf8(&game.java)?,
        "-Djava.awt.headless=true".into(),
        "--enable-native-access=ALL-UNNAMED".into(),
        "--add-exports=java.base/jdk.internal.misc=ALL-UNNAMED".into(),
        "-Dzomboid.steam=0".into(),
        "-XX:-CreateCoredumpOnCrash".into(),
        "-Xmx6144m".into(),
        "-XX:+UseZGC".into(),
        format!("-Djava.library.path={}", utf8(&game.native_dir)?),
        format!("-Duser.home={}", utf8(home)?),
        format!("-Djava.io.tmpdir={}", utf8(home)?),
    ];
    if cfg!(target_os = "macos") {
        argv.push("-XstartOnFirstThread".into());
    }
    Ok(argv)
}

fn install_agent(staging: &Path, agent: &Path) -> Result<PathBuf> {
    let zb = staging.join("mods/ZombieBuddy");
    fs::create_dir_all(zb.join("libs"))?;
    fs::create_dir(zb.join("42"))?;
    fs::write(zb.join("42/mod.info"), include_str!("../../../42/mod.info"))?;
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
    let jar = zb.join("libs/ZombieBuddy.jar");
    fs::copy(agent, &jar)?;
    Ok(jar)
}

// Only a frozen, read-only snapshot of explicitly selected mods enters the sandbox.
fn stage_mods(mods: &Path, inputs: &[String]) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    if inputs.is_empty() {
        return Ok(ids);
    }
    let mut limits = (50000, 2_u64 << 30);
    let mut staged = Vec::new();
    for input in inputs {
        let src = require_real_dir(Path::new(input), "mod directory")?;
        ensure!(!mods.starts_with(&src), "invalid mod root");
        let dst = mods.join(src.file_name().context("mod name")?);
        snapshot(&src, &dst, 0, &mut limits)?;
        let info = ["42/mod.info", "common/mod.info", "mod.info"]
            .map(|rel| dst.join(rel))
            .into_iter()
            .find(|f| f.is_file())
            .context("missing mod.info")?;
        ensure!(info.metadata()?.len() <= 65536, "mod.info is too large");
        let body = fs::read_to_string(info)?;
        let id = body
            .lines()
            .find_map(|s| s.trim().strip_prefix("id="))
            .context("missing mod ID")?
            .trim();
        ensure!(
            !id.is_empty()
                && id.len() <= 128
                && !id.contains([',', '{', '}', '=', '/', '\\'])
                && !id.chars().any(char::is_control),
            "invalid mod ID"
        );
        ensure!(
            !id.eq_ignore_ascii_case("ZombieBuddy")
                && !ids.iter().any(|s: &String| s.eq_ignore_ascii_case(id)),
            "duplicate mod ID"
        );
        ids.push(id.to_owned());
        staged.push(dst);
    }
    let policy = ScanPolicy::default();
    let report = scan_paths(&staged, &policy, None)?;
    eprintln!(
        "Scanned {} files, {} findings, max severity {:?}",
        report.targets.len(),
        report.findings.len(),
        report.max_severity
    );
    ensure!(!report.should_block(&policy), "mod scan rejected launch");
    Ok(ids)
}

fn snapshot(src: &Path, dst: &Path, depth: u8, limits: &mut (usize, u64)) -> Result<()> {
    ensure!(depth < 48, "mod directory too deep");
    fs::create_dir(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        limits.0 = limits.0.checked_sub(1).context("too many mod entries")?;
        let input = entry.path();
        let out = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            snapshot(
                &require_real_dir(&input, "mod subdirectory")?,
                &out,
                depth + 1,
                limits,
            )?;
        } else {
            let file = open_regular(&input)?;
            let size = file.metadata()?.len();
            limits.1 = limits
                .1
                .checked_sub(size)
                .context("mod snapshot exceeds 2 GiB")?;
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

fn run(request: v1::ContainerRequest, mode: &str) -> Result<u8> {
    use std::io::Read;

    let mut child = v1::spawn(request, Default::default())?;
    if !child.warnings().is_empty() {
        child.kill()?;
        bail!("MXC warnings: {:?}", child.warnings());
    }
    if mode == "run" {
        return match child.wait()? {
            WaitResult::Exited(code) => Ok(u8::try_from(code)?),
            _ => bail!("game timed out"),
        };
    }

    // Bound the untrusted JVM's output. MXC drains stderr during wait().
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
    ensure!(
        matches!(outcome, WaitResult::Exited(0)),
        "JVM failed: {outcome:?}"
    );
    ensure!(
        output.contains("SandboxGuard passed"),
        "agent failed to start"
    );
    if mode == "smoke" {
        ensure!(
            output.contains("Exiting after game init as requested"),
            "game init callback not observed"
        );
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_launch_override() {
        for arg in ["--exec", "--no-probe", "--no-yara", "--policy", "--java"] {
            assert!(launch(&[arg.into()]).is_err());
        }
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
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let src = tmp.path().join("src");
            let dst = tmp.path().join("mods");
            fs::create_dir(&src).unwrap();
            fs::create_dir(&dst).unwrap();
            fs::write(src.join("mod.info"), format!("id={id}\n")).unwrap();
            assert!(stage_mods(&dst, &[utf8(&src).unwrap()]).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn no_mod_links() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir(&src).unwrap();
        std::os::unix::fs::symlink(tmp.path(), src.join("escape")).unwrap();
        assert!(snapshot(&src, &tmp.path().join("dst"), 0, &mut (10, 100)).is_err());
    }
}
