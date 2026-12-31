//! Public, read-only Modrinth API. Catalog requests are made only in response
//! to user actions. No tokens or provider responses are persisted in instances.
mod curseforge;
use crate::{
    Result,
    content::{self, Input, Operation},
    downloads::{self, Transfer, get_bytes_cancel, local_path},
    launch::{Cancel, Progress},
    storage::Entry,
};
use lolymc_core::{
    content::{Inventory, Kind},
    modrinth::{
        PAGE_SIZE, Plan, Project, Request, Resolution, Resolver, Search, Selection, Target,
        Version, valid_id,
    },
};
use reqwest::blocking::Client;
use serde::de::DeserializeOwned;
use std::{collections::BTreeMap, fmt, path::Path};
use url::Url;

const API: &str = "https://api.modrinth.com/v2/";
const MAX_JSON: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Order {
    #[default]
    Relevance,
    Downloads,
    Updated,
    Newest,
}
impl Order {
    pub const ALL: [Self; 4] = [
        Self::Relevance,
        Self::Downloads,
        Self::Updated,
        Self::Newest,
    ];
    fn key(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Downloads => "downloads",
            Self::Updated => "updated",
            Self::Newest => "newest",
        }
    }
}
impl fmt::Display for Order {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Relevance => tr!(catalog_relevance),
            Self::Downloads => tr!(catalog_downloads),
            Self::Updated => tr!(catalog_updated),
            Self::Newest => tr!(catalog_newest),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Details {
    pub project: Project,
    pub choices: Vec<Selection>,
}

pub struct Catalog {
    client: Client,
    curse: Option<curseforge::Api>,
    base: Url,
    target: Target,
    cancel: Cancel,
}

fn limit_display(project: &mut Project) {
    project.title = project.title.chars().take(256).collect();
    project.description = project.description.chars().take(4096).collect();
    project.author = project
        .author
        .take()
        .map(|author| author.chars().take(128).collect());
    project.icon_url = project.icon_url.take().filter(|url| url.len() <= 2048);
    project.latest_version = project.latest_version.take().filter(|id| valid_id(id));
}

impl Catalog {
    pub fn new(target: Target, cancel: Cancel) -> Result<Self> {
        Ok(Self {
            client: downloads::client()?,
            curse: None,
            base: Url::parse(API)?,
            target,
            cancel,
        })
    }

    pub fn curseforge(mut self, config: &Path) -> Result<Self> {
        self.curse = Some(curseforge::Api::open(config)?);
        Ok(self)
    }
    fn get<T: DeserializeOwned>(&self, url: &Url) -> Result<T> {
        let data = get_bytes_cancel(&self.client, url.as_str(), MAX_JSON, &self.cancel)?;
        self.cancel.check()?;
        serde_json::from_slice(&data)
            .map_err(|e| tr!(modrinth_invalid_modrinth_metadata, [e]).into())
    }

    pub fn search(&self, query: &str, kind: Kind, order: Order, offset: usize) -> Result<Search> {
        if query.chars().count() > 200 || query.chars().any(char::is_control) {
            return Err(tr!(modrinth_enter_up_to_200_characters).into());
        }
        if let Some(api) = &self.curse {
            return api.search(&self.target, &self.cancel, query, kind, order, offset);
        }
        let mut url = self.base.join("search")?;
        let facets = serde_json::to_string(&self.target.facets(kind)?)?;
        url.query_pairs_mut()
            .append_pair("query", query.trim())
            .append_pair("facets", &facets)
            .append_pair("index", order.key())
            .append_pair("limit", &PAGE_SIZE.to_string())
            .append_pair("offset", &offset.to_string());
        let mut results: Search = self.get(&url)?;
        results.hits.truncate(PAGE_SIZE);
        results.hits.retain(|p| p.kind() == Ok(kind));
        for project in &mut results.hits {
            limit_display(project);
            project.body = String::new();
        }
        Ok(results)
    }

    fn project(&self, id: &str) -> Result<Project> {
        if !valid_id(id) {
            return Err(tr!(modrinth_invalid_modrinth_project_id).into());
        }
        let mut project: Project = self.get(&self.base.join(&format!("project/{id}"))?)?;
        if project.id != id {
            return Err(tr!(modrinth_modrinth_returned_another_project).into());
        }
        project.kind()?;
        // Never keep a large Markdown document alive for a whole dependency graph.
        limit_display(&mut project);
        project.body = project.body.chars().take(16_000).collect();
        Ok(project)
    }

    pub fn details(&self, id: &str) -> Result<Details> {
        if let Some(api) = &self.curse {
            return api.details(&self.target, &self.cancel, id);
        }
        let project = self.project(id)?;
        let loaders = self.target.loaders(project.kind()?)?;
        let mut url = self.base.join(&format!("project/{id}/version"))?;
        url.query_pairs_mut()
            .append_pair(
                "game_versions",
                &serde_json::to_string(&[self.target.game()])?,
            )
            .append_pair("include_changelog", "false");
        if !loaders.is_empty() {
            url.query_pairs_mut()
                .append_pair("loaders", &serde_json::to_string(&loaders)?);
        }
        let versions: Vec<Version> = self.get(&url)?;
        let choices = self.target.choices(&project, versions)?;
        Ok(Details { project, choices })
    }

    fn pinned(&self, id: &str) -> Result<Selection> {
        if !valid_id(id) {
            return Err(tr!(modrinth_invalid_modrinth_version_id).into());
        }
        let version: Version = self.get(&self.base.join(&format!("version/{id}"))?)?;
        if version.id != id {
            return Err(tr!(modrinth_modrinth_returned_a_different_dependency).into());
        }
        let project = self.project(&version.project_id)?;
        Ok(self.target.select(&project, version)?)
    }

