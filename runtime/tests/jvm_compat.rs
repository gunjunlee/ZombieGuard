//! Run explicitly via SZB_TEST_MXC=1 bash scripts/ci-java.sh.
use anyhow::{Result, ensure};
use mxc_sdk::v1::WaitResult;
use secure_zombie_buddy::{
    integrity::{require_real_dir, require_regular_file},
    sandbox::{self, GameAccess, jvm_path},
};
use std::path::Path;

#[test]
#[ignore = "requires explicit JDK fixtures"]
fn jvm_compat_inside_mxc() -> Result<()> {
    run_in_sandbox(false, "SZB_TEST_NATIVE_LIB")
}

#[test]
#[ignore = "requires explicit JDK fixtures"]
fn jvm_compat_with_game_ui_policy() -> Result<()> {
    run_in_sandbox(true, "SZB_TEST_NATIVE_LIB")?;
    if std::env::var("SZB_TEST_METAL").as_deref() == Ok("1") {
        run_in_sandbox(true, "SZB_TEST_METAL_LIB")?;
    }
    Ok(())
}

fn run_in_sandbox(gui: bool, library: &str) -> Result<()> {
    ensure!(std::env::var("SZB_TEST_MXC")? == "1");
    // setup-java may expose the trusted tool cache through a version symlink.
    let jdk = std::fs::canonicalize(std::env::var("SZB_TEST_JDK")?)?;
    let files = require_real_dir(Path::new(&std::env::var("SZB_TEST_FIXTURES")?), "fixtures")?;
    let workspace = sandbox::Workspace::new()?;
    let opts = workspace.opts.clone();
    let native = require_regular_file(Path::new(&std::env::var(library)?), "JNI")?;
    #[cfg(windows)]
    let (jdk, files, native) = {
        fn stage(src: &Path, dst: &Path) -> Result<()> {
            if src.is_dir() {
                require_real_dir(src, "fixture dir")?;
                std::fs::create_dir(dst)?;
                for item in std::fs::read_dir(src)? {
                    let item = item?;
                    stage(&item.path(), &dst.join(item.file_name()))?;
                }
            } else {
                std::io::copy(
                    &mut secure_zombie_buddy::integrity::open_regular(src)?,
                    &mut std::fs::File::create_new(dst)?,
                )?;
            }
            Ok(())
        }
        let dir = opts.root.join("readonly");
        let dest = dir.join("jdk");
        for name in ["bin", "lib", "conf", "release"] {
            std::fs::create_dir_all(&dest)?;
            stage(&jdk.join(name), &dest.join(name))?;
        }
        for name in ["classes", "guard-agent.jar", "compat-agent.jar"] {
            stage(&files.join(name), &dir.join(name))?;
        }
        let dll = dir.join(native.file_name().unwrap());
        stage(&native, &dll)?;
        (dest, dir, dll)
    };
    let java = require_regular_file(
        &jdk.join(format!("bin/java{}", std::env::consts::EXE_SUFFIX)),
        "java",
    )?;
    ensure!(
        java.starts_with(&jdk),
        "JDK executable outside installation"
    );
    let probe = Path::new(env!("CARGO_BIN_EXE_szb-probe"));

    let home = opts.root.join("allowed");
    let mut argv = vec![
        jvm_path(&java)?,
        "-Djava.awt.headless=true".into(),
        "--enable-native-access=ALL-UNNAMED".into(),
        format!("-Dnative.lib={}", jvm_path(&native)?),
        format!("-Djava.io.tmpdir={}", jvm_path(&home)?),
        format!("-Duser.home={}", jvm_path(&home)?),
        "-Xbatch".into(),
        "-XX:+PrintCompilation".into(),
        format!("-javaagent:{}", jvm_path(&files.join("guard-agent.jar"))?),
        format!("-javaagent:{}", jvm_path(&files.join("compat-agent.jar"))?),
        "-cp".into(),
        jvm_path(&files.join("classes"))?,
        "compat.SandboxJvmDriver".into(),
    ];
    if library == "SZB_TEST_METAL_LIB" {
        argv.insert(1, "-XstartOnFirstThread".into());
    }
    let access = GameAccess {
        java: &java,
        readonly: &[
            jdk,
            files.join("classes"),
            files.join("guard-agent.jar"),
            files.join("compat-agent.jar"),
            native,
        ],
        cwd: &home,
        gui,
        profile: None,
        session: None,
    };
    let req = sandbox::verified_jvm(probe, &opts, &access, &argv, Some(60_000))?;
    let result = sandbox::capture(req)?;
    let log = format!(
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    ensure!(
        result.warnings.is_empty(),
        "MXC warnings: {:?}",
        result.warnings
    );
    ensure!(
        matches!(result.outcome, WaitResult::Exited(0)),
        "JVM failed: {:?}\n{log}",
        result.outcome
    );
    for marker in [
        "SandboxGuard passed",
        "[compat-agent] premain installed",
        "COMPAT_AGENT_OK value=4242",
        "SANDBOX_JVM_OK agent-transform=4242 reflection=ok jni=42",
        "JIT_SUM=990000000",
        "HotProbe::hotSum",
    ] {
        ensure!(log.contains(marker), "missing {marker:?}\n{log}");
    }
    if library == "SZB_TEST_METAL_LIB" {
        ensure!(log.contains("METAL_COMPUTE_OK"), "missing Metal evidence");
        ensure!(log.contains("WINDOW_ONSCREEN_OK"), "missing visible window");
    }
    Ok(())
}
