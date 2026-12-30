//! Pure artifact resolution. Runtime decides which files already exist and whether to go online.
use crate::{instances::valid_id, launch::safe_relative, minecraft::Target};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

pub const VERSION_INDEX: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const RESOURCES: &str = "https://resources.download.minecraft.net";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Checksum {
    Sha1(String),
    Sha256(String),
    Sha512(String),
}
impl Checksum {
    pub fn hex(&self) -> &str {
        match self {
            Self::Sha1(s) | Self::Sha256(s) | Self::Sha512(s) => s,
        }
    }
    pub fn valid(&self) -> bool {
        let expected = match self {
            Self::Sha1(_) => 40,
            Self::Sha256(_) => 64,
            Self::Sha512(_) => 128,
        };
        self.hex().len() == expected && self.hex().bytes().all(|c| c.is_ascii_hexdigit())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    pub path: String,
    pub url: String,
    pub size: u64,
    pub checksum: Checksum,
}
impl Artifact {
    pub fn validate(&self) -> Result<(), String> {
        if !self.checksum.valid() {
            return Err(format!("invalid checksum for {}", self.path));
        }
        if !safe_relative(&self.path) {
            return Err(format!("unsafe target {}", self.path));
        }
        if !self.url.starts_with("https://") {
            return Err(format!("expected HTTPS for {}", self.path));
        }
        if self.size > 4 * 1024 * 1024 * 1024 {
            return Err(format!("artifact is too large: {}", self.path));
        }
        Ok(())
    }
    pub fn mojang(path: String, object: &Value) -> Result<Self, String> {
        let spec = Self {
            path,
            url: object["url"].as_str().ok_or("missing URL")?.into(),
            size: object["size"].as_u64().ok_or("missing size")?,
            checksum: Checksum::Sha1(object["sha1"].as_str().ok_or("missing SHA-1")?.into()),
        };
        spec.validate()?;
        Ok(spec)
    }
}

/// Different versions can reuse an index ID while referencing different contents.
pub fn asset_index(doc: &Value) -> Result<Artifact, String> {
    let id = doc["assetIndex"]["id"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or("invalid asset index")?;
    let hash = doc["assetIndex"]["sha1"]
        .as_str()
        .ok_or("missing index hash")?;
    Artifact::mojang(
        format!("assets/indexes/{id}-{hash}.json"),
        &doc["assetIndex"],
    )
}

pub fn logging(doc: &Value) -> Result<Option<Artifact>, String> {
    let Some(log) = doc.pointer("/logging/client") else {
        return Ok(None);
    };
    let file = &log["file"];
    let id = file["id"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or("invalid logging config ID")?;
    if log["argument"] != "-Dlog4j.configurationFile=${path}" {
        return Err("unsupported logging arguments".into());
    }
    let hash = file["sha1"].as_str().ok_or("missing logging hash")?;
    Ok(Some(Artifact::mojang(
        format!("assets/log_configs/{hash}-{id}"),
        file,
    )?))
}

pub fn vanilla_files(doc: &Value, target: Target, assets: &Value) -> Result<Vec<Artifact>, String> {
    let preview = target.preview(doc)?;
    let id = doc["id"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or("invalid version ID")?;
    let mut files = vec![Artifact::mojang(
        format!("versions/{id}/{id}.jar"),
        &doc["downloads"]["client"],
    )?];
    if let Some(log) = logging(doc)? {
        files.push(log)
    }
    let mut by_path = BTreeMap::new();
    for lib in doc["libraries"].as_array().ok_or("missing libraries")? {
        let d = &lib["downloads"];
        for v in d.get("artifact").into_iter().chain(
            d["classifiers"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.values()),
        ) {
            if let Some(path) = v["path"].as_str()
                && let Some(other) = by_path.insert(path, v)
                && other["sha1"] != v["sha1"]
            {
                return Err(format!("conflicting artifacts: {path}"));
            }
        }
    }
    let (_, libraries) = preview.classpath.split_last().ok_or("missing client")?;
    let mut seen = HashSet::new();
    for path in libraries.iter().chain(&preview.extract) {
        if seen.insert(path.to_lowercase()) {
            let artifact = by_path
                .get(path.as_str())
                .ok_or("missing library metadata")?;
            files.push(Artifact::mojang(format!("libraries/{path}"), artifact)?);
        }
    }
    let objects = assets["objects"]
        .as_object()
        .ok_or("missing asset objects")?;
    if objects.len() > 250_000 {
        return Err("too many assets".into());
    }
    let mut sizes = BTreeMap::new();
    for obj in objects.values() {
        let hash = obj["hash"].as_str().ok_or("missing asset hash")?;
        let checksum = Checksum::Sha1(hash.into());
        if !checksum.valid() {
            return Err("invalid asset hash".into());
        }
        let size = obj["size"].as_u64().ok_or("missing asset size")?;
        if let Some(other) = sizes.insert(hash, size) {
            if size != other {
                return Err("conflicting asset sizes".into());
            }
            continue;
        }
        let suffix = format!("{}/{hash}", &hash[..2]);
        let spec = Artifact {
            path: format!("assets/objects/{suffix}"),
            url: format!("{RESOURCES}/{suffix}"),
            size,
            checksum,
        };
        spec.validate()?;
        files.push(spec);
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> Value {
        let mut d: Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/vanilla.json")).unwrap();
        let data = json!({"sha1":"a".repeat(40),"url":"https://libraries.minecraft.net/test.jar","size":42,"path":"test.jar"});
        d["libraries"] = json!([{"downloads":{"artifact":data}}]);
        d["downloads"]["client"] = data;
        d
    }
    #[test]
    fn shared_objects_only_count_once() {
        let obj = json!({"size":3,"hash":"1".repeat(40)});
        let files = vanilla_files(
            &fixture(),
            Target::LinuxX64,
            &json!({"objects":{"a":obj,"b":obj}}),
        )
        .unwrap();
        assert_eq!(files.len(), 3);
        assert!(
            files[2]
                .url
                .starts_with("https://resources.download.minecraft.net/11/")
        );
        assert_eq!(files[0].path, "versions/fixture/fixture.jar");
    }
    #[test]
    fn rejects_escape_and_malformed_hashes() {
        let mut d = fixture();
        d["libraries"][0]["downloads"]["artifact"]["path"] = json!("../out");
        assert!(vanilla_files(&d, Target::LinuxX64, &json!({"objects":{}})).is_err());
        assert!(
            vanilla_files(
                &fixture(),
                Target::LinuxX64,
                &json!({"objects":{"x":{"hash":"☃","size":0}}})
            )
            .is_err()
        );
    }
}
