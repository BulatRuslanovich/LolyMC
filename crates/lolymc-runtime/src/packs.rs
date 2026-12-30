//! An import is inspected offline, reviewed, and published under a fresh instance ID.
//! No loader, Java or mod code is run while reading an archive.
mod archive;
mod checklist;
mod export;
mod import;
pub use export::{Export, ExportFile, Inclusion};

use crate::{
    Result,
    downloads::{self, is_link, local_path, matches_file},
    launch::Cancel,
};
use lolymc_core::{
    content::{Kind, Origin},
    install::Checksum,
    packs::{
        self, Description, Format, Group, MAX_FILE, MAX_INDEX, ModrinthIndex, Paths, Remote,
        Source, classify, modrinth_ids,
    },
};
use md5::{Digest, Md5};
use sha2::Sha256;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};
use url::Url;

const CHANGED: &str = "Файлы изменились после проверки. Откройте пакет заново.";
pub(crate) const MR: &str = "modrinth.index.json";
pub(crate) const CF: &str = "manifest.json";

/// Never carry a query, fragment or credentials from a pack into the local catalog.
/// Other providers can be supplied manually and are subject to the same hash checks.
fn download_url(raw: &str) -> bool {
    if raw.contains(['\\', '?', '#'])
        || raw.len() > 4096
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    downloads::allowed(&url)
        && matches!(
            url.host_str(),
            Some("cdn.modrinth.com" | "edge.forgecdn.net" | "mediafilez.forgecdn.net")
        )
        && url.as_str() == raw
}

fn url_for(file: &Remote) -> Option<usize> {
    let Source::Modrinth(item) = &file.source else {
        return None;
    };
    item.downloads.iter().position(|u| download_url(u))
}

fn origin(file: &Remote, url: Option<&str>) -> Origin {
    match &file.source {
        Source::CurseForge(c) => Origin::CurseForge {
            project: c.project,
            file: c.file,
        },
        Source::Modrinth(_) => match url {
            Some(url) => match modrinth_ids(url) {
                Some((project, version)) => Origin::Modrinth {
                    project: project.into(),
                    version: version.into(),
                    url: url.into(),
                },
                None => Origin::Pack { url: url.into() },
            },
            None => Origin::Local,
        },
    }
}

#[derive(Clone, Debug)]
struct Manual {
    path: PathBuf,
    target: String,
    size: u64,
    checksum: Checksum,
}

#[derive(Clone, Debug)]
struct Override {
    source: String,
    size: u64,
    // For unpacked folders each file is pinned individually. For ZIPs the whole
    // archive is pinned and a bounded read checks every extracted member's CRC.
    checksum: Option<Checksum>,
}

#[derive(Clone, Debug)]
pub struct Plan {
    path: PathBuf,
    source_size: u64,
    checksum: Checksum,
    zipped: bool,
    // A worker can validate new selections while the UI keeps its last review.
    // Share immutable package metadata, including the approved download choices.
    description: Arc<Description>,
    overrides: Arc<BTreeMap<String, Override>>,
    downloads: Arc<[Option<usize>]>,
    selected: Vec<bool>,
    manual: BTreeMap<usize, Manual>,
}

#[derive(Debug)]
pub struct FileInfo<'a> {
    pub remote: &'a Remote,
    pub selected: bool,
    pub manual: Option<&'a str>,
    pub download: Option<&'a str>,
    pub size: Option<u64>,
}
impl FileInfo<'_> {
    pub fn missing(&self) -> bool {
        self.selected && self.manual.is_none() && self.download.is_none()
    }
    fn target(&self) -> Option<&str> {
        self.manual.or(match &self.remote.source {
            Source::Modrinth(m) => Some(m.path.as_str()),
            Source::CurseForge(_) => None,
        })
    }
}

/// A loose manifest and a folder containing one are both valid local inputs.
fn manifest(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let meta = path.symlink_metadata()?;
    if is_link(&meta) {
        return Err("Пакет не должен быть ссылкой.".into());
    }
    if meta.is_dir() {
        let mr = local_path(&path, MR)?;
        let cf = local_path(&path, CF)?;
        return match (mr.is_file(), cf.is_file()) {
            (true, false) => Ok(mr),
            (false, true) => Ok(cf),
            _ => Err("Выберите папку с одним manifest.json или modrinth.index.json.".into()),
        };
    }
    if !meta.is_file() {
        return Err("Выберите обычный файл пакета.".into());
    }
    Ok(path)
}

fn parse(name: &str, bytes: &[u8]) -> Result<Description> {
    Ok(match name {
        MR => ModrinthIndex::parse(bytes)?,
        CF => packs::curseforge(bytes)?,
        _ => return Err("Неизвестный формат пакета.".into()),
    })
}

