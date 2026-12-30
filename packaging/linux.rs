use crate::Result;
use std::path::Path;

#[cfg(not(target_os = "linux"))]
pub fn package(_: &Path, _: &Path, _: &Path, _: &str, _: &str) -> Result<String> {
    Err("Build AppImages on Linux with mksquashfs and desktop-file-validate installed".into())
}

#[cfg(target_os = "linux")]
pub fn package(
    stage: &Path,
    input: &Path,
    runtime: &Path,
    version: &str,
    notices: &str,
) -> Result<String> {
    use crate::{run, sha256};
    use std::{
        fs::{self, File},
        io,
        os::unix::fs::{PermissionsExt, symlink},
        process::Command,
    };
    const ID: &str = "io.github.BulatRuslanovich.LolyMC";
    // AppImage/type2-runtime release 20251108, not the moving continuous tag.
    const RUNTIME_SHA256: &str = "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d";
    const LICENSE_SHA256: &str = "aa154fc9070614bbe7921f89db11efd1dba7a1f3a41685958110e2230f9c0ca1";
    let name = format!("LolyMC-{version}-linux-x86_64.AppImage");
    let output = stage.join(&name);
    let app = stage.join("LolyMC.AppDir");
    let desktop = format!("{ID}.desktop");
    let icon = format!("{ID}.png");
    let applications = Path::new("usr/share/applications");
    let icons = Path::new("usr/share/icons/hicolor/256x256/apps");
    let docs = app.join("usr/share/doc/lolymc");
    for dir in [
        app.join(applications),
        app.join(icons),
        docs.clone(),
        app.join("usr/bin"),
    ] {
        fs::create_dir_all(dir)?;
    }
    let license = docs.join("type2-runtime.LICENSE");
    fs::copy(runtime, &output)?;
    fs::copy(runtime.with_file_name("type2-runtime.LICENSE"), &license)?;
    if sha256(&output)? != RUNTIME_SHA256 || sha256(&license)? != LICENSE_SHA256 {
        return Err("AppImage runtime or license digest mismatch. Use the pinned files in docs/packaging.md".into());
    }
    fs::write(docs.join("NOTICES.txt"), notices)?;
    let binary = app.join("usr/bin/lolymc-desktop");
    fs::copy(input, &binary)?;
    let entry = app.join("AppRun");
    fs::write(&entry, include_str!("AppRun").replace("\r\n", "\n"))?;
    for path in [binary, entry] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    let desktop_path = applications.join(&desktop);
    fs::write(
        app.join(&desktop_path),
        include_str!("lolymc.desktop")
            .replace("@VERSION@", version)
            .replace("\r\n", "\n"),
    )?;
    run(Command::new("desktop-file-validate").arg(app.join(&desktop_path)))?;
    symlink(desktop_path, app.join(desktop))?;
    fs::write(
        app.join(icons).join(&icon),
        include_bytes!("../assets/lolymc.png"),
    )?;
    symlink(icons.join(&icon), app.join(&icon))?;
    symlink(&icon, app.join(".DirIcon"))?;
    let payload = stage.join("payload.squashfs");
    run(Command::new("mksquashfs")
        .arg(app)
        .arg(&payload)
        .env_remove("SOURCE_DATE_EPOCH")
        .args([
            "-comp",
            // The pinned type 2 runtime supports zlib and zstd.
            "zstd",
            "-processors",
            "2",
            "-noappend",
            "-no-xattrs",
            "-all-root",
            "-all-time",
            "0",
            "-mkfs-time",
            "0",
            "-no-progress",
            "-quiet",
        ]))?;
    let mut image = File::options().append(true).open(output)?;
    io::copy(&mut File::open(payload)?, &mut image)?;
    image.sync_all()?;
    Ok(name)
}
