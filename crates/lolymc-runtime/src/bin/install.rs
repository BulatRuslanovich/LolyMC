use lolymc_runtime::{
    Result, install,
    launch::{Cancel, Progress},
};
use std::path::Path;
fn display(event: Progress) {
    match event {
        Progress::Stage(s) | Progress::Log(s) => eprintln!("{s}"),
        Progress::Download(info) => eprintln!(
            "{} / {} files   {} / {} bytes   {}",
            info.files, info.total_files, info.bytes, info.total_bytes, info.current
        ),
        _ => {}
    }
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [id, root, rest @ ..] = args.as_slice() else {
        return Err("usage: install VERSION ROOT [--apply] [--java PATH] [--limit KiB/s]".into());
    };
    let mut apply = false;
    let mut java = "auto";
    let mut limit = 0;
    let mut iter = rest.iter();
    while let Some(opt) = iter.next() {
        match opt.as_str() {
            "--apply" => apply = true,
            "--java" => java = iter.next().ok_or("missing Java path")?,
            "--limit" => limit = iter.next().ok_or("missing bandwidth limit")?.parse()?,
            _ => return Err(format!("unknown option {opt}").into()),
        }
    }
    let cancel = Cancel::default();
    let plan = install::prepare(Path::new(root), id, java, &cancel, display)?;
    println!(
        "Minecraft {id}, {} files, {} bytes. Java {}: {}",
        plan.files().len(),
        plan.bytes(),
        plan.java_major,
        if plan.needs_java() {
            "install Eclipse Temurin"
        } else {
            "local JVM"
        }
    );
    if apply {
        plan.apply(limit, &cancel, display)?;
        println!("Installation complete.");
    } else {
        for file in plan.files() {
            println!("{}  {}", file.size, file.path)
        }
    }
    Ok(())
}
