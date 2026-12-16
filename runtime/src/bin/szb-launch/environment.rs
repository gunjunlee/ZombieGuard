//! Compose a private game from a frozen installation and ordered changes. The JVM, agent and native search path stay fixed.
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

use std::collections::{BTreeMap, BTreeSet};
use std::path::Component;

// The private base contains game data, not crash logs, Workshop, launchers or the JVM.
fn base_entry(name: &str) -> bool {
    matches!(
        name,
        "media"
            | "win64"
            | "linux64"
            | "natives"
            | "projectzomboid.jar"
            | "stdlib.lua"
            | "stdlib.lbc"
            | "steam_appid.txt"
            | "terms and conditions.txt"
            | "license"
    ) || name.ends_with(".dylib")
        || name.ends_with(".dll")
        || name.ends_with(".so")
        || name.contains(".so.")
        || (name.starts_with("projectzomboid") && name.ends_with(".json"))
}

fn version(root: &Path, game: &GameInstall) -> Result<()> {
    let mut hash = String::new();
    open_regular(&root.join("version"))?
        .take(65)
        .read_to_string(&mut hash)?;
    ensure!(
        hash == game.main_jar_sha256,
        "profile game version changed, reset installation"
    );
    Ok(())
}

// Installation is off the game path until the last rename. No writable copy uses hard links.
fn freeze(profile: &Profile, game: &GameInstall, source: Option<&Path>) -> Result<PathBuf> {
    let live = profile.base().join("instance");
    let offline = sandbox::appcontainer_mode();
    let stamp = format!(
        "lpac1-{}-{}",
        game.main_jar_sha256,
        game.steam_build_id.as_deref().unwrap_or("")
    );
    let exists = live.try_exists()?;
    if exists {
        require_real_dir(&live, "private game")?;
    }
    let marker = live.join("cache-version");
    let refresh = offline
        && exists
        && (!marker.try_exists()?
            || fs::read_to_string(require_regular_file(&marker, "cache version")?)? != stamp);
    if !exists || refresh {
        let mut prepared = 0;
        if offline {
            eprintln!("ZG_CACHE 0");
        }
        let tmp = tempfile::tempdir_in(profile.base())?;
        let dir = tmp.path().join("game");
        sandbox::private_game_dir(&dir, profile.base(), false)?;
        let reuse = refresh && marker.try_exists()?;
        if reuse {
            for name in ["game", "jre64"] {
                require_real_dir(&live.join(name), "cached game")?;
            }
        }
        if offline {
            let jre = tmp.path().join("jre64");
            sandbox::private_game_dir(&jre, profile.base(), false)?;
            let source = require_real_dir(&game.root.join("jre64"), "bundled runtime")?;
            for item in fs::read_dir(source)? {
                let item = item?;
                let old = live.join("jre64").join(item.file_name());
                refresh_assets(
                    &item.path(),
                    reuse.then_some(old.as_path()),
                    &jre.join(item.file_name()),
                    0,
                    &mut prepared,
                )?;
            }
            fs::write(tmp.path().join("cache-version"), &stamp)?;
        }
        let root = source.unwrap_or(&game.working_dir);
        ensure!(!dir.starts_with(root), "invalid game root");
        for item in fs::read_dir(root)? {
            let item = item?;
            if base_entry(&item.file_name().to_string_lossy().to_ascii_lowercase()) {
                let dest = dir.join(item.file_name());
                let previous = live.join("game").join(item.file_name());
                refresh_assets(
                    &item.path(),
                    reuse.then_some(previous.as_path()),
                    &dest,
                    0,
                    &mut prepared,
                )?;
            }
        }
        ensure!(
            sha256_file(&dir.join("projectzomboid.jar"))? == game.main_jar_sha256,
            "game changed during copy"
        );
        fs::write(tmp.path().join("version"), &game.main_jar_sha256)?;
        if refresh {
            let old = tempfile::tempdir_in(profile.base())?;
            let previous = old.path().join("previous");
            fs::rename(&live, &previous)?;
            if let Err(err) = fs::rename(tmp.path(), &live) {
                let retained = old.keep();
                fs::rename(retained.join("previous"), &live)?;
                return Err(err.into());
            }
        } else {
            fs::rename(tmp.path(), &live)?;
        }
        if offline {
            eprintln!("ZG_CACHE done");
        }
    }
    require_real_dir(&live, "private game")?;
    version(&live, game)?;
    let dir = require_real_dir(&live.join("game"), "private assets")?;
    ensure!(
        sha256_file(&require_regular_file(
            &dir.join("projectzomboid.jar"),
            "private JAR"
        )?)? == game.main_jar_sha256,
        "private game damaged"
    );
    Ok(dir)
}

