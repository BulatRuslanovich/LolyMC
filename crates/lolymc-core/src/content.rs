//! Content identification and dependency checks. No filesystem, network or code loading.
mod check;
mod metadata;
mod versions;

use crate::{launch::safe_relative, loader::Kind as Loader};
pub use check::{Code, Issue, Severity, analyze};
pub use metadata::{Document, read_mod, read_pack};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Mod,
    ResourcePack,
    ShaderPack,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Self::Mod, Self::ResourcePack, Self::ShaderPack];
    pub fn folder(self) -> &'static str {
        match self {
            Self::Mod => "mods",
            Self::ResourcePack => "resourcepacks",
            Self::ShaderPack => "shaderpacks",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Mod => tr!(ui_mods),
            Self::ResourcePack => tr!(catalog_resources),
            Self::ShaderPack => tr!(content_shaders),
        }
    }
    pub fn supports(self, name: &str) -> bool {
        let ext = match self {
            Self::Mod => "jar",
            _ => "zip",
        };
        name.rsplit_once('.').is_some_and(|(stem, suffix)| {
            !stem.trim().is_empty() && suffix.eq_ignore_ascii_case(ext)
        })
    }
    pub fn accepts(self, name: &str) -> bool {
        !name.contains('/') && safe_relative(name) && self.supports(name)
    }
    pub fn path(self, file: &str, enabled: bool) -> Result<String, String> {
        if !self.accepts(file) {
            return Err(tr!(content_invalid_name_in_folder, [file], self.folder()));
        }
        Ok(format!(
            "{}/{}{}",
            self.folder(),
            file,
            if enabled { "" } else { ".disabled" }
        ))
    }
    /// Content files are immediate children of a managed folder, never arbitrary pack paths.
    pub fn parse(path: &str) -> Option<(Self, &str, bool)> {
        let (folder, file) = path.split_once('/')?;
        let kind = Self::ALL.into_iter().find(|k| k.folder() == folder)?;
        let name = file.strip_suffix(".disabled").unwrap_or(file);
        kind.accepts(name).then_some((kind, name, name == file))
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Mod => tr!(content_mod),
            Self::ResourcePack => tr!(content_resource_pack),
            Self::ShaderPack => tr!(content_shaders),
        })
    }
}

/// Remote file provenance, kept without API tokens or absolute paths.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum Origin {
    #[default]
    Local,
    Modrinth {
        project: String,
        version: String,
        url: String,
    },
    CurseForge {
        project: u64,
        file: u64,
    },
    Pack {
        url: String,
    },
}
impl Origin {
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::Modrinth { url, .. } | Self::Pack { url } => Some(url),
            _ => None,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Self::Local => tr!(catalog_local),
            Self::Modrinth { .. } => "Modrinth",
            Self::CurseForge { .. } => "CurseForge",
            Self::Pack { .. } => tr!(catalog_pack),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata {
    pub display_name: String,
    pub id: Option<String>,
    pub version: Option<String>,
    pub mods: Vec<Mod>,
    pub pack_format: Option<u32>,
    pub description: Option<String>,
    pub warnings: Vec<String>,
}
impl Metadata {
    pub fn named(name: &str) -> Self {
        Self {
            display_name: name.to_owned(),
            id: None,
            version: None,
            mods: vec![],
            pack_format: None,
            description: None,
            warnings: vec![],
        }
    }
    pub fn set_mods(&mut self, mods: Vec<Mod>) {
        if let Some(head) = mods.iter().find(|m| !m.embedded) {
            self.display_name = head.name.clone();
            self.id = Some(head.id.clone());
            self.description = head.description.clone();
            self.version = head.version.clone();
        }
        self.mods = mods;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mod {
    pub authors: Vec<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub homepage: Option<String>,
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub loader: Loader,
    pub embedded: bool,
    pub server_only: bool,
    pub provides: Vec<(String, Option<String>)>,
    pub dependencies: Vec<Dependency>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Required,
    Optional,
    Incompatible,
    Discouraged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependency {
    /// At least one alternative is needed by a required dependency.
    pub alternatives: Vec<Constraint>,
    pub relation: Relation,
    pub unless: Vec<Constraint>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constraint {
    pub id: String,
    pub requirement: Requirement,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Requirement {
    #[default]
    Any,
    Range(String),
    OneOf(Vec<Self>),
    All(Vec<Self>),
    Unknown,
}
impl Requirement {
    pub fn is_any(&self) -> bool {
        matches!(self, Self::Any)
    }
}
impl fmt::Display for Requirement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Any => f.write_str("*"),
            Self::Range(value) => f.write_str(value),
            Self::OneOf(items) | Self::All(items) => {
                let separator = if matches!(self, Self::All(_)) {
                    tr!(content_and)
                } else {
                    tr!(content_or)
                };
                for (idx, item) in items.iter().enumerate() {
                    if idx > 0 {
                        f.write_str(separator)?
                    }
                    write!(f, "{item}")?
                }
                Ok(())
            }
            Self::Unknown => f.write_str("?"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Relative to the instance, for example "mods/some-mod.jar.disabled".
    pub path: String,
    pub kind: Kind,
    pub enabled: bool,
    pub origin: Origin,
    pub modified: bool,
    pub sha256: String,
    pub size: u64,
    pub metadata: Metadata,
}

#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub files: Vec<Item>,
    pub issues: Vec<Issue>,
    pub warnings: Vec<String>,
    pub can_undo: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn managed_paths_only_contain_one_filename() {
        assert_eq!(
            Kind::parse("mods/Проверка.JAR.disabled"),
            Some((Kind::Mod, "Проверка.JAR", false))
        );
        for p in [
            "mods/foo.zip",
            "mods/../bar.jar",
            "mods/aux.jar",
            "mods/a.jar.disabled.disabled",
            "mods/Dir\\a.jar",
            "saves/m.jar",
            "mods/:name.jar",
            "resourcepacks/mod.jar",
            "shaderpacks/.zip",
        ] {
            assert!(Kind::parse(p).is_none(), "{p}")
        }
        assert_eq!(
            Kind::ShaderPack.path("Ocean.zip", false).unwrap(),
            "shaderpacks/Ocean.zip.disabled"
        );
    }
}
