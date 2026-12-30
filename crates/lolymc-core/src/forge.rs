//! Client-only Forge and NeoForge installer metadata. Legacy installs have no fallback.
use crate::{
    install::{Artifact, Checksum},
    launch::{LaunchPlan, safe_relative},
    loader::{Arguments, Kind, Loader, Maven, Release, valid_token},
    minecraft::Target,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const BOOTSTRAP: &str = "cpw.mods.bootstraplauncher.BootstrapLauncher";
type Result<T> = std::result::Result<T, String>;

fn version_prefix(kind: Kind, game: &str) -> Result<String> {
    if !valid_token(game) {
        return Err("invalid game version".into());
    }
    let numbers: Vec<u32> = game
        .split('.')
        .map(|s| s.parse::<u32>())
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| "expected a numbered Minecraft release")?;
    match (kind, numbers.as_slice()) {
        (Kind::Forge, [1, minor, ..]) if *minor >= 18 => Ok(format!("{game}-")),
        (Kind::Forge, [major, ..]) if *major >= 26 => Ok(format!("{game}-")),
        (Kind::NeoForge, [1, minor, revision @ ..]) if *minor >= 20 && revision.len() <= 1 => {
            Ok(format!("{minor}.{}.", revision.first().unwrap_or(&0)))
        }
        (Kind::NeoForge, [major, minor, revision @ ..]) if *major >= 26 && revision.len() <= 1 => {
            Ok(format!(
                "{major}.{minor}.{}.",
                revision.first().unwrap_or(&0)
            ))
        }
        _ => Err(format!("{kind} does not support this Minecraft release")),
    }
}

/// Read only the leaf values of the Maven version list. Never interpret any XML entities.
pub fn releases(kind: Kind, game: &str, xml: &str) -> Result<Vec<Release>> {
    let prefix = version_prefix(kind, game)?;
    let versions = xml
        .split_once("<versions>")
        .and_then(|(_, s)| s.split_once("</versions>"))
        .ok_or("missing Maven version list")?
        .0;
    let mut list = Vec::new();
    let mut seen = HashSet::new();
    for token in versions.split("<version>").skip(1) {
        let version = token
            .split_once("</version>")
            .ok_or("incomplete Maven version")?
            .0
            .trim();
        if !valid_token(version) || !version.starts_with(&prefix) || version.contains("+snapshot") {
            continue;
        }
        let short = if kind == Kind::Forge {
            &version[prefix.len()..]
        } else {
            version
        };
        if short.is_empty() || !seen.insert(short) {
            continue;
        }
        list.push(Release {
            version: short.into(),
            stable: !short.contains('-'),
        });
    }
    list.sort_by_cached_key(|r| {
        std::cmp::Reverse((
            r.stable,
            r.version
                .split(['.', '-'])
                .map(|p| p.parse::<u32>().unwrap_or_default())
                .collect::<Vec<_>>(),
        ))
    });
    if list.is_empty() {
        return Err(format!("no {kind} available for Minecraft {game}"));
    }
    Ok(list)
}

fn profile_id(game: &str, loader: &Loader) -> String {
    if loader.kind == Kind::Forge {
        format!("{game}-forge-{}", loader.version)
    } else {
        format!("neoforge-{}", loader.version)
    }
}

/// Some profiles locate the patched client via FML instead of listing it on
/// the classpath. In both formats the installation must account for the file.
pub fn patched_paths(game: &str, loader: &Loader) -> Result<Vec<String>> {
    let v = &loader.version;
    let coords = match loader.kind {
        Kind::NeoForge => vec![
            format!("net.neoforged:neoforge:{v}:client"),
            format!("net.neoforged:minecraft-client-patched:{v}"),
        ],
        Kind::Forge => vec![format!("net.minecraftforge:forge:{game}-{v}:client")],
        _ => return Err("unexpected installer".into()),
    };
    coords
        .into_iter()
        .map(|name| Ok(name.parse::<Maven>()?.path()))
        .collect()
}

