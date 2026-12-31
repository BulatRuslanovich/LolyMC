//! Formats are decoded as data. Entrypoints, launch arguments and scripts have no meaning here.
use super::{Constraint, Dependency, Loader, Metadata, Mod, Relation, Requirement};
use serde_json::Value;

#[derive(Debug)]
pub struct Document {
    pub mods: Vec<Mod>,
    /// ZIP member names, never filesystem paths.
    pub nested: Vec<String>,
}

fn clean(s: &str) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect()
}
fn string(v: &Value) -> Option<String> {
    v.as_str().map(clean).filter(|s| !s.is_empty())
}
fn id(s: &str) -> Option<String> {
    let s = s.rsplit(':').next()?.trim();
    if s.is_empty()
        || s.len() > 128
        || !s
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
    {
        None
    } else {
        Some(s.to_ascii_lowercase())
    }
}

fn expression(v: &Value, depth: usize) -> Requirement {
    if depth > 16 {
        return Requirement::Unknown;
    }
    let convert = |items: &[Value]| {
        items
            .iter()
            .map(|x| expression(x, depth + 1))
            .collect::<Vec<_>>()
    };
    match v {
        Value::String(s) if matches!(s.trim(), "" | "*") => Requirement::Any,
        Value::String(s) if s.len() <= 1024 => Requirement::Range(clean(s)),
        Value::Array(values) if !values.is_empty() => Requirement::OneOf(convert(values)),
        Value::Object(_) if v["all"].is_array() => {
            Requirement::All(convert(v["all"].as_array().unwrap()))
        }
        Value::Object(_) if v["any"].is_array() => {
            Requirement::OneOf(convert(v["any"].as_array().unwrap()))
        }
        Value::Null => Requirement::Any,
        _ => Requirement::Unknown,
    }
}
fn authors(doc: &Value) -> Vec<String> {
    let names: Vec<_> = match &doc["authors"] {
        Value::Array(values) => values
            .iter()
            .take(32)
            .filter_map(|v| string(v).or_else(|| string(&v["name"])))
            .collect(),
        Value::String(value) => vec![clean(value)],
        _ => doc["contributors"]
            .as_object()
            .into_iter()
            .flat_map(|map| map.keys())
            .take(32)
            .map(|name| clean(name))
            .collect(),
    };
    names.into_iter().filter(|name| !name.is_empty()).collect()
}

fn icon_path(doc: &Value) -> Option<String> {
    let icon = &doc["icon"];
    let path = icon
        .as_str()
        .or_else(|| {
            icon.as_object()?
                .iter()
                .filter_map(|(edge, name)| {
                    Some((edge.parse::<u32>().ok()?.abs_diff(96), name.as_str()?))
                })
                .min_by_key(|(diff, _)| *diff)
                .map(|(_, name)| name)
        })
        .or_else(|| doc["logoFile"].as_str())?;
    (path.len() <= 512 && crate::launch::safe_relative(path)).then(|| path.to_owned())
}

