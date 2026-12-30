use super::{Dependency, Origin, Relation, Result, Selection, valid_id};
use crate::content::{Inventory, Item};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const MAX_PROJECTS: usize = 64;
const MAX_TOTAL: u64 = 4 * 1024 * 1024 * 1024;

/// A single outstanding metadata lookup. A specific version always wins over
/// an unconstrained dependency that is still in the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Project(String),
    Version(String),
}

#[derive(Debug)]
pub enum Resolution {
    Need(Request),
    Complete(Plan),
}

#[derive(Debug, Clone)]
pub struct Plan {
    /// The selected project comes first. Existing dependencies are reused
    /// unless an explicit version pin requires a reviewed change.
    pub files: Vec<Selection>,
    pub notes: Vec<String>,
    replacements: BTreeMap<String, Replacement>,
    initial: BTreeMap<String, FileState>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub path: String,
    pub version: String,
    pub enabled: bool,
    sha256: String,
}

impl Replacement {
    pub fn from_item(file: &Item) -> Option<Self> {
        let Origin::Modrinth { version, .. } = &file.origin else {
            return None;
        };
        (!file.modified).then(|| Self {
            path: file.path.clone(),
            version: version.clone(),
            enabled: file.enabled,
            sha256: file.sha256.clone(),
        })
    }

    pub fn still_installed(&self, inventory: &Inventory) -> bool {
        inventory
            .files
            .iter()
            .find(|f| f.path == self.path)
            .and_then(Self::from_item)
            .as_ref()
            == Some(self)
    }
}

/// Keep only the identity and provenance of each local file, not its full
/// descriptor. Recheck even files which were *not* downloaded: a satisfied
/// dependency might have been toggled or removed while the request ran.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileState {
    sha256: String,
    origin: Origin,
    modified: bool,
    enabled: bool,
}

fn snapshot(inventory: &Inventory) -> BTreeMap<String, FileState> {
    inventory
        .files
        .iter()
        .map(|item| {
            (
                item.path.clone(),
                FileState {
                    sha256: item.sha256.clone(),
                    origin: item.origin.clone(),
                    modified: item.modified,
                    enabled: item.enabled,
                },
            )
        })
        .collect()
}
impl Plan {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.artifact.size).sum()
    }

    pub fn replacement(&self, project: &str) -> Option<&Replacement> {
        self.replacements.get(project)
    }

    pub fn check_inventory(&self, inventory: &Inventory) -> Result<()> {
        if self.initial != snapshot(inventory) {
            return Err(
                "Состав сборки изменился. Выберите версию заново, чтобы проверить зависимости."
                    .into(),
            );
        }
        Ok(())
    }
}

impl Dependency {
    fn label(&self) -> &str {
        self.file_name
            .as_deref()
            .or(self.project_id.as_deref())
            .or(self.version_id.as_deref())
            .unwrap_or("без имени")
    }
    fn matches(&self, project: &str, version: &str) -> bool {
        (self.project_id.is_some() || self.version_id.is_some())
            && self.project_id.as_ref().is_none_or(|p| p == project)
            && self.version_id.as_ref().is_none_or(|v| v == version)
    }
}

pub struct Resolver<'a> {
    plan: Plan,
    installed: BTreeMap<&'a str, Vec<(&'a str, &'a Item)>>,
    occupied: BTreeMap<String, Vec<&'a str>>,
    reused: BTreeSet<String>,
    pins: BTreeMap<String, String>,
    queue: VecDeque<Dependency>,
    conflicts: Vec<Dependency>,
    notes: BTreeSet<String>,
    pending: Option<Dependency>,
    replay: BTreeMap<String, Selection>,
    revisions: usize,
}

