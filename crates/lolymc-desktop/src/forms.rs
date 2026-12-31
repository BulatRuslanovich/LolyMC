use lolymc_core::{
    instances::{Entry, valid_id, validate_memory},
    launch::offline_id,
    loader::{Kind, Loader},
};
use lolymc_runtime::{
    Result,
    storage::{Appearance, Library, new_id},
};
use std::path::Path;

#[derive(Debug, Clone)]
pub enum Change {
    Name(String),
    Version(String),
    Loader(Option<Kind>),
    LoaderVersion(String),
    Group(String),
    Root(String),
    Java(String),
    Memory(String),
    Limit(String),
    Profile(String),
    Jvm(String),
    Advanced,
    Motion(bool),
    English(bool),
    Appearance(Appearance),
    CheckUpdates(bool),
}
#[derive(Default, Clone)]
pub struct Form {
    pub name: String,
    pub version: String,
    pub kind: Option<Kind>,
    pub loader_version: String,
    pub group: String,
    pub root: String,
    pub java: String,
    pub memory: String,
    pub limit: String,
    pub profile: String,
    pub jvm: String,
    pub advanced: bool,
    pub reduced_motion: bool,
    pub english: bool,
    pub appearance: Appearance,
    pub check_updates: bool,
}

fn options(raw: &str) -> Vec<String> {
    raw.split_whitespace().map(str::to_owned).collect()
}

fn validate_root(path: &str) -> Result<()> {
    if !Path::new(path).is_absolute() || path.contains(if cfg!(windows) { ';' } else { ':' }) {
        return Err(tr!(forms_enter_an_absolute_data_path).into());
    }
    Ok(())
}

