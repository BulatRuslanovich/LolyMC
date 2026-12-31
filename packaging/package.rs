//! Assemble prebuilt desktop applications, without enumerating their directories.
mod linux;
mod windows;

use sha2::{Digest, Sha256};
use std::{
    env,
    error::Error,
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const USAGE: &str = "\
cargo run --locked -p lolymc-runtime --example package -- \\
  [--windows PATH/lolymc-desktop.exe] \\
  [--linux PATH/lolymc-desktop --runtime PATH/runtime-x86_64] \\
  [--notices FILE | --windows-notices FILE --linux-notices FILE] [--out-dir DIR]

Choose one or both targets. Default destination: target/dist/<desktop version>.
See docs/packaging.md for the required tools, runtime license and checksums.";
const DESKTOP: &str = include_str!("../crates/lolymc-desktop/Cargo.toml");
const STATUS: &str = include_str!("NOTICE.txt");

#[derive(Default, Debug)]
struct Options {
    windows: Option<PathBuf>,
    linux: Option<PathBuf>,
    runtime: Option<PathBuf>,
    out: Option<PathBuf>,
    windows_notices: Option<PathBuf>,
    linux_notices: Option<PathBuf>,
}
impl Options {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self> {
        let mut options = Self::default();
        let mut common = None;
        while let Some(flag) = args.next() {
            let slot = match flag.to_str() {
                Some("--windows") => &mut options.windows,
                Some("--linux") => &mut options.linux,
                Some("--runtime") => &mut options.runtime,
                Some("--out-dir") => &mut options.out,
                Some("--notices") => &mut common,
                Some("--windows-notices") => &mut options.windows_notices,
                Some("--linux-notices") => &mut options.linux_notices,
                _ => return Err(format!("Unknown option {flag:?}\n{USAGE}").into()),
            };
            let Some(path) = args
                .next()
                .filter(|v| !v.is_empty() && !v.to_string_lossy().starts_with("--"))
            else {
                return Err(format!("Missing path after {flag:?}").into());
            };
            if slot.replace(path.into()).is_some() {
                return Err(format!("Duplicate {flag:?}").into());
            }
        }
        if options.windows.is_none() && options.linux.is_none() {
            return Err(USAGE.into());
        }
        if options.linux.is_some() != options.runtime.is_some() {
            return Err("--linux and --runtime must be supplied together".into());
        }
        if (options.windows_notices.is_some() && options.windows.is_none())
            || (options.linux_notices.is_some() && options.linux.is_none())
            || (common.is_some()
                && (options.windows_notices.is_some() || options.linux_notices.is_some()))
        {
            return Err(
                "Supply one common notice file or a separate one per selected target".into(),
            );
        }
        if let Some(path) = common {
            options.windows_notices = Some(path.clone());
            options.linux_notices = Some(path);
        }
        Ok(options)
    }
}

fn desktop_version() -> Result<String> {
    let manifest = toml::from_str::<toml::Value>(DESKTOP)?;
    let version = manifest["package"]["version"]
        .as_str()
        .ok_or("Missing desktop version")?;
    if !version.starts_with(|c: char| c.is_ascii_digit())
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
    {
        return Err("Unsupported desktop version".into());
    }
    Ok(version.to_owned())
}

fn notices(path: Option<&Path>) -> Result<String> {
    let mut body = STATUS.replace("\r\n", "\n");
    body.push_str(
        "\nLolyMC is licensed under GPL-3.0-only. See the accompanying source distribution.\n",
    );
    body.push_str(include_str!("../LICENSE"));
    body.push_str("\nInter (static text weights generated from Inter Variable)\n");
    body.push_str(include_str!("../assets/fonts/OFL.txt"));
    match path {
        Some(path) => {
            let text = fs::read_to_string(path)?;
            if text.trim().is_empty() || text.contains('\0') {
                return Err("Third-party notices must be a non-empty UTF-8 text file".into());
            }
            body.push_str("\n\n");
            body.push_str(&text);
        }
        None => {
            eprintln!(
                "Warning: no third-party notices supplied. Use this build for local tests only."
            );
            body.push_str("\nLocal test build. Third-party notices were omitted.\n");
        }
    }
    Ok(body)
}

fn sha256(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn check_binary(input: &Path, windows: bool) -> Result<()> {
    let expected = if windows {
        "lolymc-desktop.exe"
    } else {
        "lolymc-desktop"
    };
    if input.file_name().and_then(|n| n.to_str()) != Some(expected)
        || !input.symlink_metadata()?.is_file()
    {
        return Err(format!("Expected a regular {expected} file at {}", input.display()).into());
    }
    let mut file = File::open(input)?;
    let mut header = [0; 64];
    file.read_exact(&mut header)?;
    let valid = if windows && &header[..2] == b"MZ" {
        let offset = u32::from_le_bytes(header[60..64].try_into()?);
        file.seek(SeekFrom::Start(u64::from(offset)))?;
        file.read_exact(&mut header)?;
        // PE signature, IMAGE_FILE_MACHINE_AMD64 and PE32+ optional header.
        header[..6] == *b"PE\0\0\x64\x86" && header[24..26] == [0x0b, 0x02]
    } else {
        !windows && header[..6] == *b"\x7fELF\x02\x01" && header[18..20] == [62, 0]
    };
    if !valid {
        return Err(format!(
            "Expected an x86-64 {expected} binary at {}",
            input.display()
        )
        .into());
    }
    Ok(())
}

fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .map_err(|why| format!("Cannot run {:?}: {why}", command.get_program()))?;
    if !status.success() {
        return Err(format!("{command:?} failed with {status}").into());
    }
    Ok(())
}

fn publish(staging: &Path, out: &Path, names: &[String]) -> Result<()> {
    fs::create_dir_all(out)?;
    // Stage on the destination volume. Keep existing (possibly signed)
    // releases intact. A checksum file is only written for a complete set.
    let mut files = vec![];
    let mut sums = String::new();
    for name in names {
        let mut temp = tempfile::NamedTempFile::new_in(out)?;
        io::copy(&mut File::open(staging.join(name))?, &mut temp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = if name.ends_with(".AppImage") {
                0o755
            } else {
                0o644
            };
            temp.as_file()
                .set_permissions(fs::Permissions::from_mode(mode))?;
        }
        temp.as_file().sync_all()?;
        sums.push_str(&format!("{}  {name}\n", sha256(temp.path())?));
        files.push((temp, out.join(name)));
    }
    let mut manifest = tempfile::NamedTempFile::new_in(out)?;
    manifest.write_all(sums.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        manifest
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o644))?;
    }
    manifest.as_file().sync_all()?;
    files.push((manifest, out.join("SHA256SUMS")));
    for (_, path) in &files {
        if path.try_exists()? {
            return Err(
                format!("{} already exists. Choose a new --out-dir", path.display()).into(),
            );
        }
    }
    for (temp, path) in files {
        temp.persist_noclobber(path)?;
    }
    println!("{}\n{sums}", out.display());
    Ok(())
}

