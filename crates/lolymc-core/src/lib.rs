#[macro_use]
pub mod i18n;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize)]
pub struct Index {
    pub versions: Vec<Entry>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Entry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub sha1: String,
}

#[derive(Serialize)]
pub struct Assessment {
    pub java: Option<u64>,
    pub format: &'static str,
    pub reason: Option<&'static str>,
}

pub fn assess(doc: &Value) -> Assessment {
    let java = doc
        .pointer("/javaVersion/majorVersion")
        .and_then(Value::as_u64);
    let modern = ["game", "jvm"]
        .iter()
        .all(|k| doc["arguments"][k].is_array());
    let legacy = doc["minecraftArguments"].is_string();
    let format = if modern {
        "structured"
    } else if legacy {
        "legacy"
    } else {
        "unknown"
    };
    let reason = if !modern && legacy {
        Some("legacy arguments require a separate launcher path")
    } else if !modern {
        Some("missing game or JVM arguments")
    } else if doc["mainClass"].as_str().is_none_or(str::is_empty) {
        Some("missing main class")
    } else if java.is_none() {
        Some("missing Java version")
    } else if !doc["libraries"].is_array()
        || !doc["assetIndex"]["id"].is_string()
        || !doc["downloads"]["client"]["sha1"].is_string()
    {
        Some("incomplete client metadata")
    } else {
        None
    };
    Assessment {
        java,
        format,
        reason,
    }
}
pub mod content;
pub mod diagnostics;
pub mod forge;
pub mod install;
pub mod instances;
pub mod launch;
pub mod loader;
pub mod minecraft;
pub mod modrinth;
pub mod packs;
pub mod releases;
pub mod transfer;
