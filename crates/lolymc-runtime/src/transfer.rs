//! Verified clones and read-only migration. Publish a new, discoverable record
//! only once all files have been copied to the destination volume and checked.
mod foreign;

use crate::{
    Result, content,
    downloads::{local_path, matches_file},
    launch::Cancel,
    storage::{self, Entry, atomic_write, exclusive, instance_dir, new_id},
    visuals,
    worlds::{Phase, Progress, rename_new, tree::Inventory},
};
use lolymc_core::{
    content::{Issue, Kind, Origin, analyze},
    install::Checksum,
    loader::Loader,
    transfer::{Mode, check_components, incompatible_mods},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    path::{Path, PathBuf},
};

const CHANGED: &str = "Состав или настройки сборки изменились. Проверьте копию заново.";

#[derive(Debug)]
enum Source {
    Local { root: PathBuf, entry: Box<Entry> },
    Foreign(foreign::Metadata),
}

#[derive(Debug)]
struct Managed {
    origin: Origin,
    sha256: String,
    size: u64,
}

#[derive(Debug)]
pub struct Plan {
    source: Source,
    directory: PathBuf,
    target: Option<Entry>,
    inventory: Inventory,
    managed: BTreeMap<String, Managed>,
    disable: BTreeSet<String>,
    cover: Option<Vec<u8>>,
    pub name: String,
    pub notes: Vec<String>,
    pub issues: Vec<Issue>,
    pub after_disabling: Vec<Issue>,
}

#[derive(Debug)]
pub enum Outcome {
    Created(Box<Entry>),
    Exported(PathBuf),
}

fn lock(dir: &Path) -> Result<File> {
    foreign::check_dir(dir)?;
    let guard = exclusive(&local_path(dir, ".lolymc.lock")?)
        .map_err(|e| format!("Сборка занята. Завершите игру или текущую операцию. {e}"))?;
    if local_path(dir, ".lolymc-content/journal.json")?.try_exists()?
        || local_path(dir, ".lolymc-mods-restore")?.try_exists()?
    {
        return Err(
            "Сначала откройте «Моды и ресурсы», чтобы восстановить прерванную операцию.".into(),
        );
    }
    Ok(guard)
}

impl Plan {
    pub fn duplicate(
        root: &Path,
        entry: &Entry,
        loader: Option<Loader>,
        cancel: &Cancel,
    ) -> Result<Self> {
        cancel.check()?;
        check_components(&entry.version, loader.as_ref())?;
        let directory = instance_dir(root, entry)?;
        let _guard = lock(&directory)?;
        let mut target = entry.clone();
        target.id = new_id();
        target.favorite = false;
        target.loader = loader;
        target.validate()?;
        let name = format!(
            "{} — копия",
            entry.name.chars().take(72).collect::<String>().trim_end()
        );
        let inventory = Inventory::game(&directory, Mode::Clone, cancel)?;
        let mut plan = Self {
            source: Source::Local { root: root.into(), entry: Box::new(entry.clone()) },
            directory,
            target: Some(target),
            inventory,
            name,
            notes: vec!["Копия сохранит миры, моды, скриншоты и настройки. История откатов, кэш и журналы останутся у исходной сборки.".into()],
            managed: BTreeMap::new(),
            disable: BTreeSet::new(),
            cover: None,
            issues: vec![],
            after_disabling: vec![],
        };
        plan.inspect_content(cancel)?;
        Ok(plan)
    }