fn main() -> Result<()> {
    if env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--help" || s == "-h")
    {
        println!("{USAGE}");
        return Ok(());
    }
    let opts = Options::parse(env::args_os().skip(1))?;
    let version = desktop_version()?;
    let out = opts
        .out
        .unwrap_or_else(|| Path::new("target/dist").join(&version));
    let stage = tempfile::tempdir()?;
    let mut names = Vec::new();
    if let Some(input) = opts.windows {
        check_binary(&input, true)?;
        let text = notices(opts.windows_notices.as_deref())?;
        names.extend(windows::package(stage.path(), &input, &version, &text)?);
    }
    if let (Some(input), Some(runtime)) = (opts.linux, opts.runtime) {
        check_binary(&input, false)?;
        let text = notices(opts.linux_notices.as_deref())?;
        names.push(linux::package(
            stage.path(),
            &input,
            &runtime,
            &version,
            &text,
        )?);
    }
    names.sort();
    publish(stage.path(), &out, &names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_read_from_the_desktop_package_table() {
        let version = desktop_version().unwrap();
        assert!(
            DESKTOP
                .lines()
                .any(|line| line == format!("version = \"{version}\""))
        );
    }

    #[test]
    fn publishing_twice_never_overwrites_existing_files() {
        let stage = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let names = ["app.zip".to_owned()];
        fs::write(stage.path().join("app.zip"), b"original").unwrap();
        publish(stage.path(), out.path(), &names).unwrap();
        let manifest = fs::read(out.path().join("SHA256SUMS")).unwrap();
        fs::write(stage.path().join("app.zip"), b"later").unwrap();
        assert!(publish(stage.path(), out.path(), &names).is_err());
        assert_eq!(fs::read(out.path().join("app.zip")).unwrap(), b"original");
        assert_eq!(fs::read(out.path().join("SHA256SUMS")).unwrap(), manifest);
    }
}
