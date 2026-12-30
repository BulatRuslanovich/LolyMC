//! Download only the requested VM into a new directory. No machine-wide installation.
use crate::{
    Result,
    downloads::{get_bytes, local_path, matches_file},
    java,
    launch::Cancel,
};
use flate2::read::GzDecoder;
use lolymc_core::{
    install::{Artifact, Checksum},
    launch::safe_relative,
    minecraft::Target,
};
use reqwest::blocking::Client;
use serde::Deserialize;
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

#[derive(Deserialize)]
struct Release {
    binary: Binary,
}
#[derive(Deserialize)]
struct Binary {
    package: Package,
}
#[derive(Deserialize)]
struct Package {
    link: String,
    size: u64,
    checksum: String,
}

#[derive(Clone, Debug)]
pub struct Runtime {
    pub archive: Artifact,
    pub major: u64,
    pub target: Target,
}
impl Runtime {
    pub fn lookup(client: &Client, target: Target, major: u64) -> Result<Self> {
        if !matches!(major, 8 | 16 | 17 | 21 | 25) {
            return Err(format!("select Java {major} manually").into());
        }
        let (os, ext) = match target {
            Target::WindowsX64 => ("windows", "zip"),
            Target::LinuxX64 => ("linux", "tar.gz"),
        };
        let image = if major == 16 { "jdk" } else { "jre" };
        let url = format!(
            "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture=x64&image_type={image}&os={os}&vendor=eclipse"
        );
        let releases: Vec<Release> =
            serde_json::from_slice(&get_bytes(client, &url, 1024 * 1024)?)?;
        let package = releases
            .into_iter()
            .next()
            .ok_or("no Temurin release for this platform")?
            .binary
            .package;
        let prefix =
            format!("https://github.com/adoptium/temurin{major}-binaries/releases/download/");
        if !package.link.starts_with(&prefix) || !package.link.ends_with(ext) {
            return Err("unexpected Temurin download link".into());
        }
        let archive = Artifact {
            path: format!(
                "runtime/archives/temurin-{major}-{os}-{}.{ext}",
                package.checksum
            ),
            url: package.link,
            size: package.size,
            checksum: Checksum::Sha256(package.checksum),
        };
        archive.validate()?;
        Ok(Self {
            archive,
            major,
            target,
        })
    }
    pub fn install(&self, root: &Path, cancel: &Cancel) -> Result<()> {
        cancel.check()?;
        if self.target != crate::launch::target()? {
            return Err("runtime does not match host".into());
        }
        let archive = local_path(root, &self.archive.path)?;
        if !matches_file(
            &archive,
            &self.archive.checksum,
            Some(self.archive.size),
            cancel,
        )? {
            return Err("invalid Temurin archive".into());
        }
        let name = format!("runtime/java-{}", self.major);
        let dest = local_path(root, &name)?;
        if dest.try_exists()? {
            return Err(format!(
                "{} already exists. Select a different Java or move the existing directory first.",
                dest.display()
            )
            .into());
        }
        let stage = tempfile::Builder::new()
            .prefix("unpack-")
            .tempdir_in(dest.parent().ok_or("invalid path")?)?;
        let mut unpacker = Unpack {
            dest: stage.path(),
            cancel,
            left: 1024 * 1024 * 1024,
        };
        let file = File::open(&archive)?;
        match self.target {
            Target::WindowsX64 => unpacker.zip(file)?,
            Target::LinuxX64 => unpacker.tar(file)?,
        }
        cancel.check()?;
        if java::probe(&stage.path().join("bin").join(java::EXE))? != self.major {
            return Err("Temurin version mismatch".into());
        }
        fs::rename(stage.path(), dest)?;
        Ok(())
    }
}

