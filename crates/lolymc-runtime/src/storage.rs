mod transaction;
use crate::{
    Result,
    downloads::{is_link, local_path},
};
pub use lolymc_core::instances::Entry;
use lolymc_core::instances::{DEFAULT_MEMORY, LaunchSettings, validate_memory};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

const SCHEMA: u32 = 2;
const RECORD: &str = "lolymc.instance.toml";

#[derive(Debug, Default, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    Lavender,
    Mint,
    Contrast,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Library {
    pub schema: u32,
    pub root: String,
    pub java: String,
    pub nick: String,
    pub compact: bool,
    #[serde(default)]
    pub reduced_motion: bool,
    #[serde(default)]
    pub english: bool,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub check_updates: bool,
    #[serde(default)]
    pub limit_kib: u32,
    pub selected: Option<String>,
    pub instances: Vec<Entry>,
    #[serde(default)]
    pub profiles: Vec<String>,
    #[serde(default = "default_memory")]
    pub memory_mib: u32,
    #[serde(default)]
    pub jvm: Vec<String>,
}
fn default_memory() -> u32 {
    DEFAULT_MEMORY
}
pub type Installation = (String, String, Option<lolymc_core::loader::Loader>);

#[derive(Clone, Debug)]
pub struct Scan {
    pub added: Vec<Entry>,
    pub installed: Vec<Installation>,
    pub warnings: Vec<String>,
}

impl Library {
    pub fn new(root: String) -> Self {
        Self {
            schema: SCHEMA,
            root,
            java: "auto".into(),
            nick: "Steve".into(),
            compact: false,
            reduced_motion: false,
            english: false,
            appearance: Appearance::default(),
            check_updates: false,
            limit_kib: 0,
            selected: None,
            instances: Vec::new(),
            profiles: vec!["Steve".into()],
            memory_mib: DEFAULT_MEMORY,
            jvm: vec![],
        }
    }
    pub fn defaults(&self) -> LaunchSettings {
        LaunchSettings {
            root: self.root.clone(),
            java: self.java.clone(),
            nick: self.nick.clone(),
            memory_mib: self.memory_mib,
            jvm: self.jvm.clone(),
        }
    }
    pub fn scan(&self) -> Result<Scan> {
        let (found, warnings) = discover(Path::new(&self.root))?;
        let mut known: HashSet<_> = self
            .instances
            .iter()
            .map(|it| it.id.to_lowercase())
            .collect();
        let added: Vec<_> = found
            .into_iter()
            .filter(|it| known.insert(it.id.to_lowercase()))
            .collect();
        let installed = self.installations(&added);
        Ok(Scan {
            added,
            installed,
            warnings,
        })
    }

    pub fn installations(&self, added: &[Entry]) -> Vec<Installation> {
        let defaults = self.defaults();
        let mut seen = HashSet::new();
        self.instances
            .iter()
            .chain(added)
            .filter_map(|entry| {
                let root = entry.settings(&defaults).root;
                let key = (root, entry.version.clone(), entry.loader.clone());
                (seen.insert(key.clone())
                    && crate::install::is_installed(Path::new(&key.0), &key.1)
                    && key.2.as_ref().is_none_or(|loader| {
                        crate::loader::installed(Path::new(&key.0), &key.1, loader)
                    }))
                .then_some(key)
            })
            .collect()
    }
    pub fn validate(&self) -> Result<()> {
        if self.schema != SCHEMA {
            return Err(format!("unsupported configuration schema {}", self.schema).into());
        }
        validate_memory(self.memory_mib)?;
        let mut ids = HashSet::new();
        for entry in &self.instances {
            entry.validate()?;
            if !ids.insert(entry.id.to_lowercase()) {
                return Err("duplicate instance ID".into());
            }
        }
        Ok(())
    }
    pub fn migrate(&mut self, default_root: &Path) -> Result<()> {
        if self.schema == 1 {
            for entry in &mut self.instances {
                // In the prototype, the version doubled as the name of the game folder.
                entry.id = entry.version.clone();
            }
            if self.java == "java" {
                self.java = "auto".into()
            }
            self.schema = SCHEMA;
        }
        self.validate()?;
        if self.root.trim().is_empty() {
            self.root = path_string(default_root)?;
        }
        if !self.profiles.contains(&self.nick) {
            self.profiles.push(self.nick.clone());
        }
        Ok(())
    }
}
pub fn path_string(path: &Path) -> Result<String> {
    Ok(path.to_str().ok_or("unsupported path encoding")?.to_owned())
}

