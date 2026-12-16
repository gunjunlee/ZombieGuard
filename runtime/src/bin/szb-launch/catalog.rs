//! Advertise B42 mods to the game's own selector. A request can only reference
//! slots in this launch's inventory, never a path supplied by the game.
use super::*;
use std::collections::HashSet;
use std::io::Read;

const MAX_MODS: usize = 2048;
type Budget = (usize, u64);

struct Entry {
    id: String,
    source: PathBuf,
    preview: PathBuf,
    loaded: bool,
}

type Scan = fn(&Path, Option<&sandbox::Workspace>) -> Result<()>;

pub(super) struct Catalog {
    scan: Scan,
    entries: Vec<Entry>,
    batch: usize,
    pub(super) budget: ModBudget,
}

fn dirs(root: &Path) -> Result<Vec<PathBuf>> {
    let root = require_real_dir(root, "mod collection")?;
    let mut paths = Vec::new();
    for item in fs::read_dir(&root)?.take(MAX_MODS + 1) {
        let path = item?.path();
        if let Ok(dir) = require_real_dir(&path, "mod folder")
            && dir.parent() == Some(&root)
        {
            paths.push(dir);
        }
    }
    paths.sort();
    Ok(paths)
}

fn versions(root: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = dirs(root)?;
    paths.retain(|dir| {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        let mut parts = name.split('.');
        name == "common"
            || (parts.next() == Some("42")
                && parts.all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())))
    });
    ensure!(paths.len() <= 64, "too many mod versions");
    Ok(paths)
}

fn manifest(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_regular(path)?.take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 65536, "mod metadata is too large");
    Ok(bytes)
}

// LoadGameScreen asks MapGroups for these before it asks to activate the save's mods.
fn map_files(version: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let media = version.join("media");
    if !media.try_exists()? {
        return Ok(files);
    }
    let maps = require_real_dir(&media, "mod media")?.join("maps");
    if maps.try_exists()? {
        for dir in dirs(&maps)? {
            if dir.join("map.info").try_exists()? {
                files.push(
                    Path::new("media/maps")
                        .join(dir.file_name().unwrap())
                        .join("map.info"),
                );
            }
        }
    }
    Ok(files)
}

pub(super) fn mod_id(dir: &Path) -> Result<String> {
    let mut id = None;
    let mut files: Vec<_> = versions(dir)?
        .iter()
        .map(|d| d.join("mod.info"))
        .filter(|p| p.exists())
        .collect();
    if files.is_empty() {
        files.push(dir.join("mod.info"));
    }
    for file in files {
        let text = String::from_utf8(manifest(&file)?)?;
        let mut declared = text
            .trim_start_matches('\u{feff}')
            .lines()
            .filter_map(|s| s.trim().strip_prefix("id="));
        if let Some(value) = declared.next() {
            let value = value.trim();
            ensure!(
                declared.next().is_none() && id.as_deref().is_none_or(|old| old == value),
                "conflicting mod IDs"
            );
            id = Some(value.to_owned());
        }
    }
    let id = id.context("missing mod ID")?;
    ensure!(
        !id.is_empty()
            && id.len() <= 128
            && !id.contains([',', '{', '}', '=', '/', '\\', '"', '#', ';'])
            && !id.chars().any(char::is_control)
            && !id.eq_ignore_ascii_case("ZombieBuddy"),
        "invalid mod ID"
    );
    Ok(id)
}

// Keep local development trees (including .git, build and signing files) out of the JVM.
fn preview(source: &Path, dest: &Path, budget: &mut Budget) -> Result<String> {
    fs::create_dir(dest)?;
    for dir in versions(source)? {
        let out = dest.join(dir.file_name().unwrap());
        fs::create_dir(&out)?;
        budget.0 = budget.0.checked_sub(1).context("catalog full")?;
        for path in map_files(&dir)? {
            let data = manifest(&dir.join(&path))?;
            budget.0 = budget.0.checked_sub(4).context("catalog full")?;
            budget.1 = budget
                .1
                .checked_sub(data.len() as u64)
                .context("catalog full")?;
            let file = out.join(path);
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(file, data)?;
        }
        let path = dir.join("mod.info");
        if !path.try_exists()? {
            continue;
        }
        let text = String::from_utf8(manifest(&path)?)?;
        budget.0 = budget.0.checked_sub(1).context("catalog full")?;
        budget.1 = budget
            .1
            .checked_sub(text.len() as u64)
            .context("catalog full")?;
        fs::write(out.join("mod.info"), &text)?;
        for name in text.lines().filter_map(|s| {
            s.strip_prefix("icon=")
                .or_else(|| s.strip_prefix("poster="))
        }) {
            let name = name.trim();
            if !name.ends_with(".png") || name.contains(['/', '\\', ':']) || out.join(name).exists()
            {
                continue;
            }
            let Ok(icon) = open_regular(&dir.join(name)) else {
                continue;
            };
            let size = icon.metadata()?.len();
            if size > 2 * 1024 * 1024 || size > budget.1 || budget.0 == 0 {
                continue;
            }
            budget.0 -= 1;
            budget.1 -= size;
            std::io::copy(
                &mut icon.take(size),
                &mut fs::File::create_new(out.join(name))?,
            )?;
        }
    }
    mod_id(dest)
}

