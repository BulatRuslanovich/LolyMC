use super::{CHANGED, MR, archive, download_url, walk};
use crate::{
    Result, content,
    downloads::{is_link, local_path, sha256},
    launch::{Cancel, Progress},
    storage::{Entry, exclusive, instance_dir},
    worlds,
};
use lolymc_core::{
    install::Checksum,
    packs::{
        Environment, Group, Hashes, ModrinthFile, ModrinthIndex, Paths, Requirement, classify,
    },
};
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Clone, Debug)]
pub struct ExportFile {
    pub path: String,
    pub size: u64,
    pub url: Option<String>,
    pub settings: bool,
    checksum: Checksum,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Inclusion {
    pub local: bool,
    pub settings: bool,
}
impl ExportFile {
    pub fn included(&self, choice: Inclusion) -> bool {
        if self.settings {
            choice.settings
        } else {
            self.url.is_some() || choice.local
        }
    }
}

#[derive(Clone, Debug)]
pub struct Export {
    dir: PathBuf,
    entry: Entry,
    files: Vec<ExportFile>,
}
fn lock(dir: &Path) -> Result<File> {
    let guard = exclusive(&local_path(dir, ".lolymc.lock")?)
        .map_err(|e| format!("Сборка занята. Завершите игру перед экспортом. {e}"))?;
    worlds::recover_locked(dir)?;
    content::recover_locked(dir)?;
    Ok(guard)
}

impl Export {
    /// Offer only enabled managed content and explicitly selected configuration folders.
    /// No worlds, launcher preferences, profiles or screenshots are walked.
    pub fn inspect(root: &Path, entry: &Entry, cancel: &Cancel) -> Result<Self> {
        cancel.check()?;
        let dir = instance_dir(root, entry)?;
        let _guard = lock(&dir)?;
        let inventory = content::scan_locked(&dir, entry, cancel)?;
        let mut files = vec![];
        let mut paths = Paths::default();
        for item in inventory.files.into_iter().filter(|v| v.enabled) {
            if classify(&item.path) != Group::Content {
                continue;
            }
            paths.add(&item.path, false, item.size)?;
            let url = item
                .origin
                .url()
                .filter(|u| !item.modified && download_url(u))
                .map(str::to_owned);
            files.push(ExportFile {
                path: item.path,
                size: item.size,
                url,
                settings: false,
                checksum: Checksum::Sha256(item.sha256),
            });
        }
        let mut configs = vec![];
        for name in [
            "config",
            "defaultconfigs",
            "configs",
            "kubejs",
            "scripts",
            "datapacks",
            "global_packs",
            "resources",
        ] {
            let path = local_path(&dir, name)?;
            if path.is_dir() {
                walk(&dir, name, &mut paths, &mut configs, cancel)?;
            }
        }
        for (path, size) in configs {
            if classify(&path) != Group::Settings {
                continue;
            }
            let checksum = sha256(&local_path(&dir, &path)?, cancel)?;
            files.push(ExportFile {
                path,
                size,
                url: None,
                settings: true,
                checksum,
            });
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Self {
            dir,
            entry: entry.clone(),
            files,
        })
    }
    pub fn files(&self) -> &[ExportFile] {
        &self.files
    }
    pub fn entry(&self) -> &Entry {
        &self.entry
    }

    /// Re-read every approved path and compare the bytes being sent to the ZIP
    /// with the preview. Never substitute a modified file behind a download URL.
    pub fn save(
        &self,
        target: &Path,
        release: &str,
        choice: Inclusion,
        cancel: &Cancel,
        mut report: impl FnMut(Progress),
    ) -> Result<()> {
        cancel.check()?;
        let _guard = lock(&self.dir)?;
        let target = std::path::absolute(target)?;
        if !target
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("mrpack"))
        {
            return Err("Для экспорта выберите файл с расширением .mrpack.".into());
        }
        if target.try_exists()? {
            return Err("Такой файл уже существует. Выберите другое имя.".into());
        }
        let parent = target.parent().ok_or("Недопустимый путь экспорта.")?;
        if parent.canonicalize()?.starts_with(self.dir.canonicalize()?) {
            return Err("Сохраните пакет за пределами исходной сборки.".into());
        }
        let release = release.trim();
        if release.is_empty() || release.len() > 100 || release.chars().any(char::is_control) {
            return Err("Укажите версию пакета длиной до 100 символов.".into());
        }
        let selected: Vec<_> = self.files.iter().filter(|f| f.included(choice)).collect();
        let size: u64 = selected
            .iter()
            .filter(|v| v.url.is_none())
            .map(|v| v.size)
            .sum();
        if fs2::available_space(parent)? < size {
            return Err("Недостаточно места для экспорта.".into());
        }
        let mut pending = tempfile::NamedTempFile::new_in(parent)?;
        let mut zip = ZipWriter::new(pending.as_file_mut());
        let mut files = vec![];
        let mut buffer = vec![0; 128 * 1024];
        for (i, item) in selected.iter().enumerate() {
            cancel.check()?;
            if i % 16 == 0 {
                report(Progress::Stage(format!(
                    "Экспорт   {} / {}",
                    i + 1,
                    selected.len()
                )));
            }
            let path = local_path(&self.dir, &item.path)?;
            let meta = path.symlink_metadata()?;
            if !meta.is_file() || is_link(&meta) || meta.len() != item.size {
                return Err(CHANGED.into());
            }
            let mut file = File::open(path)?;
            let mut check = Sha256::new();
            let mut weak = Sha1::new();
            let mut strong = Sha512::new();
            if item.url.is_none() {
                zip.start_file(
                    format!("overrides/{}", item.path),
                    SimpleFileOptions::default(),
                )?;
            }
            let mut left = item.size;
            while left != 0 {
                cancel.check()?;
                let count = left.min(buffer.len() as u64) as usize;
                file.read_exact(&mut buffer[..count])?;
                let chunk = &buffer[..count];
                check.update(chunk);
                if item.url.is_some() {
                    weak.update(chunk);
                    strong.update(chunk);
                } else {
                    zip.write_all(chunk)?;
                }
                left -= count as u64;
            }
            if file.read(&mut buffer[..1])? != 0
                || format!("{:x}", check.finalize()) != item.checksum.hex()
            {
                return Err(CHANGED.into());
            }
            if let Some(url) = &item.url {
                files.push(ModrinthFile {
                    path: item.path.clone(),
                    file_size: item.size,
                    hashes: Hashes {
                        sha1: format!("{:x}", weak.finalize()),
                        sha512: format!("{:x}", strong.finalize()),
                    },
                    downloads: vec![url.clone()],
                    env: Some(Environment {
                        client: Requirement::Required,
                        server: Requirement::Unsupported,
                    }),
                })
            }
        }
        let index = ModrinthIndex::for_entry(&self.entry, release.into(), files);
        let bytes = serde_json::to_vec_pretty(&index)?;
        ModrinthIndex::parse(&bytes)?;
        zip.start_file(MR, SimpleFileOptions::default())?;
        zip.write_all(&bytes)?;
        zip.finish()?.sync_all()?;
        let mut check = archive::open(pending.path(), cancel)?;
        if archive::index(&mut check, MR)? != bytes {
            return Err("Проверка записанного пакета не прошла.".into());
        }
        drop(check);
        cancel.check()?;
        pending.persist_noclobber(target)?;
        Ok(())
    }
}
