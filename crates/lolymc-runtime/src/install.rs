//! Build a preview first. Only the explicit apply step writes game binaries or a runtime.
use crate::{
    Result,
    downloads::{self, local_path, matches_file},
    java,
    launch::{Cancel, Progress, target},
    storage::{atomic_write, ensure_root, exclusive},
    temurin::Runtime,
};
use lolymc_core::{
    Entry, Index,
    install::{Artifact, Checksum, VERSION_INDEX, asset_index, vanilla_files},
    instances::valid_id,
    loader::{Loader, Profile},
};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

const MAX_JSON: u64 = 12 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Version {
    pub id: String,
    pub release: bool,
}

fn index_path(root: &Path) -> Result<PathBuf> {
    local_path(root, "metadata/mojang/index.json")
}
fn parse_index(data: &[u8]) -> Result<Index> {
    let index: Index = serde_json::from_slice(data)?;
    if index.versions.is_empty() {
        return Err("empty Minecraft catalogue".into());
    }
    Ok(index)
}
pub fn pin(id: &str) -> Result<String> {
    if !valid_id(id) {
        return Err("invalid Minecraft version".into());
    }
    Ok(format!("installed/{id}.json"))
}
pub fn is_installed(root: &Path, id: &str) -> bool {
    pin(id)
        .and_then(|pin| local_path(root, &format!("metadata/mojang/{pin}")))
        .is_ok_and(|p| p.is_file())
}
fn fetch_index(root: &Path, client: &Client) -> Result<Index> {
    let data = downloads::get_bytes(client, VERSION_INDEX, MAX_JSON)?;
    let index = parse_index(&data)?;
    let path = index_path(root)?;
    fs::create_dir_all(path.parent().ok_or("invalid metadata path")?)?;
    atomic_write(&path, &data)?;
    Ok(index)
}

pub fn versions(root: &Path, online: bool) -> Result<Vec<Version>> {
    let index = if online {
        ensure_root(root)?;
        fetch_index(root, &downloads::client()?)?
    } else {
        let path = index_path(root)?;
        if !path.try_exists()? {
            return Ok(vec![]);
        }
        parse_index(&fs::read(path)?)?
    };
    // This is a catalogue filter. The individual manifest is always checked before installing.
    let mut list = Vec::new();
    for entry in index.versions {
        if entry.id == "1.12.2" {
            break;
        }
        if valid_id(&entry.id) && matches!(entry.kind.as_str(), "release" | "snapshot") {
            list.push(Version {
                id: entry.id,
                release: entry.kind == "release",
            });
        }
    }
    Ok(list)
}

fn selected(root: &Path, id: &str, client: &Client) -> Result<Entry> {
    let installed = local_path(root, &format!("metadata/mojang/{}", pin(id)?))?;
    if installed.is_file() {
        let e: Entry = serde_json::from_slice(&fs::read(installed)?)?;
        if e.id != id {
            return Err("incorrect pinned version".into());
        }
        return Ok(e);
    }
    let cached = fs::read(index_path(root)?)
        .ok()
        .and_then(|b| parse_index(&b).ok());
    if let Some(entry) = cached.and_then(|idx| idx.versions.into_iter().find(|e| e.id == id)) {
        return Ok(entry);
    }
    fetch_index(root, client)?
        .versions
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("unknown version {id}").into())
}

fn json_file(root: &Path, artifact: &Artifact, client: &Client, cancel: &Cancel) -> Result<Value> {
    let path = local_path(root, &artifact.path)?;
    if !artifact.url.starts_with("https://piston-meta.mojang.com/") || !artifact.checksum.valid() {
        return Err("untrusted metadata source".into());
    }
    cancel.check()?;
    let data = if matches_file(&path, &artifact.checksum, None, cancel)? {
        fs::read(&path)?
    } else {
        let data = downloads::get_bytes(client, &artifact.url, MAX_JSON)?;
        if crate::hash(&data) != artifact.checksum.hex()
            || (artifact.size > 0 && artifact.size != data.len() as u64)
        {
            return Err("catalogue checksum mismatch".into());
        }
        fs::create_dir_all(path.parent().ok_or("missing metadata parent")?)?;
        atomic_write(&path, &data)?;
        data
    };
    Ok(serde_json::from_slice(&data)?)
}

#[derive(Clone, Debug)]
enum Components {
    Knot(Profile),
    Forge(Option<Box<crate::forge::Build>>),
}