    /// Selecting a legacy or unsupported configuration still allows a
    /// separate export. Never choose a different Minecraft version for it.
    pub fn import(chosen: &Path, personal_only: bool, cancel: &Cancel) -> Result<Self> {
        cancel.check()?;
        let metadata = foreign::Metadata::read(chosen)?;
        let description = metadata.describe();
        let directory = metadata.directory.clone();
        let target = description.entry.filter(|_| !personal_only);
        let mode = if target.is_some() {
            Mode::Import
        } else {
            Mode::Personal
        };
        let inventory = Inventory::game(&directory, mode, cancel)?;
        let mut notes = description.notes;
        let cover = if target.is_some() {
            match visuals::foreign_cover(&metadata.parent, description.icon.as_deref()) {
                Ok(data) => data,
                Err(err) => {
                    notes.push(format!("Обложка пропущена. {err}"));
                    None
                }
            }
        } else {
            notes.push("Будут скопированы только миры и скриншоты. Сохраните исходники перед открытием мира в более новой версии Minecraft.".into());
            None
        };
        let mut plan = Self {
            source: Source::Foreign(metadata),
            directory,
            target,
            inventory,
            name: description.name,
            notes,
            managed: BTreeMap::new(),
            disable: BTreeSet::new(),
            cover,
            issues: vec![],
            after_disabling: vec![],
        };
        plan.inspect_content(cancel)?;
        Ok(plan)
    }

    fn inspect_content(&mut self, cancel: &Cancel) -> Result<()> {
        let Some(target) = &self.target else {
            return Ok(());
        };
        let mut found = match &self.source {
            Source::Local { .. } => content::scan_locked(&self.directory, target, cancel)?,
            Source::Foreign(_) => content::scan_external(&self.directory, target, cancel)?,
        };
        let paths: BTreeSet<_> = self.inventory.files().map(|(p, _)| p).collect();
        found
            .files
            .retain(|file| paths.contains(file.path.as_str()));
        found.issues = analyze(target, &found.files);
        self.notes.extend(found.warnings.iter().cloned());
        if let Source::Local { entry, .. } = &self.source {
            self.disable = incompatible_mods(entry, target, &found);
        }
        let mut names: BTreeSet<_> = paths.iter().map(|p| p.to_lowercase()).collect();
        for file in &mut found.files {
            if self.disable.contains(&file.path) {
                if !names.insert(format!("{}.disabled", file.path).to_lowercase()) {
                    self.notes.push(format!(
                        "Уже существует {}.disabled. Переименуйте дубликаты перед отключением.",
                        file.path
                    ));
                    self.disable.remove(&file.path);
                } else {
                    file.enabled = false;
                }
            }
            self.managed.insert(
                file.path.clone(),
                Managed {
                    origin: if file.modified {
                        Origin::Local
                    } else {
                        file.origin.clone()
                    },
                    sha256: file.sha256.clone(),
                    size: file.size,
                },
            );
        }
        self.issues = found.issues;
        self.after_disabling = analyze(target, &found.files);
        Ok(())
    }

