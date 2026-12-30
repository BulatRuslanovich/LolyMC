use lolymc_core::minecraft::Target;
use lolymc_runtime::{Result, vanilla::metadata};
use std::path::Path;
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let id = args.next().ok_or("usage: preview VERSION windows|linux")?;
    let target = match args.next().as_deref() {
        Some("windows") => Target::WindowsX64,
        Some("linux") => Target::LinuxX64,
        _ => return Err("expected windows or linux".into()),
    };
    let doc = metadata(Path::new(".cache/mojang"), &id)?;
    println!("{}", serde_json::to_string_pretty(&target.preview(&doc)?)?);
    Ok(())
}