pub fn ensure_root(root: &Path) -> Result<()> {
    if !root.is_absolute() {
        return Err("installation root must be absolute".into());
    }
    fs::create_dir_all(root)?;
    tempfile::Builder::new()
        .prefix(".lolymc-write-")
        .tempfile_in(root)?;
    Ok(())
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or("missing parent directory")?)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub fn exclusive(path: &Path) -> Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    file.try_lock()
        .map_err(|e| format!("{} is locked: {e}", path.display()))?;
    Ok(file)
}

pub struct Store {
    path: PathBuf,
    default_root: PathBuf,
    _lock: File,
    snapshot: std::sync::Mutex<Option<String>>,
}
impl Store {
    pub fn config_dir(&self) -> &Path {
        self.path.parent().expect("library path has a parent")
    }

    pub fn local() -> Result<(Self, Option<Library>)> {
        let exe = std::env::current_exe()?;
        let base = exe.parent().ok_or("cannot locate executable directory")?;
        if std::env::args_os().any(|a| a == "--portable") || base.join("portable.txt").is_file() {
            return Self::open(&base.join("LolyMC-data"));
        }
        let paths = directories::ProjectDirs::from("", "", "LolyMC")
            .ok_or("cannot locate user config directory")?;
        Self::open_with_root(paths.config_dir(), paths.data_local_dir())
    }
    pub fn open(dir: &Path) -> Result<(Self, Option<Library>)> {
        Self::open_with_root(dir, &dir.join("data"))
    }