    pub fn source_entry(&self) -> Option<(&Path, &Entry)> {
        match &self.source {
            Source::Local { root, entry } => Some((root, entry)),
            Source::Foreign(_) => None,
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }
    pub fn target(&self) -> Option<&Entry> {
        self.target.as_ref()
    }
    pub fn files(&self) -> impl Iterator<Item = (&str, u64)> {
        self.inventory.files()
    }
    pub fn skipped(&self) -> usize {
        self.inventory.skipped
    }
    pub fn count(&self) -> u64 {
        self.inventory.files
    }
    pub fn bytes(&self) -> u64 {
        self.inventory.bytes
    }
    pub fn has_cover(&self) -> bool {
        self.cover.is_some()
    }
    pub fn incompatible(&self) -> &BTreeSet<String> {
        &self.disable
    }

    fn confirm_source(&self) -> Result<Option<File>> {
        match &self.source {
            Source::Local { root, entry } => {
                if self.directory != instance_dir(root, entry)? {
                    return Err(CHANGED.into());
                }
                Ok(Some(lock(&self.directory)?))
            }
            Source::Foreign(original) => {
                if &foreign::Metadata::read(&self.directory)? != original {
                    return Err(CHANGED.into());
                }
                Ok(None)
            }
        }
    }

    /// All mutations below are confined to a private, disposable directory.
    /// No history or pending transaction from the old instance is imported.
    fn finish(&self, dir: &Path, disable: bool, cancel: &Cancel) -> Result<()> {
        let mut origins = BTreeMap::new();
        for (path, file) in &self.managed {
            cancel.check()?;
            let src = local_path(dir, path)?;
            if !matches_file(
                &src,
                &Checksum::Sha256(file.sha256.clone()),
                Some(file.size),
                cancel,
            )? {
                return Err(CHANGED.into());
            }
            let name = if disable && self.disable.contains(path) {
                let name = format!("{path}.disabled");
                rename_new(&src, &local_path(dir, &name)?)?;
                name
            } else {
                path.clone()
            };
            origins.insert(name, file.origin.clone());
        }
        if self
            .files()
            .any(|(path, _)| Kind::parse(path).is_some() && !self.managed.contains_key(path))
        {
            return Err(CHANGED.into());
        }
        if let Some(cover) = &self.cover {
            atomic_write(&local_path(dir, ".lolymc-cover.png")?, cover)?;
        }
        if !origins.is_empty() {
            content::record_import(dir, origins, cancel)?;
        }
        Ok(())
    }

    pub fn apply(
        &self,
        root: &Path,
        name: &str,
        disable: bool,
        cancel: &Cancel,
        mut report: impl FnMut(Progress),
    ) -> Result<Outcome> {
        cancel.check()?;
        let _guard = self.confirm_source()?;
        let mut entry = self.target.clone();
        if let Some(target) = &mut entry {
            target.name = name.trim().into();
            target.validate()?;
        } else if self.count() == 0 {
            return Err("В этой сборке нет миров или скриншотов для переноса.".into());
        }
        if !root.is_absolute()
            || root
                .components()
                .any(|part| part == std::path::Component::ParentDir)
        {
            return Err("Выберите абсолютный путь к папке назначения.".into());
        }
        // Reject even an as-yet nonexistent subfolder below the source before
        // creating directories or a write probe, including via a symlink.
        let original = match &self.source {
            Source::Foreign(metadata) => &metadata.parent,
            Source::Local { .. } => &self.directory,
        }
        .canonicalize()?;
        let mut ancestor = root;
        while !ancestor.try_exists()? {
            ancestor = ancestor.parent().ok_or("Недоступна папка назначения.")?;
        }
        if ancestor.canonicalize()?.starts_with(&original) {
            return Err("Папка назначения не может находиться в исходной сборке.".into());
        }
        storage::ensure_root(root)?;
        let (parent, dest) = if let Some(target) = &entry {
            (local_path(root, "instances")?, instance_dir(root, target)?)
        } else {
            (root.to_owned(), root.join(format!("LolyMC-{}", new_id())))
        };
        if dest.try_exists()? {
            return Err("Папка назначения уже существует. Проверьте сборку заново.".into());
        }
        fs::create_dir_all(&parent)?;
        let stage = tempfile::Builder::new()
            .prefix(".transfer-")
            .tempdir_in(&parent)?;
        let dir = if let Some(target) = &entry {
            fs::create_dir(stage.path().join("instances"))?;
            instance_dir(stage.path(), target)?
        } else {
            stage.path().join("data")
        };
        self.inventory
            .copy(&self.directory, &dir, Phase::Copy, cancel, &mut report)?;
        if let Some(target) = &entry {
            self.finish(&dir, disable, cancel)?;
            storage::write_record(stage.path(), target)?;
        }
        if let Source::Foreign(original) = &self.source
            && &foreign::Metadata::read(&self.directory)? != original
        {
            return Err(CHANGED.into());
        }
        cancel.check()?;
        rename_new(&dir, &dest)?;
        Ok(match entry {
            Some(target) => Outcome::Created(Box::new(target)),
            None => Outcome::Exported(dest),
        })
    }
}
