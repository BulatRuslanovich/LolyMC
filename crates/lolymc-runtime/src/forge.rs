//! Staged, client-only execution of verified Forge and NeoForge processors.
//! Neither browsing versions nor inspecting a profile launches an installer.
use crate::{
    Result,
    downloads::{self, get_bytes_cancel, local_path, matches_file},
    java,
    launch::{Cancel, Progress},
    storage::{atomic_write, new_id, path_string},
};
use lolymc_core::{
    forge::{self, Installer, Processor, Version, bracket, variable},
    install::{Artifact, Checksum},
    launch::LaunchPlan,
    loader::{Loader, Maven},
    minecraft::Target,
};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

const MAX_JSON: u64 = 4 * 1024 * 1024;
const MAX_INSTALLER: u64 = 48 * 1024 * 1024;
const PATCH: &str = "data/client.lzma";

#[derive(Clone, Debug)]
pub struct Build {
    installer: Installer,
    version: Version,
    archive: PathBuf,
    hash: Checksum,
    dependencies: Vec<Artifact>,
    client: Artifact,
    mapping: Option<Artifact>,
}

fn member(source: &Path, name: &str, max: u64) -> Result<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(File::open(source)?)?;
    let item = zip.by_name_with_options(
        name,
        zip::read::ZipReadOptions::default().enforce_header_consistency(true),
    )?;
    if item.size() > max || !item.is_file() || item.is_symlink() {
        return Err(format!("invalid installer member {name}").into());
    }
    let mut buf = Vec::new();
    item.take(max + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > max {
        return Err("installer member exceeds limit".into());
    }
    Ok(buf)
}

fn archive(
    root: &Path,
    client: &Client,
    game: &str,
    loader: &Loader,
    cancel: &Cancel,
) -> Result<(PathBuf, Checksum)> {
    let url = forge::installer_url(game, loader)?;
    let path = local_path(
        root,
        &format!(
            "metadata/installers/{}/{game}/{}-installer.jar",
            loader.kind.id(),
            loader.version
        ),
    )?;
    let sidecar = local_path(
        root,
        &format!(
            "metadata/installers/{}/{game}/{}-installer.sha1",
            loader.kind.id(),
            loader.version
        ),
    )?;
    cancel.check()?;
    if let Ok(hash) = fs::read_to_string(&sidecar) {
        let sum = Checksum::Sha1(hash.trim().into());
        if sum.valid()
            && fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_INSTALLER)
            && matches_file(&path, &sum, None, cancel)?
        {
            return Ok((path, sum));
        }
    }
    let text = String::from_utf8(get_bytes_cancel(
        client,
        &format!("{url}.sha1"),
        512,
        cancel,
    )?)?;
    let sum = Checksum::Sha1(
        text.split_whitespace()
            .next()
            .ok_or("missing installer checksum")?
            .to_lowercase(),
    );
    if !sum.valid() {
        return Err("invalid installer checksum".into());
    }
    cancel.check()?;
    let data = get_bytes_cancel(client, &url, MAX_INSTALLER, cancel)?;
    cancel.check()?;
    if crate::hash(&data) != sum.hex() {
        return Err("installer checksum mismatch".into());
    }
    fs::create_dir_all(path.parent().ok_or("missing installer directory")?)?;
    atomic_write(&path, &data)?;
    atomic_write(&sidecar, sum.hex().as_bytes())?;
    Ok((path, sum))
}

