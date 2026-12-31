use crate::{Result, run};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
    process::Command,
};
use zip::{ZipWriter, write::SimpleFileOptions};

const EXE: &str = "lolymc-desktop.exe";
const MARKER: &str = "Portable mode. Keep this file beside lolymc-desktop.exe.\r\nBack up the LolyMC-data directory before upgrading.\r\n";

fn portable(out: &Path, binary: &Path, notices: &str) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(out)?);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file(format!("LolyMC/{EXE}"), options)?;
    io::copy(&mut File::open(binary)?, &mut zip)?;
    zip.start_file("LolyMC/portable.txt", options)?;
    zip.write_all(MARKER.as_bytes())?;
    zip.start_file("LolyMC/NOTICES.txt", options)?;
    zip.write_all(notices.as_bytes())?;
    zip.finish()?.sync_all()?;
    Ok(())
}

pub fn package(stage: &Path, binary: &Path, version: &str, notices: &str) -> Result<[String; 2]> {
    let base = format!("LolyMC-{version}-windows-x86_64");
    let archive = format!("{base}-portable.zip");
    let setup = format!("{base}-setup.exe");
    let numeric = version
        .split(['-', '+'])
        .next()
        .ok_or("Missing numeric version")?;
    if numeric.split('.').count() != 3 || numeric.split('.').any(|n| n.parse::<u16>().is_err()) {
        return Err("NSIS requires three numeric version components up to 65535".into());
    }
    let script = include_str!("windows.nsi")
        .replace("@VERSION@", version)
        .replace("@VERSION_NUM@", numeric);
    fs::write(stage.join("windows.nsi"), script)?;
    fs::write(
        stage.join("lolymc.ico"),
        include_bytes!("../assets/lolymc.ico"),
    )?;
    fs::write(stage.join("NOTICES.txt"), notices)?;
    let exe = stage.join(EXE);
    fs::copy(binary, &exe)?;
    let mut compiler = Command::new("makensis");
    if cfg!(windows) {
        // The script includes Russian strings even on English build hosts.
        compiler.args(["/WX", "/V2", "/INPUTCHARSET", "UTF8"]);
    } else {
        compiler.args(["-WX", "-V2"]);
    }
    run(compiler.current_dir(stage).arg("windows.nsi"))?;
    fs::rename(stage.join("LolyMC-Installer.exe"), stage.join(&setup))?;
    portable(&stage.join(&archive), &exe, notices)?;
    Ok([archive, setup])
}
