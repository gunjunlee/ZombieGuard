//! A small file-installation language. Never invoke a host shell or expand host variables.
use anyhow::{Result, bail, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn relative(value: &str) -> Result<PathBuf> {
    let mut path = PathBuf::new();
    ensure!(
        !value.starts_with('/') && !value.is_empty(),
        "absolute path"
    );
    for part in value.split('/') {
        if matches!(part, "" | ".") {
            continue;
        }
        ensure!(
            !part.ends_with(['.', ' '])
                && part
                    .chars()
                    .all(|c| c.is_alphanumeric() || " ._-()+".contains(c)),
            "unsafe component"
        );
        let stem = part
            .split('.')
            .next()
            .unwrap()
            .trim_end()
            .to_ascii_uppercase();
        ensure!(
            !matches!(stem.as_str(), "AUX" | "CON" | "PRN" | "NUL")
                && !(stem.chars().count() == 4
                    && (stem.starts_with("LPT") || stem.starts_with("COM"))),
            "reserved name"
        );
        path.push(part);
    }
    Ok(path)
}

fn words(line: &str) -> Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    for c in line.chars() {
        if quote == Some(c) {
            quote = None;
        } else if quote.is_none() && matches!(c, '"' | '\'') {
            quote = Some(c);
        } else if quote.is_none() && c.is_whitespace() {
            if !word.is_empty() {
                tokens.push(std::mem::take(&mut word));
            }
        } else {
            ensure!(!"&|;`<".contains(c), "unsupported syntax");
            word.push(if c == '\\' { '/' } else { c });
        }
    }
    ensure!(quote.is_none(), "unterminated quote");
    if !word.is_empty() {
        tokens.push(word);
    }
    Ok(tokens)
}

fn execute(package: &Path, game: &Path, line: &str, remaining: &mut u64) -> Result<()> {
    let tokens = words(line)?;
    let (cmd, args) = tokens
        .split_first()
        .ok_or_else(|| anyhow::anyhow!("empty command"))?;
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let target = |v: &str| -> Result<PathBuf> {
        let v = v
            .replace("$GAME_DIR", ".")
            .replace("${GAME_DIR}", ".")
            .replace("%GAME_DIR%", ".");
        Ok(game.join(relative(&v)?))
    };
    match (cmd.to_ascii_lowercase().as_str(), args.as_slice()) {
        ("@echo", ["off"]) | ("set", ["-e"]) => {}
        ("mkdir" | "md", [dir]) | ("mkdir", ["-p", dir]) => fs::create_dir_all(target(dir)?)?,
        ("copy" | "cp", [src, dst]) | ("copy", ["/Y", src, dst]) | ("cp", ["-f", src, dst]) => {
            let src = src
                .replace("$MOD_DIR/", "")
                .replace("${MOD_DIR}/", "")
                .replace("%MOD_DIR%/", "")
                .replace("%~dp0", "");
            let src = package.join(relative(&src)?);
            ensure!(src.is_file(), "missing input");
            let mut dst = target(dst)?;
            if dst.is_dir() {
                dst.push(src.file_name().unwrap());
            }
            *remaining = remaining
                .checked_sub(src.metadata()?.len())
                .ok_or_else(|| anyhow::anyhow!("copy limit"))?;
            fs::copy(src, dst)?;
        }
        ("echo", [value, op @ (">" | ">>"), dst]) => {
            ensure!(
                value
                    .chars()
                    .all(|c| c.is_alphanumeric() || " ._=-+".contains(c)),
                "invalid value"
            );
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(*op == ">")
                .append(*op == ">>")
                .open(target(dst)?)?;
            writeln!(out, "{value}")?;
        }
        _ => bail!("unsupported instruction"),
    }
    Ok(())
}

pub(super) fn run(package: &Path, game: &Path, script: &str) -> Result<(), usize> {
    let path = package.join(relative(script).map_err(|_| 0usize)?);
    if fs::metadata(&path).map_err(|_| 0usize)?.len() > 65536 {
        return Err(0);
    }
    let text = fs::read_to_string(path).map_err(|_| 0usize)?;
    let mut remaining = 2_u64 << 30;
    for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with("::")
            || line.starts_with("REM ")
        {
            continue;
        }
        execute(package, game, line, &mut remaining).map_err(|_| index + 1)?;
    }
    Ok(())
}

// Executed only by the verified, headless MXC worker after the control byte.
// Never interpolate a path into a command submitted to the host.
pub(super) fn shell(package: &Path, game: &Path, script: &str) -> Result<()> {
    if !script.ends_with(".zg") {
        return run_script(package, game, script);
    }
    let path = package.join(script);
    ensure!(fs::metadata(&path)?.len() <= 65536, "recipe too large");
    let source = fs::read_to_string(path)?;
    let mut lines = source
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'));
    let from = lines
        .next()
        .and_then(|s| s.strip_prefix("FROM "))
        .ok_or_else(|| anyhow::anyhow!("missing FROM"))?;
    ensure!(
        from == "game" || from == crate::integrity::sha256_file(&game.join("projectzomboid.jar"))?,
        "wrong game version"
    );
    let mut count = 0;
    for line in lines {
        let file = line
            .strip_prefix("RUN ")
            .ok_or_else(|| anyhow::anyhow!("expected RUN"))?;
        count += 1;
        ensure!(
            count <= 32 && !file.contains(['/', '\\', ':']),
            "invalid script reference"
        );
        run_script(package, game, file)?;
    }
    ensure!(count > 0, "empty recipe");
    Ok(())
}

fn run_script(package: &Path, game: &Path, script: &str) -> Result<()> {
    use std::process::{Command, Stdio};
    let lower = script.to_ascii_lowercase();
    let allowed = if cfg!(windows) {
        [".cmd", ".bat"]
    } else {
        [".sh", ".command"]
    };
    ensure!(
        allowed.iter().any(|ext| lower.ends_with(ext)),
        "wrong shell for this OS"
    );
    let path = package.join(script);
    ensure!(
        path.parent() == Some(package) && path.is_file(),
        "invalid recipe"
    );
    #[cfg(unix)]
    let mut cmd = {
        let mut cmd = Command::new("/bin/bash");
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("LC_CTYPE", "C.UTF-8")
            .args(["--noprofile", "--norc", "-e", "--"])
            .arg(path);
        cmd
    };
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        ensure!(
            script
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "unsafe batch filename"
        );
        let root = std::env::var("SystemRoot")?;
        let system = Path::new(&root).join("System32");
        let exe = system.join("cmd.exe");
        let mut cmd = Command::new(&exe);
        cmd.env_clear()
            .env("SystemRoot", root)
            .env("PATH", system)
            .env("COMSPEC", exe)
            .env("USERPROFILE", game)
            .env("TEMP", game)
            .env("TMP", game)
            .raw_arg(format!(r"/d /q /v:off /c ..\..\readonly\package\{script}"));
        cmd
    };
    let mut child = cmd
        .current_dir(game)
        .env("GAME_DIR", game)
        .env("MOD_DIR", package)
        .env("HOME", game)
        .env("TMPDIR", game)
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut errors = child.stderr.take().unwrap();
    let pump = std::thread::spawn(move || std::io::copy(&mut errors, &mut std::io::stdout()));
    let status = child.wait()?;
    pump.join()
        .map_err(|_| anyhow::anyhow!("shell output failed"))??;
    ensure!(status.success(), "installer failed");
    Ok(())
}
