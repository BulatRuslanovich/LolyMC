//! Resolve metadata supplied by the official loader service. No network or filesystem I/O.
use crate::{
    install::{Artifact, Checksum},
    instances::valid_id,
    launch::LaunchPlan,
    minecraft::Target,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, fmt, str::FromStr};

pub const FABRIC_MAVEN: &str = "https://maven.fabricmc.net/";
pub const QUILT_MAVEN: &str = "https://maven.quiltmc.org/repository/release/";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Fabric,
    Quilt,
    NeoForge,
    Forge,
}

impl Kind {
    pub fn has_processors(self) -> bool {
        matches!(self, Self::NeoForge | Self::Forge)
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Fabric => "fabric",
            Self::Quilt => "quilt",
            Self::NeoForge => "neoforge",
            Self::Forge => "forge",
        }
    }
    pub fn api(self) -> &'static str {
        match self {
            Self::Fabric => "https://meta.fabricmc.net/v2",
            Self::Quilt => "https://meta.quiltmc.org/v3",
            Self::NeoForge => "https://maven.neoforged.net/releases/net/neoforged/neoforge",
            Self::Forge => "https://maven.minecraftforge.net/net/minecraftforge/forge",
        }
    }
    pub fn supports(self, name: &str) -> bool {
        match self {
            Self::Fabric => matches!(
                name,
                "net.fabricmc.loader.impl.launch.knot.KnotClient"
                    | "net.fabricmc.loader.launch.knot.KnotClient"
            ),
            Self::Quilt => name == "org.quiltmc.loader.impl.launch.knot.KnotClient",
            Self::NeoForge => matches!(
                name,
                "cpw.mods.bootstraplauncher.BootstrapLauncher" | "net.neoforged.fml.startup.Client"
            ),
            Self::Forge => matches!(
                name,
                "cpw.mods.bootstraplauncher.BootstrapLauncher"
                    | "net.minecraftforge.bootstrap.ForgeBootstrap"
            ),
        }
    }
    pub fn coordinate(self) -> &'static str {
        match self {
            Self::Fabric => "net.fabricmc:fabric-loader",
            Self::Quilt => "org.quiltmc:quilt-loader",
            Self::NeoForge => "net.neoforged:neoforge",
            Self::Forge => "net.minecraftforge:forge",
        }
    }
    pub fn list_url(self, game: &str) -> Result<String, String> {
        if !valid_token(game) {
            return Err("invalid game version for mod loader".into());
        }
        if self.has_processors() {
            return Ok(format!("{}/maven-metadata.xml", self.api()));
        }
        Ok(format!("{}/versions/loader/{game}", self.api()))
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Fabric => "Fabric",
            Self::Quilt => "Quilt",
            Self::NeoForge => "NeoForge",
            Self::Forge => "Forge",
        })
    }
}
impl FromStr for Kind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "fabric" => Ok(Kind::Fabric),
            "quilt" => Ok(Kind::Quilt),
            "neoforge" => Ok(Kind::NeoForge),
            "forge" => Ok(Kind::Forge),
            _ => Err(format!("unsupported loader {s}")),
        }
    }
}

pub fn valid_token(s: &str) -> bool {
    valid_id(s)
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'+' | b'.' | b'_'))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Loader {
    pub kind: Kind,
    pub version: String,
}
impl fmt::Display for Loader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.kind, self.version)
    }
}
impl FromStr for Loader {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let (kind, version) = s.split_once(':').ok_or("expected loader:VERSION")?;
        Self::new(kind.parse()?, version)
    }
}
impl Loader {
    pub fn new(kind: Kind, version: &str) -> Result<Self, String> {
        if !valid_token(version) {
            return Err("invalid loader version".into());
        }
        Ok(Self {
            kind,
            version: version.into(),
        })
    }
    pub fn validate(&self, game: &str) -> Result<(), &'static str> {
        if !valid_token(game) || !valid_token(&self.version) {
            Err("invalid game or loader version")
        } else {
            Ok(())
        }
    }
    pub fn pin(&self, game: &str) -> Result<String, String> {
        self.validate(game)?;
        Ok(format!(
            "metadata/loaders/{}/{game}/{}.json",
            self.kind.id(),
            self.version
        ))
    }
    pub fn profile_url(&self, game: &str) -> Result<String, String> {
        self.validate(game)?;
        Ok(format!(
            "{}/{}/profile/json",
            self.kind.list_url(game)?,
            self.version
        ))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub stable: bool,
}