impl<'a> Resolver<'a> {
    pub fn new(
        selected: Selection,
        replace: Option<String>,
        inventory: &'a Inventory,
    ) -> Result<Self> {
        let mut this = Self {
            plan: Plan {
                files: vec![],
                notes: vec![],
                replacements: BTreeMap::new(),
                initial: snapshot(inventory),
            },
            installed: BTreeMap::new(),
            occupied: BTreeMap::new(),
            reused: BTreeSet::new(),
            pins: BTreeMap::new(),
            queue: VecDeque::new(),
            conflicts: vec![],
            notes: BTreeSet::new(),
            pending: None,
            replay: BTreeMap::new(),
            revisions: 0,
        };
        for file in &inventory.files {
            let path = file.path.strip_suffix(".disabled").unwrap_or(&file.path);
            this.occupied
                .entry(path.to_lowercase())
                .or_default()
                .push(&file.path);
            if let Origin::Modrinth {
                project, version, ..
            } = &file.origin
            {
                this.installed
                    .entry(project)
                    .or_default()
                    .push((version, file));
            }
        }
        let current = this.installed.get(selected.project.as_str());
        match (&replace, current.map(Vec::as_slice)) {
            (Some(path), Some([(_, file)]))
                if file.path == *path && file.kind == selected.kind && !file.modified => {}
            (Some(_), _) => {
                return Err(
                    "Исходный файл изменён, перемещён или не соответствует проекту.".into(),
                );
            }
            (None, Some(_)) => {
                return Err(
                    "Проект уже установлен. Откройте его в списке файлов для смены версии.".into(),
                );
            }
            (None, None) => {}
        }
        this.add(selected)?;
        Ok(this)
    }

    fn add(&mut self, file: Selection) -> Result<()> {
        if self.plan.files.len() >= MAX_PROJECTS
            || self.plan.bytes() + file.artifact.size > MAX_TOTAL
        {
            return Err("Слишком много обязательных зависимостей или превышен лимит 4 ГиБ.".into());
        }
        if self.plan.files.iter().any(|other| {
            other.kind == file.kind && other.filename.to_lowercase() == file.filename.to_lowercase()
        }) {
            return Err(format!("Два проекта используют имя {}.", file.filename));
        }
        if let Some(items) = self.installed.get(file.project.as_str()) {
            let [(version, item)] = items.as_slice() else {
                return Err(format!("Несколько файлов проекта {}.", file.title));
            };
            if item.modified || item.kind != file.kind {
                return Err(format!("Замена недоступна — {}.", item.path));
            }
            if *version == file.version {
                return Err(format!("Эта версия уже установлена — {}.", item.path));
            }
            self.reused.remove(&item.path);
            let previous = Replacement::from_item(item).ok_or("Недоступный источник файла.")?;
            self.plan
                .replacements
                .insert(file.project.clone(), previous);
        }
        let destination = file.kind.path(&file.filename, true)?;
        let previous = self
            .plan
            .replacement(&file.project)
            .map(|p| p.path.as_str());
        if let Some(paths) = self.occupied.get(&destination.to_lowercase())
            && let Some(path) = paths.iter().find(|&&path| Some(path) != previous)
        {
            return Err(format!(
                "Имя занято файлом {path}. Проверьте его в списке файлов."
            ));
        }
        for dep in file.dependencies.iter().cloned() {
            if dep.project_id.as_deref().is_some_and(|id| !valid_id(id))
                || dep.version_id.as_deref().is_some_and(|id| !valid_id(id))
            {
                return Err("Некорректный идентификатор зависимости.".into());
            }
            match dep.dependency_type {
                Relation::Required if dep.version_id.is_some() => self.queue.push_front(dep),
                Relation::Required if dep.project_id.is_some() => self.queue.push_back(dep),
                Relation::Required => {
                    return Err(format!("Потребуется установить вручную — {}.", dep.label()));
                }
                Relation::Incompatible => self.conflicts.push(dep),
                Relation::Optional => {
                    self.notes
                        .insert(format!("Необязательная зависимость — {}.", dep.label()));
                }
                Relation::Embedded => {}
            }
        }
        self.plan.files.push(file);
        Ok(())
    }

