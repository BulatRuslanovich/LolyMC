//! Map CurseForge metadata into the catalog's shared review and dependency model.
//! A missing download URL is never reconstructed from a file ID.
use super::*;
use serde::Deserialize;

pub const GAME: u64 = 432;
pub fn class(kind: Kind) -> u64 {
    match kind {
        Kind::Mod => 6,
        Kind::ResourcePack => 12,
        Kind::ShaderPack => 6552,
    }
}
pub fn loader(target: &Target, kind: Kind) -> Result<Option<u8>> {
    if kind != Kind::Mod {
        return Ok(None);
    }
    Ok(Some(
        match target.loader.ok_or("Choose a mod loader first")? {
            Loader::Fabric => 4,
            Loader::Forge => 1,
            Loader::Quilt => 5,
            Loader::NeoForge => 6,
        },
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mod {
    pub id: u64,
    game_id: u64,
    class_id: Option<u64>,
    name: String,
    summary: String,
    authors: Vec<Author>,
    download_count: f64,
    is_available: bool,
    allow_mod_distribution: Option<bool>,
}
#[derive(Deserialize)]
struct Author {
    name: String,
}
impl Mod {
    pub fn distributed(&self) -> bool {
        self.is_available && self.allow_mod_distribution == Some(true)
    }
    pub fn project(self) -> Result<Project> {
        let kind = Kind::ALL
            .into_iter()
            .find(|&k| Some(class(k)) == self.class_id)
            .ok_or("Unsupported CurseForge project")?;
        if self.id == 0 || self.game_id != GAME || !self.is_available {
            return Err("Unavailable CurseForge project".into());
        }
        Ok(Project {
            id: self.id.to_string(),
            project_type: provider_type(kind).into(),
            title: self.name,
            description: self.summary,
            author: self.authors.into_iter().next().map(|a| a.name),
            downloads: self.download_count as u64,
            icon_url: None,
            latest_version: None,
            client_side: "unknown".into(),
            body: String::new(),
        })
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    id: u64,
    game_id: u64,
    mod_id: u64,
    is_available: bool,
    file_name: String,
    display_name: String,
    release_type: u8,
    file_date: String,
    file_length: u64,
    download_url: Option<String>,
    game_versions: Vec<String>,
    hashes: Vec<Hash>,
    dependencies: Vec<Link>,
}
#[derive(Deserialize)]
struct Hash {
    algo: u8,
    value: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    mod_id: u64,
    relation_type: u8,
}

impl Release {
    pub fn select(self, target: &Target, project: &Project) -> Result<Selection> {
        let kind = project.kind()?;
        if self.game_id != GAME
            || self.id == 0
            || self.mod_id.to_string() != project.id
            || !self.is_available
            || !self.game_versions.contains(&target.game)
            || (kind == Kind::Mod
                && !target.loaders(kind)?.iter().any(|loader| {
                    self.game_versions
                        .iter()
                        .any(|v| v.eq_ignore_ascii_case(loader))
                }))
            || !kind.accepts(&self.file_name)
            || self.file_name.len() > 245
            || self.file_length == 0
            || self.file_length > 2 * 1024 * 1024 * 1024
            || self.dependencies.len() > 256
        {
            return Err("Incompatible CurseForge release".into());
        }
        let url = self.download_url.ok_or("Manual download required")?;
        let Some(path) = url
            .strip_prefix("https://edge.forgecdn.net/files/")
            .or_else(|| url.strip_prefix("https://mediafilez.forgecdn.net/files/"))
        else {
            return Err("Invalid CurseForge download host".into());
        };
        if url.len() > 4096
            || url.contains(['?', '#', '\\'])
            || url.chars().any(|c| c.is_control() || c.is_whitespace())
            || !crate::launch::safe_relative(path)
        {
            return Err("Invalid CurseForge download path".into());
        }
        let mut hashes = self.hashes.into_iter().filter(|h| h.algo == 1);
        let checksum = Checksum::Sha1(
            hashes
                .next()
                .ok_or("Missing CurseForge SHA-1")?
                .value
                .to_ascii_lowercase(),
        );
        if hashes.next().is_some() {
            return Err("Ambiguous CurseForge SHA-1".into());
        }
        let artifact = Artifact {
            path: format!("cache/curseforge/{}", checksum.hex()),
            url,
            size: self.file_length,
            checksum,
        };
        artifact.validate()?;
        let mut dependencies = vec![];
        for dep in self.dependencies {
            let dependency_type = match dep.relation_type {
                1 | 6 => Relation::Embedded,
                2 | 4 => Relation::Optional,
                3 => Relation::Required,
                5 => Relation::Incompatible,
                _ => return Err("Unknown CurseForge dependency".into()),
            };
            if dep.mod_id == 0 {
                return Err("Invalid dependency ID".into());
            }
            dependencies.push(Dependency {
                dependency_type,
                project_id: Some(dep.mod_id.to_string()),
                version_id: None,
                file_name: None,
            });
        }
        Ok(Selection {
            curse: Some((self.mod_id, self.id)),
            project: project.id.clone(),
            title: project.title.clone(),
            version: self.id.to_string(),
            number: self.display_name.chars().take(200).collect(),
            published: self.file_date,
            channel: match self.release_type {
                1 => "release",
                2 => "beta",
                3 => "alpha",
                _ => return Err("Unsupported channel".into()),
            }
            .into(),
            filename: self.file_name,
            kind,
            artifact,
            dependencies,
        })
    }
}
