//! Read local JAR and ZIP metadata without loading code. All writes are made under the instance lock.
use crate::{Result, launch::Cancel, storage::Entry};
pub use lolymc_core::content::{Code, Inventory, Issue, Item, Kind, Metadata, Origin, Severity};
use lolymc_core::install::Checksum;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// A local or provider-managed file. The source path is never persisted in the instance.
#[derive(Debug, Clone)]
pub struct Input {
    pub path: PathBuf,
    pub name: Option<String>,
    pub kind: Option<Kind>,
    pub origin: Origin,
    pub checksum: Option<Checksum>,
    pub replace: Option<String>,
}
impl Input {
    pub fn local(path: PathBuf) -> Self {
        Self {
            path,
            name: None,
            kind: None,
            origin: Origin::Local,
            checksum: None,
            replace: None,
        }
    }
    pub fn remote(
        path: PathBuf,
        name: String,
        kind: Kind,
        origin: Origin,
        checksum: Checksum,
    ) -> Self {
        Self {
            path,
            name: Some(name),
            kind: Some(kind),
            origin,
            checksum: Some(checksum),
            replace: None,
        }
    }
    pub fn replacing(mut self, relative: String) -> Self {
        self.replace = Some(relative);
        self
    }
}

#[derive(Debug, Clone)]
pub struct Change {
    pub path: String,
    pub replaces: Option<String>,
    pub size: u64,
    pub sha256: String,
    pub origin: Origin,
    pub version: Option<String>,
    pub modified: bool,
}

mod archive;
pub(crate) use archive::has_shaders;
mod transaction;
use crate::{
    downloads::{is_link, local_path, matches_file, sha256},
    storage::{atomic_write, exclusive, instance_dir},
};
use lolymc_core::content::analyze;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Read,
};
pub use transaction::recover_locked;
use transaction::{Delta, FileInfo, Record, Registry};

const STATE: &str = ".lolymc-content/state.json";
const MAX_DOC: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_FILES: usize = 10_000;
const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;

