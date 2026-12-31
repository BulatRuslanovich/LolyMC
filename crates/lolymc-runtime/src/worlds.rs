//! World saves, screenshots and offline backups for a single instance.
//!
//! The instance lock covers every change, including the complete snapshot copy.
//! Keep mod and world data disjoint: a world is always restored under a new
//! name, while swapping mods keeps a verified, restorable undo snapshot.
mod backup;
mod catalog;
pub(crate) mod tree;

use crate::{
    Result,
    downloads::{is_link, local_path},
    storage::{Entry, instance_dir},
};
pub use backup::Backup;
pub use catalog::{Catalog, Screenshot, Thumbnail, World};
use std::{
    fs::{self, File},
    io::ErrorKind,
    path::{Path, PathBuf},
};

use lolymc_core::launch::safe_relative;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vault {
    root: PathBuf,
    entry: Entry,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackupKind {
    World,
    Mods,
}

impl BackupKind {
    fn folder(self) -> &'static str {
        match self {
            Self::World => "worlds",
            Self::Mods => "mods",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    Duplicate(String),
    BackUp(String),
    SnapshotMods,
    Restore(BackupKind, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    World { folder: String },
    Saved(Backup),
    RestoredMods { undo: Option<Backup> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Inspect,
    Copy,
    Restore,
    Undo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    pub done: u64,
    pub total: u64,
}

/// All filesystem targets are resolved again when the action is performed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Picture {
    WorldIcon(String),
    Screenshot(String),
}

#[derive(Clone, Debug)]
pub enum Location {
    World(String),
    Picture(Picture),
    Backups(BackupKind),
}

fn filename(name: &str) -> bool {
    !name.contains('/') && safe_relative(name)
}

impl Vault {
    pub fn new(root: impl Into<PathBuf>, entry: Entry) -> Self {
        Self {
            root: root.into(),
            entry,
        }
    }

    fn instance(&self) -> Result<PathBuf> {
        if !self.root.is_absolute() {
            return Err(tr!(worlds_missing_full_data_folder_path).into());
        }
        instance_dir(&self.root, &self.entry)
    }

    fn world(&self, name: &str) -> Result<PathBuf> {
        if !filename(name) {
            return Err(tr!(worlds_invalid_world_folder_name).into());
        }
        let world = local_path(&self.instance()?, &format!("saves/{name}"))?;
        if !world.is_dir() {
            return Err(tr!(worlds_world_folder_missing).into());
        }
        Ok(world)
    }
}

const MOD_JOURNAL: &str = ".lolymc-mods-restore";
fn busy_world_message() -> &'static str {
    tr!(worlds_world_open_in_game_leave)
}

/// Hold this handle until the entire copy has finished. Do not copy or reopen
/// session.lock: closing a second descriptor can release a POSIX record lock.
pub fn lock_world(path: &Path) -> Result<Option<File>> {
    let dir = path.symlink_metadata()?;
    if !dir.is_dir() || is_link(&dir) {
        return Err(tr!(worlds_world_must_be_in_a).into());
    }
    let lock = local_path(path, "session.lock")?;
    match lock.symlink_metadata() {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
        Ok(meta) if !meta.is_file() || is_link(&meta) => {
            return Err(tr!(worlds_invalid_session_lock_file).into());
        }
        Ok(_) => {}
    }
    let handle = File::open(lock)?;
    handle.try_lock_shared().map_err(|_| busy_world_message())?;
    // Java FileChannel uses fcntl. On Linux, flock alone does not conflict
    // with an exclusive POSIX lock held by another process.
    #[cfg(target_os = "linux")]
    rustix::fs::fcntl_lock(&handle, rustix::fs::FlockOperation::NonBlockingLockShared)
        .map_err(|_| busy_world_message())?;
    Ok(Some(handle))
}

fn id_ok(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn rename_new(from: &Path, to: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?;
    }
    #[cfg(not(target_os = "linux"))]
    {
        if to.try_exists()? {
            return Err(tr!(worlds_folder_already_exists, to.display()).into());
        }
        fs::rename(from, to)?;
    }
    Ok(())
}

/// Call after acquiring the instance's .lolymc.lock and before touching mods.
/// The only state that needs repair is a crash between the two renames. Never
/// delete either directory on recovery. A finished swap can leave an orphaned
/// staging folder, but the verified undo snapshot is still available.
pub fn recover_locked(instance: &Path) -> Result<()> {
    let journal = local_path(instance, MOD_JOURNAL)?;
    if !journal.try_exists()? {
        return Ok(());
    }
    let invalid = tr!(worlds_corrupt_mod_recovery_journal_check);
    let meta = journal.symlink_metadata()?;
    if !meta.is_file() || meta.len() != 32 {
        return Err(invalid.into());
    }
    let id = fs::read_to_string(&journal)?;
    if !id_ok(&id) {
        return Err(invalid.into());
    }
    let current = local_path(instance, "mods")?;
    if !current.try_exists()? {
        let original = local_path(instance, &format!(".lolymc-swap-{id}/previous"))?;
        if !original.is_dir() {
            return Err(tr!(worlds_mod_recovery_interrupted_original_folder).into());
        }
        rename_new(&original, &current)?;
    }
    if !current.is_dir() {
        return Err(invalid.into());
    }
    fs::remove_file(journal)?;
    Ok(())
}
