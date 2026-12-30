use crate::{
    Result, java,
    storage::{exclusive, instance_dir, path_string},
    vanilla::{metadata, unpack},
};
use lolymc_core::{
    instances::{DEFAULT_MEMORY, Entry, LaunchSettings},
    launch::{LaunchOptions, Settings},
    minecraft::Target,
};
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

#[derive(Default, Clone, Debug)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn request(&self) {
        self.0.store(true, Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        if self.0.load(Ordering::Relaxed) {
            Err("operation cancelled".into())
        } else {
            Ok(())
        }
    }
}
#[derive(Debug, Clone)]
pub enum Progress {
    Assets(usize, usize),
    Running,
    Stage(String),
    Download(crate::downloads::Transfer),
    Log(String),
}
pub fn target() -> Result<Target> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok(Target::WindowsX64),
        ("linux", "x86_64") => Ok(Target::LinuxX64),
        _ => Err("unsupported host".into()),
    }
}

pub fn launch(mode: &str, id: &str, root: &str, java: &str, name: &str) -> Result<()> {
    launch_with_loader(mode, id, root, java, name, None)
}
pub fn launch_with_loader(
    mode: &str,
    id: &str,
    root: &str,
    java: &str,
    name: &str,
    loader: Option<lolymc_core::loader::Loader>,
) -> Result<()> {
    let instance = loader
        .as_ref()
        .map(|l| format!("{id}-{}-{}", l.kind.id(), l.version))
        .unwrap_or_else(|| id.to_owned());
    let mut entry = Entry::new(instance, id.into(), id.into());
    entry.loader = loader;
    let settings = LaunchSettings {
        root: root.into(),
        java: java.into(),
        nick: name.into(),
        memory_mib: DEFAULT_MEMORY,
        jvm: vec![],
    };
    // Keep CLI compatibility with the prototype's audit command.
    let metadata_dir = Path::new(root).join("metadata/mojang");
    let source = if metadata_dir.join("index.json").is_file()
        || metadata_dir.join(crate::install::pin(id)?).is_file()
    {
        metadata_dir
    } else {
        ".cache/mojang".into()
    };
    launch_from(
        mode,
        &entry,
        &settings,
        &source,
        &Cancel::default(),
        |event| {
            if let Progress::Log(line) = event {
                println!("{line}")
            }
        },
    )
}