    pub fn open_with_root(dir: &Path, default_root: &Path) -> Result<(Self, Option<Library>)> {
        fs::create_dir_all(dir)?;
        let lock = exclusive(&dir.join("library.lock"))?;
        let path = dir.join("lolymc.toml");
        let mut store = Self {
            snapshot: Default::default(),
            path,
            default_root: default_root.to_owned(),
            _lock: lock,
        };
        let library = match fs::read_to_string(&store.path) {
            Ok(raw) => {
                *store.snapshot.get_mut().unwrap() = Some(transaction::digest(&raw));
                let mut library: Library = toml::from_str(&raw)
                    .map_err(|e| tr!(library_unreadable, [e], store.path.display()))?;
                let legacy = library.schema == 1;
                library.migrate(default_root)?;
                if legacy {
                    let backup = dir.join("lolymc.v1.toml");
                    if !backup.try_exists()? {
                        atomic_write(&backup, raw.as_bytes())?;
                    }
                }
                Some(library)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        store.recover_edit()?;
        Ok((store, library))
    }
    pub fn initial(&self) -> Result<Library> {
        Ok(Library::new(path_string(&self.default_root)?))
    }
    fn encode(&self, state: &Library) -> Result<String> {
        state.validate()?;
        let mut persisted = state.clone();
        // An empty root follows the executable in portable mode and the OS data directory otherwise.
        if Path::new(&persisted.root) == self.default_root {
            persisted.root.clear();
        }
        Ok(toml::to_string_pretty(&persisted)?)
    }
}

#[derive(Serialize, Deserialize)]
struct Record {
    schema: u32,
    entry: Entry,
}

/// A directory opened as a library can contain data from another machine.
/// Never discover an executable, external path or JVM switches from its records.
fn portable_entry(entry: &Entry) -> Entry {
    let mut record = entry.clone();
    record.root.clear();
    record.overrides.java.clear();
    record.overrides.jvm.clear();
    record
}

pub fn instance_dir(root: &Path, entry: &Entry) -> Result<PathBuf> {
    entry.validate()?;
    local_path(root, &format!("instances/{}", entry.id))
}
pub fn write_record(root: &Path, entry: &Entry) -> Result<()> {
    if !root.is_absolute() {
        return Err("installation root must be absolute".into());
    }
    let dir = instance_dir(root, entry)?;
    fs::create_dir_all(&dir)?;
    let path = local_path(&dir, RECORD)?;
    if path.try_exists()? {
        let old = read_record(&dir)?;
        if entry.id != old.id {
            return Err("conflicting instance metadata".into());
        }
    }
    atomic_write(&path, encode_record(entry)?.as_bytes())
}
fn encode_record(entry: &Entry) -> Result<String> {
    let record = Record {
        schema: 1,
        entry: portable_entry(entry),
    };
    Ok(toml::to_string_pretty(&record)?)
}
fn read_record(dir: &Path) -> Result<Entry> {
    let path = local_path(dir, RECORD)?;
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.len() > 1024 * 1024 {
        return Err("invalid instance metadata".into());
    }
    let record: Record = toml::from_str(&fs::read_to_string(&path)?)?;
    if record.schema != 1 || dir.file_name() != Some(record.entry.id.as_ref()) {
        return Err(format!("inconsistent metadata in {}", dir.display()).into());
    }
    record.entry.validate()?;
    Ok(portable_entry(&record.entry))
}

pub fn discover(root: &Path) -> Result<(Vec<Entry>, Vec<String>)> {
    let mut items = Vec::new();
    let mut warnings = Vec::new();
    let parent = local_path(root, "instances")?;
    if !parent.try_exists()? {
        return Ok((items, warnings));
    }
    for child in fs::read_dir(parent)? {
        let child = child?;
        if child.file_type()?.is_dir()
            && !is_link(&child.path().symlink_metadata()?)
            && child.path().join(RECORD).is_file()
        {
            match read_record(&child.path()) {
                Ok(item) => items.push(item),
                Err(err) => warnings.push(format!("{}: {err}", child.path().display())),
            }
        }
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((items, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_and_reopens_library() {
        let dir = tempfile::tempdir().unwrap();
        let (store, existing) = Store::open(dir.path()).unwrap();
        assert!(existing.is_none());
        assert!(Store::open(dir.path()).is_err());
        let mut data = store.initial().unwrap();
        store.save(&data).unwrap();
        data.instances
            .push(Entry::new(new_id(), "Мой мир".into(), "26.3".into()));
        data.selected = Some(data.instances[0].id.clone());
        store.save(&data).unwrap();
        drop(store);
        assert_eq!(Store::open(dir.path()).unwrap().1.unwrap(), data);
    }
    #[test]
    fn invalid_config_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lolymc.toml");
        fs::write(&path, "invalid").unwrap();
        assert!(Store::open(dir.path()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "invalid");
    }
    #[test]
    fn migrates_version_folders_and_keeps_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let original = "schema=1\nroot=''\njava='java'\nnick='Alex'\ncompact=true\nselected='1.13'\n[[instances]]\nname='Старая'\nversion='1.13'\n";
        fs::write(dir.path().join("lolymc.toml"), original).unwrap();
        let (store, state) = Store::open(dir.path()).unwrap();
        let data = state.unwrap();
        assert_eq!(data.instances[0].id, "1.13");
        assert_eq!(data.selected.as_deref(), Some("1.13"));
        store.save(&data).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("lolymc.v1.toml")).unwrap(),
            original
        );
    }
    #[test]
    fn records_recover_instances_but_do_not_import_programs() {
        let dir = tempfile::tempdir().unwrap();
        let mut item = Entry::new(new_id(), "Один".into(), "1.21".into());
        item.overrides.java = "custom.exe".into();
        item.overrides.jvm.push("-Dparam=local".into());
        write_record(dir.path(), &item).unwrap();
        let mut twin = item.clone();
        twin.id = new_id();
        write_record(dir.path(), &twin).unwrap();
        let (all, warnings) = discover(dir.path()).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(all.len(), 2);
        assert_ne!(all[0].id, all[1].id);
        assert!(
            all.iter()
                .all(|i| i.overrides.java.is_empty() && i.overrides.jvm.is_empty())
        );
    }
    #[test]
    fn portable_data_follows_a_moved_config() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = Store::open(dir.path()).unwrap();
        store.save(&store.initial().unwrap()).unwrap();
        let other = tempfile::tempdir().unwrap();
        fs::copy(
            dir.path().join("lolymc.toml"),
            other.path().join("lolymc.toml"),
        )
        .unwrap();
        let moved = Store::open(other.path()).unwrap().1.unwrap();
        assert_eq!(Path::new(&moved.root), other.path().join("data"));
    }
}
