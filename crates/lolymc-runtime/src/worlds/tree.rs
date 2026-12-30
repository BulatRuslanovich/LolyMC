//! Only directories and ordinary files participate in a copy. Nothing from a
//! manifest is used as a path inside the copy. Always enumerate the real tree.
use super::{Phase, Progress};
use crate::{
    Result,
    downloads::{is_link, local_path, matches_file},
    launch::Cancel,
};
use lolymc_core::{install::Checksum, launch::safe_relative};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, Metadata},
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant, SystemTime},
};

const MAX_ENTRIES: usize = 250_000;
const MAX_DEPTH: usize = 64;
const MAX_PATH_BYTES: usize = 4096;
const MAX_PATH_SUM: usize = 64 * 1024 * 1024;
const CHANGED: &str = "Файлы изменились во время копирования. Закройте игру и повторите попытку.";

#[derive(Debug, PartialEq)]
struct Stamp {
    bytes: u64,
    modified: Option<SystemTime>,
    directory: bool,
}

impl Stamp {
    fn new(meta: &Metadata) -> Result<Self> {
        if is_link(meta) || !(meta.is_dir() || meta.is_file()) {
            return Err("Ссылки и специальные файлы нельзя включать в копию.".into());
        }
        Ok(Self {
            bytes: if meta.is_dir() { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            directory: meta.is_dir(),
        })
    }
}

#[derive(Default, Debug, PartialEq)]
pub struct Inventory {
    paths: Vec<(String, Stamp)>,
    session: Option<Stamp>,
    pub bytes: u64,
    pub files: u64,
    path_bytes: usize,
}

impl Inventory {
    pub fn has_session(&self)->bool{self.session.is_some()}

    pub fn scan(dir: &Path, world: bool, cancel: &Cancel) -> Result<Self> {
        cancel.check()?;
        let root = Stamp::new(&dir.symlink_metadata()?)?;
        if !root.directory {
            return Err("Не найдена папка с данными.".into());
        }
        let mut info = Self::default();
        info.visit(dir, "", world, cancel)?;
        info.paths.sort_unstable_by(|a,b| a.0.cmp(&b.0));
        if world && !info.paths.iter().any(|(path, meta)| {
            !meta.directory && matches!(path.as_str(), "level.dat" | "level.dat_old")
        }) {
            return Err("В папке мира нет level.dat или level.dat_old.".into());
        }
        Ok(info)
    }

    fn visit(&mut self, dir: &Path, prefix: &str, world: bool, cancel: &Cancel) -> Result<()> {
        if prefix.matches('/').count() > MAX_DEPTH {
            return Err("Превышена глубина вложенности папок.".into());
        }
        let mut names = HashSet::new();
        for entry in fs::read_dir(dir)? {
            cancel.check()?;
            let entry = entry?;
            let file = entry.file_name().into_string().map_err(|_|"Имя файла не в UTF-8.")?;
            if !safe_relative(&file) || !names.insert(file.to_lowercase()) {
                return Err(format!("Непереносимое или повторяющееся имя файла «{file}».").into());
            }
            let name = format!("{prefix}{file}");
            let path = entry.path();
            let stamp = Stamp::new(&path.symlink_metadata()?)?;
            // A session lock belongs to a running game, never to its backup.
            if world && name == "session.lock" {
                if stamp.directory { return Err("Некорректный session.lock.".into()); }
                self.session = Some(stamp);
                continue;
            }
            self.path_bytes += name.len();
            if name.len() > MAX_PATH_BYTES || self.path_bytes > MAX_PATH_SUM || self.paths.len() >= MAX_ENTRIES {
                return Err("Слишком много файлов или слишком длинные пути для одной копии.".into());
            }
            let subdir = stamp.directory;
            self.bytes = self.bytes.checked_add(stamp.bytes).ok_or("Размер копии слишком велик.")?;
            self.files += u64::from(!subdir);
            self.paths.push((name, stamp));
            if subdir {
                self.visit(&path, &format!("{prefix}{file}/"), world, cancel)?;
            }
        }
        Ok(())
    }

    pub fn copy(
        &self, source: &Path, target: &Path, world: bool, phase: Phase,
        cancel: &Cancel, progress: &mut impl FnMut(Progress),
    ) -> Result<String> {
        cancel.check()?;
        let parent = target.parent().ok_or("Нет папки назначения.")?;
        if fs2::available_space(parent)? < self.bytes {
            return Err("Недостаточно места для копии. Освободите место и повторите попытку.".into());
        }
        fs::create_dir(target)?;
        let mut copied = 0;
        let mut last = Instant::now();
        let mut buf = vec![0_u8; 128 * 1024];
        let mut digest = Sha256::new();
        digest.update(b"LolyMC tree v1\0");
        progress(Progress{phase,done:0,total:self.bytes});
        for (name, stamp) in &self.paths {
            cancel.check()?;
            let src = local_path(source, name)?;
            let dst = local_path(target, name)?;
            // Length-prefixed names and content digests make the tree digest
            // unambiguous. Empty directories are part of the backup too.
            digest.update((name.len() as u64).to_be_bytes());
            digest.update(name.as_bytes());
            digest.update([u8::from(stamp.directory)]);
            if stamp.directory {
                fs::create_dir(dst)?;
                continue;
            }
            let mut input = File::open(src)?;
            if &Stamp::new(&input.metadata()?)? != stamp {
                return Err(CHANGED.into());
            }
            let mut file_hash = Sha256::new();
            let mut dest = File::create_new(&dst)?;
            let mut left = stamp.bytes;
            while left != 0 {
                cancel.check()?;
                let count = left.min(buf.len() as u64) as usize;
                input.read_exact(&mut buf[..count])?;
                file_hash.update(&buf[..count]);
                dest.write_all(&buf[..count])?;
                left -= count as u64;
                copied += count as u64;
                if last.elapsed() >= Duration::from_millis(100) {
                    progress(Progress{phase,done:copied,total:self.bytes});
                    last = Instant::now();
                }
            }
            if input.read(&mut buf[..1])? != 0 || &Stamp::new(&input.metadata()?)? != stamp {
                return Err(CHANGED.into());
            }
            if let Some(modified)=stamp.modified { dest.set_modified(modified)?; }
            dest.sync_all()?;
            drop(dest);
            let sum=file_hash.finalize();
            let checksum=Checksum::Sha256(format!("{sum:x}"));
            if !matches_file(&dst,&checksum,Some(stamp.bytes),cancel)? {
                return Err(format!("Не удалось проверить копию файла «{name}».").into());
            }
            digest.update(stamp.bytes.to_be_bytes());
            digest.update(sum);
        }
        // Catch files added/removed mid-copy and any writes after a file was read.
        if self != &Self::scan(source, world, cancel)? {
            return Err(CHANGED.into());
        }
        progress(Progress{phase,done:copied,total:self.bytes});
        cancel.check()?;
        Ok(format!("{:x}",digest.finalize()))
    }
}
