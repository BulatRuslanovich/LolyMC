//! Public Modrinth v2 metadata and deterministic client-side compatibility rules.
//! Provider responses are untrusted. Only the desktop can render provider text.
pub mod curseforge;
mod resolve;

use crate::{
    content::{Kind, Origin},
    install::{Artifact, Checksum},
    instances::Entry,
    loader::{Kind as Loader, valid_token},
    packs::modrinth_ids,
};
pub use resolve::{Plan, Replacement, Request, Resolution, Resolver};
use serde::Deserialize;
use std::collections::HashSet;

type Result<T> = std::result::Result<T, String>;
pub const PAGE_SIZE: usize = 12;

pub fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|c| c.is_ascii_alphanumeric())
}

pub fn provider_type(kind: Kind) -> &'static str {
    match kind {
        Kind::Mod => "mod",
        Kind::ResourcePack => "resourcepack",
        Kind::ShaderPack => "shader",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    game: String,
    loader: Option<Loader>,
}

impl Target {
    pub fn from_entry(entry: &Entry) -> Result<Self> {
        if !valid_token(&entry.version) {
            return Err(tr!(modrinth_the_catalog_requires_an_exact).into());
        }
        Ok(Self {
            game: entry.version.clone(),
            loader: entry.loader.as_ref().map(|l| l.kind),
        })
    }

    pub fn game(&self) -> &str {
        &self.game
    }

    pub fn loaders(&self, kind: Kind) -> Result<Vec<&'static str>> {
        match kind {
            Kind::Mod => match self.loader {
                Some(Loader::Quilt) => Ok(vec!["quilt", "fabric"]),
                Some(loader) => Ok(vec![loader.id()]),
                None => Err(tr!(modrinth_choose_an_instance_with_a).into()),
            },
            Kind::ResourcePack => Ok(vec!["minecraft"]),
            // Iris and OptiFine are shader engines, not the instance's mod loader.
            Kind::ShaderPack => Ok(vec![]),
        }
    }

    pub fn facets(&self, kind: Kind) -> Result<Vec<Vec<String>>> {
        let mut groups = vec![
            vec![format!("project_type:{}", provider_type(kind))],
            vec![format!("versions:{}", self.game)],
            vec!["client_side!=unsupported".to_owned()],
        ];
        if kind == Kind::Mod {
            groups.push(
                self.loaders(kind)?
                    .into_iter()
                    .map(|id| format!("categories:{id}"))
                    .collect(),
            );
        }
        Ok(groups)
    }

    pub fn select(&self, project: &Project, version: Version) -> Result<Selection> {
        let kind = project.kind()?;
        let loaders = self.loaders(kind)?;
        if version.project_id != project.id
            || !valid_id(&version.id)
            || !matches!(version.status.as_str(), "listed" | "unlisted")
            || !matches!(version.version_type.as_str(), "release" | "beta" | "alpha")
            || !version.game_versions.contains(&self.game)
            || (!loaders.is_empty()
                && !version
                    .loaders
                    .iter()
                    .any(|id| loaders.contains(&id.as_str())))
        {
            return Err(tr!(
                modrinth_version_is_incompatible_with_this,
                version.version_number
            ));
        }
        if version.dependencies.len() > 256 {
            return Err(tr!(modrinth_too_many_dependencies_in_one).into());
        }
        let mut primaries = version.files.iter().filter(|file| file.primary);
        let file = primaries
            .next()
            .or({
                if let [file] = version.files.as_slice() {
                    Some(file)
                } else {
                    None
                }
            })
            .ok_or(tr!(modrinth_no_main_file_specified_for))?;
        if primaries.next().is_some()
            || !kind.accepts(&file.filename)
            || file.filename.len() > 245
            || file.size == 0
            || file.size > 2 * 1024 * 1024 * 1024
            || file.url.len() > 4096
            || file.url.contains(['?', '#', '\\'])
            || file
                .url
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
            || modrinth_ids(&file.url) != Some((project.id.as_str(), version.id.as_str()))
        {
            return Err(tr!(modrinth_invalid_modrinth_file_or_url).into());
        }
        let checksum = Checksum::Sha512(file.hashes.sha512.to_ascii_lowercase());
        let artifact = Artifact {
            path: format!("cache/modrinth/{}", checksum.hex()),
            url: file.url.clone(),
            size: file.size,
            checksum,
        };
        artifact.validate()?;
        Ok(Selection {
            curse: None,
            project: project.id.clone(),
            title: project.title.clone(),
            version: version.id,
            number: version.version_number,
            channel: version.version_type,
            published: version.date_published,
            filename: file.filename.clone(),
            kind,
            artifact,
            dependencies: version.dependencies,
        })
    }

    /// The API may return a mix of old, incompatible, archived or alternate files.
    /// Always filter locally, even when loader and game parameters were sent.
    pub fn choices(&self, project: &Project, versions: Vec<Version>) -> Result<Vec<Selection>> {
        self.loaders(project.kind()?)?;
        let mut choices = Vec::new();
        let mut seen = HashSet::new();
        for version in versions {
            if version.status == "listed"
                && let Ok(v) = self.select(project, version)
                && seen.insert(v.version.clone())
            {
                choices.push(v);
            }
        }
        choices.sort_by(|a, b| b.published.cmp(&a.published));
        Ok(choices)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Search {
    pub hits: Vec<Project>,
    pub total_hits: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Project {
    #[serde(alias = "project_id")]
    pub id: String,
    pub project_type: String,
    pub title: String,
    pub description: String,
    pub client_side: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub latest_version: Option<String>,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub body: String,
}
impl Project {
    pub fn kind(&self) -> Result<Kind> {
        if !valid_id(&self.id) || self.client_side == "unsupported" {
            return Err(tr!(modrinth_project_unavailable_for_clients).into());
        }
        Kind::ALL
            .into_iter()
            .find(|&k| provider_type(k) == self.project_type)
            .ok_or_else(|| tr!(modrinth_unsupported_project_type, self.project_type))
    }
}
#[derive(Debug, Clone, Deserialize)]
pub struct Version {
    pub id: String,
    pub project_id: String,
    version_number: String,
    version_type: String,
    date_published: String,
    status: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    files: Vec<File>,
    dependencies: Vec<Dependency>,
}
#[derive(Debug, Clone, Deserialize)]
struct File {
    filename: String,
    url: String,
    size: u64,
    primary: bool,
    hashes: Hashes,
}
#[derive(Debug, Clone, Deserialize)]
struct Hashes {
    sha512: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Dependency {
    dependency_type: Relation,
    project_id: Option<String>,
    version_id: Option<String>,
    file_name: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Relation {
    Required,
    Optional,
    Incompatible,
    Embedded,
}

#[derive(Debug, Clone)]
pub struct Selection {
    curse: Option<(u64, u64)>,
    pub project: String,
    pub title: String,
    pub version: String,
    pub number: String,
    pub channel: String,
    pub published: String,
    pub filename: String,
    pub kind: Kind,
    pub artifact: Artifact,
    dependencies: Vec<Dependency>,
}
impl Selection {
    pub fn stable(&self) -> bool {
        self.channel == "release"
    }
    pub fn origin(&self) -> Origin {
        if let Some((project, file)) = self.curse {
            return Origin::CurseForge { project, file };
        }
        Origin::Modrinth {
            project: self.project.clone(),
            version: self.version.clone(),
            url: self.artifact.url.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