fn walk(
    base: &Path,
    prefix: &str,
    paths: &mut Paths,
    files: &mut Vec<(String, u64)>,
    cancel: &Cancel,
) -> Result<()> {
    for entry in fs::read_dir(local_path(base, prefix)?)? {
        cancel.check()?;
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "Имя файла не в UTF-8.")?;
        let rel = format!("{prefix}/{name}");
        let meta = entry.path().symlink_metadata()?;
        if is_link(&meta) || !(meta.is_dir() || meta.is_file()) {
            return Err(format!("В папке пакета есть ссылка или специальный файл — {rel}").into());
        }
        let bytes = if meta.is_file() { meta.len() } else { 0 };
        paths.add(&rel, meta.is_dir(), bytes)?;
        if meta.is_dir() {
            walk(base, &rel, paths, files, cancel)?;
        } else {
            files.push((rel, bytes));
        }
    }
    Ok(())
}

impl Plan {
    pub fn inspect(path: &Path, cancel: &Cancel) -> Result<Self> {
        cancel.check()?;
        let path = manifest(path)?;
        let source_size = path.symlink_metadata()?.len();
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or_default();
        let base = path.parent().ok_or("Нет папки пакета.")?;
        let zipped = !matches!(name, CF | MR);
        let mut files = vec![];
        let (mut description, checksum) = if zipped {
            let mut zip = archive::open(&path, cancel)?;
            let name = match (zip.index_for_name(MR), zip.index_for_name(CF)) {
                (Some(_), None) => MR,
                (None, Some(_)) => CF,
                _ => {
                    return Err(
                        "В корне ZIP нужен один manifest.json или modrinth.index.json.".into(),
                    );
                }
            };
            let doc = parse(name, &archive::index(&mut zip, name)?)?;
            for i in 0..zip.len() {
                cancel.check()?;
                let item = zip.by_index_raw(i)?;
                if item.is_file() {
                    files.push((item.name().to_owned(), item.size()));
                }
            }
            (doc, archive::digest(zip, cancel)?)
        } else {
            let mut bytes = Vec::new();
            File::open(&path)?
                .take(MAX_INDEX + 1)
                .read_to_end(&mut bytes)?;
            let doc = parse(name, &bytes)?;
            let mut paths = Paths::default();
            let mut folders = vec![doc.overrides.as_str()];
            if doc.format == Format::Modrinth {
                folders.push("client-overrides");
            }
            for folder in folders {
                if local_path(base, folder)?.try_exists()? {
                    walk(base, folder, &mut paths, &mut files, cancel)?;
                }
            }
            (
                doc,
                Checksum::Sha256(format!("{:x}", Sha256::digest(&bytes))),
            )
        };
        let mut overrides = BTreeMap::new();
        let mut skipped = 0;
        // Exact client override names shadow the common layer regardless of ZIP order.
        let mut layers = vec![format!("{}/", description.overrides)];
        if description.format == Format::Modrinth {
            layers.push("client-overrides/".into());
        }
        for prefix in layers {
            for (source, size) in &files {
                cancel.check()?;
                let Some(target) = source.strip_prefix(&prefix) else {
                    continue;
                };
                if classify(target) == Group::Omit {
                    skipped += 1;
                    continue;
                }
                let checksum = if zipped {
                    None
                } else {
                    Some(downloads::sha256(&local_path(base, source)?, cancel)?)
                };
                overrides.insert(
                    target.to_owned(),
                    Override {
                        source: source.clone(),
                        size: *size,
                        checksum,
                    },
                );
            }
        }
        if skipped > 0 {
            description.notes.push(format!(
                "Пропущено служебных или неподдерживаемых файлов — {skipped}."
            ));
        }
        let selected = description.files.iter().map(|r| r.required).collect();
        let downloads = description.files.iter().map(url_for).collect();
        let plan = Self {
            path,
            source_size,
            checksum,
            zipped,
            description: Arc::new(description),
            overrides: Arc::new(overrides),
            downloads,
            selected,
            manual: BTreeMap::new(),
        };
        plan.validate_layout()?;
        Ok(plan)
    }