impl Build {
    pub fn prepare(
        root: &Path,
        client: &Client,
        loader: &Loader,
        doc: &Value,
        cancel: &Cancel,
        mut progress: impl FnMut(Progress),
    ) -> Result<Option<Self>> {
        let game = doc["id"].as_str().ok_or("missing Minecraft version")?;
        if doc["javaVersion"]["majorVersion"]
            .as_u64()
            .unwrap_or_default()
            < 17
        {
            return Err(
                "only modern Forge and NeoForge profiles with Java 17+ are supported".into(),
            );
        }
        progress(Progress::Stage(format!("Проверка {loader}")));
        if Installation::read(root, game, loader)
            .and_then(|pin| pin.verify(root, cancel))
            .is_ok()
        {
            return Ok(None);
        }
        cancel.check()?;
        let (archive, hash) = archive(root, client, game, loader, cancel)?;
        let installer: Installer =
            serde_json::from_slice(&member(&archive, "install_profile.json", MAX_JSON)?)?;
        let version: Version =
            serde_json::from_slice(&member(&archive, "version.json", MAX_JSON)?)?;
        let dependencies = installer.inputs(game, loader, &version)?;
        let mapping = if installer.client().any(Processor::copy_mappings) {
            let path = format!("components/mappings/{game}/client.txt");
            let file = Artifact::mojang(path, &doc["downloads"]["client_mappings"])?;
            if !file.url.starts_with("https://piston-data.mojang.com/") {
                return Err("unexpected mappings source".into());
            }
            Some(file)
        } else {
            None
        };
        let client = Artifact::mojang(
            format!("versions/{game}/{game}.jar"),
            &doc["downloads"]["client"],
        )?;
        Ok(Some(Self {
            installer,
            version,
            archive,
            hash,
            dependencies,
            mapping,
            client,
        }))
    }
    pub fn inputs(&self) -> impl Iterator<Item = &Artifact> {
        self.dependencies.iter().chain(&self.mapping)
    }
    pub fn processors(&self) -> Vec<String> {
        self.installer
            .client()
            .map(|p| p.task().unwrap_or(&p.jar).to_owned())
            .collect()
    }
    pub fn apply(
        &self,
        root: &Path,
        loader: &Loader,
        java: &Path,
        cancel: &Cancel,
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        cancel.check()?;
        if !matches_file(&self.archive, &self.hash, None, cancel)? {
            return Err("installer changed since preview".into());
        }
        let mut files = BTreeMap::new();
        for input in self.inputs().chain([&self.client]) {
            let path = local_path(root, &input.path)?;
            if !matches_file(&path, &input.checksum, Some(input.size), cancel)? {
                return Err(format!("input changed since preview: {}", input.path).into());
            }
            if let Some((_, rel)) = input.path.split_once("/cache/") {
                files.insert(rel.to_owned(), path);
            }
        }
        let game = &self.installer.minecraft;
        let id = new_id();
        let base = local_path(root, &format!("components/{}/builds", loader.kind.id()))?;
        fs::create_dir_all(&base)?;
        let stage = tempfile::Builder::new()
            .prefix("prepare-")
            .tempdir_in(&base)?;
        let libraries = stage.path().join("libraries");
        fs::create_dir(&libraries)?;
        let patch = stage.path().join("client.lzma");
        fs::write(&patch, member(&self.archive, PATCH, MAX_INSTALLER)?)?;
        let ctx = Context {
            root,
            stage: stage.path(),
            libraries: &libraries,
            java,
            files: &files,
            build: self,
            cancel,
        };
        let count = self.installer.client().count();
        for (i, p) in self.installer.client().enumerate() {
            cancel.check()?;
            progress(Progress::Stage(format!(
                "{loader}   ·   {} / {count}   ·   {}",
                i + 1,
                p.task().unwrap_or(&p.jar)
            )));
            ctx.process(p).map_err(|e| format!("{}: {e}", p.jar))?;
        }
        let patched = local_path(&libraries, &self.installer.data_path("PATCHED")?)?;
        let jar = zip::ZipArchive::new(File::open(&patched)?)?;
        if jar.is_empty() {
            return Err("processor produced an empty client".into());
        }
        drop(jar);
        if self.installer.data.contains_key("PATCHED_SHA") {
            ctx.verify_output(&patched, self.installer.literal("PATCHED_SHA")?)?;
        }
        // Supply the module path and FML's explicit library lookups next to the generated client.
        let mut seen = HashSet::new();
        for lib in self
            .version
            .libraries
            .iter()
            .chain(self.installer.libraries.iter().filter(|l| {
                l.name.starts_with("net.minecraftforge:")
                    || l.name.starts_with("net.neoforged:neoforge:")
            }))
        {
            cancel.check()?;
            let rel = lib.path()?;
            if !seen.insert(rel.clone()) {
                continue;
            }
            let path = local_path(&libraries, &rel)?;
            let info = &lib.downloads.artifact;
            if !info.url.is_empty() {
                let source = files.get(&rel).ok_or("missing Maven dependency")?;
                fs::create_dir_all(path.parent().ok_or("invalid Maven path")?)?;
                if !path.try_exists()? {
                    fs::copy(source, &path)?;
                }
            }
            if !matches_file(
                &path,
                &Checksum::Sha1(info.sha1.clone()),
                Some(info.size),
                cancel,
            )? {
                return Err(format!("incorrect processor output or library {rel}").into());
            }
        }
        progress(Progress::Stage(format!("Проверка результатов {loader}")));
        let mut records = Vec::new();
        collect(&libraries, "", &mut records, cancel)?;
        let result = Installation {
            game: game.clone(),
            loader: loader.clone(),
            id: id.clone(),
            version: self.version.clone(),
            files: records,
        };
        result.validate(game, loader)?;
        let pin = local_path(root, &loader.pin(game)?)?;
        fs::create_dir_all(pin.parent().ok_or("invalid pin path")?)?;
        let data = serde_json::to_vec(&result)?;
        if data.len() as u64 > MAX_JSON {
            return Err("profile too large".into());
        }
        cancel.check()?;
        // Never mutate the previous build. Switch only after validating every new output.
        let target = base.join(&id);
        fs::rename(libraries, &target)?;
        if let Err(error) = atomic_write(&pin, &data) {
            // This fresh build has never been published. The old pin still owns its directory.
            let _ = fs::remove_dir_all(&target);
            return Err(error);
        }
        Ok(())
    }
}