// The trusted launcher always starts the Steam JVM. This cache is for
// the sandbox only. The profile lock serializes cache updates and game use.
fn cached_java(base: &Path, game: &GameInstall) -> Result<PathBuf> {
    let java = require_regular_file(
        &base
            .parent()
            .context("instance")?
            .join("jre64/bin/java.exe"),
        "private Java",
    )?;
    ensure!(
        sha256_file(&java)? == sha256_file(&game.java)?,
        "bundled Java changed"
    );
    Ok(java)
}
pub(super) fn offline_default(
    profile: &Profile,
    game: &mut GameInstall,
    access: &mut Vec<PathBuf>,
) -> Result<()> {
    let dir = freeze(profile, game, None)?;
    game.java = cached_java(&dir, game)?;
    game.main_jar = dir.join("projectzomboid.jar");
    game.native_dir = dir.clone();
    game.working_dir = dir.clone();
    *access = vec![dir.clone(), dir.parent().unwrap().join("jre64")];
    Ok(())
}

fn refresh_assets(
    src: &Path,
    old: Option<&Path>,
    dest: &Path,
    depth: u8,
    prepared: &mut u64,
) -> Result<()> {
    ensure!(depth < 64, "game directory too deep");
    if src.is_dir() {
        require_real_dir(src, "game directory")?;
        if let Some(dir) = old
            && dir.try_exists()?
            && dir.is_dir()
        {
            require_real_dir(dir, "old game directory")?;
        }
        fs::create_dir(dest)?;
        for item in fs::read_dir(src)? {
            let item = item?;
            let previous = old.map(|p| p.join(item.file_name()));
            refresh_assets(
                &item.path(),
                previous.as_deref(),
                &dest.join(item.file_name()),
                depth + 1,
                prepared,
            )?;
        }
        return Ok(());
    }
    if let Some(prev) = old
        && prev.is_file()
        && identical(src, prev)?
    {
        fs::hard_link(prev, dest)?;
    } else if sandbox::appcontainer_mode() || old.is_some() {
        copy_file(src, dest)?;
    } else {
        open_regular(src)?;
        fs::copy(src, dest)?;
    }
    *prepared += 1;
    if sandbox::appcontainer_mode() && prepared.is_multiple_of(500) {
        eprintln!("ZG_CACHE {prepared}");
    }
    Ok(())
}

fn copy_assets(src: &Path, dest: &Path, depth: u8) -> Result<()> {
    refresh_assets(src, None, dest, depth, &mut 0)
}

type Files = BTreeMap<PathBuf, PathBuf>;
fn files(dir: &Path, untrusted: bool) -> Result<Files> {
    require_real_dir(dir, "installation")?;
    let mut budget = ModBudget::default();
    let mut stack = vec![dir.to_owned()];
    let mut map = Files::new();
    while let Some(path) = stack.pop() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let path = entry.path();
            let key = path.strip_prefix(dir)?;
            ensure!(key.components().count() < 48, "installer output too deep");
            if entry.file_type()?.is_dir() {
                budget.entry(0)?;
                stack.push(require_real_dir(&path, "installation directory")?);
            } else {
                let file = open_regular(&path)?;
                if untrusted {
                    play::check_links(&file)?;
                }
                budget.entry(file.metadata()?.len())?;
                map.insert(key.to_owned(), path);
            }
        }
    }
    Ok(map)
}