fn mod_info(doc: &Value, loader: Loader) -> Result<Mod, String> {
    let key = if matches!(loader, Loader::Forge | Loader::NeoForge) {
        "modId"
    } else {
        "id"
    };
    let id = doc[key]
        .as_str()
        .and_then(id)
        .ok_or(tr!(metadata_no_valid_mod_id))?;
    let name = string(&doc["name"])
        .or_else(|| string(&doc["metadata"]["name"]))
        .or_else(|| string(&doc["displayName"]))
        .unwrap_or_else(|| id.clone());
    let mut provides = vec![];
    for value in doc["provides"].as_array().into_iter().flatten() {
        if let Some(alias) = quilt_id(value) {
            provides.push((alias, string(&value["version"])));
        }
    }
    let version = string(&doc["version"]).filter(|s| !s.contains('$'));
    let detail = if loader == Loader::Quilt {
        &doc["metadata"]
    } else {
        doc
    };
    let description = detail["description"]
        .as_str()
        .map(|value| {
            value
                .trim()
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .take(16_000)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty());
    let homepage = detail["contact"]["homepage"]
        .as_str()
        .or_else(|| detail["displayURL"].as_str())
        .filter(|url| url.len() <= 2048 && !url.chars().any(char::is_control))
        .map(str::to_owned);
    Ok(Mod {
        authors: authors(detail),
        icon: icon_path(detail),
        description,
        homepage,
        id,
        name,
        version,
        loader,
        embedded: false,
        server_only: doc["environment"] == "server",
        provides,
        dependencies: vec![],
    })
}

fn fabric(doc: &Value) -> Result<Document, String> {
    let mut info = mod_info(doc, Loader::Fabric)?;
    for (field, relation) in [
        ("depends", Relation::Required),
        ("recommends", Relation::Optional),
        ("suggests", Relation::Optional),
        ("breaks", Relation::Incompatible),
        ("conflicts", Relation::Discouraged),
    ] {
        if let Some(deps) = doc[field].as_object() {
            for (key, value) in deps {
                let Some(id) = id(key) else { continue };
                info.dependencies.push(Dependency {
                    alternatives: vec![Constraint {
                        id,
                        requirement: expression(value, 0),
                    }],
                    relation,
                    unless: vec![],
                });
            }
        }
    }
    let nested = doc["jars"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["file"].as_str().map(str::to_owned))
        .collect();
    Ok(Document {
        mods: vec![info],
        nested,
    })
}
fn quilt_id(v: &Value) -> Option<String> {
    v.as_str().or_else(|| v["id"].as_str()).and_then(id)
}
fn quilt_constraints(v: &Value) -> Vec<Constraint> {
    let group = match v {
        Value::Array(items) => items.as_slice(),
        other => std::slice::from_ref(other),
    };
    group
        .iter()
        .filter_map(|e| {
            Some(Constraint {
                id: quilt_id(e)?,
                requirement: expression(&e["versions"], 0),
            })
        })
        .collect()
}
fn quilt(doc: &Value) -> Result<Document, String> {
    let q = &doc["quilt_loader"];
    let mut info = mod_info(q, Loader::Quilt)?;
    info.server_only = doc["minecraft"]["environment"] == "dedicated_server"
        || doc["minecraft"]["environment"] == "server";
    for (field, default) in [
        ("depends", Relation::Required),
        ("breaks", Relation::Incompatible),
    ] {
        for value in q[field].as_array().into_iter().flatten() {
            let alternatives = quilt_constraints(value);
            let relation = if value["optional"] == true && default == Relation::Required {
                Relation::Optional
            } else {
                default
            };
            if !alternatives.is_empty() {
                info.dependencies.push(Dependency {
                    alternatives,
                    relation,
                    unless: quilt_constraints(&value["unless"]),
                })
            }
        }
    }
    let nested = q["jars"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    Ok(Document {
        mods: vec![info],
        nested,
    })
}
fn forge(doc: &Value, kind: Loader, manifest_version: Option<&str>) -> Result<Document, String> {
    let mut mods = Vec::new();
    for row in doc["mods"].as_array().into_iter().flatten() {
        let mut info = mod_info(row, kind)?;
        if info.version.is_none()
            && row["version"]
                .as_str()
                .is_some_and(|s| s.contains("file.jarVersion"))
        {
            info.version = manifest_version.map(clean)
        }
        let original_id = row["modId"].as_str().unwrap_or(&info.id);
        for dependency in doc["dependencies"][original_id]
            .as_array()
            .into_iter()
            .flatten()
        {
            if dependency["side"] == "SERVER" {
                continue;
            }
            let Some(id) = dependency["modId"].as_str().and_then(id) else {
                continue;
            };
            let relation = match dependency["type"].as_str() {
                Some("incompatible") => Relation::Incompatible,
                Some("discouraged") => Relation::Discouraged,
                Some("optional") => Relation::Optional,
                _ if dependency["mandatory"] == false => Relation::Optional,
                _ => Relation::Required,
            };
            let requirement = expression(&dependency["versionRange"], 0);
            info.dependencies.push(Dependency {
                alternatives: vec![Constraint { id, requirement }],
                relation,
                unless: vec![],
            });
        }
        mods.push(info);
    }
    if mods.is_empty() {
        return Err(tr!(metadata_empty_toml_mod_list).into());
    }
    Ok(Document {
        mods,
        nested: vec![],
    })
}

/// Structurally parse a single known loader descriptor. No class discovery is performed.
pub fn read_mod(
    kind: Loader,
    body: &[u8],
    manifest_version: Option<&str>,
) -> Result<Document, String> {
    let text = std::str::from_utf8(body)
        .map_err(|_| tr!(metadata_the_mod_description_must_use))?
        .trim_start_matches('\u{feff}');
    let doc = match kind {
        Loader::Fabric | Loader::Quilt => serde_json::from_str::<Value>(text)
            .map_err(|_| tr!(metadata_could_not_read_the_json))?,
        Loader::Forge | Loader::NeoForge => {
            toml::from_str::<Value>(text).map_err(|_| tr!(metadata_could_not_read_the_toml))?
        }
    };
    let parsed = match kind {
        Loader::Fabric => fabric(&doc),
        Loader::Quilt => quilt(&doc),
        Loader::Forge | Loader::NeoForge => forge(&doc, kind, manifest_version),
    }?;
    if parsed.mods.len() > 256
        || parsed.nested.len() > 512
        || parsed
            .mods
            .iter()
            .map(|m| m.dependencies.len() + m.provides.len())
            .sum::<usize>()
            > 4096
    {
        return Err(tr!(metadata_too_many_entries_in_the).into());
    }
    Ok(parsed)
}

pub fn read_pack(name: &str, body: &[u8]) -> Result<Metadata, String> {
    let doc: Value =
        serde_json::from_slice(body).map_err(|_| tr!(metadata_could_not_read_pack_mcmeta))?;
    let pack = &doc["pack"];
    if !pack.is_object() {
        return Err(tr!(metadata_missing_pack_section_in_pack).into());
    }
    let mut info = Metadata::named(name);
    info.pack_format = pack["pack_format"]
        .as_u64()
        .or_else(|| pack["min_format"].as_u64())
        .or_else(|| pack["min_format"][0].as_u64())
        .and_then(|n| u32::try_from(n).ok());
    info.description =
        string(&pack["description"]).or_else(|| string(&pack["description"]["text"]));
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fabric_dependencies_provides_and_declared_nested_jars() {
        let doc=read_mod(Loader::Fabric,br#"{"id":"mod_a","name":"Example","version":"2.1","depends":{"base":["1.1","1.2"]},"breaks":{"other":"*"},"suggests":{"nice":"*"},"provides":["alias"],"jars":[{"file":"libs/inner.jar"}]}"#,None).unwrap();
        let m = &doc.mods[0];
        assert_eq!(doc.nested, ["libs/inner.jar"]);
        assert_eq!(m.provides[0].0, "alias");
        assert_eq!(m.dependencies.len(), 3);
        assert!(
            m.dependencies[0].alternatives[0]
                .requirement
                .satisfied(Some("1.2.0"))
                .unwrap()
        );
        assert_eq!(m.dependencies[2].relation, Relation::Incompatible);
    }
    #[test]
    fn quilt_groups_conditions_and_optional_mods() {
        let doc=read_mod(Loader::Quilt,br#"{"quilt_loader":{"id":"a","metadata":{"name":"Example"},"depends":[["b","group:c"],{"id":"d","optional":true,"versions":{"all":[">=1","<2"]},"unless":"e"}]}}"#,None).unwrap();
        let m = &doc.mods[0];
        assert_eq!(m.name, "Example");
        assert_eq!(m.dependencies[0].alternatives[1].id, "c");
        let d = &m.dependencies[1];
        assert_eq!(d.relation, Relation::Optional);
        assert_eq!(d.unless[0].id, "e");
        assert_eq!(
            d.alternatives[0].requirement.satisfied(Some("2")),
            Some(false)
        );
    }
    #[test]
    fn forge_multi_mod_file_expands_versions_and_skips_server_dependencies() {
        let doc = read_mod(
            Loader::NeoForge,
            br#"
            [[mods]]
            modId="one"
            version="${file.jarVersion}"
            [[dependencies.one]]
            modId="minecraft"
            versionRange="[1.21,1.22)"
            [[dependencies.one]]
            modId="again"
            side="SERVER"
            [[mods]]
            modId="two"
            [[dependencies.two]]
            modId="other"
            type="incompatible"
        "#,
            Some("2.0"),
        )
        .unwrap();
        assert_eq!(doc.mods.len(), 2);
        assert_eq!(doc.mods[0].version.as_deref(), Some("2.0"));
        assert_eq!(doc.mods[0].dependencies.len(), 1);
        assert_eq!(doc.mods[1].dependencies[0].relation, Relation::Incompatible);
    }
    #[test]
    fn resource_pack_uses_plain_text_description() {
        let meta = read_pack(
            "a",
            br#"{"pack":{"description":{"text":"Hello"},"min_format":[65,1]}}"#,
        )
        .unwrap();
        assert_eq!(meta.description.as_deref(), Some("Hello"));
        assert_eq!(meta.pack_format, Some(65));
    }
}

#[cfg(test)]
mod presentation_tests {
    use super::*;
    #[test]
    fn reads_local_fields_for_all_supported_descriptors() {
        let fabric=read_mod(Loader::Fabric,br#"{"id":"test","authors":["Alex",{"name":"Sam"}],"icon":{"16":"small.png","96":"large.png"},"description":"Hello\nWorld","contact":{"homepage":"https://modrinth.com/mod/test"}}"#,None).unwrap();
        let m = &fabric.mods[0];
        assert_eq!(m.authors, ["Alex", "Sam"]);
        assert_eq!(m.description.as_deref(), Some("Hello\nWorld"));
        assert_eq!(m.icon.as_deref(), Some("large.png"));
        assert_eq!(m.homepage.as_deref(), Some("https://modrinth.com/mod/test"));
        let quilt=read_mod(Loader::Quilt,br#"{"quilt_loader":{"id":"a","metadata":{"contributors":{"Quinn":"Owner"},"icon":"images/q.png","description":"Example"}}}"#,None).unwrap();
        assert_eq!(quilt.mods[0].authors, ["Quinn"]);
        assert_eq!(quilt.mods[0].icon.as_deref(), Some("images/q.png"));
        for kind in [Loader::Forge, Loader::NeoForge] {
            let document = read_mod(
                kind,
                br#"
            [[mods]]
            modId="one"
            authors="Steve"
            logoFile="one.png"
            description="First"
            [[mods]]
            modId="two"
            authors="Alex"
            logoFile="../unsafe.png"
            description="Second"
            "#,
                None,
            )
            .unwrap();
            assert_eq!(document.mods[0].icon.as_deref(), Some("one.png"));
            assert_eq!(document.mods[1].authors, ["Alex"]);
            assert_eq!(document.mods[1].description.as_deref(), Some("Second"));
            assert!(document.mods[1].icon.is_none());
        }
    }

    #[test]
    fn description_and_author_counts_are_bounded() {
        let doc = serde_json::json!({"id":"test","authors":vec!["author";1000],"description":"я".repeat(25_000)});
        let info = mod_info(&doc, Loader::Fabric).unwrap();
        assert_eq!(info.authors.len(), 32);
        assert_eq!(info.description.unwrap().chars().count(), 16_000);
    }
}
