//! Build a private, additive working directory. The JVM, agent and native search path stay fixed.
use super::*;
use std::io::Read;

fn options(dir: &Path) -> Result<Vec<String>> {
    let path = dir.join("zombieguard.args");
    if !path.try_exists()? {
        return Ok(Vec::new());
    }
    let mut text = String::new();
    open_regular(&path)?.take(8193).read_to_string(&mut text)?;
    ensure!(text.len() <= 8192, "too many launch options");
    text.lines()
        .map(|line| {
            let (key, value) = line
                .strip_prefix("-Dzg.mod.")
                .and_then(|s| s.split_once('='))
                .context("unsupported launch option")?;
            ensure!(
                !key.is_empty()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b)),
                "invalid mod option"
            );
            Ok(line.to_owned())
        })
        .collect()
}

fn validate(dir: &Path, base: &Path, root: bool) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let original = base.join(entry.file_name());
        let name = entry
            .file_name()
            .to_str()
            .context("invalid installer path")?
            .to_ascii_lowercase();
        if root && name == "mods" {
            ensure!(entry.file_name() == "mods", "use lowercase mods");
            let mut ids = std::collections::HashSet::new();
            for item in fs::read_dir(&path)? {
                let item = item?;
                ensure!(
                    item.file_type()?.is_dir()
                        && ids.insert(catalog::mod_id(&item.path())?.to_ascii_lowercase()),
                    "invalid script mod"
                );
            }
            continue;
        }
        ensure!(
            ![
                ".dll", ".so", ".dylib", ".exe", ".jar", ".class", ".com", ".sys"
            ]
            .iter()
            .any(|ext| name.ends_with(ext))
                && !name.contains(".so."),
            "unsupported executable"
        );
        if entry.file_type()?.is_dir() {
            ensure!(
                !original.try_exists()? || original.is_dir(),
                "game path conflict"
            );
            validate(&path, &original, false)?;
        } else {
            ensure!(!original.try_exists()?, "cannot replace game file");
        }
    }
    Ok(())
}

fn stage(src: &Path, dest: &Path, game: &GameInstall) -> Result<Vec<String>> {
    let src = require_real_dir(src, "installation")?;
    let mut budget = ModBudget::default();
    budget.check_space(dest.parent().unwrap())?;
    snapshot(&src, dest, 0, &mut budget)?;
    check_batch(dest)?;
    validate(dest, &game.working_dir, true)?;
    options(dest)
}

fn load(base: &Path, game: &GameInstall) -> Result<Option<PathBuf>> {
    let env = base.join("environment");
    if !env.try_exists()? {
        return Ok(None);
    }
    require_real_dir(&env, "environment")?;
    let mut hash = String::new();
    open_regular(&env.join("version"))?
        .take(65)
        .read_to_string(&mut hash)?;
    ensure!(
        hash == game.main_jar_sha256,
        "profile game version changed, reset installation"
    );
    Ok(Some(env.join("game")))
}

fn publish(profile: &Profile, src: &Path, game: &GameInstall) -> Result<()> {
    let stage_dir = tempfile::tempdir_in(profile.base())?;
    let env = stage_dir.path().join("environment");
    fs::create_dir(&env)?;
    stage(src, &env.join("game"), game)?;
    fs::write(env.join("version"), &game.main_jar_sha256)?;
    profile.publish_environment(&env)
}

pub(super) fn copy_profile(profile: &Profile, inputs: &[String]) -> Result<()> {
    let source = if inputs[0] == "default" {
        profile.storage().to_owned()
    } else {
        profile.sibling(&inputs[0])?
    };
    let include = |part: &str| inputs[1..].iter().any(|s| s == part);
    profile.copy_data(&source, include("settings"), include("saves"))?;
    if include("environment") {
        let game = discover_game()?;
        let dir = load(&source, &game)?.context("missing installation")?;
        publish(profile, &dir, &game)?;
    }
    Ok(())
}

pub(super) fn reset(profile: &Profile) -> Result<()> {
    let env = profile.base().join("environment");
    if env.try_exists()? {
        let tmp = tempfile::tempdir_in(profile.base())?;
        fs::rename(
            require_real_dir(&env, "environment")?,
            tmp.path().join("old"),
        )?;
    }
    Ok(())
}

pub(super) fn install(profile: &Profile, path: &Path) -> Result<()> {
    let game = discover_game()?;
    let path = require_regular_file(path, "installer")?;
    let src = path.parent().context("missing package")?;
    let script = path
        .file_name()
        .and_then(|s| s.to_str())
        .context("invalid filename")?;
    ensure!(
        matches!(
            path.extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("sh" | "command" | "bat" | "cmd")
        ),
        "unsupported installer"
    );
    let workspace = sandbox::Workspace::new()?;
    let root = &workspace.opts.root;
    ensure!(
        !root.starts_with(src)
            && !profile.storage().starts_with(src)
            && !src.starts_with(profile.storage())
            && !game.root.starts_with(src),
        "choose a dedicated package"
    );
    let package = root.join("readonly/package");
    let mut budget = ModBudget::default();
    budget.check_space(root)?;
    snapshot(src, &package, 0, &mut budget)?;
    check_batch(&package)?;
    let dest = root.join("allowed/game");
    if let Some(prev) = load(profile.base(), &game)? {
        snapshot(
            &require_real_dir(&prev, "installation")?,
            &dest,
            0,
            &mut budget,
        )?;
    } else {
        fs::create_dir(&dest)?;
    }
    sandbox::scan::install(&workspace, script.to_owned())?;
    publish(profile, &dest, &game)
}

// Link untouched asset directories only after the worker exits and its output is scanned.
fn assets(src: &Path, dest: &Path, lua: bool) -> Result<()> {
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let out = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            let dir = require_real_dir(&path, "game assets")?;
            // B42 canonicalizes Lua paths, then looks them up relative to the working directory.
            let copy = lua || path.ends_with("media/lua");
            if copy || path.ends_with("media") || out.try_exists()? {
                fs::create_dir_all(&out)?;
                assets(&dir, &out, copy)?;
            } else {
                #[cfg(unix)]
                std::os::unix::fs::symlink(dir, out)?;
                #[cfg(windows)]
                std::os::windows::fs::symlink_dir(dir, out)?;
            }
        } else {
            let mut file = open_regular(&path)?;
            std::io::copy(&mut file, &mut fs::File::create_new(out)?)?;
        }
    }
    Ok(())
}

pub(super) fn activate(
    profile: &Profile,
    game: &mut GameInstall,
    staging: &Path,
    argv: &mut Vec<String>,
    mods: &mut Vec<String>,
) -> Result<()> {
    if let Some(dir) = load(profile.base(), game)? {
        let dest = staging.join("game");
        argv.extend(stage(&dir, &dest, game)?);
        let scripts = dest.join("mods");
        if scripts.try_exists()? {
            let batch = staging.join("script-mods");
            fs::rename(scripts, &batch)?;
            let mut paths = fs::read_dir(batch)?
                .map(|e| sandbox::utf8(&e?.path()))
                .collect::<Result<Vec<_>>>()?;
            paths.sort();
            mods.extend(paths);
        }
        assets(&game.working_dir, &dest, false)?;
        let lua = dest.join("media/lua");
        if lua.try_exists()? {
            ensure!(
                require_real_dir(&lua, "Lua assets")? == lua,
                "Lua real path outside game directory"
            );
        }
        game.working_dir = dest;
    }
    Ok(())
}