fn change_allowed(path: &Path) -> Result<()> {
    ensure!(
        path.components().all(|c| matches!(c, Component::Normal(_))),
        "invalid installation path"
    );
    let key = sandbox::utf8(path)?.replace('\\', "/").to_ascii_lowercase();
    ensure!(
        !key.split('/')
            .any(|part| part.is_empty() || part.ends_with(['.', ' ']) || part.contains(':')),
        "ambiguous path"
    );
    if path.starts_with("mods") {
        return Ok(());
    }
    ensure!(
        !key.starts_with("win64/")
            && !key.starts_with("linux64/")
            && !key.starts_with("natives/")
            && !key.contains(".so.")
            && ![
                ".dll", ".so", ".dylib", ".exe", ".jar", ".class", ".com", ".sys", ".jnilib"
            ]
            .iter()
            .any(|ext| key.ends_with(ext)),
        "unsupported executable"
    );
    Ok(())
}

fn steps(env: &Path) -> Result<Vec<PathBuf>> {
    let dir = env.join("steps");
    if !dir.try_exists()? {
        return Ok(Vec::new());
    }
    let count = fs::read_dir(require_real_dir(&dir, "installation history")?)?.count();
    ensure!(count <= 1000, "too many installations");
    (0..count)
        .map(|i| require_real_dir(&dir.join(format!("{i:04}")), "installation step"))
        .collect()
}

fn changes(env: &Path) -> Result<(Files, BTreeSet<PathBuf>)> {
    let mut writes = Files::new();
    let mut deleted = BTreeSet::new();
    // Keep pre-layer installations as the first, immutable layer.
    if env.join("game").try_exists()? {
        writes = files(&env.join("game"), true)?;
    }
    for step in steps(env)? {
        let removed: Vec<PathBuf> =
            serde_json::from_reader(open_regular(&step.join("removed.json"))?.take(16 << 20))?;
        for key in removed {
            change_allowed(&key)?;
            writes.remove(&key);
            deleted.insert(key);
        }
        for (key, path) in files(&step.join("files"), true)? {
            deleted.remove(&key);
            writes.insert(key, path);
        }
    }
    Ok((writes, deleted))
}

// Build and scan the effective changes separately. Game assets never enter the mod scanner.
fn compose(env: &Path, dest: &Path, game: &GameInstall) -> Result<BTreeSet<PathBuf>> {
    fs::create_dir(dest)?;
    if !env.try_exists()? {
        return Ok(BTreeSet::new());
    }
    require_real_dir(env, "installation")?;
    version(env, game)?;
    let (writes, deleted) = changes(env)?;
    for (key, path) in &writes {
        change_allowed(key)?;
        let target = dest.join(key);
        fs::create_dir_all(target.parent().unwrap())?;
        copy_file(path, &target)?;
    }
    // Each layer owns only its new JVM properties. Removing an earlier layer
    // must not keep its properties via a later append.
    for step in steps(env)? {
        let args = options(&step)?;
        if !args.is_empty() {
            use std::io::Write;
            let mut out = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dest.join("zombieguard.args"))?;
            for arg in args {
                writeln!(out, "{arg}")?;
            }
        }
    }
    if !writes.is_empty() || dest.join("zombieguard.args").try_exists()? {
        check_batch(dest)?;
    }
    options(dest)?;
    let mods = dest.join("mods");
    if mods.try_exists()? {
        let mut ids = BTreeSet::new();
        for entry in fs::read_dir(mods)? {
            let item = entry?;
            ensure!(
                item.file_type()?.is_dir()
                    && ids.insert(catalog::mod_id(&item.path())?.to_ascii_lowercase()),
                "invalid script mod"
            );
        }
    }
    Ok(deleted)
}

fn copy_file(src: &Path, dest: &Path) -> Result<()> {
    let mut input = open_regular(src)?;
    let size = input.metadata()?.len();
    let mut output = fs::File::create_new(dest)?;
    ensure!(
        std::io::copy(&mut input.by_ref().take(size + 1), &mut output)? == size,
        "installer file changed"
    );
    Ok(())
}

fn materialize(base: &Path, dest: &Path, deleted: &BTreeSet<PathBuf>) -> Result<()> {
    // Links exist only between this profile's immutable base and its read-only session.
    for (key, path) in files(base, false)? {
        let target = dest.join(&key);
        if !deleted.contains(&key) && !target.try_exists()? {
            fs::create_dir_all(target.parent().unwrap())?;
            fs::hard_link(path, target)?;
        }
    }
    for dir in ["media", "win64", "linux64", "natives"] {
        if base.join(dir).is_dir() {
            fs::create_dir_all(dest.join(dir))?;
        }
    }
    Ok(())
}