#[derive(Clone, Debug)]
pub struct Plan {
    root: PathBuf,
    entry: Entry,
    files: Vec<Artifact>,
    runtime: Option<Runtime>,
    loader: Option<(Loader, Components)>,
    pub java_major: u64,
    pub existing_java: Option<PathBuf>,
}
/// Probe each existing destination directory once, without creating the game tree.
fn check_destinations<'a>(
    root: &Path,
    paths: impl IntoIterator<Item = &'a str>,
    cancel: &Cancel,
) -> Result<()> {
    let mut checked = std::collections::HashSet::new();
    for rel in paths {
        cancel.check()?;
        let path = local_path(root, rel)?;
        if path.try_exists()? && !path.is_file() {
            return Err(format!("expected a file at {}", path.display()).into());
        }
        let mut dir = path.parent().ok_or("missing installation directory")?;
        while !dir.try_exists()? {
            dir = dir.parent().ok_or("missing installation root")?;
        }
        if checked.insert(dir.to_owned()) {
            tempfile::Builder::new()
                .prefix(".lolymc-write-")
                .tempfile_in(dir)
                .and_then(|probe| probe.close())
                .map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
        }
    }
    Ok(())
}

impl Plan {
    fn preflight(&self, cancel: &Cancel) -> Result<()> {
        downloads::check_space(&self.files, fs2::available_space(&self.root)?)?;
        let mut extra = vec![format!("metadata/mojang/{}", pin(self.id())?)];
        if !self.files.is_empty() {
            extra.push(".lolymc-parts/write.lock".into());
        }
        if let Some(loader) = self.loader() {
            extra.push(loader.pin(self.id())?);
        }
        if self.needs_java() {
            extra.push("runtime/.lolymc-probe".into());
        }
        check_destinations(
            &self.root,
            extra
                .iter()
                .map(String::as_str)
                .chain(self.files.iter().map(|file| file.path.as_str())),
            cancel,
        )
    }