fn read_doc<T: serde::de::DeserializeOwned>(dir: &Path, path: &str) -> Result<Option<T>> {
    let path = local_path(dir, path)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > MAX_DOC {
        return Err(tr!(content_corrupt_instance_file_metadata).into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_DOC + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_DOC {
        return Err(tr!(content_mod_journal_too_large).into());
    }
    Ok(Some(serde_json::from_slice(&bytes)?))
}
fn write_doc(dir: &Path, path: &str, value: &impl Serialize) -> Result<()> {
    let dest = local_path(dir, path)?;
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() as u64 > MAX_DOC {
        return Err(tr!(content_mod_journal_too_large).into());
    }
    fs::create_dir_all(dest.parent().ok_or(tr!(content_missing_journal_folder))?)?;
    atomic_write(&dest, &bytes)
}

fn lock(dir: &Path) -> Result<File> {
    fs::create_dir_all(dir)?;
    let guard = exclusive(&local_path(dir, ".lolymc.lock")?)
        .map_err(|e| tr!(content_instance_busy_close_the_game, [e]))?;
    crate::worlds::recover_locked(dir)?;
    recover_locked(dir)?;
    Ok(guard)
}

fn file_size(path: &Path) -> Result<u64> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || is_link(&meta) || meta.len() > MAX_FILE {
        return Err(tr!(content_choose_a_regular_file_up, path.display()).into());
    }
    Ok(meta.len())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Selection {
    Content { ambiguous: Vec<usize> },
    Modpack(PathBuf),
}

/// Read a dropped batch once, without extracting anything. A modpack goes
/// through its own review and must never be copied into resourcepacks.
pub fn classify(inputs: &mut [Input], cancel: &Cancel) -> Result<Selection> {
    if inputs.is_empty() || inputs.len() > MAX_FILES {
        return Err(tr!(content_choose_between_1_and_10).into());
    }
    let single = inputs.len() == 1;
    let mut ambiguous = Vec::new();
    for (i, input) in inputs.iter_mut().enumerate() {
        cancel.check()?;
        file_size(&input.path)?;
        if input.kind.is_none() {
            match archive::detect(&input.path, input.filename()?)? {
                archive::Detection::Content(Some(kind)) => input.kind = Some(kind),
                archive::Detection::Content(None) => ambiguous.push(i),
                archive::Detection::Modpack if single && input.replace.is_none() => {
                    cancel.check()?;
                    return Ok(Selection::Modpack(input.path.clone()));
                }
                archive::Detection::Modpack => {
                    return Err(tr!(content_open_modpacks_separately_from_mods).into());
                }
            }
        }
    }
    cancel.check()?;
    Ok(Selection::Content { ambiguous })
}

pub fn identify(inputs: &mut [Input], cancel: &Cancel) -> Result<Vec<usize>> {
    match classify(inputs, cancel)? {
        Selection::Content { ambiguous } => Ok(ambiguous),
        Selection::Modpack(_) => Err(tr!(content_open_the_zip_under_import).into()),
    }
}
impl Input {
    pub fn filename(&self) -> Result<&str> {
        self.name
            .as_deref()
            .or_else(|| self.path.file_name()?.to_str())
            .ok_or_else(|| tr!(content_invalid_file_name).into())
    }
}

pub fn scan(root: &Path, entry: &Entry, cancel: &Cancel) -> Result<Inventory> {
    cancel.check()?;
    let dir = instance_dir(root, entry)?;
    let _guard = lock(&dir)?;
    scan_locked(&dir, entry, cancel)
}

pub fn scan_locked(dir: &Path, entry: &Entry, cancel: &Cancel) -> Result<Inventory> {
    cancel.check()?;
    inspect_directory(dir, entry, &Registry::read(dir)?, cancel)
}

/// Read a foreign game folder without acquiring or creating LolyMC locks,
/// recovering transactions, or accepting provider records from that folder.
pub fn scan_external(dir: &Path, entry: &Entry, cancel: &Cancel) -> Result<Inventory> {
    cancel.check()?;
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir() || is_link(&meta) {
        return Err(tr!(content_choose_a_regular_game_folder).into());
    }
    inspect_directory(dir, entry, &Registry::default(), cancel)
}

fn inspect_directory(
    dir: &Path,
    entry: &Entry,
    state: &Registry,
    cancel: &Cancel,
) -> Result<Inventory> {
    let mut inventory = Inventory::default();
    for kind in Kind::ALL {
        let folder = local_path(dir, kind.folder())?;
        if !folder.try_exists()? {
            continue;
        }
        for child in fs::read_dir(folder)? {
            cancel.check()?;
            let child = child?;
            let path = format!("{}/{}", kind.folder(), child.file_name().to_string_lossy());
            let Some((_, name, enabled)) = Kind::parse(&path) else {
                continue;
            };
            if inventory.files.len() >= MAX_FILES {
                return Err(tr!(content_too_many_instance_files).into());
            }
            if child.file_name().to_str().is_none() || child.file_type()?.is_dir() {
                inventory.warnings.push(tr!(content_skipped, [path]));
                continue;
            }
            let source = local_path(dir, &path)?;
            let size = file_size(&source)?;
            let hash = sha256(&source, cancel)?.hex().to_owned();
            let saved = state.files.get(&path);
            let modified = saved.is_some_and(|s| s.sha256 != hash);
            let origin = saved.map(|s| s.origin.clone()).unwrap_or_default();
            let metadata = archive::inspect(
                &source,
                name,
                kind,
                entry.loader.as_ref().map(|l| l.kind),
                cancel,
            )
            .unwrap_or_else(|e| {
                let mut info = Metadata::named(name);
                info.warnings.push(e.to_string());
                info
            });
            cancel.check()?;
            inventory.files.push(Item {
                path,
                kind,
                enabled,
                origin,
                modified,
                sha256: hash,
                size,
                metadata,
            });
        }
    }
    inventory.files.sort_by(|a, b| a.path.cmp(&b.path));
    inventory.issues = analyze(entry, &inventory.files);
    inventory.can_undo = state
        .undo
        .as_ref()
        .is_some_and(|undo| undo.matches(&inventory.files));
    Ok(inventory)
}

/// Called only on a private, unpublished import. Never inherit registry data from a pack.
pub fn record_import(dir: &Path, origins: BTreeMap<String, Origin>, cancel: &Cancel) -> Result<()> {
    if origins.len() > MAX_FILES {
        return Err(tr!(content_too_many_instance_files).into());
    }
    if local_path(dir, ".lolymc-content")?.try_exists()? {
        return Err(tr!(content_file_tracking_folder_already_exists).into());
    }
    let mut state = Registry::default();
    for (path, origin) in origins {
        cancel.check()?;
        let Some((kind, name, _)) = Kind::parse(&path) else {
            return Err(tr!(content_unknown_import_path).into());
        };
        let source = local_path(dir, &path)?;
        file_size(&source)?;
        let version = archive::inspect(&source, name, kind, None, cancel)
            .ok()
            .and_then(|i| i.version);
        let rec = Record {
            origin,
            sha256: sha256(&source, cancel)?.hex().to_owned(),
            version,
        };
        state.files.insert(path, rec);
    }
    cancel.check()?;
    write_doc(dir, STATE, &state)
}

#[derive(Debug, Clone)]
pub enum Operation {
    Add(Vec<Input>),
    Toggle(String),
    Remove(String),
    Undo,
}

#[derive(Debug, Clone)]
struct Source {
    path: PathBuf,
    checksum: Option<Checksum>,
}

impl From<PathBuf> for Source {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            checksum: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Plan {
    root: PathBuf,
    entry: Entry,
    state: Registry,
    before: BTreeMap<String, String>,
    sources: BTreeMap<String, Source>,
    changes: Delta,
    pub issues: Vec<Issue>,
}

fn fingerprint(files: &[Item]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|i| (i.path.clone(), i.sha256.clone()))
        .collect()
}

impl Plan {
    pub fn target(&self) -> (&Path, &Entry) {
        (&self.root, &self.entry)
    }
    pub fn removed(&self) -> impl Iterator<Item = &str> {
        self.changes
            .old
            .keys()
            .filter(|k| !self.changes.new.contains_key(*k))
            .map(String::as_str)
    }
    /// Includes the previous bytes of in-place replacements.
    pub fn originals(&self) -> impl ExactSizeIterator<Item = Change> + '_ {
        self.changes.old.iter().map(|(path, item)| Change {
            path: path.clone(),
            replaces: None,
            size: item.size,
            sha256: item.sha256.clone(),
            origin: item.origin.clone(),
            version: item.version.clone(),
            modified: self
                .state
                .files
                .get(path)
                .is_some_and(|s| s.sha256 != item.sha256),
        })
    }
    pub fn additions(&self) -> impl ExactSizeIterator<Item = Change> + '_ {
        self.changes.new.iter().map(|(path, item)| Change {
            path: path.clone(),
            replaces: self
                .changes
                .renames
                .get(path)
                .cloned()
                .or_else(|| self.changes.old.contains_key(path).then(|| path.clone())),
            size: item.size,
            sha256: item.sha256.clone(),
            origin: item.origin.clone(),
            version: item.version.clone(),
            modified: item.baseline.is_some(),
        })
    }

    pub fn apply(&self, cancel: &Cancel) -> Result<()> {
        cancel.check()?;
        let dir = instance_dir(&self.root, &self.entry)?;
        let _guard = lock(&dir)?;
        let current = inspect_directory(&dir, &self.entry, &self.state, cancel)?;
        if self.before != fingerprint(&current.files) || self.state != Registry::read(&dir)? {
            return Err(tr!(content_instance_contents_changed_check_again).into());
        }
        transaction::commit(&dir, &self.state, &self.changes, &self.sources, cancel)
    }
}

