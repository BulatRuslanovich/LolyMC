//! Java detection and classpath handling on Windows and Linux.
use crate::Result;
use lolymc_core::launch::LaunchPlan;
use std::{
    env,
    fs::{self, File},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use url::Url;

#[cfg(windows)]
pub const EXE: &str = "java.exe";
#[cfg(not(windows))]
pub const EXE: &str = "java";

pub fn command(java: &Path) -> Command {
    let mut command = Command::new(java);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command.stdin(Stdio::null());
    command
}

pub fn major_from_properties(settings: &str) -> Result<u64> {
    let value = |key: &str| {
        settings
            .lines()
            .find_map(|line| line.trim().strip_prefix(key))
    };
    if !matches!(value("os.arch = "), Some("amd64" | "x86_64")) {
        return Err("expected x86-64 JVM".into());
    }
    let version = value("java.specification.version = ").ok_or("missing Java version")?;
    Ok(version.strip_prefix("1.").unwrap_or(version).parse()?)
}

pub fn probe(path: &Path) -> Result<u64> {
    if !path.is_file() {
        return Err(format!("Java not found at {}", path.display()).into());
    }
    let mut output = tempfile::tempfile()?;
    let mut child = command(path)
        .args(["-XshowSettings:properties", "-version"])
        .stdout(Stdio::null())
        .stderr(output.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(format!("Java probe exited with {status}").into());
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Java version check timed out".into());
        }
        thread::sleep(Duration::from_millis(25));
    }
    output.rewind()?;
    let mut bytes = Vec::new();
    output.take(128 * 1024).read_to_end(&mut bytes)?;
    major_from_properties(&String::from_utf8_lossy(&bytes))
}

fn path_candidates() -> Vec<PathBuf> {
    env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| env::split_paths(&paths).collect::<Vec<_>>())
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(EXE))
        .filter(|exe| exe.is_file())
        .collect()
}

fn candidates(root: &Path, major: u64) -> Vec<PathBuf> {
    let mut list = vec![
        root.join("runtime")
            .join(format!("java-{major}"))
            .join("bin")
            .join(EXE),
    ];
    if let Some(home) = env::var_os("JAVA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        list.push(home.join("bin").join(EXE));
    }
    list.extend(path_candidates());
    #[cfg(windows)]
    let folders: Vec<_> = ["ProgramFiles", "ProgramW6432"]
        .into_iter()
        .filter_map(env::var_os)
        .flat_map(|base| {
            [
                "Java",
                "Eclipse Adoptium",
                "Microsoft",
                "Zulu",
                "BellSoft",
                "Amazon Corretto",
            ]
            .map(|vendor| Path::new(&base).join(vendor))
        })
        .collect();
    #[cfg(not(windows))]
    let folders = [PathBuf::from("/usr/lib/jvm"), PathBuf::from("/opt/java")];
    for dir in folders {
        if let Ok(entries) = fs::read_dir(dir) {
            let mut paths: Vec<_> = entries
                .flatten()
                .map(|e| e.path().join("bin").join(EXE))
                .collect();
            paths.sort();
            list.extend(paths.into_iter().rev());
        }
    }
    let mut seen = std::collections::HashSet::new();
    list.retain(|p| p.is_file() && seen.insert(fs::canonicalize(p).unwrap_or_else(|_| p.clone())));
    list
}

pub fn resolve(root: &Path, choice: &str, major: u64) -> Result<PathBuf> {
    if choice.is_empty() || choice == "auto" {
        for exe in candidates(root, major) {
            if probe(&exe).is_ok_and(|found| found == major) {
                return Ok(exe);
            }
        }
        return Err(format!("Java {major} x64 not found").into());
    }
    let path = if choice == "java" || choice == EXE {
        path_candidates()
            .into_iter()
            .next()
            .ok_or("Java not found on PATH")?
    } else {
        let mut path = std::path::absolute(choice)?;
        if path.is_dir() {
            path = path.join("bin").join(EXE)
        }
        #[cfg(windows)]
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err("expected a Java executable (.exe)".into());
        }
        path
    };
    let found = probe(&path)?;
    if found != major {
        return Err(format!("expected Java {major}, found {found}").into());
    }
    Ok(path)
}

