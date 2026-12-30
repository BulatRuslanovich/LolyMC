use lolymc_core::{Entry, Index, assess, launch::Settings, minecraft::Target};
use lolymc_runtime::{Result, client, hash, read};
use serde_json::{Value, json};
use std::{fs, path::Path, thread};
const URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
fn inspect(e: &Entry, c: Option<&reqwest::blocking::Client>, dir: &Path) -> Result<Value> {
    let bytes = read(
        c,
        &e.url,
        &dir.join(format!("{}.json", e.sha1)),
        Some(&e.sha1),
    )?;
    let doc: Value = serde_json::from_slice(&bytes)?;
    if doc["id"] != e.id {
        return Err("version id mismatch".into());
    }
    let assessment = assess(&doc);
    let mut result = serde_json::to_value(&assessment)?;
    if assessment.reason.is_none() {
        for (os, target) in [("windows", Target::WindowsX64), ("linux", Target::LinuxX64)] {
            result[os] = match target.preview(&doc) {
                Ok(p) => {
                    let root = if target == Target::WindowsX64 {
                        "C:/LolyMC"
                    } else {
                        "/opt/lolymc"
                    };
                    let settings = Settings {
                        root,
                        java: "java",
                        name: "LolyTest",
                        natives: &format!("{root}/natives"),
                    };
                    match target.launch_plan(&doc, settings) {
                        Ok(plan) => {
                            json!({"classpath":p.classpath.len(),"extract":p.extract.len(),"arguments":plan.jvm.len()+plan.game.len()})
                        }
                        Err(reason) => json!({"error":reason}),
                    }
                }
                Err(reason) => json!({"error":reason}),
            };
        }
    }
    Ok(result)
}
fn main() -> Result<()> {
    let offline = match std::env::args().nth(1).as_deref() {
        Some("--offline") => true,
        None => false,
        _ => return Err("usage: audit [--offline]".into()),
    };
    let dir = Path::new(".cache/mojang");
    fs::create_dir_all(dir)?;
    let c = if offline { None } else { Some(client()?) };
    let bytes = read(c.as_ref(), URL, &dir.join("index.json"), None)?;
    let index: Index = serde_json::from_slice(&bytes)?;
    if index.versions.is_empty() {
        return Err("empty version index".into());
    }
    let mut rows = Vec::new();
    thread::scope(|s| {
        let mut workers = vec![];
        for chunk in index
            .versions
            .chunks(index.versions.len().div_ceil(5).max(1))
        {
            let client = c.as_ref();
            workers.push(s.spawn(move || {
                chunk
                    .iter()
                    .map(|e| {
                        let mut row = serde_json::to_value(e).unwrap();
                        match inspect(e, client, dir) {
                            Ok(v) => row["assessment"] = v,
                            Err(err) => row["error"] = json!(err.to_string()),
                        }
                        row
                    })
                    .collect::<Vec<_>>()
            }));
        }
        for w in workers {
            rows.extend(w.join().unwrap())
        }
    });
    let errors = rows.iter().filter(|v| v.get("error").is_some()).count();
    let candidates = rows
        .iter()
        .filter(|v| v.pointer("/assessment/reason") == Some(&Value::Null))
        .count();
    println!(
        "{} versions, {candidates} candidates, {errors} errors",
        rows.len()
    );
    for os in ["windows", "linux"] {
        let planned = rows
            .iter()
            .filter(|v| v["assessment"][os]["classpath"].is_number())
            .count();
        println!("{os}: {planned} previews");
    }
    let report = json!({"source":URL,"sha1":hash(&bytes),"versions":rows});
    fs::write(".cache/report.json", serde_json::to_vec_pretty(&report)?)?;
    if errors > 0 {
        return Err("incomplete audit, see .cache/report.json".into());
    }
    Ok(())
}