pub fn prepare(root: &Path, entry: &Entry, op: Operation, cancel: &Cancel) -> Result<Plan> {
    prepare_checked(root, entry, op, cancel, |_| Ok(()))
}

/// Check a provider's view of installed files and prepare the local transaction
/// under one instance lock. The transaction verifies this state again on Apply.
pub(crate) fn prepare_checked(
    root: &Path,
    entry: &Entry,
    op: Operation,
    cancel: &Cancel,
    validate: impl FnOnce(&Inventory) -> Result<()>,
) -> Result<Plan> {
    cancel.check()?;
    let dir = instance_dir(root, entry)?;
    let _guard = lock(&dir)?;
    let state = Registry::read(&dir)?;
    let inventory = inspect_directory(&dir, entry, &state, cancel)?;
    validate(&inventory)?;
    let before = fingerprint(&inventory.files);
    let mut files = inventory.files;
    let mut sources = BTreeMap::new();
    let mut changes = Delta::default();
    let lookup = |path: &str| {
        files
            .iter()
            .find(|f| f.path == path)
            .ok_or(tr!(content_file_missing))
    };
    let adding = matches!(op, Operation::Add(_));
    match op {
        Operation::Add(mut inputs) => {
            if !identify(&mut inputs, cancel)?.is_empty() {
                return Err(tr!(content_select_zip_type).into());
            }
            for input in inputs {
                cancel.check()?;
                let kind = input.kind.ok_or(tr!(content_choose_file_type))?;
                let name = input.filename()?;
                let mut enabled = true;
                if let Some(old) = &input.replace {
                    let previous = lookup(old)?;
                    if let Origin::Modrinth { project, .. } = &input.origin
                        && !matches!(&previous.origin,Origin::Modrinth { project:id,.. } if project == id)
                    {
                        return Err(tr!(content_original_project_changed_refresh_the).into());
                    }
                    if let Origin::CurseForge { project, .. } = &input.origin
                        && !matches!(&previous.origin,Origin::CurseForge { project:id,.. } if project == id)
                    {
                        return Err(tr!(content_original_project_changed_refresh_the).into());
                    }
                    if previous.kind != kind
                        || previous.modified
                        || changes
                            .old
                            .insert(old.clone(), FileInfo::capture(previous, &state))
                            .is_some()
                    {
                        return Err(tr!(content_cannot_replace, [old]).into());
                    }
                    enabled = previous.enabled;
                }
                let dest = kind.path(name, enabled)?;
                if before.contains_key(&dest) && input.replace.as_ref() != Some(&dest) {
                    return Err(tr!(content_already_exists_select_the_file, [dest]).into());
                }
                if let Some(old) = &input.replace
                    && old != &dest
                {
                    changes.renames.insert(dest.clone(), old.clone());
                }
                let size = file_size(&input.path)?;
                if input.origin != Origin::Local && input.checksum.is_none() {
                    return Err(tr!(content_no_provider_checksum_for, [name]).into());
                }
                if let Some(checksum) = &input.checksum
                    && (!checksum.valid()
                        || !matches_file(&input.path, checksum, Some(size), cancel)?)
                {
                    return Err(tr!(content_invalid_checksum, [name]).into());
                }
                let hash = sha256(&input.path, cancel)?.hex().to_owned();
                let source = Source {
                    path: input.path,
                    checksum: input.checksum,
                };
                if sources.insert(dest.clone(), source).is_some() {
                    return Err(tr!(content_selected_twice, [dest]).into());
                }
                changes.new.insert(
                    dest,
                    FileInfo {
                        size,
                        sha256: hash,
                        origin: input.origin,
                        version: None,
                        baseline: None,
                    },
                );
            }
        }
        Operation::Toggle(ref path) | Operation::Remove(ref path) => {
            let item = lookup(path)?;
            changes
                .old
                .insert(path.clone(), FileInfo::capture(item, &state));
            if matches!(op, Operation::Toggle(_)) {
                let (kind, name, enabled) = Kind::parse(path).ok_or(tr!(content_invalid_name))?;
                let dest = kind.path(name, !enabled)?;
                if before.contains_key(&dest) {
                    return Err(tr!(content_file_already_exists, [dest]).into());
                }
                sources.insert(dest.clone(), local_path(&dir, path)?.into());
                changes.renames.insert(dest.clone(), path.clone());
                changes.new.insert(dest, changes.old[path].clone());
            }
        }
        Operation::Undo => {
            let undo = state
                .undo
                .as_ref()
                .filter(|u| u.matches(&files))
                .ok_or(tr!(content_cannot_undo_check_changes_on))?;
            changes.old = undo.new.clone();
            changes.new = undo.old.clone();
            changes.renames = undo
                .renames
                .iter()
                .map(|(new, old)| (old.clone(), new.clone()))
                .collect();
            for (path, info) in &changes.new {
                let saved = undo.backup(&dir, path)?;
                info.verify(&saved, cancel)?;
                sources.insert(path.clone(), saved.into());
            }
        }
    }
    files.retain(|f| !changes.old.contains_key(&f.path));
    // Reserve both states when adding a file so the user can still toggle it.
    // Undo must be able to restore pre-existing enabled/disabled pairs.
    let key = |path: &str| {
        if adding {
            path.strip_suffix(".disabled")
                .unwrap_or(path)
                .to_lowercase()
        } else {
            path.to_lowercase()
        }
    };
    let mut names: BTreeSet<_> = files.iter().map(|f| key(&f.path)).collect();
    for (path, info) in &mut changes.new {
        cancel.check()?;
        if !names.insert(key(path)) {
            return Err(tr!(content_duplicate_name, [path]).into());
        }
        let (kind, name, enabled) = Kind::parse(path).ok_or(tr!(content_invalid_path))?;
        let source = &sources[path].path;
        let metadata = match archive::inspect(
            source,
            name,
            kind,
            entry.loader.as_ref().map(|l| l.kind),
            cancel,
        ) {
            Ok(m) => m,
            Err(e) if !adding => {
                let mut m = Metadata::named(name);
                m.warnings.push(e.to_string());
                m
            }
            Err(e) => return Err(format!("{path} — {e}").into()),
        };
        info.version = metadata.version.clone();
        files.push(Item {
            path: path.clone(),
            kind,
            enabled,
            origin: info.origin.clone(),
            modified: info.baseline.is_some(),
            sha256: info.sha256.clone(),
            size: info.size,
            metadata,
        });
    }
    cancel.check()?;
    if files.len() > MAX_FILES {
        return Err(tr!(content_too_many_instance_files).into());
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let issues = analyze(entry, &files);
    Ok(Plan {
        root: root.into(),
        entry: entry.clone(),
        state,
        before,
        sources,
        changes,
        issues,
    })
}

/// Only inspect the exact top-level archive and icon named in the current inventory.
/// Never follow a JAR path into the host filesystem or run a mod entrypoint.
pub fn thumbnail(
    root: &Path,
    entry: &Entry,
    path: &str,
    hash: &str,
    icon: &str,
) -> Result<crate::visuals::Pixels> {
    if !matches!(Kind::parse(path), Some((Kind::Mod, _, _)))
        || icon.len() > 512
        || !lolymc_core::launch::safe_relative(icon)
    {
        return Err("invalid mod icon path".into());
    }
    let source = local_path(&crate::storage::instance_dir(root, entry)?, path)?;
    file_size(&source)?;
    if sha256(&source, &Cancel::default())?.hex() != hash {
        return Err("archive changed".into());
    }
    let mut zip = zip::ZipArchive::new(std::fs::File::open(source)?)?;
    if zip.len() > 100_000 {
        return Err("archive too large".into());
    }
    let bytes =
        archive::member(&mut zip, icon, crate::visuals::ICON_BYTES)?.ok_or("missing icon")?;
    crate::visuals::thumbnail(&bytes)
}
