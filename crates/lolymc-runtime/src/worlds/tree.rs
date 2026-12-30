//! Only directories and ordinary files participate in a copy. Nothing from a
//! manifest is used as a path inside the copy. Always enumerate the real tree.
use super::{Phase, Progress, lock_world};
use crate::{
    Result,
    downloads::{is_link, local_path, matches_file},
    launch::Cancel,
};
use lolymc_core::{install::Checksum, launch::safe_relative, transfer::Mode};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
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
    #[cfg(unix)]
    identity: (u64, u64),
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
            #[cfg(unix)]
            identity: {
                use std::os::unix::fs::MetadataExt;
                (meta.dev(), meta.ino())
            },
        })
    }
}

#[derive(Default, Debug, PartialEq)]
pub struct Inventory {
    paths: Vec<(String, Stamp)>,
    world: bool,
    mode: Option<Mode>,
    session: Option<Stamp>,
    sessions: BTreeMap<String, Stamp>,
    excluded: BTreeSet<String>,
    pub skipped: usize,
    pub bytes: u64,
    pub files: u64,
    path_bytes: usize,
}

impl Inventory {
    pub fn latest_write(&self) -> Option<SystemTime> {
        self.paths
            .iter()
            .filter(|(_, stamp)| !stamp.directory)
            .filter_map(|(_, stamp)| stamp.modified)
            .max()
    }

    /// The lock may have appeared or changed between opening it and the
    /// directory walk. Keep the handle alive until the verified copy is done.
    pub fn for_copy(source: &Path, world: bool, cancel: &Cancel) -> Result<(Self, Option<File>)> {
        let session = if world { lock_world(source)? } else { None };
        let inventory = Self::scan(source, world, cancel)?;
        if let Some(lock) = &session {
            if inventory.session.as_ref() != Some(&Stamp::new(&lock.metadata()?)?) {
                return Err(CHANGED.into());
            }
        } else if inventory.has_session() {
            return Err(CHANGED.into());
        }
        Ok((inventory, session))
    }

    pub fn has_session(&self) -> bool {
        self.session.is_some()
    }

    pub fn scan(dir: &Path, world: bool, cancel: &Cancel) -> Result<Self> {
        Self::inspect(dir, world, None, cancel)
    }

    pub fn game(dir: &Path, mode: Mode, cancel: &Cancel) -> Result<Self> {
        Self::inspect(dir, false, Some(mode), cancel)
    }

    pub fn files(&self) -> impl Iterator<Item = (&str, u64)> {
        self.paths
            .iter()
            .filter(|(_, stamp)| !stamp.directory)
            .map(|(name, stamp)| (name.as_str(), stamp.bytes))
    }

    /// Keep potentially sensitive foreign settings out of both the staging
    /// directory and the preview. Reapply the same decisions to the final scan.
    pub(crate) fn exclude(&mut self, files: BTreeSet<String>) {
        if files.is_empty() {
            return;
        }
        self.paths.retain(|(name, stamp)| {
            if stamp.directory || !files.contains(name) {
                return true;
            }
            self.files -= 1;
            self.bytes -= stamp.bytes;
            self.skipped += 1;
            false
        });
        self.excluded.extend(files);
    }

    /// Keep all existing Java session locks until every file is verified.
    /// A newly created session.lock invalidates the final inventory as well.
    pub(crate) fn lock_sessions(&self, source: &Path, cancel: &Cancel) -> Result<Vec<File>> {
        let mut guards = Vec::new();
        if self.mode.is_some() {
            for (name, stamp) in &self.paths {
                if stamp.directory && name.starts_with("saves/") && name.matches('/').count() == 1 {
                    cancel.check()?;
                    let handle = lock_world(&local_path(source, name)?)?;
                    let expected = self.sessions.get(name);
                    if let Some(file) = handle {
                        if expected != Some(&Stamp::new(&file.metadata()?)?) {
                            return Err(CHANGED.into());
                        }
                        guards.push(file);
                    } else if expected.is_some() {
                        return Err(CHANGED.into());
                    }
                }
            }
        }
        Ok(guards)
    }

    fn inspect(dir: &Path, world: bool, mode: Option<Mode>, cancel: &Cancel) -> Result<Self> {
        cancel.check()?;
        let root = Stamp::new(&dir.symlink_metadata()?)?;
        if !root.directory {
            return Err("Не найдена папка с данными.".into());
        }
        let mut info = Self {
            world,
            mode,
            ..Self::default()
        };
        info.visit(dir, "", cancel)?;
        info.paths.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        if world
            && !info.paths.iter().any(|(path, meta)| {
                !meta.directory && matches!(path.as_str(), "level.dat" | "level.dat_old")
            })
        {
            return Err("В папке мира нет level.dat или level.dat_old.".into());
        }
        Ok(info)
    }