pub fn installer_url(game: &str, loader: &Loader) -> Result<String> {
    loader.validate(game)?;
    let prefix = version_prefix(loader.kind, game)?;
    let id = match loader.kind {
        Kind::NeoForge if loader.version.starts_with(&prefix) => loader.version.clone(),
        Kind::Forge if !loader.version.starts_with(&prefix) => {
            format!("{prefix}{}", loader.version)
        }
        _ => return Err(format!("{loader} is not compatible with {game}")),
    };
    Ok(format!(
        "{}/{id}/{}-{id}-installer.jar",
        loader.kind.api(),
        loader.kind.id()
    ))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Library {
    pub name: String,
    pub downloads: Downloads,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Downloads {
    pub artifact: MavenFile,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MavenFile {
    pub path: String,
    pub sha1: String,
    pub url: String,
    pub size: u64,
}
impl Library {
    pub fn path(&self) -> Result<String> {
        let path = self.name.parse::<Maven>()?.path();
        let data = &self.downloads.artifact;
        if path != data.path
            || !Checksum::Sha1(data.sha1.clone()).valid()
            || data.size == 0
            || data.size > 1024 * 1024 * 1024
        {
            return Err(format!("invalid metadata for {}", self.name));
        }
        Ok(path)
    }
    pub fn download(&self, kind: Kind) -> Result<Artifact> {
        let path = self.path()?;
        let data = &self.downloads.artifact;
        let base = match kind {
            Kind::NeoForge => "https://maven.neoforged.net/releases/",
            Kind::Forge => "https://maven.minecraftforge.net/",
            _ => return Err("unexpected installer".into()),
        };
        if ![base, "https://libraries.minecraft.net/"]
            .iter()
            .any(|b| data.url.strip_prefix(b) == Some(path.as_str()))
        {
            return Err(format!("unexpected library source for {}", self.name));
        }
        let item = Artifact {
            path: format!("components/{}/cache/{path}", kind.id()),
            url: data.url.clone(),
            size: data.size,
            checksum: Checksum::Sha1(data.sha1.clone()),
        };
        item.validate()?;
        Ok(item)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Data {
    pub client: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Processor {
    pub jar: String,
    #[serde(default)]
    pub classpath: Vec<String>,
    #[serde(default)]
    pub sides: Option<Vec<String>>,
    pub args: Vec<String>,
    #[serde(default)]
    pub outputs: BTreeMap<String, String>,
}
impl Processor {
    pub fn client(&self) -> bool {
        self.sides
            .as_ref()
            .is_none_or(|s| s.iter().any(|v| v == "client"))
    }
    pub fn task(&self) -> Option<&str> {
        self.args
            .windows(2)
            .find(|p| p[0] == "--task")
            .map(|p| p[1].as_str())
    }
    pub fn copy_mappings(&self) -> bool {
        self.task() == Some("DOWNLOAD_MOJMAPS") && !self.args.iter().any(|v| v == "--sanitize")
    }
    pub fn validate(&self, kind: Kind) -> Result<()> {
        let coord = self.jar.parse::<Maven>()?;
        let allowed = match (kind, coord.group.as_str(), coord.name.as_str()) {
            (Kind::NeoForge, "net.neoforged.installertools", "installertools")
            | (Kind::Forge, "net.minecraftforge", "installertools") => matches!(
                self.task(),
                Some("MCP_DATA" | "DOWNLOAD_MOJMAPS" | "MERGE_MAPPING" | "PROCESS_MINECRAFT_JAR")
            ),
            (Kind::NeoForge, "net.neoforged.installertools", "binarypatcher" | "jarsplitter")
            | (Kind::NeoForge, "net.neoforged", "AutoRenamingTool")
            | (
                Kind::Forge,
                "net.minecraftforge",
                "binarypatcher" | "jarsplitter" | "ForgeAutoRenamingTool",
            ) => self.task().is_none(),
            _ => false,
        };
        if !allowed
            || coord.extension != "jar"
            || self.args.len() > 96
            || self.classpath.len() > 128
        {
            return Err(format!("unsupported installation processor {}", self.jar));
        }
        for arg in &self.args {
            if arg == "{ROOT}/libraries/" || variable(arg).is_some() || bracket(arg).is_some() {
                continue;
            }
            if !valid_token(arg) {
                return Err(format!("unexpected processor argument {arg}"));
            }
        }
        Ok(())
    }
}
pub fn bracket(value: &str) -> Option<&str> {
    value.strip_prefix('[')?.strip_suffix(']')
}
pub fn variable(value: &str) -> Option<&str> {
    value.strip_prefix('{')?.strip_suffix('}')
}

#[derive(Clone, Debug, Deserialize)]
pub struct Installer {
    pub spec: u32,
    pub profile: String,
    pub version: String,
    pub minecraft: String,
    pub data: BTreeMap<String, Data>,
    pub processors: Vec<Processor>,
    pub libraries: Vec<Library>,
}
impl Installer {
    pub fn client(&self) -> impl Iterator<Item = &Processor> {
        self.processors.iter().filter(|p| p.client())
    }
    pub fn data_path(&self, key: &str) -> Result<String> {
        let entry = self.data.get(key).ok_or_else(|| format!("missing {key}"))?;
        let coord = bracket(&entry.client)
            .ok_or("expected installer coordinate")?
            .parse::<Maven>()?;
        Ok(coord.path())
    }
    pub fn literal(&self, key: &str) -> Result<&str> {
        let data = &self
            .data
            .get(key)
            .ok_or_else(|| format!("missing {key}"))?
            .client;
        data.strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .ok_or_else(|| "expected literal value".into())
    }
    pub fn inputs(&self, game: &str, loader: &Loader, launch: &Version) -> Result<Vec<Artifact>> {
        let kind = loader.kind;
        installer_url(game, loader)?;
        let identity = profile_id(game, loader);
        if self.spec != 1
            || self.minecraft != game
            || self.version != identity
            || !self.profile.eq_ignore_ascii_case(kind.id())
            || self.client().count() == 0
            || self.client().count() > 20
        {
            return Err(format!(
                "unsupported client install profile for {loader} and {game}"
            ));
        }
        launch.validate(game, loader)?;
        if self.libraries.len() > 512 {
            return Err("too many installer libraries".into());
        }
        let patched = self.data_path("PATCHED")?;
        if !patched_paths(game, loader)?.contains(&patched)
            || !self
                .client()
                .any(|p| p.args.windows(2).any(|a| a == ["--output", "{PATCHED}"]))
            || !self
                .data
                .get("BINPATCH")
                .is_some_and(|p| p.client == "/data/client.lzma")
        {
            return Err("missing client patches".into());
        }
        if self.data.contains_key("PATCHED_SHA")
            && !Checksum::Sha1(self.literal("PATCHED_SHA")?.into()).valid()
        {
            return Err("invalid patched client checksum".into());
        }
        let mut files = BTreeMap::new();
        let mut names = HashSet::new();
        for lib in self.libraries.iter().chain(&launch.libraries) {
            let path = lib.path()?;
            if lib.downloads.artifact.url.is_empty() && path == patched {
                continue;
            }
            let item = lib.download(kind)?;
            names.insert(lib.name.as_str());
            if let Some(old) = files.insert(path, item.clone())
                && old != item
            {
                return Err(format!("conflicting library {}", lib.name));
            }
        }
        for p in self.client() {
            p.validate(kind)?;
            for artifact in p.classpath.iter().chain([&p.jar]) {
                if !names.contains(artifact.as_str()) {
                    return Err(format!("undeclared tool {artifact}"));
                }
            }
            // Reject unsupported tasks and outputs before any processor can run.
            if p.task() == Some("DOWNLOAD_MOJMAPS") && !p.copy_mappings() {
                return Err("unsupported mappings transformation".into());
            }
            for (key, value) in &p.outputs {
                self.data_path(variable(key).ok_or("invalid processor output")?)?;
                let sum = match variable(value) {
                    Some(token) => self.literal(token)?,
                    None => value,
                };
                if !Checksum::Sha1(sum.into()).valid() {
                    return Err("invalid processor output checksum".into());
                }
            }
            for arg in &p.args {
                if let Some(key) = variable(arg)
                    && !matches!(key, "MINECRAFT_JAR" | "SIDE" | "BINPATCH")
                {
                    self.data_path(key)?;
                }
                if let Some(name) = bracket(arg)
                    && !names.contains(name)
                {
                    return Err(format!("undeclared input {name}"));
                }
            }
        }
        Ok(files.into_values().collect())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub id: String,
    pub inherits_from: String,
    pub main_class: String,
    pub arguments: Arguments,
    pub libraries: Vec<Library>,
}
impl Version {
    pub fn validate(&self, game: &str, loader: &Loader) -> Result<()> {
        installer_url(game, loader)?;
        if self.inherits_from != game
            || !loader.kind.supports(&self.main_class)
            || self.id != profile_id(game, loader)
            || self.libraries.is_empty()
            || self.libraries.len() > 512
        {
            return Err("unsupported loader or game version".into());
        }
        for lib in &self.libraries {
            lib.path()?;
        }
        if self.arguments.jvm.len() > 100 || self.arguments.game.len() > 100 {
            return Err("too many loader arguments".into());
        }
        for arg in &self.arguments.jvm {
            if arg.starts_with("${library_directory}/") {
                for path in arg.split("${classpath_separator}") {
                    let rel = path
                        .strip_prefix("${library_directory}/")
                        .ok_or("invalid module path")?;
                    if !safe_relative(rel)
                        || !self
                            .libraries
                            .iter()
                            .any(|l| l.downloads.artifact.path == rel)
                    {
                        return Err("unexpected library in module path".into());
                    }
                }
            }
            let fixed = matches!(
                arg.as_str(),
                "-Djava.net.preferIPv6Addresses=system"
                    | "-XX:+UseCompactObjectHeaders"
                    | "-XX:StackShadowPages=32"
                    | "-p"
                    | "--module-path"
                    | "--add-modules"
                    | "ALL-MODULE-PATH"
                    | "--add-opens"
                    | "--add-exports"
            );
            let property = ["-DignoreList=", "-DmergeModules=", "-DlibraryDirectory="]
                .iter()
                .any(|k| arg.starts_with(k));
            let module = arg.starts_with("java.base/") || arg.starts_with("jdk.naming.dns/");
            if !(fixed || property || module || arg.starts_with("${library_directory}/"))
                || arg.contains("..")
                || arg.chars().any(char::is_control)
            {
                return Err(format!("unexpected loader JVM option {arg}"));
            }
        }
        let mut flags = HashSet::new();
        for pair in self.arguments.game.chunks(2) {
            let [flag, value] = pair else {
                return Err("missing loader option value".into());
            };
            let valid = match flag.as_str() {
                "--fml.mcVersion" => value == game,
                "--fml.neoForgeVersion" => {
                    loader.kind == Kind::NeoForge && *value == loader.version
                }
                "--fml.forgeVersion" => loader.kind == Kind::Forge && *value == loader.version,
                "--fml.forgeGroup" => value == "net.minecraftforge",
                "--launchTarget" => matches!(
                    value.as_str(),
                    "forgeclient" | "forge_client" | "neoforgeclient"
                ),
                "--fml.fmlVersion" | "--fml.neoFormVersion" | "--fml.mcpVersion" => {
                    valid_token(value)
                }
                _ => false,
            };
            if !valid || !flags.insert(flag) {
                return Err(format!("unexpected loader option {flag} {value}"));
            }
        }
        Ok(())
    }
    pub fn configure(
        &self,
        game: &str,
        loader: &Loader,
        target: Target,
        libraries: &str,
        plan: &mut LaunchPlan,
    ) -> Result<()> {
        self.validate(game, loader)?;
        let sep = if target == Target::WindowsX64 {
            ";"
        } else {
            ":"
        };
        let mut modules = HashSet::new();
        let mut cp = Vec::new();
        for lib in &self.libraries {
            let path = lib.path()?;
            let parent = path.rsplitn(3, '/').nth(2).ok_or("invalid path")?;
            modules.insert(parent.to_owned());
            cp.push(format!("{libraries}/{path}"));
        }
        for path in &plan.classpath {
            if let Some((_, rel)) = path.rsplit_once("/libraries/") {
                let name = rel
                    .rsplitn(3, '/')
                    .nth(2)
                    .ok_or("invalid library directory")?;
                if !modules.contains(name) && !cp.contains(path) {
                    cp.push(path.clone())
                }
            } else if self.main_class == BOOTSTRAP {
                cp.push(path.clone())
            }
        }
        let index = plan
            .jvm
            .iter()
            .position(|v| matches!(v.as_str(), "-cp" | "-classpath" | "--class-path"))
            .ok_or("missing classpath switch")?
            + 1;
        *plan.jvm.get_mut(index).ok_or("missing classpath value")? = cp.join(sep);
        plan.classpath = cp;
        plan.main_class = self.main_class.clone();
        for arg in &self.arguments.jvm {
            let value = arg
                .replace("${classpath_separator}", sep)
                .replace("${version_name}", game)
                .replace("${library_directory}", libraries);
            if value.contains("${") {
                return Err("unknown variable in loader arguments".into());
            }
            plan.jvm.push(value)
        }
        plan.game.extend(self.arguments.game.iter().cloned());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn release_filter_uses_a_whole_minecraft_version() {
        let xml = "<versions><version>21.1.3</version><version>21.11.4</version><version>21.1.12</version><version>21.1.13-beta</version><version>26.4.1.0-beta</version><version>1.20.1-47.4.32</version></versions>";
        let versions = releases(Kind::NeoForge, "1.21.1", xml).unwrap();
        assert_eq!(versions.len(), 3);
        assert_eq!(versions[0].version, "21.1.12");
        assert!(!versions[2].stable);
        assert_eq!(
            releases(Kind::Forge, "1.20.1", xml).unwrap()[0].version,
            "47.4.32"
        );
        assert_eq!(
            releases(Kind::NeoForge, "26.4.1", xml).unwrap()[0].version,
            "26.4.1.0-beta"
        );
        assert!(releases(Kind::Forge, "1.12.2", xml).is_err());
    }
    #[test]
    fn installer_paths_are_derived_from_loader_and_game() {
        let forge: Loader = "forge:47.4.32".parse().unwrap();
        assert_eq!(
            installer_url("1.20.1", &forge).unwrap(),
            "https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.4.32/forge-1.20.1-47.4.32-installer.jar"
        );
        let neo: Loader = "neoforge:21.1.269".parse().unwrap();
        assert!(installer_url("1.21.11", &neo).is_err());
        assert!(installer_url("../1.21.1", &neo).is_err());
        assert!(
            installer_url("1.21.1", &neo)
                .unwrap()
                .ends_with("/neoforge-21.1.269-installer.jar")
        );
    }
    #[test]
    fn processors_reject_foreign_classes_and_arbitrary_paths() {
        let mut p:Processor=serde_json::from_value(json!({"jar":"net.neoforged.installertools:installertools:4.0.17:fatjar","sides":["client"],"args":["--task","PROCESS_MINECRAFT_JAR","--input","{MINECRAFT_JAR}","--output","{PATCHED}","--extract-libraries-to","{ROOT}/libraries/"]})).unwrap();
        assert!(p.client());
        assert!(p.validate(Kind::NeoForge).is_ok());
        assert!(p.validate(Kind::Forge).is_err());
        p.args.push("../../untrusted".into());
        assert!(p.validate(Kind::NeoForge).is_err());
        p.args.pop();
        p.jar = "arbitrary:tool:1.0".into();
        assert!(p.validate(Kind::NeoForge).is_err());
        p.sides = Some(vec!["server".into()]);
        assert!(!p.client());
    }
    #[test]
    fn a_maven_file_cannot_choose_its_own_path_or_host() {
        let mut lib:Library=serde_json::from_value(json!({"name":"net.test:lib:1","downloads":{"artifact":{
            "path":"net/test/lib/1/lib-1.jar","url":"https://maven.minecraftforge.net/net/test/lib/1/lib-1.jar","size":1234,"sha1":"a".repeat(40)
        }}})).unwrap();
        assert!(lib.download(Kind::Forge).is_ok());
        assert!(lib.download(Kind::NeoForge).is_err());
        lib.downloads.artifact.url = "https://example.com/net/test/lib/1/lib-1.jar".into();
        assert!(lib.download(Kind::Forge).is_err());
        lib.downloads.artifact.path = "../client.jar".into();
        assert!(lib.path().is_err());
    }
    fn profile() -> Version {
        serde_json::from_value(json!({
            "id":"neoforge-21.1.269", "inheritsFrom":"1.21.1",
            "mainClass":BOOTSTRAP,
            "arguments":{
                "game":["--fml.neoForgeVersion","21.1.269","--fml.mcVersion","1.21.1","--launchTarget","forgeclient"],
                "jvm":["-DlibraryDirectory=${library_directory}","-p","${library_directory}/a/b/2/b-2.jar"]
            },
            "libraries":[{"name":"a:b:2","downloads":{"artifact":{
                "path":"a/b/2/b-2.jar","url":"https://maven.neoforged.net/releases/a/b/2/b-2.jar","size":12,"sha1":"a".repeat(40)
            }}}]
        })).unwrap()
    }

    #[test]
    fn loader_libraries_precede_vanilla_and_replace_older_modules() {
        let loader = "neoforge:21.1.269".parse().unwrap();
        for (target, sep) in [(Target::LinuxX64, ":"), (Target::WindowsX64, ";")] {
            let mut plan = LaunchPlan {
                java: "java".into(),
                major: 21,
                working_dir: "world".into(),
                natives: "natives".into(),
                classpath: vec![
                    "root/libraries/a/b/1/b-1.jar".into(),
                    "root/libraries/a/c/1/c-1.jar".into(),
                    "root/versions/1.21.1/1.21.1.jar".into(),
                ],
                jvm: vec!["-cp".into(), "old".into()],
                main_class: "vanilla".into(),
                game: vec!["--demo".into()],
            };
            profile()
                .configure("1.21.1", &loader, target, "Мой путь", &mut plan)
                .unwrap();
            assert_eq!(
                plan.classpath,
                [
                    "Мой путь/a/b/2/b-2.jar",
                    "root/libraries/a/c/1/c-1.jar",
                    "root/versions/1.21.1/1.21.1.jar"
                ]
            );
            assert_eq!(plan.jvm[1], plan.classpath.join(sep));
            assert_eq!(
                plan.jvm[2..],
                [
                    "-DlibraryDirectory=Мой путь",
                    "-p",
                    "Мой путь/a/b/2/b-2.jar"
                ]
            );
            assert_eq!(plan.main_class, BOOTSTRAP);
            assert_eq!(plan.game[0], "--demo");
        }
    }

    #[test]
    fn release_identity_game_arguments_and_module_paths_must_match() {
        let loader = "neoforge:21.1.269".parse().unwrap();
        let valid = |v: &Version| v.validate("1.21.1", &loader).is_ok();
        let mut v = profile();
        assert!(valid(&v));
        v.id = "neoforge-21.1.268".into();
        assert!(!valid(&v));
        v = profile();
        v.arguments.game[1] = "21.1.270".into();
        assert!(!valid(&v));
        v = profile();
        v.arguments.game[5] = "forgeserver".into();
        assert!(!valid(&v));
        v = profile();
        v.arguments.jvm[2] = "${library_directory}/other.jar".into();
        assert!(!valid(&v));
    }

    #[test]
    fn validate_all_client_processors_before_execution() {
        let loader = "neoforge:21.1.269".parse().unwrap();
        let mut installer:Installer=serde_json::from_value(json!({
            "minecraft":"1.21.1","version":"neoforge-21.1.269","profile":"NeoForge","spec":1,
            "data":{"BINPATCH":{"client":"/data/client.lzma"},"PATCHED":{"client":"[net.neoforged:neoforge:21.1.269:client]"}},
            "processors":[{"sides":["server"],"jar":"unsupported:server:1","args":[]},
                {"jar":"net.neoforged.installertools:binarypatcher:2","args":["--output","{PATCHED}","--apply","{BINPATCH}"]}],
            "libraries":[{"name":"net.neoforged.installertools:binarypatcher:2",
                "downloads":{"artifact":{"path":"net/neoforged/installertools/binarypatcher/2/binarypatcher-2.jar","url":"https://maven.neoforged.net/releases/net/neoforged/installertools/binarypatcher/2/binarypatcher-2.jar","size":2,"sha1":"1".repeat(40)}}}]
        })).unwrap();
        let valid = |i: &Installer| i.inputs("1.21.1", &loader, &profile()).is_ok();
        assert!(valid(&installer));
        assert_eq!(installer.client().count(), 1);
        installer.processors[1]
            .outputs
            .insert("{PATCHED}".into(), "{UNKNOWN_SHA}".into());
        assert!(!valid(&installer));
        installer.processors[1].outputs.clear();
        installer.processors[1].args.push("{MISSING}".into());
        assert!(!valid(&installer));
        installer.processors[1].args.pop();
        installer.data.get_mut("PATCHED").unwrap().client = "[a:b:2]".into();
        assert!(!valid(&installer));
    }
}