pub fn launch_from(
    mode: &str,
    entry: &Entry,
    settings: &LaunchSettings,
    source: &Path,
    cancel: &Cancel,
    mut progress: impl FnMut(Progress),
) -> Result<()> {
    if !matches!(mode, "check" | "dry-run" | "play") {
        return Err("unknown mode".into());
    }
    entry.validate()?;
    cancel.check()?;
    let target = target()?;
    let id = &entry.version;
    let doc = metadata(source, id)?;
    let root = std::path::absolute(&settings.root)?;
    if !root.is_dir() {
        return Err("installation root must exist".into());
    }
    let major = target.preview(&doc)?.java_major;
    let exe = java::resolve(&root, &settings.java, major)?;
    let native = tempfile::Builder::new().prefix("lolymc-").tempdir()?;
    let index_name = crate::vanilla::index_name(&root, &doc)?;
    let mut plan = target.launch_for(
        &doc,
        Settings {
            root: &path_string(&root)?,
            java: &path_string(&exe)?,
            name: &settings.nick,
            natives: &path_string(native.path())?,
        },
        LaunchOptions {
            instance: Some(&entry.id),
            memory_mib: Some(settings.memory_mib),
            extra_jvm: &settings.jvm,
            asset_index: Some(&index_name),
        },
    )?;
    let mut errors =
        crate::vanilla::verify_installation(&root, target, &doc, cancel, |done, total| {
            progress(Progress::Assets(done, total))
        })?;
    if let Some(loader) = &entry.loader {
        if loader.kind.has_processors() {
            progress(Progress::Stage(format!("Проверка {loader}")));
            let installation = crate::forge::Installation::read(&root, id, loader)?;
            installation.verify(&root, cancel)?;
            installation.configure(&root, target, &mut plan)?;
        } else {
            let profile = crate::loader::read(&root, id, loader)?;
            let artifacts = profile.artifacts(id, loader)?;
            let missing = crate::downloads::missing(&root, artifacts, cancel, |done, total| {
                progress(Progress::Assets(done, total))
            })?;
            errors.extend(missing.into_iter().map(|a| a.path));
            profile.configure(id, loader, target, &path_string(&root)?, &mut plan)?;
        }
        progress(Progress::Log(format!("{loader}, {}", plan.main_class)));
    }
    if !errors.is_empty() {
        for line in errors.iter().take(50) {
            progress(Progress::Log(line.clone()))
        }
        return Err(format!("{} missing or corrupt files", errors.len()).into());
    }
    progress(Progress::Log(format!(
        "Minecraft {id}, Java {major}, {} classpath entries. File checks passed.",
        plan.classpath.len()
    )));
    if mode == "check" {
        return Ok(());
    }
    let dir = instance_dir(&root, entry)?;
    std::fs::create_dir_all(&dir)?;
    let _guard = exclusive(&crate::downloads::local_path(&dir, ".lolymc.lock")?)?;
    let mut command = java::command(&exe);
    if mode == "dry-run" {
        if major < 9 {
            return Err("Java --dry-run requires Java 9 or newer".into());
        }
        command.arg("--dry-run");
    }
    for rel in target.preview(&doc)?.extract {
        cancel.check()?;
        unpack(&root.join("libraries").join(rel), native.path())?;
    }
    java::log_config_uri(&mut plan.jvm)?;
    java::shorten_classpath(&mut plan, native.path())?;
    cancel.check()?;
    let mut child = command
        .current_dir(&plan.working_dir)
        .args(&plan.jvm)
        .arg(&plan.main_class)
        .args(&plan.game)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    progress(Progress::Running);
    let (sender, receiver) = mpsc::sync_channel(256);
    let stdout = child.stdout.take().ok_or("missing stdout pipe")?;
    let stderr = child.stderr.take().ok_or("missing stderr pipe")?;
    let out_sender = sender.clone();
    thread::spawn(move || pump(stdout, out_sender));
    thread::spawn(move || pump(stderr, sender));
    for line in receiver {
        progress(Progress::Log(line));
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("Java exited with {status}").into());
    }
    Ok(())
}

fn pump(stream: impl Read, sender: mpsc::SyncSender<String>) {
    let mut reader = BufReader::new(stream);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let result = reader
            .by_ref()
            .take(16 * 1024)
            .read_until(b'\n', &mut buffer);
        if !matches!(result,Ok(n) if n>0) {
            break;
        }
        let line = String::from_utf8_lossy(&buffer);
        let text = redact(line.trim_end());
        if sender.send(text).is_err() {
            break;
        }
    }
}
fn redact(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if [
        "accesstoken",
        "access_token",
        "authorization:",
        "bearer ",
        "--clientid",
        "--xuid",
        "refresh_token",
    ]
    .iter()
    .any(|key| lower.contains(key))
    {
        "[credentials omitted]".into()
    } else {
        line.chars()
            .filter(|c| !c.is_control() || *c == '\t')
            .take(4096)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn logs_are_bounded_and_filter_sensitive_lines() {
        let (sender, receiver) = mpsc::sync_channel(5);
        let data = format!("ok\r\nAuthorization: Bearer abc\n{}\n", "x".repeat(9000));
        pump(data.as_bytes(), sender);
        let lines: Vec<_> = receiver.into_iter().collect();
        assert_eq!(lines[0], "ok");
        assert!(!lines[1].contains("abc"));
        assert_eq!(lines[2].len(), 4096);
    }
}
