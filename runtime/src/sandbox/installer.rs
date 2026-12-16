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
