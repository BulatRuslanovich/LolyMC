use crate::{Result, read};
use lolymc_core::{Index, launch::safe_relative, minecraft::Target};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

pub fn metadata(dir: &Path, id: &str) -> Result<Value> {
    let index: Index = serde_json::from_slice(
        &std::fs::read(dir.join("index.json"))
            .map_err(|e| format!("{}: {e}", dir.join("index.json").display()))?,
    )?;
    let e = index
        .versions
        .iter()
        .find(|e| e.id == id)
        .ok_or("unknown version")?;
    let bytes = read(
        None,
        &e.url,
        &dir.join(format!("{}.json", e.sha1)),
        Some(&e.sha1),
    )?;
    let doc: Value = serde_json::from_slice(&bytes)?;
    if doc["id"] != id {
        return Err("version id mismatch".into());
    }
    Ok(doc)
}

fn valid_hash(h: &str) -> bool {
    h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())
}
fn verify(path: &Path, h: &str) -> Result<()> {
    if !valid_hash(h) {
        return Err("invalid expected file hash".into());
    }
    let mut file = File::open(path)?;
    let mut hasher = Sha1::new();
    io::copy(&mut file, &mut hasher)?;
    if format!("{:x}", hasher.finalize()) != h {
        return Err("SHA-1 mismatch".into());
    }
    Ok(())
}

pub fn check_files(root: &Path, target: Target, doc: &Value) -> Result<Vec<String>> {
    check_with_progress(root, target, doc, |_, _| {})
}
pub fn check_with_progress(
    root: &Path,
    target: Target,
    doc: &Value,
    progress: impl FnMut(usize, usize),
) -> Result<Vec<String>> {
    verify_installation(
        root,
        target,
        doc,
        &crate::launch::Cancel::default(),
        progress,
    )
}
pub fn verify_installation(
    root: &Path,
    target: Target,
    doc: &Value,
    cancel: &crate::launch::Cancel,
    mut progress: impl FnMut(usize, usize),
) -> Result<Vec<String>> {
    let p = target.preview(doc)?;
    let mut artifacts = std::collections::BTreeMap::new();
    for lib in doc["libraries"].as_array().ok_or("missing libraries")? {
        let d = &lib["downloads"];
        for file in d.get("artifact").into_iter().chain(
            d["classifiers"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.values()),
        ) {
            if let Some(path) = file["path"].as_str() {
                artifacts.insert(
                    path,
                    file["sha1"].as_str().ok_or("missing library checksum")?,
                );
            }
        }
    }
    let mut errors = Vec::new();
    let mut check = |rel: &str, hash: &str| -> Result<bool> {
        cancel.check()?;
        if !safe_relative(rel) {
            return Err("invalid relative file name".into());
        }
        if let Err(e) = verify(&root.join(rel), hash) {
            errors.push(format!("{rel}: {e}"));
            return Ok(false);
        }
        Ok(true)
    };
    let (jar, libs) = p.classpath.split_last().ok_or("empty classpath")?;
    check(
        jar,
        doc["downloads"]["client"]["sha1"]
            .as_str()
            .ok_or("missing client hash")?,
    )?;
    for lib in libs.iter().chain(&p.extract) {
        check(
            &format!("libraries/{lib}"),
            artifacts.get(lib.as_str()).ok_or("unknown library")?,
        )?;
    }
    let index = &doc["assetIndex"];
    let path = format!(
        "assets/indexes/{}.json",
        index["id"].as_str().ok_or("missing asset id")?
    );
    if check(&path, index["sha1"].as_str().ok_or("missing index hash")?)? {
        let data: Value =
            serde_json::from_reader(io::BufReader::new(File::open(root.join(path))?))?;
        let mut seen = std::collections::HashSet::new();
        let objects = data["objects"].as_object().ok_or("missing assets")?;
        for (i, obj) in objects.values().enumerate() {
            if i % 64 == 0 {
                progress(i, objects.len())
            }
            let h = obj["hash"]
                .as_str()
                .filter(|h| valid_hash(h))
                .ok_or("invalid asset hash")?;
            if seen.insert(h) {
                check(&format!("assets/objects/{}/{h}", &h[..2]), h)?;
            }
        }
    }
    Ok(errors)
}

pub fn unpack(archive: &Path, dest: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(archive)?)?;
    let mut limit = 128u64 * 1024 * 1024;
    for n in 0..zip.len() {
        let entry = zip.by_index(n)?;
        if entry.is_dir() || entry.name().starts_with("META-INF/") {
            continue;
        }
        let name = entry.name();
        if !safe_relative(name) || entry.is_symlink() {
            return Err("invalid native library path".into());
        }
        if ![".dll", ".so", ".dylib"]
            .iter()
            .any(|ext| name.ends_with(ext))
        {
            continue;
        }
        let path = dest.join(name);
        std::fs::create_dir_all(path.parent().ok_or("missing parent")?)?;
        let mut file = File::create_new(path)?;
        let size = io::copy(&mut entry.take(limit + 1), &mut file)?;
        limit = limit
            .checked_sub(size)
            .ok_or("native libraries exceed size limit")?;
    }
    Ok(())
}