fn pending(profile: &Profile, src: &Path, game: &GameInstall) -> Result<tempfile::TempDir> {
    let tmp = tempfile::tempdir_in(profile.base())?;
    let env = tmp.path().join("environment");
    if src.try_exists()? {
        version(&require_real_dir(src, "installation")?, game)?;
        snapshot(src, &env, 0, &mut ModBudget::default())?;
    } else {
        fs::create_dir(&env)?;
        fs::write(env.join("version"), &game.main_jar_sha256)?;
    }
    fs::create_dir_all(env.join("steps"))?;
    Ok(tmp)
}

fn commit(profile: &Profile, tmp: &tempfile::TempDir, game: &GameInstall) -> Result<()> {
    let env = tmp.path().join("environment");
    compose(&env, &tmp.path().join("check"), game)?;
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
        let src = source.join("environment");
        ensure!(
            src.try_exists()? || source.join("instance").try_exists()?,
            "missing source installation"
        );
        let tmp = pending(profile, &src, &game)?;
        let base = source.join("instance");
        if base.try_exists()? {
            version(&require_real_dir(&base, "source instance")?, &game)?;
            freeze(
                profile,
                &game,
                Some(&require_real_dir(&base.join("game"), "source assets")?),
            )?;
        } else {
            freeze(profile, &game, None)?;
        }
        commit(profile, &tmp, &game)?;
    }
    Ok(())
}

pub(super) fn reset(profile: &Profile) -> Result<()> {
    let tmp = tempfile::tempdir_in(profile.base())?;
    for name in ["environment", "instance"] {
        let dir = profile.base().join(name);
        if dir.try_exists()? {
            fs::rename(
                require_real_dir(&dir, "installation")?,
                tmp.path().join(name),
            )?;
        }
    }
    Ok(())
}

pub(super) fn remove(profile: &Profile, index: usize) -> Result<()> {
    let game = discover_game()?;
    let tmp = pending(profile, &profile.base().join("environment"), &game)?;
    let dirs = steps(&tmp.path().join("environment"))?;
    ensure!(index < dirs.len(), "unknown installation");
    fs::remove_dir_all(&dirs[index])?;
    for i in index + 1..dirs.len() {
        fs::rename(&dirs[i], &dirs[i - 1])?;
    }
    commit(profile, &tmp, &game)
}