impl Catalog {
    pub(super) fn new(scan: Scan) -> Self {
        Self {
            scan,
            entries: Vec::new(),
            batch: 0,
            budget: ModBudget::default(),
        }
    }

    pub(super) fn discover(
        &mut self,
        user: &Path,
        library: &Path,
        mods: &Path,
        active: &[String],
    ) -> Result<()> {
        // PZ's default modFoldersOrder is workshop,steam,mods.
        let local = require_real_dir(&user.join("Zomboid"), "Zomboid").ok();
        let mut roots = Vec::new();
        if let Some(z) = &local {
            for item in dirs(&z.join("Workshop")).unwrap_or_default() {
                if let Ok(contents) = require_real_dir(&item.join("Contents"), "Workshop contents")
                {
                    roots.push(contents.join("mods"));
                }
            }
        }
        let subscriptions = ["workshop", "content", "108600"]
            .iter()
            .try_fold(library.to_path_buf(), |parent, name| {
                require_real_dir(&parent.join(name), "Steam Workshop")
            });
        if let Ok(steam) = subscriptions {
            for item in dirs(&steam)? {
                let id = item
                    .file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u64>().ok());
                if matches!(id, Some(n) if n!=0 && n!=UPSTREAM_WORKSHOP_ID) {
                    roots.push(item.join("mods"));
                }
            }
        }
        if let Some(z) = local {
            roots.push(z.join("mods"));
        }
        let mut seen: HashSet<_> = active.iter().map(|s| s.to_ascii_lowercase()).collect();
        let mut budget = (50000, 256u64 << 20);
        let previews = tempfile::tempdir_in(mods)?;
        for source in roots
            .iter()
            .filter_map(|root| dirs(root).ok())
            .flatten()
            .take(MAX_MODS)
        {
            if source.ends_with("ZombieBuddy") {
                continue;
            }
            let name = format!("zg-item-{}", self.entries.len());
            let dest = previews.path().join(&name);
            let preview_path = mods.join(name);
            ensure!(!preview_path.try_exists()?, "reserved mod folder name");
            let mut remaining = budget;
            match preview(&source, &dest, &mut remaining) {
                Ok(id) if seen.insert(id.to_ascii_lowercase()) => {
                    budget = remaining;
                    self.entries.push(Entry {
                        id,
                        source,
                        preview: preview_path,
                        loaded: false,
                    });
                }
                _ if dest.exists() => fs::remove_dir_all(&dest)?,
                _ => {}
            }
        }
        if !self.entries.is_empty() {
            (self.scan)(previews.path(), None)?;
            publish_batch(previews.path(), mods)?;
            let list = self
                .entries
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            fs::write(mods.parent().unwrap().join("catalog.txt"), list)?;
        }
        Ok(())
    }

    pub(super) fn loaded(&self, id: &str) -> bool {
        self.entries.iter().any(|e| e.loaded && e.id == id)
    }

    pub(super) fn restore(&self, ids: &mut Vec<String>, saved: &[String]) {
        for id in saved {
            if self.entries.iter().any(|e| e.id == *id) && !ids.contains(id) {
                ids.push(id.clone());
            }
        }
    }

    pub(super) fn service(&mut self, root: &Path) -> Result<()> {
        if self.batch >= self.entries.len() {
            return Ok(());
        }
        let trigger = root
            .join("allowed")
            .join(format!(".zg-request-{}", self.batch));
        match fs::symlink_metadata(&trigger) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            r => {
                r?;
            }
        }
        let mut flags = Vec::new();
        open_regular(&trigger)?
            .take(MAX_MODS as u64 + 1)
            .read_to_end(&mut flags)?;
        ensure!(
            flags.len() == self.entries.len() && flags.iter().all(|&f| f <= 1),
            "invalid mod request"
        );
        // In LPAC the first snapshot must inherit the scanner SID, never
        // the running game's SID. Only publish a separate copy after success.
        let scan = sandbox::appcontainer_mode()
            .then(sandbox::Workspace::new)
            .transpose()?;
        let scratch = match &scan {
            Some(ws) => tempfile::tempdir_in(ws.opts.root.join("readonly"))?,
            None => tempfile::tempdir_in(root.parent().unwrap())?,
        };
        self.budget.check_space(scratch.path())?;
        let before = (self.budget.entries, self.budget.payload);
        let mut pending = Vec::new();
        for (slot, entry) in self.entries.iter_mut().enumerate() {
            if flags[slot] != 1 || entry.loaded {
                continue;
            }
            let source = require_real_dir(&entry.source, "mod directory")?;
            ensure!(source == entry.source, "mod directory changed");
            let dest = scratch.path().join(slot.to_string());
            fs::create_dir(&dest)?;
            let dirs = versions(&source)?;
            ensure!(
                dirs.len() == versions(&entry.preview)?.len(),
                "mod versions changed"
            );
            for version in dirs {
                let name = version.file_name().unwrap();
                ensure!(entry.preview.join(name).is_dir(), "mod version changed");
                self.budget.entry(0)?;
                let dir = dest.join(name);
                snapshot(&version, &dir, 0, &mut self.budget)?;
                let preview = entry.preview.join(name);
                let mut files = map_files(&preview)?;
                ensure!(
                    files == map_files(&dir)?,
                    "map list changed since game start"
                );
                if preview.join("mod.info").try_exists()? || dir.join("mod.info").try_exists()? {
                    files.push("mod.info".into());
                }
                for file in files {
                    ensure!(
                        manifest(&dir.join(&file))? == manifest(&preview.join(file))?,
                        "mod changed since game start"
                    );
                }
            }
            ensure!(mod_id(&dest)? == entry.id, "mod ID changed");
            pending.push((entry, dest));
        }
        ensure!(!pending.is_empty(), "empty mod request");
        if scan.is_some() {
            // Keep the same limits as the scanner's own copy_input. snapshot
            // charges nested entries. Add the batch and slot roots.
            let entries = before.0 - self.budget.entries + 1 + pending.len();
            let bytes = self.budget.payload - before.1;
            ensure!(
                entries <= sandbox::scan::MAX_INPUT_ENTRIES
                    && bytes <= sandbox::scan::MAX_INPUT_BYTES,
                "scan input too large"
            );
        }
        (self.scan)(scratch.path(), scan.as_ref())?;
        for (entry, dest) in pending {
            fs::rename(&entry.preview, dest.with_extension("preview"))?;
            if sandbox::appcontainer_mode() {
                let tmp = tempfile::tempdir_in(root.join("readonly"))?;
                let staged = tmp.path().join("mod");
                snapshot(&dest, &staged, 0, &mut ModBudget::default())?;
                fs::rename(staged, &entry.preview)?;
            } else {
                fs::rename(dest, &entry.preview)?;
            }
            entry.loaded = true;
        }
        fs::write(
            root.join("readonly")
                .join(format!(".zg-ready-{}", self.batch)),
            [],
        )?;
        self.batch += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(root: &Path) -> Result<Catalog> {
        let mods = root.join("readonly/mods");
        fs::create_dir_all(&mods)?;
        fs::create_dir_all(root.join("allowed"))?;
        // These deterministic tests run on builders without an OS backend.
        let mut catalog = Catalog::new(|dir, _| {
            use secure_zombie_buddy::{policy::ScanPolicy, scanner::scan_paths};
            let policy = ScanPolicy::default();
            let report = scan_paths(&[dir.to_owned()], &policy, None)?;
            ensure!(!report.should_block(&policy), "rejected batch");
            Ok(())
        });
        catalog.discover(root, &root.join("steamapps"), &mods, &[])?;
        Ok(catalog)
    }

    fn create(root: &Path, relative: &str, id: &str) -> Result<PathBuf> {
        let dir = root.join(relative);
        fs::create_dir_all(dir.join("42.20/media"))?;
        fs::write(
            dir.join("42.20/mod.info"),
            format!("name=Example\nid={id}\n"),
        )?;
        fs::write(dir.join("42.20/media/demo.lua"), "return true")?;
        fs::write(dir.join("private.txt"), "local development only")?;
        Ok(dir)
    }

    #[test]
    fn order_versioned_entries_and_lazy_loading() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let staged = create(
            &root,
            "Zomboid/Workshop/One/Contents/mods/Staged",
            "Duplicate",
        )?;
        let steam = create(
            &root,
            "steamapps/workshop/content/108600/100/mods/Workshop",
            "Steam",
        )?;
        create(
            &root,
            "steamapps/workshop/content/108600/101/mods/Dupe",
            "Duplicate",
        )?;
        create(
            &root,
            "steamapps/workshop/content/108600/3619862853/mods/Original",
            "Other",
        )?;
        create(&root, "Zomboid/mods/Dupe", "Steam")?;
        create(&root, "Zomboid/mods/Fork", "ZombieBuddy")?;
        create(&root, "Zomboid/mods/Local", "Local")?;
        let mut catalog = fixture(&root)?;
        assert_eq!(catalog.entries.len(), 3);
        assert_eq!(catalog.entries[0].source, staged);
        assert_eq!(catalog.entries[1].source, steam);
        let mut ids = vec![];
        catalog.restore(&mut ids, &["Steam".into(), "gone".into(), "Steam".into()]);
        assert_eq!(ids, ["Steam"]);
        let file = "42.20/media/demo.lua";
        assert!(
            catalog
                .entries
                .iter()
                .all(|e| !e.preview.join(file).exists())
        );
        fs::write(root.join("allowed/.zg-request-0"), [0, 1, 0])?;
        catalog.service(&root)?;
        assert!(catalog.loaded("Steam"));
        assert!(!catalog.loaded("Duplicate"));
        assert!(root.join("readonly/.zg-ready-0").is_file());
        let ready = &catalog.entries[1].preview;
        assert!(!ready.join("private.txt").exists());
        fs::write(steam.join(file), "changed")?;
        assert_eq!(fs::read_to_string(ready.join(file))?, "return true");
        Ok(())
    }

    #[test]
    fn save_picker_sees_common_and_version_maps_before_activation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let source = create(&root, "Zomboid/mods/City", "City")?;
        let maps = ["common/media/maps/Old Town", "42.20/media/maps/New Town"];
        for path in maps {
            let dir = source.join(path);
            fs::create_dir_all(&dir)?;
            fs::write(dir.join("map.info"), "lots=Muldraugh, KY")?;
            fs::write(dir.join("objects.lua"), "return {}")?;
        }
        let mut catalog = fixture(&root)?;
        let preview = catalog.entries[0].preview.clone();
        for path in maps {
            let dir = preview.join(path);
            assert_eq!(
                fs::read_to_string(dir.join("map.info"))?,
                "lots=Muldraugh, KY"
            );
            assert!(!dir.join("objects.lua").exists());
        }
        fs::write(root.join("allowed/.zg-request-0"), [1])?;
        catalog.service(&root)?;
        assert!(preview.join(maps[0]).join("objects.lua").is_file());
        Ok(())
    }

    #[test]
    fn changed_map_manifest_blocks_publication() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let dir = create(&root, "Zomboid/mods/City", "City")?.join("common/media/maps/City");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("map.info"), "title=City")?;
        let mut catalog = fixture(&root)?;
        fs::write(root.join("allowed/.zg-request-0"), [1])?;
        fs::write(dir.join("map.info"), "title=Changed")?;
        assert!(catalog.service(&root).is_err());
        assert!(!root.join("readonly/.zg-ready-0").exists());
        Ok(())
    }

    #[test]
    fn refuses_bad_requests_changes_and_rejected_code_before_publication() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let src = create(&root, "Zomboid/mods/Sample", "Sample")?;
        let mut catalog = fixture(&root)?;
        let request = root.join("allowed/.zg-request-0");
        for invalid in [&[1, 1][..], &[2], &[0]] {
            fs::write(&request, invalid)?;
            assert!(catalog.service(&root).is_err());
        }
        fs::write(request, [1])?;
        fs::write(src.join("42.20/mod.info"), "id=Different")?;
        assert!(catalog.service(&root).is_err());
        fs::write(src.join("42.20/mod.info"), "name=Example\nid=Sample\n")?;
        fs::write(src.join("42.20/media/invalid.jar"), "broken")?;
        assert!(catalog.service(&root).is_err());
        assert!(!root.join("readonly/.zg-ready-0").exists());
        assert!(!catalog.entries[0].preview.join("42.20/media").exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn ignores_linked_sources_and_rejects_linked_requests() -> Result<()> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let outside = create(&root, "outside", "Outside")?;
        create(&root, "Zomboid/mods/Sample", "Sample")?;
        symlink(&outside, root.join("Zomboid/mods/Linked"))?;
        symlink(&outside, root.join("Zomboid/mods/Sample/42.20/icon.png"))?;
        let linked = create(&root, "Zomboid/mods/LinkedMedia", "LinkedMedia")?;
        fs::create_dir(linked.join("common"))?;
        symlink(&outside, linked.join("common/media"))?;
        let mut catalog = fixture(&root)?;
        assert_eq!(catalog.entries.len(), 1);
        let request = root.join("allowed/.zg-request-0");
        fs::write(root.join("flags"), [1])?;
        symlink(root.join("flags"), &request)?;
        assert!(catalog.service(&root).is_err());
        fs::remove_file(&request)?;
        fs::write(request, [1])?;
        assert!(catalog.service(&root).is_err());
        Ok(())
    }
}