struct Unpack<'a> {
    dest: &'a Path,
    cancel: &'a Cancel,
    left: u64,
}
impl Unpack<'_> {
    fn write(&mut self, path: &str, mut reader: impl Read, mode: u32) -> Result<()> {
        self.cancel.check()?;
        if !safe_relative(path) {
            return Err("invalid archive path".into());
        }
        let (_, relative) = path
            .split_once('/')
            .ok_or("invalid runtime archive layout")?;
        let output = self.dest.join(relative);
        fs::create_dir_all(output.parent().ok_or("invalid directory")?)?;
        let mut file = File::create_new(&output)?;
        let n = io::copy(&mut (&mut reader).take(self.left + 1), &mut file)?;
        self.left = self
            .left
            .checked_sub(n)
            .ok_or("runtime exceeds unpack size limit")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if mode & 0o111 != 0 {
                file.set_permissions(fs::Permissions::from_mode(0o755))?
            }
        }
        #[cfg(not(unix))]
        let _ = mode;
        Ok(())
    }
    fn zip(&mut self, file: File) -> Result<()> {
        let mut zip = zip::ZipArchive::new(file)?;
        if zip.len() > 50000 {
            return Err("too many files in Java runtime".into());
        }
        zip.validate_header_consistency()?;
        for n in 0..zip.len() {
            let mut item = zip.by_index(n)?;
            if item.is_dir() {
                continue;
            }
            if !item.is_file() || item.is_symlink() {
                return Err("unexpected runtime archive entry".into());
            }
            let name = item.name()?.into_owned();
            self.write(&name, &mut item, 0)?;
        }
        Ok(())
    }
    fn tar(&mut self, file: File) -> Result<()> {
        let mut links = Vec::new();
        let mut archive = tar::Archive::new(GzDecoder::new(file));
        for (n, item) in archive.entries()?.enumerate() {
            if n > 50000 {
                return Err("too many files in Java runtime".into());
            }
            let item = item?;
            let ty = item.header().entry_type();
            if ty.is_dir() {
                continue;
            }
            if ty.is_symlink() {
                let name = item.path()?.to_str().ok_or("invalid link name")?.to_owned();
                let target = item.link_name()?.ok_or("missing link target")?.into_owned();
                links.push((name, target));
                continue;
            }
            if !ty.is_file() {
                return Err("unexpected entry type in runtime archive".into());
            }
            let name = item
                .path()?
                .to_str()
                .ok_or("invalid path encoding")?
                .to_owned();
            let mode = item.header().mode()?;
            self.write(&name, item, mode)?;
        }
        // Temurin uses internal aliases such as server/libjsig.so -> ../libjsig.so.
        // Never install a link. Copy a verified regular file from this staging tree.
        let staged = self.dest.canonicalize()?;
        for (name, target) in links {
            if !safe_relative(&name) || target.is_absolute() {
                return Err("invalid runtime link".into());
            }
            let (_, rel) = name.split_once('/').ok_or("invalid runtime link")?;
            if rel.starts_with("man/") {
                continue;
            }
            let alias = self.dest.join(rel);
            let parent = alias.parent().ok_or("invalid path")?;
            // Some legal/* directories contain aliases only. They were skipped
            // during the regular-file pass and must exist to resolve "../".
            fs::create_dir_all(parent)?;
            let resolved = parent
                .join(&target)
                .canonicalize()
                .map_err(|e| format!("cannot resolve {name} -> {}: {e}", target.display()))?;
            if !resolved.starts_with(&staged) || !resolved.is_file() {
                return Err("unresolved runtime link".into());
            }
            let mode = if rel.starts_with("bin/") {
                0o755
            } else {
                0o644
            };
            self.write(&name, File::open(resolved)?, mode)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extracts_internal_aliases_to_regular_files_only() {
        use flate2::{Compression, write::GzEncoder};
        use std::io::{Seek, SeekFrom};
        for target in ["../java.base/LICENSE", "../../../secret", "/etc/passwd"] {
            let root = tempfile::tempdir().unwrap();
            let dest = root.path().join("stage");
            fs::create_dir(&dest).unwrap();
            fs::write(root.path().join("secret"), "outside").unwrap();
            let mut writer = tar::Builder::new(GzEncoder::new(
                tempfile::tempfile().unwrap(),
                Compression::fast(),
            ));
            let mut h = tar::Header::new_gnu();
            h.set_mode(0o644);
            h.set_size(2);
            writer
                .append_data(&mut h, "jdk/legal/java.base/LICENSE", &b"ok"[..])
                .unwrap();
            h.set_size(0);
            h.set_entry_type(tar::EntryType::Symlink);
            writer
                .append_link(&mut h, "jdk/legal/java.xml/LICENSE", target)
                .unwrap();
            let mut file = writer.into_inner().unwrap().finish().unwrap();
            file.seek(SeekFrom::Start(0)).unwrap();
            let mut unpacker = Unpack {
                dest: &dest,
                cancel: &Cancel::default(),
                left: 16,
            };
            let result = unpacker.tar(file);
            let alias = dest.join("legal/java.xml/LICENSE");
            if target.starts_with("../java.") {
                result.unwrap();
                assert!(!alias.is_symlink());
                assert_eq!(fs::read(alias).unwrap(), b"ok");
            } else {
                assert!(result.is_err());
                assert!(!alias.exists());
            }
        }
    }
    #[test]
    fn rejects_bad_paths_and_limits_extraction() {
        let dir = tempfile::tempdir().unwrap();
        let mut unpacker = Unpack {
            dest: dir.path(),
            cancel: &Cancel::default(),
            left: 6,
        };
        assert!(unpacker.write("jdk/../java", &b"x"[..], 0o755).is_err());
        unpacker
            .write("jdk/bin/java", &b"hello"[..], 0o755)
            .unwrap();
        assert_eq!(fs::read(dir.path().join("bin/java")).unwrap(), b"hello");
        assert!(unpacker.write("jdk/lib/a", &b"ab"[..], 0o644).is_err());
    }
}
