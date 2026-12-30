use crate::{
    Result,
    vanilla::{check_with_progress, metadata, unpack},
};
use lolymc_core::{launch::Settings, minecraft::Target};
use std::{path::Path, process::Command};

fn java_major(java: &str) -> Result<u64> {
    let probe = Command::new(java)
        .args(["-XshowSettings:properties", "-version"])
        .output()?;
    if !probe.status.success() {
        return Err("Java probe failed".into());
    }
    let settings = String::from_utf8_lossy(&probe.stderr);
    let property = |key: &str| {
        settings
            .lines()
            .find_map(|line| line.trim().strip_prefix(key))
    };
    if !matches!(property("os.arch = "), Some("amd64" | "x86_64")) {
        return Err("expected x86-64 JVM".into());
    }
    let version = property("java.specification.version = ").ok_or("missing Java version")?;
    Ok(version.strip_prefix("1.").unwrap_or(version).parse()?)
}

pub fn launch(mode: &str, id: &str, root: &str, java: &str, name: &str) -> Result<()> {
    launch_with_progress(mode, id, root, java, name, |_| {})
}
#[derive(Debug, Clone)]
pub enum Progress {
    Assets(usize, usize),
    Running,
}
pub fn launch_with_progress(
    mode: &str,
    id: &str,
    root: &str,
    java: &str,
    name: &str,
    mut progress: impl FnMut(Progress),
) -> Result<()> {
    if !matches!(mode, "check" | "dry-run" | "play") {
        return Err("unknown mode".into());
    }
    let target = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Target::WindowsX64,
        ("linux", "x86_64") => Target::LinuxX64,
        _ => return Err("unsupported host".into()),
    };
    let doc = metadata(Path::new(".cache/mojang"), id)?;
    let root = std::path::absolute(root)?;
    if !root.is_dir() {
        return Err("installation root must exist".into());
    }
    let java = if Path::new(java).components().count() > 1 {
        std::path::absolute(java)?
    } else {
        java.into()
    };
    let native = tempfile::Builder::new().prefix("lolymc-").tempdir()?;
    let plan = target.launch_plan(
        &doc,
        Settings {
            root: root.to_str().ok_or("invalid root")?,
            java: java.to_str().ok_or("invalid JVM path")?,
            name,
            natives: native.path().to_str().ok_or("invalid native directory")?,
        },
    )?;
    let major = java_major(&plan.java)?;
    if major != plan.major {
        return Err(format!("Minecraft {id} needs Java {}, found {major}", plan.major).into());
    }
    let errors = check_with_progress(&root, target, &doc, |done, total| {
        progress(Progress::Assets(done, total))
    })?;
    if !errors.is_empty() {
        for line in &errors {
            eprintln!("{line}")
        }
        return Err(format!("{} missing or corrupt files", errors.len()).into());
    }
    println!(
        "Minecraft {id}, Java {major}, {} classpath entries. File checks passed.",
        plan.classpath.len()
    );
    if mode == "check" {
        return Ok(());
    }
    let mut command = Command::new(&plan.java);
    if mode == "dry-run" {
        if major < 9 {
            return Err("Java --dry-run requires Java 9 or newer".into());
        }
        command.arg("--dry-run");
    }
    for rel in target.preview(&doc)?.extract {
        unpack(&root.join("libraries").join(rel), native.path())?;
    }
    std::fs::create_dir_all(&plan.working_dir)?;
    let mut child = command
        .current_dir(&plan.working_dir)
        .args(&plan.jvm)
        .arg(&plan.main_class)
        .args(&plan.game)
        .spawn()?;
    progress(Progress::Running);
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("Java exited with {status}").into());
    }
    Ok(())
}
