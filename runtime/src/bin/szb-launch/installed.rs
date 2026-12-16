//! A named profile owns one scanned set. Only the launcher reads its source paths.
use super::*;
use std::io::{Read, Write};

const MAX_INDEX: u64 = 1 << 20;
const INDEX: &str = "installed.txt";

struct Installed {
    dir: PathBuf,
    sources: Vec<String>,
}

impl Installed {
    fn read(base: &Path) -> Result<Self> {
        let mut index = String::new();
        open_regular(&base.join(INDEX))?
            .take(MAX_INDEX + 1)
            .read_to_string(&mut index)?;
        ensure!(index.len() as u64 <= MAX_INDEX, "oversized mod index");
        let mut lines = index.lines();
        let name = lines.next().context("empty mod index")?;
        ensure!(
            name.strip_prefix("mods-").is_some_and(
                |token| token.len() == 16 && token.bytes().all(|b| b.is_ascii_alphanumeric())
            ),
            "invalid installed mod set"
        );
        let dir = require_real_dir(&base.join(name), "installed mod set")?;
        let sources = lines.map(str::to_owned).collect();
        Ok(Self { dir, sources })
    }

    fn path(&self, source: &str) -> Result<String> {
        let leaf = Path::new(source)
            .file_name()
            .context("missing mod folder name")?;
        sandbox::utf8(&self.dir.join(leaf))
    }
}

pub(super) fn paths(profile: &Profile) -> Result<Vec<String>> {
    let installed = Installed::read(profile.base())?;
    installed
        .sources
        .iter()
        .map(|s| installed.path(s))
        .collect()
}

// Hold play.lock across the copy, inspection and atomic index replacement.
// Retain the installed version of an unchanged selection even after a Steam update.
pub(super) fn install(
    profile: &Profile,
    selected: &[String],
    copy_from: Option<&str>,
) -> Result<()> {
    let base = profile.base();
    let index = base.join(INDEX);
    let old = if index.try_exists()? {
        Some(Installed::read(base)?)
    } else {
        None
    };
    let copy = copy_from
        .map(|id| Installed::read(&profile.sibling(id)?))
        .transpose()?;
    let sources = copy.as_ref().map_or(selected, |set| set.sources.as_slice());
    let previous = copy.as_ref().or(old.as_ref());
    let mut inputs = Vec::new();
    for source in sources {
        ensure!(
            Path::new(source).is_absolute() && !source.chars().any(char::is_control),
            "invalid mod source"
        );
        if let Some(set) = previous.filter(|set| set.sources.contains(source)) {
            inputs.push(set.path(source)?);
        } else {
            let dir = require_real_dir(Path::new(source), "mod directory")?;
            ensure!(
                !dir.starts_with(profile.storage()) && !profile.storage().starts_with(&dir),
                "invalid mod root"
            );
            inputs.push(source.clone());
        }
    }
    let set = tempfile::Builder::new()
        .prefix("mods-")
        .rand_bytes(16)
        .tempdir_in(base)?;
    stage_mods(set.path(), &inputs, &mut ModBudget::default())?;
    let mut pending = tempfile::NamedTempFile::new_in(base)?;
    writeln!(
        pending,
        "{}",
        set.path().file_name().unwrap().to_string_lossy()
    )?;
    for source in sources {
        writeln!(pending, "{source}")?;
    }
    ensure!(
        pending.as_file().metadata()?.len() <= MAX_INDEX,
        "oversized mod index"
    );
    pending.as_file().sync_all()?;
    pending.persist(index)?;
    let _ = set.keep();
    if let Some(old) = old
        && let Err(err) = fs::remove_dir_all(old.dir)
    {
        eprintln!("Could not remove previous mod set: {err}");
    }
    Ok(())
}