    /// The caller has already selected the main version. Resolve all required
    /// dependencies before requesting any binary, never follow optional edges.
    pub fn resolve(
        &self,
        selected: Selection,
        replace: Option<String>,
        inventory: &Inventory,
        previews: bool,
    ) -> Result<Plan> {
        let mut resolver = Resolver::new(selected, replace, inventory)?;
        let mut answer = None;
        let mut pinned = BTreeMap::<String, Selection>::new();
        loop {
            self.cancel.check()?;
            match resolver.advance(answer)? {
                Resolution::Complete(plan) => return Ok(plan),
                Resolution::Need(Request::Version(id)) => {
                    let file = match pinned.get(&id) {
                        Some(file) => file.clone(),
                        None => {
                            let file = self.pinned(&id)?;
                            pinned.insert(id, file.clone());
                            file
                        }
                    };
                    if !previews && !file.stable() {
                        return Err(
                            tr!(modrinth_requires_a_prerelease_enable_beta, file.title).into()
                        );
                    }
                    answer = Some(file);
                }
                Resolution::Need(Request::Project(id)) => {
                    let details = self.details(&id)?;
                    let title = details.project.title;
                    let best = details
                        .choices
                        .into_iter()
                        .find(|f| f.stable() || previews)
                        .ok_or_else(|| {
                            tr!(modrinth_no_compatible_version_of_dependency, [title])
                        })?;
                    answer = Some(best);
                }
            }
        }
    }
}

/// Verify downloads, then revalidate dependency decisions against the same
/// locked inventory that supplies the final preview. No instance files are
/// installed until the user confirms that preview.
pub fn prepare(
    root: &Path,
    entry: &Entry,
    plan: &Plan,
    limit_kib: u32,
    cancel: &Cancel,
    mut progress: impl FnMut(Progress),
) -> Result<content::Plan> {
    let inputs = cache(root, plan, limit_kib, cancel, |event| {
        progress(Progress::Download(event))
    })?;
    progress(Progress::Stage(
        tr!(modrinth_checking_file_contents_and_dependencies).into(),
    ));
    content::prepare_checked(root, entry, Operation::Add(inputs), cancel, |inventory| {
        Ok(plan.check_inventory(inventory)?)
    })
}

fn cache(
    root: &Path,
    plan: &Plan,
    limit_kib: u32,
    cancel: &Cancel,
    progress: impl FnMut(Transfer),
) -> Result<Vec<Input>> {
    cancel.check()?;
    let mut files = BTreeMap::new();
    for file in &plan.files {
        let artifact = &file.artifact;
        if let Some(size) = files.insert(artifact.path.clone(), artifact)
            && size.size != artifact.size
        {
            return Err(tr!(modrinth_catalog_file_sizes_disagree).into());
        }
    }
    let missing = downloads::missing(
        root,
        files.into_values().cloned().collect(),
        cancel,
        |_, _| {},
    )?;
    if !missing.is_empty() {
        downloads::download(
            &downloads::client()?,
            root,
            &missing,
            limit_kib,
            cancel,
            progress,
        )?;
    }
    cancel.check()?;
    plan.files
        .iter()
        .map(|file| {
            let mut input = Input::remote(
                local_path(root, &file.artifact.path)?,
                file.filename.clone(),
                file.kind,
                file.origin(),
                file.artifact.checksum.clone(),
            );
            if let Some(previous) = plan.replacement(&file.project) {
                input = input.replacing(previous.path.clone());
            }
            Ok(input)
        })
        .collect()
}

#[cfg(test)]
mod tests;

/// Accept catalog thumbnails only from the project's own CDN directory.
/// Markdown destinations never reach this downloader.
pub fn icon_url(id: &str, url: &str) -> bool {
    valid_id(id)
        && url.len() <= 2048
        && url.starts_with(&format!("https://cdn.modrinth.com/data/{id}/"))
        && !url.contains(['?', '#', '%', '\\'])
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
        && lolymc_core::launch::safe_relative(&url["https://cdn.modrinth.com/".len()..])
}

pub fn thumbnail(id: &str, url: &str) -> Result<crate::visuals::Pixels> {
    use std::io::Read;
    if !icon_url(id, url) {
        return Err("unsupported project icon".into());
    }
    let client = Client::builder()
        .user_agent(concat!("LolyMC/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let response = client.get(url).send()?.error_for_status()?;
    if !response.status().is_success() {
        return Err("icon unavailable".into());
    }
    let mut bytes = vec![];
    response
        .take(crate::visuals::ICON_BYTES + 1)
        .read_to_end(&mut bytes)?;
    crate::visuals::thumbnail(&bytes)
}

#[cfg(test)]
mod icon_tests {
    #[test]
    fn only_matching_cdn_icons_are_requested() {
        assert!(super::icon_url(
            "abc",
            "https://cdn.modrinth.com/data/abc/icon.png"
        ));
        for path in [
            "https://cdn.modrinth.com/data/abcc/icon.png",
            "https://cdn.modrinth.com/data/abc/../b/icon.png",
            "https://cdn.modrinth.com/data/abc/%2e%2e/b/icon.png",
            "https://other.invalid/data/abc/icon.png",
            "file:///tmp/icon.png",
        ] {
            assert!(!super::icon_url("abc", path));
        }
    }
}