impl Form {
    pub fn edit(&mut self, change: Change) {
        match change {
            Change::Name(v) => self.name = v,
            Change::Version(v) => {
                if self.version != v.trim() {
                    self.loader_version.clear()
                }
                self.version = v.trim().to_owned();
            }
            Change::Loader(kind) => {
                if self.kind != kind {
                    self.loader_version.clear()
                }
                self.kind = kind;
            }
            Change::LoaderVersion(v) => self.loader_version = v.trim().to_string(),
            Change::Group(v) => self.group = v,
            Change::Root(v) => self.root = v,
            Change::Java(v) => self.java = v,
            Change::Memory(v) => self.memory = v,
            Change::Limit(v) => self.limit = v,
            Change::Profile(v) => self.profile = v,
            Change::Jvm(v) => self.jvm = v,
            Change::English(en) => self.english = en,
            Change::Appearance(theme) => self.appearance = theme,
            Change::CheckUpdates(enabled) => self.check_updates = enabled,
            Change::Motion(enabled) => self.reduced_motion = !enabled,
            Change::Advanced => self.advanced = !self.advanced,
        }
    }
    pub fn from_instance(item: &Entry) -> Self {
        Self {
            name: item.name.clone(),
            version: item.version.clone(),
            kind: item.loader.as_ref().map(|l| l.kind),
            loader_version: item
                .loader
                .as_ref()
                .map(|l| l.version.clone())
                .unwrap_or_default(),
            group: item.group.clone(),
            root: item.root.clone(),
            java: item.overrides.java.clone(),
            memory: item
                .overrides
                .memory_mib
                .map(|m| m.to_string())
                .unwrap_or_default(),
            profile: item.overrides.profile.clone(),
            jvm: item.overrides.jvm.join(" "),
            advanced: true,
            ..Default::default()
        }
    }
    pub fn from_library(data: &Library) -> Self {
        Self {
            profile: data.nick.clone(),
            reduced_motion: data.reduced_motion,
            english: data.english,
            appearance: data.appearance,
            check_updates: data.check_updates,
            root: data.root.clone(),
            java: data.java.clone(),
            memory: data.memory_mib.to_string(),
            limit: data.limit_kib.to_string(),
            jvm: data.jvm.join(" "),
            ..Default::default()
        }
    }
    fn memory_limit(&self) -> Result<u32> {
        let value = self
            .memory
            .trim()
            .parse::<u32>()
            .map_err(|_| tr!(forms_enter_memory_in_mib))?;
        validate_memory(value)?;
        Ok(value)
    }
    pub fn instance(&self, existing: Option<&Entry>) -> Result<Entry> {
        if self.name.trim().is_empty() || self.name.trim().chars().count() > 80 {
            return Err(tr!(forms_enter_a_name_of_up).into());
        }
        if !valid_id(&self.version) {
            return Err(tr!(forms_enter_a_minecraft_version).into());
        }
        let mut item = existing
            .cloned()
            .unwrap_or_else(|| Entry::new(new_id(), self.name.clone(), self.version.clone()));
        item.name = self.name.trim().into();
        item.group = self.group.trim().into();
        if existing.is_none() {
            if let Some(kind) = self.kind {
                item.loader = Some(
                    Loader::new(kind, &self.loader_version)
                        .map_err(|_| tr!(forms_choose_an_exact_version, [kind]))?,
                );
            }
            if !self.root.trim().is_empty() {
                validate_root(self.root.trim())?;
            }
            item.root = self.root.trim().into();
        }
        item.overrides.java = self.java.trim().into();
        item.overrides.profile = self.profile.trim().into();
        item.overrides.memory_mib = if self.memory.trim().is_empty() {
            None
        } else {
            Some(self.memory_limit()?)
        };
        item.overrides.jvm = options(&self.jvm);
        item.validate()?;
        Ok(item)
    }
    pub fn apply_defaults(&self, library: &Library, first: bool) -> Result<Library> {
        let root = self.root.trim();
        validate_root(root)?;
        let nick = self.profile.trim();
        offline_id(nick)?;
        let mut next = library.clone();
        if root != library.root {
            // Moving the default must not silently switch existing worlds to another disk.
            for entry in &mut next.instances {
                if entry.root.is_empty() {
                    entry.root = library.root.clone()
                }
            }
        }
        next.root = root.into();
        next.reduced_motion = self.reduced_motion;
        next.english = self.english;
        next.appearance = self.appearance;
        next.check_updates = self.check_updates;
        next.nick = nick.into();
        if first {
            next.profiles.clear()
        }
        if !next.profiles.contains(&next.nick) {
            next.profiles.push(next.nick.clone())
        }
        next.java = match self.java.trim() {
            "" => "auto".to_owned(),
            s => s.into(),
        };
        next.memory_mib = self.memory_limit()?;
        next.limit_kib = self
            .limit
            .trim()
            .parse()
            .map_err(|_| tr!(forms_enter_a_whole_number_in))?;
        next.jvm = options(&self.jvm);
        next.validate()?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_root_keeps_old_worlds_in_place() {
        let root = if cfg!(windows) { "C:/Games" } else { "/games" };
        let mut data = Library::new(root.into());
        data.instances
            .push(Entry::new("first".into(), "Example".into(), "1.21".into()));
        let mut form = Form::from_library(&data);
        form.root = format!("{root}/new");
        let next = form.apply_defaults(&data, false).unwrap();
        assert_eq!(next.instances[0].root, root);
        assert_ne!(next.root, root);
    }
    #[test]
    fn same_version_yields_distinct_ids() {
        let form = Form {
            name: "Ваниль".into(),
            version: "26.3".into(),
            ..Form::default()
        };
        let first = form.instance(None).unwrap();
        let other = form.instance(None).unwrap();
        assert_ne!(first.id, other.id);
        assert_eq!(
            first,
            Form::from_instance(&first).instance(Some(&first)).unwrap()
        );
    }
}

#[cfg(test)]
mod loader_tests {
    use super::*;
    #[test]
    fn loader_version_is_pinned_and_invalidated_on_game_change() {
        let mut f = Form {
            name: "Test".into(),
            version: "1.21.1".into(),
            ..Form::default()
        };
        f.edit(Change::Loader(Some(Kind::Fabric)));
        assert!(f.instance(None).is_err());
        f.edit(Change::LoaderVersion("0.20.1".into()));
        let item = f.instance(None).unwrap();
        assert_eq!(item.loader.as_ref().unwrap().version, "0.20.1");
        assert_eq!(
            Form::from_instance(&item).instance(Some(&item)).unwrap(),
            item
        );
        f.edit(Change::Version("1.20.1".into()));
        assert!(f.instance(None).is_err());
    }
}

#[test]
fn appearance_language_and_updates_only_change_after_save() {
    let root = if cfg!(windows) { "C:/Games" } else { "/games" };
    let data = Library::new(root.into());
    let mut form = Form::from_library(&data);
    form.edit(Change::Appearance(Appearance::Mint));
    form.edit(Change::English(true));
    form.edit(Change::CheckUpdates(true));
    assert!(!data.english && !data.check_updates);
    assert_eq!(data.appearance, Appearance::Lavender);
    let next = form.apply_defaults(&data, false).unwrap();
    let saved = Form::from_library(&next);
    assert!(saved.english && saved.check_updates);
    assert_eq!(saved.appearance, Appearance::Mint);
}
