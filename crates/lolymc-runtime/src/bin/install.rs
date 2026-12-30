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
    if let [flag, kind, game] = args.as_slice()
        && flag == "--list-loaders"
    {
        for release in lolymc_runtime::loader::list(kind.parse()?, game)? {
            println!(
                "{} {}",
                release.version,
                if release.stable { "release" } else { "preview" }
            );
        }
        return Ok(());
    }
    let [id, root, rest @ ..] = args.as_slice() else {
        return Err("usage: install VERSION ROOT [--apply] [--java PATH] [--limit KiB/s] [--loader KIND:VERSION]".into());
    };
    let mut loader = None;
    let mut apply = false;
    let mut java = "auto";
    let mut limit = 0;
    let mut iter = rest.iter();
    while let Some(opt) = iter.next() {
        match opt.as_str() {
            "--apply" => apply = true,
            "--loader" => loader = Some(iter.next().ok_or("missing loader")?.parse()?),
            "--java" => java = iter.next().ok_or("missing Java path")?,
            "--limit" => limit = iter.next().ok_or("missing bandwidth limit")?.parse()?,
            _ => return Err(format!("unknown option {opt}").into()),
        }
    }
    let cancel = Cancel::default();
    let plan = install::prepare_for(Path::new(root), id, java, loader.as_ref(), &cancel, display)?;
    if let Some(loader) = plan.loader() {
        println!("{loader}")
    }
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
    for processor in plan.processors() {
        println!("Processor: {processor}")
    }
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