fn identical(a: &Path, b: &Path) -> Result<bool> {
    let (mut left, mut right) = (open_regular(a)?, open_regular(b)?);
    let mut remaining = left.metadata()?.len();
    if remaining != right.metadata()?.len() {
        return Ok(false);
    }
    let mut x = [0; 65536];
    let mut y = [0; 65536];
    while remaining > 0 {
        let n = remaining.min(x.len() as u64) as usize;
        left.read_exact(&mut x[..n])?;
        right.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(true)
}

pub(super) fn install(profile: &Profile, path: &Path, shell: bool) -> Result<()> {
    let game = discover_game()?;
    let path = require_regular_file(path, "installer")?;
    let src = path.parent().context("missing package")?;
    let script = path
        .file_name()
        .and_then(|s| s.to_str())
        .context("invalid filename")?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let unix = matches!(ext.as_str(), "sh" | "command");
    let batch = matches!(ext.as_str(), "bat" | "cmd");
    ensure!(
        ((shell && script.ends_with(".zg")) || ((unix || batch) && (!shell || unix == cfg!(unix))))
            && !script.chars().any(char::is_control)
            && script.len() <= 255,
        "unsupported installer"
    );
    let mut workspace = sandbox::Workspace::new()?;
    let root = workspace.opts.root.clone();
    ensure!(
        !root.starts_with(src)
            && !profile.storage().starts_with(src)
            && !src.starts_with(profile.storage())
            && !game.root.starts_with(src)
            && !src.starts_with(&game.root),
        "choose a dedicated package"
    );
    let package = root.join("readonly/package");
    let mut budget = ModBudget::default();
    budget.check_space(&root)?;
    snapshot(src, &package, 0, &mut budget)?;
    check_batch(&package)?;
    let base = freeze(profile, &game, None)?;
    let tmp = pending(profile, &profile.base().join("environment"), &game)?;
    let env = tmp.path().join("environment");
    let mut before = tmp.path().join("before");
    let dest = root.join("allowed/game");
    let deleted = compose(&env, &before, &game)?;
    if shell {
        if deleted.is_empty() && fs::read_dir(&before)?.next().is_none() {
            // Copy the frozen base into the writable sandbox exactly once.
            before = base.clone();
        } else {
            materialize(&base, &before, &deleted)?;
        }
        copy_assets(&before, &dest, 0)?;
        sandbox::scan::shell(&mut workspace, script.to_owned())?;
    } else {
        snapshot(&before, &dest, 0, &mut budget)?;
        sandbox::scan::install(&workspace, script.to_owned())?;
    }
    let mut previous = files(&before, false)?;
    let mut current = files(&dest, true)?;
    // MXC can deny CMD deletion. Exclude only known data files from the
    // profile overlay, without issuing a host deletion for a supplied path.
    let manifest = Path::new("zombieguard.remove");
    if shell && let Some(path) = current.remove(manifest) {
        ensure!(
            !previous.contains_key(manifest),
            "reserved removal manifest"
        );
        let mut list = String::new();
        open_regular(&path)?.take(65537).read_to_string(&mut list)?;
        ensure!(list.len() <= 65536, "removal manifest too large");
        for line in list.lines() {
            let key = Path::new(line);
            change_allowed(key)?;
            ensure!(
                key != Path::new("zombieguard.args")
                    && previous.contains_key(key)
                    && current.remove(key).is_some(),
                "expected an existing game data file"
            );
        }
    }
    let count = steps(&env)?.len();
    let step = env.join(format!("steps/{count:04}"));
    let delta = step.join("files");
    fs::create_dir_all(&delta)?;
    let old_args = options(&before)?;
    let new_args = options(&dest)?;
    ensure!(
        new_args.starts_with(&old_args),
        "only append launch options"
    );
    previous.remove(Path::new("zombieguard.args"));
    let mut changed = new_args.len() != old_args.len();
    if changed {
        fs::write(
            step.join("zombieguard.args"),
            new_args[old_args.len()..].join("\n"),
        )?;
    }
    for (key, path) in current {
        if key == Path::new("zombieguard.args") {
            continue;
        }
        if let Some(old) = previous.remove(&key)
            && identical(&old, &path)?
        {
            continue;
        }
        change_allowed(&key)?;
        if !shell {
            ensure!(
                !base.join(&key).try_exists()?,
                "cannot replace game file in restricted mode"
            );
        }
        let target = delta.join(key);
        fs::create_dir_all(target.parent().unwrap())?;
        copy_file(&path, &target)?;
        changed = true;
    }
    for key in previous.keys() {
        change_allowed(key)?;
    }
    let removed: Vec<_> = previous.into_keys().collect();
    if !changed && removed.is_empty() {
        return Ok(());
    }
    fs::write(step.join("removed.json"), serde_json::to_vec(&removed)?)?;
    fs::write(step.join("name.txt"), script)?;
    fs::write(step.join("sha256"), sha256_file(&package.join(script))?)?;
    commit(profile, &tmp, &game)
}

// The session already stages mods and JVM properties separately. Only
// changes to the game itself need a new tree of links to the frozen base.
fn needs_overlay(session: &Path, deleted: &BTreeSet<PathBuf>) -> Result<bool> {
    if !deleted.is_empty() {
        return Ok(true);
    }
    for entry in fs::read_dir(session)? {
        let name = entry?.file_name();
        if name != "mods" && name != "zombieguard.args" {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(unix)]
fn validate_base(dir: &Path, depth: u8, budget: &mut ModBudget) -> Result<()> {
    ensure!(depth < 48, "game directory too deep");
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if depth == 0 {
            ensure!(
                base_entry(&entry.file_name().to_string_lossy().to_ascii_lowercase()),
                "unexpected cached game entry"
            );
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            budget.entry(0)?;
            validate_base(
                &require_real_dir(&entry.path(), "game directory")?,
                depth + 1,
                budget,
            )?;
        } else {
            ensure!(kind.is_file(), "invalid cached game file");
            budget.entry(entry.metadata()?.len())?;
        }
    }
    Ok(())
}

pub(super) fn activate(
    profile: &Profile,
    game: &mut GameInstall,
    argv: &mut Vec<String>,
    mods: &mut Vec<String>,
    access: &mut Vec<PathBuf>,
) -> Result<tempfile::TempDir> {
    let base = freeze(profile, game, None)?;
    let tmp = tempfile::tempdir_in(profile.base())?;
    let env = profile.base().join("environment");
    if sandbox::appcontainer_mode() {
        game.java = cached_java(&base, game)?;
    }
    let parent = tmp.path().join("session");
    sandbox::private_game_dir(&parent, profile.base(), false)?;
    let session = parent.join("game");
    let deleted = compose(&env, &session, game)?;
    argv.extend(options(&session)?);
    let scripts = session.join("mods");
    let dest = if needs_overlay(&session, &deleted)? {
        materialize(&base, &session, &deleted)?;
        session
    } else {
        #[cfg(unix)]
        validate_base(&base, 0, &mut ModBudget::default())?;
        base
    };
    if scripts.try_exists()? {
        let mut paths = fs::read_dir(&scripts)?
            .map(|e| sandbox::utf8(&e?.path()))
            .collect::<Result<Vec<_>>>()?;
        paths.sort();
        mods.extend(paths);
    }
    let runtime = game
        .java
        .parent()
        .and_then(Path::parent)
        .context("invalid runtime")?;
    access.clear();
    access.push(runtime.to_owned());
    access.push(dest.clone());
    game.native_dir = if game.native_dir == game.working_dir {
        dest.clone()
    } else {
        dest.join(game.native_dir.strip_prefix(&game.working_dir)?)
    };
    game.working_dir = dest.clone();
    game.main_jar = dest.join("projectzomboid.jar");
    Ok(tmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_game_changes_need_session_links() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let mut deleted = BTreeSet::new();
        assert!(!needs_overlay(dir, &deleted)?);
        fs::create_dir(dir.join("mods"))?;
        fs::write(dir.join("zombieguard.args"), "-Dzg.mod.test=true")?;
        assert!(!needs_overlay(dir, &deleted)?);
        deleted.insert(PathBuf::from("media/old"));
        assert!(needs_overlay(dir, &deleted)?);
        fs::create_dir(dir.join("media"))?;
        assert!(needs_overlay(dir, &BTreeSet::new())?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn reused_base_rejects_links_and_injected_mods() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path();
        fs::create_dir(base.join("media"))?;
        fs::write(base.join("media/map"), "map")?;
        validate_base(base, 0, &mut ModBudget::default())?;
        std::os::unix::fs::symlink("../other", base.join("media/link"))?;
        assert!(validate_base(base, 0, &mut ModBudget::default()).is_err());
        fs::remove_file(base.join("media/link"))?;
        fs::create_dir(base.join("mods"))?;
        assert!(validate_base(base, 0, &mut ModBudget::default()).is_err());
        Ok(())
    }

    #[test]
    fn refresh_reuses_only_unchanged_private_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let src = tmp.path().join("steam");
        let old = tmp.path().join("old");
        let fresh = tmp.path().join("fresh");
        fs::create_dir(&src)?;
        for name in ["same", "changed", "removed"] {
            fs::write(src.join(name), b"old")?;
        }
        let mut count = 0;
        refresh_assets(&src, None, &old, 0, &mut count)?;
        assert_eq!(count, 3);
        fs::remove_file(src.join("removed"))?;
        fs::write(src.join("changed"), b"new")?;
        count = 0;
        refresh_assets(&src, Some(&old), &fresh, 0, &mut count)?;
        assert_eq!(count, 2);
        assert!(!fresh.join("removed").exists());
        assert_eq!(fs::read(fresh.join("changed"))?, b"new");
        assert_eq!(fs::read(old.join("changed"))?, b"old");
        fs::write(old.join("same"), b"linked")?;
        assert_eq!(fs::read(fresh.join("same"))?, b"linked");
        assert_eq!(fs::read(src.join("same"))?, b"old");
        Ok(())
    }
}