    fn visit(&mut self, dir: &Path, prefix: &str, cancel: &Cancel) -> Result<()> {
        if prefix.matches('/').count() > MAX_DEPTH {
            return Err("Превышена глубина вложенности папок.".into());
        }
        let mut names = HashSet::new();
        for entry in fs::read_dir(dir)? {
            cancel.check()?;
            let entry = entry?;
            let file = entry
                .file_name()
                .into_string()
                .map_err(|_| "Имя файла не в UTF-8.")?;
            if !safe_relative(&file) || !names.insert(file.to_lowercase()) {
                return Err(format!("Непереносимое или повторяющееся имя файла «{file}».").into());
            }
            let name = format!("{prefix}{file}");
            let path = entry.path();
            let stamp = Stamp::new(&path.symlink_metadata()?)?;
            // A session lock belongs to a running game, never to its backup.
            if self.mode.is_some() {
                if file == "session.lock"
                    && prefix.starts_with("saves/")
                    && prefix.matches('/').count() == 2
                {
                    if stamp.directory {
                        return Err("Некорректный session.lock.".into());
                    }
                    self.sessions
                        .insert(prefix.trim_end_matches('/').to_owned(), stamp);
                    continue;
                }
                if self
                    .mode
                    .is_some_and(|mode| !mode.include(&name, stamp.directory))
                {
                    self.skipped += 1;
                    if self.skipped > MAX_ENTRIES {
                        return Err("Слишком много объектов в папке сборки.".into());
                    }
                    continue;
                }
            }
            if self.world && name == "session.lock" {
                if stamp.directory {
                    return Err("Некорректный session.lock.".into());
                }
                self.session = Some(stamp);
                continue;
            }
            self.path_bytes += name.len();
            if name.len() > MAX_PATH_BYTES
                || self.path_bytes > MAX_PATH_SUM
                || self.paths.len() >= MAX_ENTRIES
            {
                return Err(
                    "Слишком много файлов или слишком длинные пути для одной копии.".into(),
                );
            }
            let subdir = stamp.directory;
            self.bytes = self
                .bytes
                .checked_add(stamp.bytes)
                .ok_or("Размер копии слишком велик.")?;
            self.files += u64::from(!subdir);
            self.paths.push((name, stamp));
            if subdir {
                self.visit(&path, &format!("{prefix}{file}/"), cancel)?;
            }
        }
        Ok(())
    }

    pub fn copy(
        &self,
        source: &Path,
        target: &Path,
        phase: Phase,
        cancel: &Cancel,
        progress: &mut impl FnMut(Progress),
    ) -> Result<String> {
        cancel.check()?;
        let parent = target.parent().ok_or("Нет папки назначения.")?;
        if fs2::available_space(parent)? < self.bytes {
            return Err(
                "Недостаточно места для копии. Освободите место и повторите попытку.".into(),
            );
        }
        let _sessions = self.lock_sessions(source, cancel)?;
        fs::create_dir(target)?;
        let mut copied = 0;
        let mut last = Instant::now();
        let mut buf = vec![0_u8; 128 * 1024];
        let mut digest = Sha256::new();
        digest.update(b"LolyMC tree v1\0");
        progress(Progress {
            phase,
            done: 0,
            total: self.bytes,
        });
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
                    progress(Progress {
                        phase,
                        done: copied,
                        total: self.bytes,
                    });
                    last = Instant::now();
                }
            }
            if input.read(&mut buf[..1])? != 0 || &Stamp::new(&input.metadata()?)? != stamp {
                return Err(CHANGED.into());
            }
            if let Some(modified) = stamp.modified {
                dest.set_modified(modified)?;
            }
            dest.sync_all()?;
            drop(dest);
            let sum = file_hash.finalize();
            let checksum = Checksum::Sha256(format!("{sum:x}"));
            if !matches_file(&dst, &checksum, Some(stamp.bytes), cancel)? {
                return Err(format!("Не удалось проверить копию файла «{name}».").into());
            }
            digest.update(stamp.bytes.to_be_bytes());
            digest.update(sum);
        }
        progress(Progress {
            phase,
            done: copied,
            total: self.bytes,
        });
        // Catch files added/removed mid-copy and any writes after a file was read.
        let mut current = Self::inspect(source, self.world, self.mode, cancel)?;
        current.exclude(self.excluded.clone());
        if self != &current {
            return Err(CHANGED.into());
        }
        cancel.check()?;
        Ok(format!("{:x}", digest.finalize()))
    }
}
