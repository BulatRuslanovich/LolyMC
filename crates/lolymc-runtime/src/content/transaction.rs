//! Stage copies on the same volume. The registry switch is the commit point.
//! Recovery can be re-entered after any rename. Never overwrite an unknown file.
use super::*;
use crate::{storage::new_id, worlds::rename_new};
use std::io::Write;

const JOURNAL: &str = ".lolymc-content/journal.json";
const CHANGED: &str = "Файл изменился после проверки. Повторите операцию.";
const INVALID: &str = "Повреждён журнал изменений модов. Проверьте папку .lolymc-content.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Record {
    pub origin: Origin,
    pub version: Option<String>,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FileInfo {
    pub size: u64,
    pub sha256: String,
    pub origin: Origin,
    pub version: Option<String>,
}

impl From<&Item> for FileInfo {
    fn from(item: &Item) -> Self {
        Self {
            size: item.size,
            sha256: item.sha256.clone(),
            origin: if item.modified {
                Origin::Local
            } else {
                item.origin.clone()
            },
            version: item.metadata.version.clone(),
        }
    }
}

impl FileInfo {
    pub(super) fn verify(&self, path: &Path, cancel: &Cancel) -> Result<()> {
        if !matches_file(
            path,
            &Checksum::Sha256(self.sha256.clone()),
            Some(self.size),
            cancel,
        )? {
            return Err(format!("{CHANGED} {}", path.display()).into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Delta {
    id: String,
    pub old: BTreeMap<String, FileInfo>,
    pub new: BTreeMap<String, FileInfo>,
}

impl Default for Delta {
    fn default() -> Self {
        Self {
            id: new_id(),
            old: BTreeMap::new(),
            new: BTreeMap::new(),
        }
    }
}
impl Delta {
    fn validate(&self) -> Result<()> {
        if self.id.len() != 32
            || !self.id.bytes().all(|b| b.is_ascii_hexdigit())
            || self.old.len().max(self.new.len()) > MAX_FILES
            || self.old.is_empty() && self.new.is_empty()
        {
            return Err(INVALID.into());
        }
        for (path, info) in self.old.iter().chain(&self.new) {
            if Kind::parse(path).is_none()
                || !Checksum::Sha256(info.sha256.clone()).valid()
                || info.size > MAX_FILE
            {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
    pub fn matches(&self, files: &[Item]) -> bool {
        let now = fingerprint(files);
        self.new
            .iter()
            .all(|(path, item)| now.get(path) == Some(&item.sha256))
            && self
                .old
                .keys()
                .all(|path| self.new.contains_key(path) || !now.contains_key(path))
    }
    pub fn backup(&self, dir: &Path, path: &str) -> Result<PathBuf> {
        local_path(dir, &format!(".lolymc-content/{}/old/{path}", self.id))
    }
    fn pending(&self, dir: &Path, path: &str) -> Result<PathBuf> {
        local_path(dir, &format!(".lolymc-content/{}/new/{path}", self.id))
    }

    fn remove_stash(&self, dir: &Path) {
        // Delete only verified files of the obsolete undo set. No recursive removal
        // based on directory names read from a journal.
        for (path, info) in &self.old {
            if let Ok(backup) = self.backup(dir, path)
                && info.verify(&backup, &Cancel::default()).is_ok()
            {
                let _ = fs::remove_file(backup);
            }
        }
        if let Ok(base) = local_path(dir, &format!(".lolymc-content/{}", self.id)) {
            for sub in ["old", "new"] {
                for kind in Kind::ALL {
                    let _ = fs::remove_dir(base.join(sub).join(kind.folder()));
                }
                let _ = fs::remove_dir(base.join(sub));
            }
            let _ = fs::remove_dir(base);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Registry {
    schema: u32,
    pub files: BTreeMap<String, Record>,
    pub undo: Option<Delta>,
}
impl Default for Registry {
    fn default() -> Self {
        Self {
            schema: 1,
            files: BTreeMap::new(),
            undo: None,
        }
    }
}
impl Registry {
    pub fn read(dir: &Path) -> Result<Self> {
        let state = read_doc::<Self>(dir, STATE)?.unwrap_or_default();
        if state.schema != 1
            || state.files.iter().any(|(path, file)| {
                Kind::parse(path).is_none() || !Checksum::Sha256(file.sha256.clone()).valid()
            })
        {
            return Err(INVALID.into());
        }
        if let Some(undo) = &state.undo {
            undo.validate()?;
        }
        Ok(state)
    }
}

fn parent(path: &Path) -> Result<()> {
    fs::create_dir_all(path.parent().ok_or(INVALID)?)?;
    Ok(())
}

pub fn recover_locked(dir: &Path) -> Result<()> {
    let Some(delta) = read_doc::<Delta>(dir, JOURNAL)? else {
        return Ok(());
    };
    delta.validate()?;
    let committed = Registry::read(dir)?.undo.is_some_and(|u| u == delta);
    if !committed {
        let cancel = Cancel::default();
        for (path, info) in &delta.new {
            let pending = delta.pending(dir, path)?;
            // Staging is complete before writing the journal. A missing staged
            // file means its rename succeeded. Move it back only if unchanged.
            if !pending.try_exists()? {
                let target = local_path(dir, path)?;
                if delta.old.contains_key(path) && !delta.backup(dir, path)?.try_exists()? {
                    delta.old[path].verify(&target, &cancel)?;
                    continue;
                }
                info.verify(&target, &cancel)?;
                parent(&pending)?;
                rename_new(&target, &pending)?;
            }
        }
        for (path, info) in &delta.old {
            let backup = delta.backup(dir, path)?;
            let target = local_path(dir, path)?;
            if backup.try_exists()? {
                info.verify(&backup, &cancel)?;
                parent(&target)?;
                rename_new(&backup, &target)?;
            } else {
                info.verify(&target, &cancel)?;
            }
        }
    }
    fs::remove_file(local_path(dir, JOURNAL)?)?;
    if !committed {
        for (path, info) in &delta.new {
            let pending = delta.pending(dir, path)?;
            if info.verify(&pending, &Cancel::default()).is_ok() {
                let _ = fs::remove_file(pending);
            }
        }
        delta.remove_stash(dir);
    }
    Ok(())
}

fn stage(source: &Source, target: &Path, info: &FileInfo, cancel: &Cancel) -> Result<()> {
    if file_size(&source.path)? != info.size {
        return Err(CHANGED.into());
    }
    parent(target)?;
    let mut input = File::open(&source.path)?.take(info.size + 1);
    let mut output = File::create_new(target)?;
    let mut buffer = vec![0; 128 * 1024];
    loop {
        cancel.check()?;
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        output.write_all(&buffer[..n])?;
    }
    output.sync_all()?;
    drop(output);
    info.verify(target, cancel)?;
    // Both checks must describe the very same staged bytes. The external
    // cache may have changed between the two hash reads during preview.
    if let Some(expected) = &source.checksum
        && !matches_file(target, expected, Some(info.size), cancel)?
    {
        return Err("Загруженный файл не совпадает с контрольной суммой поставщика.".into());
    }
    Ok(())
}

pub(super) fn commit(
    dir: &Path,
    state: &Registry,
    delta: &Delta,
    sources: &BTreeMap<String, Source>,
    cancel: &Cancel,
) -> Result<()> {
    delta.validate()?;
    let parent_dir = local_path(dir, ".lolymc-content")?;
    fs::create_dir_all(&parent_dir)?;
    let bytes: u64 = delta.new.values().map(|f| f.size).sum();
    if fs2::available_space(dir)? < bytes {
        return Err("Недостаточно места для установки файлов".into());
    }
    let mut next = state.clone();
    let stash = local_path(dir, &format!(".lolymc-content/{}", delta.id))?;
    fs::create_dir(&stash)?;
    let prepare = (|| -> Result<()> {
        for path in delta.old.keys() {
            next.files.remove(path);
            parent(&delta.backup(dir, path)?)?;
        }
        for (path, info) in &delta.new {
            let source = sources.get(path).ok_or(INVALID)?;
            stage(source, &delta.pending(dir, path)?, info, cancel)?;
            next.files.insert(
                path.clone(),
                Record {
                    sha256: info.sha256.clone(),
                    origin: info.origin.clone(),
                    version: info.version.clone(),
                },
            );
        }
        next.undo = Some(delta.clone());
        cancel.check()?;
        write_doc(dir, JOURNAL, delta)
    })();
    if let Err(e) = prepare {
        let _ = fs::remove_dir_all(stash);
        return Err(e);
    }

    let result = (|| -> Result<()> {
        for (path, info) in &delta.old {
            cancel.check()?;
            let old = local_path(dir, path)?;
            let backup = delta.backup(dir, path)?;
            info.verify(&old, cancel)?;
            rename_new(&old, &backup)?;
        }
        for (path, info) in &delta.new {
            cancel.check()?;
            let dest = local_path(dir, path)?;
            parent(&dest)?;
            rename_new(&delta.pending(dir, path)?, &dest)?;
            info.verify(&dest, cancel)?;
        }
        cancel.check()?;
        write_doc(dir, STATE, &next)
    })();
    if let Err(e) = result {
        recover_locked(dir).map_err(|why| format!("{e} Не удалось завершить откат. {why}"))?;
        return Err(e);
    }
    // A leftover journal now references the committed state, so recovery is a no-op.
    let _ = fs::remove_file(local_path(dir, JOURNAL)?);
    if let Some(previous) = &state.undo {
        previous.remove_stash(dir)
    }
    Ok(())
}
