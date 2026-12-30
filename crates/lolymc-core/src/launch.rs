//! Resolve a trusted Vanilla manifest for a local profile. No I/O.
use crate::minecraft::Target;
use md5::{Digest, Md5};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct LaunchPlan {
    pub java: String,
    pub major: u64,
    pub working_dir: String,
    pub natives: String,
    pub classpath: Vec<String>,
    pub jvm: Vec<String>,
    pub main_class: String,
    pub game: Vec<String>,
}

pub fn offline_id(name: &str) -> Result<String, String> {
    if !(1..=16).contains(&name.len())
        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err("nickname must contain 1–16 ASCII letters, digits or underscores".into());
    }
    // Java UUID.nameUUIDFromBytes uses MD5 for compatibility, not authentication.
    let mut id = Md5::digest(format!("OfflinePlayer:{name}"));
    id[6] = (id[6] & 15) | 0x30;
    id[8] = (id[8] & 63) | 0x80;
    Ok(format!("{id:x}"))
}

pub fn safe_relative(path: &str) -> bool {
    path.split('/').all(|segment| {
        let stem = segment
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        let device = matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["LPT", "COM"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|id| {
                matches!(
                    id,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
        !device
            && !matches!(segment, "" | "." | "..")
            && !segment.ends_with(['.', ' '])
            && !segment.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
            && !segment.chars().any(char::is_control)
    })
}

fn expand(args: Vec<String>, vars: &BTreeMap<&str, &str>) -> Result<Vec<String>, String> {
    args.into_iter()
        .map(|arg| {
            let mut rest = arg.as_str();
            let mut out = String::new();
            while let Some((prefix, tail)) = rest.split_once("${") {
                let (key, suffix) = tail.split_once('}').ok_or("unfinished placeholder")?;
                out.push_str(prefix);
                out.push_str(
                    vars.get(key)
                        .ok_or_else(|| format!("unknown variable {key}"))?,
                );
                rest = suffix;
            }
            out.push_str(rest);
            Ok(out)
        })
        .collect()
}

pub struct Settings<'a> {
    pub root: &'a str,
    pub java: &'a str,
    pub name: &'a str,
    pub natives: &'a str,
}
#[derive(Default)]
pub struct LaunchOptions<'a> {
    pub instance: Option<&'a str>,
    pub memory_mib: Option<u32>,
    pub extra_jvm: &'a [String],
    pub asset_index: Option<&'a str>,
}

impl Target {
    pub fn launch_plan(self, doc: &Value, s: Settings<'_>) -> Result<LaunchPlan, String> {
        self.launch_for(doc, s, LaunchOptions::default())
    }
    pub fn launch_for(
        self,
        doc: &Value,
        s: Settings<'_>,
        opts: LaunchOptions<'_>,
    ) -> Result<LaunchPlan, String> {
        let p = self.preview(doc)?;
        let id = doc["id"].as_str().ok_or("missing id")?;
        let asset = opts
            .asset_index
            .or_else(|| doc["assetIndex"]["id"].as_str())
            .ok_or("missing index")?;
        let instance = opts.instance.unwrap_or(id);
        let root = s.root;
        let sep = if self == Target::WindowsX64 { ";" } else { ":" };
        if root.contains(sep)
            || [id, asset, instance]
                .iter()
                .any(|k| k.contains('/') || !safe_relative(k))
            || p.classpath
                .iter()
                .chain(&p.extract)
                .any(|k| !safe_relative(k))
        {
            return Err("invalid installation path or artifact name".into());
        }
        let working_dir = format!("{root}/instances/{instance}");
        let assets = format!("{root}/assets");
        let uuid = offline_id(s.name)?;
        let classpath: Vec<_> = p
            .classpath
            .iter()
            .enumerate()
            .map(|(i, path)| {
                if i + 1 == p.classpath.len() {
                    format!("{root}/{path}")
                } else {
                    format!("{root}/libraries/{path}")
                }
            })
            .collect();
        let cp = classpath.join(sep);
        let vars = BTreeMap::from([
            ("classpath", cp.as_str()),
            ("natives_directory", s.natives),
            ("launcher_name", "LolyMC"),
            ("launcher_version", env!("CARGO_PKG_VERSION")),
            ("game_directory", working_dir.as_str()),
            ("assets_root", assets.as_str()),
            ("assets_index_name", asset),
            ("version_name", id),
            ("version_type", doc["type"].as_str().unwrap_or("release")),
            ("auth_player_name", s.name),
            ("auth_uuid", uuid.as_str()),
            ("auth_access_token", "0"),
            ("user_type", "legacy"),
            ("clientid", "0"),
            ("auth_xuid", "0"),
            ("user_properties", "{}"),
        ]);
        let mut jvm = Vec::new();
        if let Some(mib) = opts.memory_mib {
            crate::instances::validate_memory(mib)?;
            jvm.push(format!("-Xmx{mib}M"));
        }
        for arg in opts.extra_jvm {
            if !["-D", "-XX:", "-Xss", "-Xms"]
                .iter()
                .any(|prefix| arg.starts_with(prefix))
                || arg.chars().any(char::is_control)
            {
                return Err("expected one -D, -XX:, -Xms or -Xss option per line".into());
            }
            jvm.push(arg.clone());
        }
        if let Some(log) = crate::install::logging(doc)? {
            jvm.push(format!("-Dlog4j.configurationFile={root}/{}", log.path));
            jvm.push("-Dlog4j2.formatMsgNoLookups=true".into());
        }
        jvm.extend(expand(p.jvm, &vars)?);
        let game = expand(p.game, &vars)?;
        Ok(LaunchPlan {
            java: s.java.into(),
            major: p.java_major,
            working_dir,
            natives: s.natives.into(),
            classpath,
            jvm,
            main_class: p.main_class,
            game,
        })
    }
}
