use super::{Constraint, Item, Kind, Loader, Mod, Relation, versions};
use crate::instances::Entry;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Code {
    Duplicate,
    Missing,
    Optional,
    Conflict,
    Cycle,
    Version,
    Loader,
    Uncertain,
    Modified,
    Unreadable,
    ServerOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Issue {
    pub severity: Severity,
    pub path: String,
    pub code: Code,
    pub message: String,
}
impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl Issue {
    fn new(item: &Item, severity: Severity, code: Code, message: String) -> Self {
        Self {
            path: item.path.clone(),
            severity,
            code,
            message,
        }
    }
}

struct Provider<'a> {
    version: Option<&'a str>,
    node: Option<usize>,
}
type Index<'a> = BTreeMap<&'a str, Vec<Provider<'a>>>;
fn compatible(loader: Option<Loader>, kind: Loader) -> bool {
    loader.is_some_and(|l| l == kind || (l == Loader::Quilt && kind == Loader::Fabric))
}

fn satisfied(dep: &Constraint, index: &Index<'_>) -> Option<bool> {
    let providers = index.get(dep.id.as_str())?;
    versions::any(
        providers
            .iter()
            .map(|p| dep.requirement.satisfied(p.version)),
    )
}

fn describe(dep: &Constraint) -> String {
    if dep.requirement.is_any() {
        dep.id.clone()
    } else {
        format!("{} {}", dep.id, dep.requirement)
    }
}

/// An iterative DFS prevents a deep mod chain from using the thread stack.
/// A dependency cycle is a warning: it does not automatically imply a loader failure.
fn cycles(edges: &[Vec<usize>], nodes: &[(&Item, &Mod)], issues: &mut Vec<Issue>) {
    let mut color = vec![0u8; nodes.len()];
    let mut path = Vec::new();
    let mut printed = BTreeSet::new();
    for start in 0..nodes.len() {
        if color[start] != 0 {
            continue;
        }
        color[start] = 1;
        path.push((start, 0));
        while let Some((at, next)) = path.last_mut() {
            let Some(&to) = edges[*at].get(*next) else {
                color[*at] = 2;
                path.pop();
                continue;
            };
            *next += 1;
            match color[to] {
                0 => {
                    color[to] = 1;
                    path.push((to, 0))
                }
                1 if printed.insert(to) => {
                    let names = path
                        .iter()
                        .skip_while(|(node, _)| *node != to)
                        .take(16)
                        .map(|(node, _)| nodes[*node].1.id.as_str())
                        .chain([nodes[to].1.id.as_str()])
                        .collect::<Vec<_>>()
                        .join(" → ");
                    issues.push(Issue::new(
                        nodes[to].0,
                        Severity::Warning,
                        Code::Cycle,
                        format!("Циклическая зависимость — {names}"),
                    ))
                }
                _ => {}
            }
        }
    }
}