// Log4j implementations can interpret a Windows drive letter as a URI scheme.
// A file URL keeps spaces, Cyrillic characters and literal '#' unambiguous.
pub fn log_config_uri(args: &mut [String]) -> Result<()> {
    const KEY: &str = "-Dlog4j.configurationFile=";
    if let Some(value) = args.iter_mut().rev().find(|s| s.starts_with(KEY)) {
        let path = Path::new(&value[KEY.len()..]);
        if path.is_absolute() {
            let uri =
                Url::from_file_path(path).map_err(|_| "invalid logging configuration path")?;
            *value = format!("{KEY}{uri}");
        }
    }
    Ok(())
}

// A pathing JAR also works with Java 8. Manifest lines are ASCII percent-encoded URLs
// folded at 70 bytes, below the JAR specification's line limit including CRLF.
fn classpath_manifest(paths: &[String]) -> Result<Vec<u8>> {
    let mut attribute = "Class-Path:".to_owned();
    for path in paths {
        let url =
            Url::from_file_path(path).map_err(|_| format!("invalid classpath entry {path}"))?;
        attribute.push(' ');
        attribute.push_str(url.as_str());
    }
    let mut manifest = b"Manifest-Version: 1.0\r\n".to_vec();
    for (n, line) in attribute.as_bytes().chunks(69).enumerate() {
        if n > 0 {
            manifest.push(b' ')
        }
        manifest.extend_from_slice(line);
        manifest.extend_from_slice(b"\r\n");
    }
    manifest.extend_from_slice(b"\r\n");
    Ok(manifest)
}

pub fn shorten_classpath(plan: &mut LaunchPlan, dir: &Path) -> Result<()> {
    let length = plan
        .jvm
        .iter()
        .chain(&plan.game)
        .map(|arg| arg.encode_utf16().count() + 3)
        .sum::<usize>();
    if length < 24_000 {
        return Ok(());
    }
    let index = plan
        .jvm
        .iter()
        .position(|v| matches!(v.as_str(), "-cp" | "-classpath" | "--class-path"))
        .ok_or("missing classpath switch")?
        + 1;
    let value = plan.jvm.get_mut(index).ok_or("missing classpath value")?;
    let path = dir.join("classpath.jar");
    let mut jar = zip::ZipWriter::new(File::create_new(&path)?);
    jar.start_file(
        "META-INF/MANIFEST.MF",
        zip::write::SimpleFileOptions::default(),
    )?;
    jar.write_all(&classpath_manifest(&plan.classpath)?)?;
    jar.finish()?;
    *value = crate::storage::path_string(&path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_uri_round_trips_special_characters() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Мир #1/log.xml");
        let mut args = vec![format!("-Dlog4j.configurationFile={}", path.display())];
        log_config_uri(&mut args).unwrap();
        let (_, uri) = args[0].split_once('=').unwrap();
        assert!(uri.is_ascii());
        assert_eq!(Url::parse(uri).unwrap().to_file_path().unwrap(), path);
    }
    #[test]
    fn understands_java_8_and_modern_java() {
        for (ver, major) in [("1.8", 8), ("17", 17), ("25", 25)] {
            assert_eq!(
                major_from_properties(&format!(
                    "    os.arch = amd64\n java.specification.version = {ver}\n"
                ))
                .unwrap(),
                major
            );
        }
        assert!(major_from_properties("os.arch = x86\njava.specification.version = 17").is_err());
    }
    #[test]
    fn classpath_manifest_folds_urls_and_escapes_special_characters() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("Мир #1/a.jar").display().to_string();
        let output = String::from_utf8(classpath_manifest(&[lib.clone(), lib]).unwrap()).unwrap();
        assert!(output.lines().all(|l| l.len() <= 70));
        assert_eq!(output.replace("\r\n ", "").matches("%20%231").count(), 2);
        assert!(output.ends_with("\r\n\r\n"));
    }
}