struct Context<'a> {
    root: &'a Path,
    stage: &'a Path,
    libraries: &'a Path,
    java: &'a Path,
    files: &'a BTreeMap<String, PathBuf>,
    build: &'a Build,
    cancel: &'a Cancel,
}

impl Context<'_> {
    fn tool(&self, coord: &str) -> Result<&Path> {
        let path = coord.parse::<Maven>()?.path();
        Ok(self
            .files
            .get(&path)
            .ok_or_else(|| format!("undeclared tool {coord}"))?)
    }
    fn resolve(&self, arg: &str) -> Result<String> {
        if let Some(coord) = bracket(arg) {
            return path_string(self.tool(coord)?);
        }
        if arg == "{ROOT}/libraries/" {
            return path_string(self.libraries);
        }
        if let Some(key) = variable(arg) {
            return match key {
                "SIDE" => Ok("client".into()),
                "MINECRAFT_JAR" => path_string(&local_path(self.root, &self.build.client.path)?),
                "BINPATCH" => path_string(&self.stage.join("client.lzma")),
                _ => {
                    let rel = self.build.installer.data_path(key)?;
                    let path = local_path(self.libraries, &rel)?;
                    fs::create_dir_all(path.parent().ok_or("invalid output")?)?;
                    path_string(&path)
                }
            };
        }
        Ok(arg.to_string())
    }
    fn verify_output(&self, path: &Path, expected: &str) -> Result<()> {
        let hash = Checksum::Sha1(expected.into());
        if !hash.valid() || !matches_file(path, &hash, None, self.cancel)? {
            return Err(format!("processor output checksum mismatch at {}", path.display()).into());
        }
        Ok(())
    }
    fn process(&self, p: &Processor) -> Result<()> {
        let args = p
            .args
            .iter()
            .map(|a| self.resolve(a))
            .collect::<Result<Vec<_>>>()?;
        if p.copy_mappings() {
            let input = self
                .build
                .mapping
                .as_ref()
                .ok_or("missing Mojang mappings")?;
            let out = self.resolve("{MOJMAPS}")?;
            fs::copy(local_path(self.root, &input.path)?, out)?;
        } else {
            let jar = self.tool(&p.jar)?;
            let manifest = String::from_utf8(member(jar, "META-INF/MANIFEST.MF", 512 * 1024)?)?
                .replace("\r\n ", "")
                .replace("\n ", "");
            let main = manifest
                .lines()
                .find_map(|s| s.strip_prefix("Main-Class: "))
                .ok_or("no processor main class")?
                .trim();
            if !main
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'$'))
                || !["net.minecraftforge.", "net.neoforged."]
                    .iter()
                    .any(|prefix| main.starts_with(prefix))
            {
                return Err(format!("unexpected processor entry point {main}").into());
            }
            let mut paths = vec![jar];
            for dep in &p.classpath {
                let path = self.tool(dep)?;
                if !paths.contains(&path) {
                    paths.push(path)
                }
            }
            let mut log = tempfile::tempfile_in(self.stage)?;
            let mut child = java::command(self.java)
                .current_dir(self.stage)
                .arg("-Xmx1536m")
                .arg("-cp")
                .arg(std::env::join_paths(paths)?)
                .arg(main)
                .args(&args)
                .stdout(Stdio::from(log.try_clone()?))
                .stderr(Stdio::from(log.try_clone()?))
                .spawn()?;
            let began = Instant::now();
            let status = loop {
                if let Some(exited) = child.try_wait()? {
                    break exited;
                }
                if self.cancel.check().is_err()
                    || began.elapsed() > Duration::from_secs(600)
                    || log.metadata()?.len() > 32 * 1024 * 1024
                {
                    let _ = child.kill();
                    let _ = child.wait();
                    self.cancel.check()?;
                    return Err("processor exceeded time or log limit".into());
                }
                thread::sleep(Duration::from_millis(80))
            };
            if !status.success() {
                let offset = log.metadata()?.len().saturating_sub(8192);
                log.seek(SeekFrom::Start(offset))?;
                let mut tail = Vec::new();
                log.take(8192).read_to_end(&mut tail)?;
                let error = String::from_utf8_lossy(&tail);
                return Err(format!("{status}: {error}").into());
            }
        }
        for (key, value) in &p.outputs {
            let path = self.resolve(key)?;
            let hash = if let Some(token) = variable(value) {
                self.build.installer.literal(token)?
            } else {
                value
            };
            self.verify_output(Path::new(&path), hash)?;
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Record {
    path: String,
    size: u64,
    checksum: Checksum,
}

fn collect(dir: &Path, prefix: &str, records: &mut Vec<Record>, cancel: &Cancel) -> Result<()> {
    if prefix.len() > 1024 || prefix.matches('/').count() > 48 {
        return Err("excessive build directory depth".into());
    }
    for file in fs::read_dir(dir)? {
        cancel.check()?;
        let file = file?;
        let meta = file.path().symlink_metadata()?;
        if downloads::is_link(&meta) || records.len() >= 4096 {
            return Err("unsafe installer output".into());
        }
        let name = format!(
            "{prefix}{}",
            file.file_name().to_str().ok_or("invalid output name")?
        );
        if !lolymc_core::launch::safe_relative(&name) {
            return Err("invalid build path".into());
        }
        if meta.is_dir() {
            collect(&file.path(), &format!("{name}/"), records, cancel)?
        } else if meta.is_file() && meta.len() <= 1024 * 1024 * 1024 {
            let checksum = downloads::sha256(&file.path(), cancel)?;
            records.push(Record {
                path: name,
                size: meta.len(),
                checksum,
            });
        } else {
            return Err("invalid build output".into());
        }
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Installation {
    game: String,
    loader: Loader,
    id: String,
    version: Version,
    files: Vec<Record>,
}
impl Installation {
    fn dir(&self, root: &Path) -> Result<PathBuf> {
        local_path(
            root,
            &format!("components/{}/builds/{}", self.loader.kind.id(), self.id),
        )
    }
    fn validate(&self, game: &str, loader: &Loader) -> Result<()> {
        if self.game != game
            || &self.loader != loader
            || self.id.len() != 32
            || !self.id.bytes().all(|c| c.is_ascii_hexdigit())
            || self.files.len() > 4096
        {
            return Err("invalid loader installation".into());
        }
        self.version.validate(game, loader)?;
        let mut paths = HashSet::new();
        for file in &self.files {
            if !matches!(file.checksum, Checksum::Sha256(_))
                || !file.checksum.valid()
                || !lolymc_core::launch::safe_relative(&file.path)
                || !paths.insert(file.path.as_str())
            {
                return Err("invalid installed library".into());
            }
        }
        if !forge::patched_paths(game, loader)?
            .iter()
            .any(|path| paths.contains(path.as_str()))
        {
            return Err("missing patched client in installed profile".into());
        }
        for lib in &self.version.libraries {
            if !paths.contains(lib.path()?.as_str()) {
                return Err("incomplete library list".into());
            }
        }
        Ok(())
    }
    pub fn read(root: &Path, game: &str, loader: &Loader) -> Result<Self> {
        let path = local_path(root, &loader.pin(game)?)?;
        if fs::metadata(&path)?.len() > MAX_JSON {
            return Err("installed profile too large".into());
        }
        let result: Self = serde_json::from_slice(&fs::read(path)?)?;
        result.validate(game, loader)?;
        Ok(result)
    }
    pub fn verify(&self, root: &Path, cancel: &Cancel) -> Result<()> {
        let dir = self.dir(root)?;
        for file in &self.files {
            cancel.check()?;
            if !matches_file(
                &local_path(&dir, &file.path)?,
                &file.checksum,
                Some(file.size),
                cancel,
            )? {
                return Err(format!("missing or damaged processor output: {}", file.path).into());
            }
        }
        Ok(())
    }
    pub fn configure(&self, root: &Path, target: Target, plan: &mut LaunchPlan) -> Result<()> {
        Ok(self.version.configure(
            &self.game,
            &self.loader,
            target,
            &path_string(&self.dir(root)?)?,
            plan,
        )?)
    }
}

/// ForgeBootstrap's ZIP filesystem cannot round-trip non-ASCII Unix paths
/// ("Bad escape"). Give it short, local names for just the verified classpath.
/// The loader resolves symlinks, so use hard links on the same filesystem and
/// ordinary copies across filesystems. Never alias worlds or the instance.
#[cfg(target_os = "linux")]
pub(crate) fn linux_classpath(
    plan: &mut LaunchPlan,
    cancel: &Cancel,
) -> Result<Option<tempfile::TempDir>> {
    if plan.main_class != "net.minecraftforge.bootstrap.ForgeBootstrap"
        || plan.classpath.iter().all(|path| path.is_ascii())
    {
        return Ok(None);
    }
    cancel.check()?;
    let temp = std::env::temp_dir();
    let base = if temp.is_absolute()
        && temp.as_os_str().is_ascii()
        && !temp.as_os_str().as_encoded_bytes().contains(&b':')
    {
        temp
    } else {
        "/tmp".into()
    };
    let stage = tempfile::Builder::new()
        .prefix("lolymc-cp-")
        .tempdir_in(base)?;
    let mut paths = Vec::with_capacity(plan.classpath.len());
    for (i, source) in plan.classpath.iter().enumerate() {
        cancel.check()?;
        if source.is_ascii() {
            paths.push(source.clone());
            continue;
        }
        let source = Path::new(source);
        let name = source
            .file_name()
            .filter(|s| s.is_ascii())
            .ok_or("invalid Forge library name")?;
        let meta = source.symlink_metadata()?;
        if !meta.is_file() || downloads::is_link(&meta) || !source.is_absolute() {
            return Err("invalid Forge library".into());
        }
        let directory = stage.path().join(i.to_string());
        fs::create_dir(&directory)?;
        let dest = directory.join(name);
        if fs::hard_link(source, &dest).is_err() && fs::copy(source, &dest)? != meta.len() {
            return Err("incomplete temporary Forge library".into());
        }
        paths.push(path_string(&dest)?);
    }
    let cp = plan
        .jvm
        .iter()
        .position(|v| matches!(v.as_str(), "-cp" | "-classpath" | "--class-path"))
        .ok_or("missing classpath switch")?
        + 1;
    *plan.jvm.get_mut(cp).ok_or("missing classpath value")? = paths.join(":");
    plan.classpath = paths;
    Ok(Some(stage))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn temporary_bootstrap_classpath_keeps_order_and_lifetime() {
        let root = tempfile::tempdir().unwrap();
        let mut files = vec![];
        for name in ["Сборка 1", "Сборка 2"] {
            let path = root.path().join(name).join("module.jar");
            fs::create_dir(path.parent().unwrap()).unwrap();
            fs::write(&path, name).unwrap();
            files.push(path_string(&path).unwrap());
        }
        let mut plan = LaunchPlan {
            java: "java".into(),
            major: 25,
            working_dir: "Моя игра".into(),
            natives: "natives".into(),
            main_class: "net.minecraft.client.main.Main".into(),
            classpath: files.clone(),
            jvm: vec!["-cp".into(), files.join(":")],
            game: vec![],
        };
        let cancel = Cancel::default();
        assert!(linux_classpath(&mut plan, &cancel).unwrap().is_none());
        plan.main_class = "net.minecraftforge.bootstrap.ForgeBootstrap".into();
        let stage = linux_classpath(&mut plan, &cancel).unwrap().unwrap();
        assert_eq!(plan.jvm[1], plan.classpath.join(":"));
        assert!(plan.jvm[1].is_ascii());
        assert_eq!(plan.working_dir, "Моя игра");
        for (src, dest) in files.iter().zip(&plan.classpath) {
            assert_eq!(fs::read(src).unwrap(), fs::read(dest).unwrap());
        }
        drop(stage);
        assert!(plan.classpath.iter().all(|f| !Path::new(f).exists()));
        assert!(files.iter().all(|f| Path::new(f).is_file()));
    }
}