pub fn releases(kind: Kind, entries: &Value) -> Result<Vec<Release>, String> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for row in entries.as_array().ok_or("invalid loader response")? {
        let version = row["loader"]["version"]
            .as_str()
            .ok_or("missing loader version")?;
        if valid_token(version)
            && seen.insert(version)
            && row["loader"]["maven"] == format!("{}:{version}", kind.coordinate())
        {
            let stable = row["loader"]["stable"]
                .as_bool()
                .unwrap_or(!version.contains('-'));
            result.push(Release {
                version: version.to_owned(),
                stable,
            });
        }
    }
    // Quilt's service does not guarantee newest-first ordering.
    result.sort_by_cached_key(|r| {
        std::cmp::Reverse((
            r.stable,
            r.version
                .split(['.', '-', '+'])
                .map(|v| v.parse::<u32>().unwrap_or(0))
                .collect::<Vec<_>>(),
        ))
    });
    if result.is_empty() {
        return Err(format!("no {kind} releases for this game version"));
    }
    Ok(result)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Maven {
    pub group: String,
    pub name: String,
    pub version: String,
    pub classifier: Option<String>,
    pub extension: String,
}
impl FromStr for Maven {
    type Err = String;
    fn from_str(coord: &str) -> Result<Self, String> {
        let (body, extension) = coord.split_once('@').unwrap_or((coord, "jar"));
        let parts: Vec<_> = body.split(':').collect();
        if !matches!(parts.len(), 3 | 4)
            || !parts.iter().all(|v| valid_token(v))
            || !parts[0].split('.').all(valid_token)
            || !valid_token(extension)
        {
            return Err(format!("invalid Maven coordinate {coord}"));
        }
        Ok(Self {
            group: parts[0].into(),
            name: parts[1].into(),
            version: parts[2].into(),
            classifier: parts.get(3).map(|v| (*v).to_owned()),
            extension: extension.into(),
        })
    }
}
impl Maven {
    pub fn path(&self) -> String {
        let suffix = self
            .classifier
            .as_ref()
            .map(|c| format!("-{c}"))
            .unwrap_or_default();
        format!(
            "{}/{}/{}/{}-{}{suffix}.{}",
            self.group.replace('.', "/"),
            self.name,
            self.version,
            self.name,
            self.version,
            self.extension
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Dependency {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub sha512: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}
impl Dependency {
    pub fn checksum(&self) -> Option<Checksum> {
        self.sha512
            .clone()
            .map(Checksum::Sha512)
            .or_else(|| self.sha256.clone().map(Checksum::Sha256))
            .or_else(|| self.sha1.clone().map(Checksum::Sha1))
    }
    pub fn artifact(&self, kind: Kind) -> Result<Artifact, String> {
        let coord = self.name.parse::<Maven>()?;
        let source = match self.url.as_str() {
            FABRIC_MAVEN => "fabric",
            QUILT_MAVEN if kind == Kind::Quilt => "quilt",
            _ => return Err(format!("unsupported source for {}", self.name)),
        };
        if coord.extension != "jar" {
            return Err("expected loader JAR".into());
        }
        let path = coord.path();
        let item = Artifact {
            path: format!("components/{source}/{path}"),
            url: format!("{}{path}", self.url),
            size: self.size.ok_or("missing loader file size")?,
            checksum: self.checksum().ok_or("missing loader checksum")?,
        };
        item.validate()?;
        if !(1..=512 * 1024 * 1024).contains(&item.size) {
            return Err("unexpected loader library size".into());
        }
        Ok(item)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Arguments {
    #[serde(default)]
    pub jvm: Vec<String>,
    #[serde(default)]
    pub game: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub inherits_from: String,
    pub main_class: String,
    pub arguments: Arguments,
    pub libraries: Vec<Dependency>,
}
impl Profile {
    pub fn validate(&self, game: &str, loader: &Loader) -> Result<(), String> {
        loader.validate(game)?;
        if loader.kind.has_processors()
            || self.inherits_from != game
            || !loader.kind.supports(&self.main_class)
        {
            return Err("loader profile does not match the game or main class".into());
        }
        if !self.arguments.game.is_empty()
            || self.arguments.jvm.iter().any(|arg| {
                !matches!(
                    arg.trim(),
                    "-XX:+UnlockDiagnosticVMOptions"
                        | "-XX:-UseBASE64Intrinsics"
                        | "-DFabricMcEmu= net.minecraft.client.main.Main"
                )
            })
        {
            return Err("unexpected loader arguments".into());
        }
        let expected = format!("{}:{}", loader.kind.coordinate(), loader.version);
        if self.libraries.is_empty()
            || self.libraries.len() > 128
            || !self.libraries.iter().any(|dep| dep.name == expected)
        {
            return Err(format!("missing or incorrect {loader} library"));
        }
        let mut seen = HashSet::new();
        for lib in &self.libraries {
            let coord = lib.name.parse::<Maven>()?;
            if !seen.insert(coord.path().to_ascii_lowercase()) {
                return Err("duplicate loader library".into());
            }
            if coord.extension != "jar"
                || !(lib.url == FABRIC_MAVEN
                    || (loader.kind == Kind::Quilt && lib.url == QUILT_MAVEN))
            {
                return Err("untrusted loader library source".into());
            }
            if lib.checksum().is_some_and(|c| !c.valid()) {
                return Err("invalid loader checksum".into());
            }
        }
        Ok(())
    }
    pub fn artifacts(&self, game: &str, loader: &Loader) -> Result<Vec<Artifact>, String> {
        self.validate(game, loader)?;
        self.libraries
            .iter()
            .map(|d| d.artifact(loader.kind))
            .collect()
    }
    pub fn configure(
        &self,
        game: &str,
        loader: &Loader,
        target: Target,
        root: &str,
        plan: &mut LaunchPlan,
    ) -> Result<(), String> {
        let files = self.artifacts(game, loader)?;
        let mut cp = files
            .iter()
            .map(|a| format!("{root}/{}", a.path))
            .collect::<Vec<_>>();
        let mut seen = HashSet::new();
        for path in &plan.classpath {
            if seen.insert(path) {
                cp.push(path.clone())
            }
        }
        let index = plan
            .jvm
            .iter()
            .position(|v| matches!(v.as_str(), "-cp" | "-classpath" | "--class-path"))
            .ok_or("missing classpath switch")?
            + 1;
        let sep = if target == Target::WindowsX64 {
            ";"
        } else {
            ":"
        };
        *plan.jvm.get_mut(index).ok_or("missing classpath value")? = cp.join(sep);
        plan.classpath = cp;
        plan.jvm.extend(self.arguments.jvm.iter().cloned());
        plan.main_class = self.main_class.clone();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_valid_maven_coordinates_can_become_file_paths() {
        let c: Maven = "org.example:library:1.2+build.4:client@jar"
            .parse()
            .unwrap();
        assert_eq!(
            c.path(),
            "org/example/library/1.2+build.4/library-1.2+build.4-client.jar"
        );
        for bad in [
            "../io:a:1",
            "io::1",
            "io:test:1/../2",
            "io:test:1:bin@../zip",
            "com..io:test:2",
            "io:con:1",
            "a:b:c:d:e",
        ] {
            assert!(bad.parse::<Maven>().is_err(), "{bad}");
        }
    }
    #[test]
    fn latest_stable_release_uses_numeric_order_and_game_specific_results() {
        let rows:Vec<_>=["0.20.1-beta.3","0.9.9","0.11.0","0.11.0"].iter().map(|version|json!({
            "loader":{"version":version,"maven":format!("org.quiltmc:quilt-loader:{version}")}
        })).collect();
        let data = json!(rows);
        let versions = releases(Kind::Quilt, &data).unwrap();
        assert_eq!(versions.len(), 3);
        assert_eq!(versions[0].version, "0.11.0");
        assert!(!versions[2].stable);
        assert!(releases(Kind::Fabric, &data).is_err());
    }
    fn profile() -> Profile {
        serde_json::from_value(json!({
            "inheritsFrom":"1.21.1",
            "mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient",
            "arguments":{"game":[],"jvm":["-XX:+UnlockDiagnosticVMOptions"]},
            "libraries":[{"name":"net.fabricmc:fabric-loader:0.20.1","url":FABRIC_MAVEN,"size":42,"sha1":"a".repeat(40)}]
        })).unwrap()
    }
    #[test]
    fn profile_cannot_change_executables_or_point_outside_the_repository() {
        let loader = "fabric:0.20.1".parse::<Loader>().unwrap();
        assert!(profile().artifacts("1.21.1", &loader).is_ok());
        assert!(profile().artifacts("1.20.1", &loader).is_err());
        assert!(
            profile()
                .artifacts("1.21.1", &"fabric:0.20.0".parse().unwrap())
                .is_err()
        );
        let mut p = profile();
        p.libraries[0].url = "https://example.com/".into();
        assert!(p.validate("1.21.1", &loader).is_err());
        let mut p = profile();
        p.arguments.jvm.push("-javaagent:untrusted.jar".into());
        assert!(p.validate("1.21.1", &loader).is_err());
        let mut p = profile();
        p.main_class = "OtherMain".into();
        assert!(p.validate("1.21.1", &loader).is_err());
        assert!("quilt:..".parse::<Loader>().is_err());
        assert!(loader.pin("../../test").is_err());
    }
    #[test]
    fn loader_libraries_come_first_and_minecraft_remains_on_classpath() {
        let loader = "fabric:0.20.1".parse::<Loader>().unwrap();
        for (target, sep) in [(Target::LinuxX64, ":"), (Target::WindowsX64, ";")] {
            let mut plan = LaunchPlan {
                java: String::new(),
                major: 21,
                working_dir: String::new(),
                natives: String::new(),
                classpath: vec!["old.jar".into(), "client.jar".into()],
                jvm: vec!["-cp".into(), "original".into()],
                main_class: "Vanilla".into(),
                game: vec!["--demo".into()],
            };
            profile()
                .configure("1.21.1", &loader, target, "folder", &mut plan)
                .unwrap();
            assert!(plan.classpath[0].ends_with("/fabric-loader-0.20.1.jar"));
            assert_eq!(plan.jvm[1], plan.classpath.join(sep));
            assert_eq!(plan.classpath.last().unwrap(), "client.jar");
            assert_eq!(plan.main_class, profile().main_class);
            assert_eq!(plan.game, ["--demo"]);
        }
    }
}