    fn accept(&mut self, dep: &Dependency, file: Selection) -> Result<()> {
        // An answer to a project lookup is a candidate, not an exact requirement.
        if self.satisfied(&file.project, dep.version_id.as_deref())? {
            return Ok(());
        }
        if !self.plan.files.iter().any(|f| f.project == file.project) {
            return self.add(file);
        }

        // A later branch pinned a different version of an automatic candidate.
        // Revisit reachable edges only. The discarded version may have introduced
        // downloads, removals, optional notes and incompatibilities of its own.
        if self.revisions >= MAX_PROJECTS {
            return Err("Не удалось согласовать версии зависимостей.".into());
        }
        self.revisions += 1;
        let mut selected = std::mem::take(&mut self.plan.files).into_iter();
        let root = selected.next().ok_or("Не выбран основной файл.")?;
        self.replay = selected.map(|f| (f.project.clone(), f)).collect();
        self.replay.insert(file.project.clone(), file);
        self.plan.replacements.clear();
        self.reused.clear();
        self.pins.clear();
        self.queue.clear();
        self.conflicts.clear();
        self.notes.clear();
        self.add(root)
    }

    /// Drive the pure resolver with one answer at a time. Each pass visits a
    /// project once. Bound revisions separately in case of oscillating pins.
    pub fn advance(&mut self, answer: Option<Selection>) -> Result<Resolution> {
        match (self.pending.take(), answer) {
            (None, None) => {}
            (Some(dep), Some(file)) if dep.matches(&file.project, &file.version) => {
                self.accept(&dep, file)?;
            }
            _ => return Err("Ответ каталога не совпал с запрошенной зависимостью.".into()),
        }
        while let Some(dep) = self.queue.pop_front() {
            if let Some(project) = &dep.project_id
                && self.satisfied(project, dep.version_id.as_deref())?
            {
                continue;
            }
            if let Some(project) = &dep.project_id
                && self
                    .replay
                    .get(project)
                    .is_some_and(|f| dep.matches(project, &f.version))
                && let Some(file) = self.replay.remove(project)
            {
                self.accept(&dep, file)?;
                continue;
            }
            let request = match (&dep.version_id, &dep.project_id) {
                (Some(id), _) => Request::Version(id.clone()),
                (None, Some(id)) => Request::Project(id.clone()),
                _ => return Err("Для зависимости нет идентификатора.".into()),
            };
            self.pending = Some(dep);
            return Ok(Resolution::Need(request));
        }
        for dep in &self.conflicts {
            let conflict = self
                .plan
                .files
                .iter()
                .any(|f| dep.matches(&f.project, &f.version))
                || self.installed.iter().any(|(id, entries)| {
                    !self.plan.replacements.contains_key(*id)
                        && entries.iter().any(|(v, f)| f.enabled && dep.matches(id, v))
                });
            if conflict {
                return Err(format!(
                    "Modrinth указывает несовместимость с {}.",
                    dep.label()
                ));
            }
        }
        self.plan.notes = self.notes.iter().cloned().collect();
        self.plan.notes.extend(
            self.reused
                .iter()
                .map(|path| format!("Уже установлено — {path}.")),
        );
        Ok(Resolution::Complete(self.plan.clone()))
    }

    fn satisfied(&mut self, project: &str, version: Option<&str>) -> Result<bool> {
        if let Some(version) = version
            && let Some(old) = self.pins.insert(project.to_owned(), version.to_owned())
            && old != version
        {
            return Err(format!("Требуются разные версии проекта {project}."));
        }
        if let Some(selected) = self.plan.files.iter().find(|f| f.project == project) {
            if version.is_some_and(|v| v != selected.version) {
                if self.plan.files[0].project != project {
                    return Ok(false);
                }
                return Err(format!("Требуются разные версии проекта {project}."));
            }
            return Ok(true);
        }
        let Some(items) = self.installed.get(project) else {
            return Ok(false);
        };
        let [(current, item)] = items.as_slice() else {
            return Err(format!("Найдено несколько файлов зависимости {project}."));
        };
        if !item.enabled || item.modified {
            return Err(format!(
                "Проверьте зависимость {}. Файл отключён или изменён вручную.",
                item.path
            ));
        }
        if version.is_some_and(|v| v != *current) {
            return Ok(false);
        }
        self.reused.insert(item.path.clone());
        Ok(true)
    }
}
