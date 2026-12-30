use lolymc_core::{Index, minecraft::Target};
use lolymc_runtime::{Result, read};
use std::path::Path;
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let id = args.next().ok_or("usage: preview VERSION windows|linux")?;
    let target = match args.next().as_deref() {
        Some("windows") => Target::WindowsX64,
        Some("linux") => Target::LinuxX64,
        _ => return Err("expected windows or linux".into()),
    };
    let dir = Path::new(".cache/mojang");
    let index: Index = serde_json::from_slice(&std::fs::read(dir.join("index.json"))?)?;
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
    let doc: serde_json::Value = serde_json::from_slice(&bytes)?;
    if doc["id"] != id {
        return Err("version id mismatch".into());
    }
    println!("{}", serde_json::to_string_pretty(&target.preview(&doc)?)?);
    Ok(())
}
