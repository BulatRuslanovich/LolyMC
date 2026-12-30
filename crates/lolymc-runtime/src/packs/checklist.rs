//! A checklist is useful outside the launcher as well. Never persist URLs, API
//! keys or absolute paths. Restoring local choices requires a user-picked folder.
use super::{Plan, Result};
use crate::{
    downloads::{is_link, local_path},
    launch::Cancel,
    storage::{atomic_write, ensure_root, exclusive},
};
use lolymc_core::{
    install::Checksum,
    packs::{MAX_ENTRIES, Source, validate_path},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const MAX_LIST: u64 = 32 * 1024 * 1024;
const INVALID: &str = "Некорректный список недостающих файлов. Сохраните его ещё раз.";

#[derive(Serialize, Deserialize)]
struct LocalFile {
    name: String,
    sha256: String,
}

/// Human-readable hints for a manual download. Never use these for matching
/// or installing a file. Only data in the inspected manifest is authoritative.
#[derive(Serialize)]
struct Expected {
    project: u64,
    file: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sha1: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    md5: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Checklist {
    schema: u32,
    pack: String,
    minecraft: String,
    sha256: String,
    remaining: Vec<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    curseforge: Vec<Expected>,
    optional: Vec<usize>,
    approved: BTreeMap<usize, LocalFile>,
}

impl Plan {
    fn journal(&self, root: &Path) -> Result<PathBuf> {
        local_path(
            root,
            &format!(".lolymc-packs/missing-{}.json", self.checksum.hex()),
        )
    }

    pub(super) fn save_pending(&self, root: &Path, waiting: &BTreeSet<usize>) -> Result<PathBuf> {
        let path = self.journal(root)?;
        fs::create_dir_all(path.parent().ok_or("Нет папки журнала.")?)?;
        let mut doc = Checklist {
            schema: 2,
            pack: self.description.name.clone(),
            minecraft: self.description.game.clone(),
            sha256: self.checksum.hex().into(),
            remaining: vec![],
            curseforge: vec![],
            optional: vec![],
            approved: BTreeMap::new(),
        };
        for (i, file) in self.files().enumerate().filter(|(_, file)| file.selected) {
            if waiting.contains(&i) {
                doc.remaining.push(file.remote.label());
                if let Source::CurseForge(cf) = &file.remote.source {
                    doc.curseforge.push(Expected {
                        project: cf.project,
                        file: cf.file,
                        name: cf.name.clone(),
                        size: cf.size,
                        sha1: cf.sha1.clone(),
                        md5: cf.md5.clone(),
                    });
                }
            }
            if !file.remote.required {
                doc.optional.push(i);
            }
            if let Some(local) = self.manual.get(&i)
                && let Some(name) = local.path.file_name().and_then(|n| n.to_str())
                && validate_path(name).is_ok()
            {
                doc.approved.insert(
                    i,
                    LocalFile {
                        name: name.into(),
                        sha256: local.checksum.hex().into(),
                    },
                );
            }
        }
        let bytes = serde_json::to_vec_pretty(&doc)?;
        if bytes.len() as u64 > MAX_LIST {
            return Err("Слишком большой список файлов.".into());
        }
        atomic_write(&path, &bytes)?;
        Ok(path)
    }

    pub fn save_missing(&self, root: &Path) -> Result<PathBuf> {
        ensure_root(root)?;
        let _lock = exclusive(&local_path(root, ".lolymc-pack.lock")?)?;
        let missing = self
            .files()
            .enumerate()
            .filter_map(|(i, file)| file.missing().then_some(i))
            .collect();
        self.save_pending(root, &missing)
    }

    fn checklist(&self, root: &Path) -> Result<Option<Checklist>> {
        let path = self.journal(root)?;
        if !path.try_exists()? {
            return Ok(None);
        }
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || is_link(&meta) || meta.len() > MAX_LIST {
            return Err(INVALID.into());
        }
        let mut bytes = vec![];
        File::open(path)?
            .take(MAX_LIST + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_LIST {
            return Err(INVALID.into());
        }
        let doc: Checklist = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if doc.schema != 2
            || doc.sha256 != self.checksum.hex()
            || doc.approved.len() > MAX_ENTRIES
            || doc.optional.len() > MAX_ENTRIES
            || doc.optional.iter().any(|&i| i >= self.selected.len())
            || doc.approved.iter().any(|(&i, file)| {
                i >= self.selected.len()
                    || file.name.contains('/')
                    || validate_path(&file.name).is_err()
                    || !Checksum::Sha256(file.sha256.clone()).valid()
            })
        {
            return Err(INVALID.into());
        }
        Ok(Some(doc))
    }

    /// Check only expected basenames in one chosen folder. An ID-only
    /// CurseForge file still needs explicit selection at least once.
    pub fn find_files(&mut self, root: &Path, folder: &Path, cancel: &Cancel) -> Result<usize> {
        cancel.check()?;
        let folder = std::path::absolute(folder)?;
        let meta = folder.symlink_metadata()?;
        if is_link(&meta) || !meta.is_dir() {
            return Err("Выберите обычную папку с файлами модпака.".into());
        }
        let mut next = self.clone();
        let mut choices = BTreeMap::new();
        if let Some(list) = self.checklist(root)? {
            for i in list.optional {
                next.selected[i] = true;
            }
            choices = list.approved;
        }
        let mut count = 0;
        for (i, remote) in self.description.files.iter().enumerate() {
            cancel.check()?;
            if !next.selected[i] || self.manual.contains_key(&i) {
                continue;
            }
            let prior = choices.get(&i);
            let name = prior
                .map(|f| f.name.as_str())
                .or_else(|| remote.verified_name());
            let Some(name) = name else { continue };
            let path = local_path(&folder, name)?;
            if !path.try_exists()? {
                continue;
            }
            let manual = self.prepare_manual(i, &path, cancel)?;
            if prior.is_some_and(|p| p.sha256 != manual.checksum.hex()) {
                return Err(format!(
                    "Выбранный ранее файл изменился — {name}. Проверьте его вручную."
                )
                .into());
            }
            next.manual.insert(i, manual);
            count += 1;
        }
        next.validate_layout()?;
        cancel.check()?;
        *self = next;
        Ok(count)
    }
}