    pub fn description(&self) -> &Description {
        &self.description
    }
    pub fn source(&self) -> &Path {
        &self.path
    }
    fn download(&self, index: usize) -> Option<&str> {
        let Source::Modrinth(file) = &self.description.files[index].source else {
            return None;
        };
        Some(&file.downloads[self.downloads[index]?])
    }
    pub fn files(&self) -> impl ExactSizeIterator<Item = FileInfo<'_>> {
        self.description
            .files
            .iter()
            .enumerate()
            .map(|(i, remote)| {
                let manual = self.manual.get(&i);
                FileInfo {
                    remote,
                    selected: self.selected[i],
                    manual: manual.map(|f| f.target.as_str()),
                    download: if manual.is_some() {
                        None
                    } else {
                        self.download(i)
                    },
                    size: manual.map(|f| f.size).or_else(|| remote.size()),
                }
            })
    }
    /// Hash of the exact local bytes selected for this row. This is separate
    /// from any provider checksums included in the original manifest.
    pub fn manual_sha256(&self, index: usize) -> Option<&str> {
        self.manual.get(&index).map(|local| local.checksum.hex())
    }

    pub fn overrides(&self) -> impl ExactSizeIterator<Item = (&str, u64)> {
        self.overrides
            .iter()
            .map(|(target, v)| (target.as_str(), v.size))
    }
    pub fn bytes(&self) -> u64 {
        self.files()
            .filter(|r| r.selected)
            .filter_map(|r| r.size)
            .sum::<u64>()
            + self.overrides.values().map(|v| v.size).sum::<u64>()
    }
    pub fn missing(&self) -> Vec<String> {
        self.files()
            .filter(|r| r.missing())
            .map(|r| r.remote.label())
            .collect()
    }
    fn validate_layout(&self) -> Result<()> {
        let mut paths = Paths::default();
        let mut content = 0;
        for (target, size) in self.overrides() {
            paths.add(target, false, size)?;
            content += usize::from(Kind::parse(target).is_some());
        }
        for r in self.files().filter(|r| r.selected) {
            if let Some(target) = r.target() {
                if classify(target) == Group::Omit {
                    return Err(format!("Недопустимый файл — {target}").into());
                }
                paths.add(target, false, r.size.unwrap_or_default())?;
                content += usize::from(Kind::parse(target).is_some());
            } else {
                paths.reserve(r.size.unwrap_or_default())?;
                content += 1;
            }
        }
        if content > crate::content::MAX_FILES {
            return Err("Слишком много модов, ресурспаков и шейдеров в одной сборке.".into());
        }
        Ok(())
    }
    pub fn select(&mut self, index: usize, enabled: bool) -> Result<()> {
        let remote = self
            .description
            .files
            .get(index)
            .ok_or("Неизвестный файл.")?;
        if !enabled && remote.required {
            return Err("Нельзя исключить обязательный файл.".into());
        }
        let old = std::mem::replace(&mut self.selected[index], enabled);
        if let Err(e) = self.validate_layout() {
            self.selected[index] = old;
            return Err(e);
        }
        Ok(())
    }

    /// Pin exactly what was selected, including files with no provider checksum.
    /// The latter still require the user to verify the project and file IDs.
    pub fn choose(&mut self, index: usize, path: &Path, cancel: &Cancel) -> Result<()> {
        let manual = self.prepare_manual(index, path, cancel)?;
        let old = self.manual.insert(index, manual);
        if let Err(e) = self.select(index, true) {
            self.manual.remove(&index);
            if let Some(previous) = old {
                self.manual.insert(index, previous);
            }
            return Err(e);
        }
        Ok(())
    }

    pub fn clear_manual(&mut self, index: usize) {
        self.manual.remove(&index);
    }

    fn prepare_manual(&self, index: usize, path: &Path, cancel: &Cancel) -> Result<Manual> {
        cancel.check()?;
        let remote = self
            .description
            .files
            .get(index)
            .ok_or("Неизвестный файл.")?;
        let path = std::path::absolute(path)?;
        let meta = path.symlink_metadata()?;
        let size = meta.len();
        if is_link(&meta)
            || !meta.is_file()
            || !(1..=MAX_FILE).contains(&size)
            || remote.size().is_some_and(|expected| size != expected)
        {
            return Err(format!("Тип или размер файла не совпадает — {}", remote.label()).into());
        }
        let target = match &remote.source {
            Source::Modrinth(m) => m.path.clone(),
            Source::CurseForge(c) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or("Некорректное имя файла.")?;
                if c.name.as_deref().is_some_and(|expected| name != expected) {
                    return Err(format!("Ожидается файл {}", remote.label()).into());
                }
                let zip = archive::open(&path, cancel)?;
                let kind = if Kind::Mod.accepts(name) {
                    Kind::Mod
                } else if zip.index_for_name("pack.mcmeta").is_some() {
                    Kind::ResourcePack
                } else if zip
                    .file_names()
                    .any(|n| n.starts_with("shaders/") && !n.ends_with('/'))
                {
                    Kind::ShaderPack
                } else {
                    return Err("Выберите мод JAR, ресурспак или набор шейдеров ZIP.".into());
                };
                kind.path(name, true)?
            }
        };
        let checksum = downloads::sha256(&path, cancel)?;
        verify_remote(&path, remote, cancel)?;
        Ok(Manual {
            path,
            target,
            size,
            checksum,
        })
    }
}

fn verify_remote(path: &Path, remote: &Remote, cancel: &Cancel) -> Result<()> {
    for sum in remote.expected() {
        if !matches_file(path, &sum, remote.size(), cancel)? {
            return Err(format!("Контрольная сумма не совпадает — {}", remote.label()).into());
        }
    }
    if let Source::CurseForge(file) = &remote.source
        && let Some(md5) = &file.md5
    {
        // Legacy CurseForge metadata. The user-selected source is also pinned by SHA-256.
        let mut reader = File::open(path)?;
        let mut buffer = vec![0; 128 * 1024];
        let mut hash = Md5::new();
        loop {
            cancel.check()?;
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        if format!("{:x}", hash.finalize()) != *md5 {
            return Err(format!("Контрольная сумма MD5 не совпадает — {}", remote.label()).into());
        }
    }
    Ok(())
}