    pub fn id(&self) -> &str {
        &self.entry.id
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
    pub fn files(&self) -> &[Artifact] {
        &self.files
    }
    pub fn loader(&self) -> Option<&Loader> {
        self.loader.as_ref().map(|(loader, _)| loader)
    }
    pub fn processors(&self) -> Vec<String> {
        match &self.loader {
            Some((_, Components::Forge(Some(build)))) => build.processors(),
            _ => Vec::new(),
        }
    }
    pub fn needs_java(&self) -> bool {
        self.runtime.is_some()
    }
    pub fn apply(
        &self,
        limit_kib: u32,
        cancel: &Cancel,
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        cancel.check()?;
        let root = &self.root;
        let _lock = exclusive(&local_path(root, ".lolymc-install.lock")?)?;
        self.preflight(cancel)?;
        let client = downloads::client()?;
        downloads::download(&client, root, &self.files, limit_kib, cancel, |info| {
            progress(Progress::Download(info))
        })?;
        if let Some(runtime) = &self.runtime {
            progress(Progress::Stage(format!(
                "Eclipse Temurin {}",
                self.java_major
            )));
            runtime.install(root, cancel)?;
        }
        cancel.check()?;
        let pin = local_path(root, &format!("metadata/mojang/{}", pin(self.id())?))?;
        fs::create_dir_all(pin.parent().ok_or("invalid pin path")?)?;
        atomic_write(&pin, &serde_json::to_vec_pretty(&self.entry)?)?;
        if let Some((loader, component)) = &self.loader {
            match component {
                Components::Knot(profile) => {
                    crate::loader::write(root, self.id(), loader, profile)?
                }
                Components::Forge(Some(build)) => {
                    let exe = match &self.existing_java {
                        Some(path) => path.clone(),
                        None => java::resolve(root, "auto", self.java_major)?,
                    };
                    build.apply(root, loader, &exe, cancel, &mut progress)?
                }
                Components::Forge(None) => {}
            }
        }
        Ok(())
    }
}

pub fn prepare(
    root: &Path,
    id: &str,
    choice: &str,
    cancel: &Cancel,
    progress: impl FnMut(Progress),
) -> Result<Plan> {
    prepare_for(root, id, choice, None, cancel, progress)
}
pub fn prepare_for(
    root: &Path,
    id: &str,
    choice: &str,
    loader: Option<&Loader>,
    cancel: &Cancel,
    mut progress: impl FnMut(Progress),
) -> Result<Plan> {
    cancel.check()?;
    if !valid_id(id) {
        return Err("invalid version identifier".into());
    }
    let root = std::path::absolute(root)?;
    ensure_root(&root)?;
    let client = downloads::client()?;
    let target = target()?;
    progress(Progress::Stage(format!("Minecraft {id}")));
    let entry = selected(&root, id, &client)?;
    let manifest = Artifact {
        path: format!("metadata/mojang/{}.json", entry.sha1),
        url: entry.url.clone(),
        size: 0,
        checksum: Checksum::Sha1(entry.sha1.clone()),
    };
    let doc = json_file(&root, &manifest, &client, cancel)?;
    if doc["id"] != entry.id {
        return Err("unexpected Minecraft version".into());
    }
    let major = target.preview(&doc)?.java_major;
    let index = asset_index(&doc)?;
    let data = json_file(&root, &index, &client, cancel)?;
    let mut artifacts = vanilla_files(&doc, target, &data)?;
    if artifacts.iter().any(|f| {
        !f.url.starts_with("https://libraries.minecraft.net/")
            && !f.url.starts_with("https://piston-data.mojang.com/")
            && !f
                .url
                .starts_with("https://resources.download.minecraft.net/")
    }) {
        return Err("unexpected Vanilla source".into());
    }
    let loader = if let Some(component) = loader {
        let parts = if component.kind.has_processors() {
            let build = crate::forge::Build::prepare(
                &root,
                &client,
                component,
                &doc,
                cancel,
                &mut progress,
            )?;
            if let Some(build) = &build {
                artifacts.extend(build.inputs().cloned())
            }
            Components::Forge(build.map(Box::new))
        } else {
            let profile =
                crate::loader::prepare(&root, &client, id, component, cancel, &mut progress)?;
            artifacts.extend(profile.artifacts(id, component)?);
            Components::Knot(profile)
        };
        Some((component.clone(), parts))
    } else {
        None
    };
    let mut files = downloads::missing(&root, artifacts, cancel, |done, total| {
        progress(Progress::Assets(done, total))
    })?;
    progress(Progress::Stage(format!("Java {major}")));
    let (existing_java, runtime) = match java::resolve(&root, choice, major) {
        Ok(path) => (Some(path), None),
        Err(_) if choice == "auto" || choice.is_empty() => {
            cancel.check()?;
            let runtime = Runtime::lookup(&client, target, major)?;
            let artifact = &runtime.archive;
            if !matches_file(
                &local_path(&root, &artifact.path)?,
                &artifact.checksum,
                Some(artifact.size),
                cancel,
            )? {
                files.push(artifact.clone())
            }
            (None, Some(runtime))
        }
        Err(e) => return Err(e),
    };
    cancel.check()?;
    let plan = Plan {
        root,
        entry,
        files,
        runtime,
        loader,
        java_major: major,
        existing_java,
    };
    plan.preflight(cancel)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn preflight_does_not_create_outputs_or_replace_conflicting_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let cancel = Cancel::default();
        check_destinations(root, ["libraries/sub/test.jar", "assets/a"], &cancel).unwrap();
        assert_eq!(fs::read_dir(root).unwrap().count(), 0);
        fs::write(root.join("libraries"), b"keep").unwrap();
        assert!(check_destinations(root, ["libraries/test.jar"], &cancel).is_err());
        assert_eq!(fs::read(root.join("libraries")).unwrap(), b"keep");
        fs::create_dir(root.join("directory.jar")).unwrap();
        assert!(check_destinations(root, ["directory.jar"], &cancel).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn preflight_detects_denied_destination_for_regular_users() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let dir = root.join("libraries");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        // Privileged containers may still be allowed to write here.
        if tempfile::tempfile_in(&dir).is_err() {
            let error =
                check_destinations(root, ["libraries/sub/a.jar"], &Cancel::default()).unwrap_err();
            assert!(error.to_string().contains("cannot write to"));
        }
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        check_destinations(root, ["libraries/sub/a.jar"], &Cancel::default()).unwrap();
    }

    #[test]
    fn catalogue_and_pins_are_independent() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(versions(root, false).unwrap().is_empty());
        let meta = root.join("metadata/mojang");
        fs::create_dir_all(&meta).unwrap();
        let first = json!({"id":"1.21","type":"release","url":"https://piston-meta.mojang.com/a","sha1":"a".repeat(40)});
        let mut second = first.clone();
        second["sha1"] = json!("b".repeat(40));
        let mut snapshot = second.clone();
        snapshot["type"] = json!("snapshot");
        snapshot["id"] = json!("24w10a");
        let mut old = second.clone();
        old["id"] = json!("1.12.2");
        fs::write(
            meta.join("index.json"),
            json!({"versions":[snapshot,second,old,first]}).to_string(),
        )
        .unwrap();
        let list = versions(root, false).unwrap();
        assert_eq!(list.len(), 2);
        assert!(!list[0].release);
        assert_eq!(list[1].id, "1.21");
        let client = downloads::client().unwrap();
        assert_eq!(
            selected(root, "1.21", &client).unwrap().sha1,
            "b".repeat(40)
        );
        let plan = Plan {
            root: root.into(),
            entry: serde_json::from_value(first).unwrap(),
            files: vec![],
            runtime: None,
            loader: None,
            java_major: 21,
            existing_java: None,
        };
        let cancel = Cancel::default();
        cancel.request();
        assert!(plan.apply(0, &cancel, |_| {}).is_err());
        assert!(!is_installed(root, "1.21"));
        plan.apply(0, &Cancel::default(), |_| {}).unwrap();
        assert!(is_installed(root, "1.21"));
        assert_eq!(
            selected(root, "1.21", &client).unwrap().sha1,
            "a".repeat(40)
        );
        assert!(pin("../1.21").is_err());
        assert!(pin("CON").is_err());
    }
}