pub fn analyze(entry: &Entry, files: &[Item]) -> Vec<Issue> {
    use Severity::{Error, Info, Warning};
    let loader = entry.loader.as_ref().map(|l| l.kind);
    let mut issues = vec![];
    let mut nodes = vec![];
    let mut index = Index::new();
    let mut builtin = |id, version| {
        index.entry(id).or_default().push(Provider {
            version,
            node: None,
        })
    };
    builtin("minecraft", Some(&entry.version));
    // Java is checked against the selected runtime on launch. Don't invent its version here.
    builtin("java", None);
    if let Some(loader) = &entry.loader {
        match loader.kind {
            Loader::Fabric => builtin("fabricloader", Some(&loader.version)),
            Loader::Quilt => {
                builtin("quilt_loader", Some(&loader.version));
                builtin("fabricloader", None)
            }
            Loader::Forge => builtin("forge", Some(&loader.version)),
            Loader::NeoForge => builtin("neoforge", Some(&loader.version)),
        }
    }
    for file in files {
        if file.modified {
            issues.push(Issue::new(
                file,
                Warning,
                Code::Modified,
                format!(
                    "{} изменён вручную. Автоматическая замена недоступна.",
                    file.path
                ),
            ))
        }
        for warning in &file.metadata.warnings {
            issues.push(Issue::new(
                file,
                if file.enabled { Warning } else { Info },
                Code::Unreadable,
                format!("{} — {warning}", file.path),
            ))
        }
        if !file.enabled || file.kind != Kind::Mod {
            continue;
        }
        for info in &file.metadata.mods {
            if !info.embedded && !compatible(loader, info.loader) {
                issues.push(Issue::new(
                    file,
                    Error,
                    Code::Loader,
                    format!(
                        "{} рассчитан на {}. В сборке выбран {}.",
                        info.name,
                        info.loader,
                        loader
                            .map(|l| l.to_string())
                            .unwrap_or_else(|| "Vanilla".into())
                    ),
                ))
            }
            if info.server_only {
                if !info.embedded {
                    issues.push(Issue::new(
                        file,
                        Warning,
                        Code::ServerOnly,
                        format!("{} предназначен для сервера", info.name),
                    ))
                }
                continue;
            }
            nodes.push((file, info));
        }
    }
    let mut seen = BTreeMap::new();
    for (node, (file, info)) in nodes.iter().enumerate() {
        if !info.embedded
            && let Some(other) = seen.insert(&info.id, &file.path)
        {
            issues.push(Issue::new(
                file,
                Error,
                Code::Duplicate,
                format!("Одинаковый ID {} в {} и {}", info.id, other, file.path),
            ))
        }
        index.entry(&info.id).or_default().push(Provider {
            version: info.version.as_deref(),
            node: Some(node),
        });
        for (alias, version) in &info.provides {
            index.entry(alias).or_default().push(Provider {
                version: version.as_deref().or(info.version.as_deref()),
                node: Some(node),
            })
        }
    }
    let mut edges = vec![Vec::<usize>::new(); nodes.len()];
    for (node, (file, info)) in nodes.iter().enumerate() {
        for dep in &info.dependencies {
            if dep
                .unless
                .iter()
                .any(|d| satisfied(d, &index) == Some(true))
            {
                continue;
            }
            let optional = dep.relation == Relation::Optional;
            let negative = matches!(dep.relation, Relation::Incompatible | Relation::Discouraged);
            let mut matched = None;
            let mut uncertain = false;
            let mut available = false;
            for alt in &dep.alternatives {
                let Some(providers) = index.get(alt.id.as_str()) else {
                    continue;
                };
                available = true;
                for provider in providers {
                    match alt.requirement.satisfied(provider.version) {
                        Some(true) => {
                            matched = Some(provider.node);
                            break;
                        }
                        Some(false) => {}
                        None => uncertain = true,
                    }
                }
                if matched.is_some() {
                    break;
                }
            }
            if let Some(other) = matched {
                if negative {
                    let severity = if dep.relation == Relation::Discouraged {
                        Warning
                    } else {
                        Error
                    };
                    let target = dep
                        .alternatives
                        .iter()
                        .map(describe)
                        .collect::<Vec<_>>()
                        .join(" или ");
                    issues.push(Issue::new(
                        file,
                        severity,
                        Code::Conflict,
                        format!("{} конфликтует с {target}", info.name),
                    ))
                } else if !optional && let Some(other) = other {
                    edges[node].push(other)
                }
                continue;
            }
            let target = dep
                .alternatives
                .iter()
                .map(describe)
                .collect::<Vec<_>>()
                .join(" или ");
            let (severity, code, message) = if uncertain {
                if dep.alternatives.iter().all(|d| d.id == "java") {
                    continue;
                }
                (
                    Info,
                    Code::Uncertain,
                    format!("{} — проверьте версию {target}", info.name),
                )
            } else if negative {
                continue;
            } else if optional {
                if available {
                    (
                        Warning,
                        Code::Version,
                        format!("{} — проверьте необязательный мод {target}", info.name),
                    )
                } else {
                    (
                        Info,
                        Code::Optional,
                        format!("{} — необязательный мод {target} отсутствует", info.name),
                    )
                }
            } else if available {
                (
                    Error,
                    Code::Version,
                    format!("{} требует другую версию — {target}", info.name),
                )
            } else {
                (
                    Error,
                    Code::Missing,
                    format!("{} требует {target}", info.name),
                )
            };
            issues.push(Issue::new(file, severity, code, message))
        }
    }
    cycles(&edges, &nodes, &mut issues);
    issues.sort();
    issues.dedup();
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{Metadata, Origin, read_mod};
    use serde_json::json;
    fn file(id: &str, depends: &str) -> Item {
        let body=json!({"name":id,"id":id,"version":"1.0", "depends":{depends:"*", "minecraft":"[1.21,1.22)"}, "recommends":{"nice":"*"},"breaks":{"forbidden":"*"}}).to_string();
        let mut metadata = Metadata::named(id);
        metadata.set_mods(
            read_mod(Loader::Fabric, body.as_bytes(), None)
                .unwrap()
                .mods,
        );
        Item {
            path: format!("mods/{id}.jar"),
            kind: Kind::Mod,
            enabled: true,
            origin: Origin::Local,
            modified: false,
            size: 10,
            sha256: String::new(),
            metadata,
        }
    }
    fn entry() -> Entry {
        let mut e = Entry::new("x".into(), "Example".into(), "1.21.1".into());
        e.loader = Some("fabric:0.20.1".parse().unwrap());
        e
    }
    #[test]
    fn only_enabled_mods_supply_dependencies_or_collide() {
        let mut files = vec![
            file("a", "b"),
            file("b", "a"),
            file("forbidden", "absent"),
            file("a", "b"),
        ];
        let e = entry();
        let issues = analyze(&e, &files);
        for code in [
            Code::Duplicate,
            Code::Missing,
            Code::Conflict,
            Code::Optional,
            Code::Cycle,
        ] {
            assert!(issues.iter().any(|i| i.code == code), "{code:?}")
        }
        files[2].enabled = false;
        files[3].enabled = false;
        assert!(
            analyze(&e, &files)
                .iter()
                .all(|i| i.severity != Severity::Error)
        );
        files[1].enabled = false;
        assert!(analyze(&e, &files).iter().any(|i| i.code == Code::Missing))
    }
    #[test]
    fn game_version_mismatch_and_unavailable_loader_are_reported_separately() {
        let mut e = entry();
        e.version = "1.20.1".into();
        e.loader = None;
        let issues = analyze(&e, &[file("a", "b")]);
        assert!(issues.iter().any(|i| i.code == Code::Version));
        assert!(issues.iter().any(|i| i.code == Code::Loader));
    }
    #[test]
    fn follows_aliases_while_avoiding_spurious_duplicate_nested_mod_warnings() {
        let mut files = vec![
            file("outer", "alt"),
            file("embedded", "minecraft"),
            file("embedded", "minecraft"),
        ];
        for f in &mut files[1..] {
            let info = &mut f.metadata.mods[0];
            info.embedded = true;
            info.provides.push(("alt".into(), None));
        }
        assert!(
            analyze(&entry(), &files)
                .iter()
                .all(|i| i.severity != Severity::Error)
        )
    }
}
