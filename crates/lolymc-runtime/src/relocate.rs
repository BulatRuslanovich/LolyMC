//! Moving a local instance, including its world and mod backups.
//!
//! The worker prepares and verifies a copy while holding the source lock.
//! Only the short journalled publish step touches the active library.
mod journal;
mod paths;
mod trash;

pub use journal::{Completion, recover};
pub use trash::{Catalog, Ticket};

use crate::{
    Result, content,
    downloads::local_path,
    launch::Cancel,
    storage::{self, Entry, Library, Store},
    worlds::{self, Phase, Progress, tree::Inventory},
};
use lolymc_core::transfer::Mode;
use paths::Folders;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};

fn stale_message() -> &'static str {
    tr!(relocate_instance_contents_or_settings_changed)
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Operation {
    Move(PathBuf),
    Trash,
    Restore,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Save {
    pub name: String,
    pub bytes: u64,
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    game: Inventory,
    copies: Option<Inventory>,
}

impl Snapshot {
    fn scan(dirs: &Folders, cancel: &Cancel) -> Result<Self> {
        let game = Inventory::game(&dirs.game, Mode::Relocate, cancel)?;
        let copies = dirs
            .copies
            .try_exists()?
            .then(|| Inventory::scan(&dirs.copies, false, cancel))
            .transpose()?;
        game.bytes
            .checked_add(copies.as_ref().map_or(0, |v| v.bytes))
            .ok_or(tr!(relocate_too_much_data))?;
        Ok(Self { game, copies })
    }

    fn saves(&self, dirs: &Folders, cancel: &Cancel) -> Result<Vec<Save>> {
        let mut sizes = BTreeMap::new();
        let saves = local_path(&dirs.game, "saves")?;
        if saves.try_exists()? {
            for item in fs::read_dir(saves)? {
                cancel.check()?;
                let item = item?;
                if item.file_type()?.is_dir() {
                    sizes.insert(
                        item.file_name()
                            .into_string()
                            .map_err(|_| stale_message())?,
                        0,
                    );
                }
            }
        }
        for (file, bytes) in self.game.files() {
            if let Some((name, _)) = file.strip_prefix("saves/").and_then(|v| v.split_once('/')) {
                *sizes.get_mut(name).ok_or(stale_message())? += bytes;
            }
        }
        Ok(sizes
            .into_iter()
            .map(|(name, bytes)| Save { name, bytes })
            .collect())
    }

    fn verify(&self, dirs: &Folders, cancel: &Cancel) -> Result<()> {
        if *self != Self::scan(dirs, cancel)? {
            return Err(stale_message().into());
        }
        cancel.check()
    }
}

/// A preview binds confirmation to the exact instance, directory and inventory.
#[derive(Debug)]
pub struct Preview {
    entry: Entry,
    root: PathBuf,
    ticket: Option<Ticket>,
    snapshot: Snapshot,
    saves: Vec<Save>,
}

impl Preview {
    pub fn active(data: &Library, entry: &Entry, cancel: &Cancel) -> Result<Self> {
        if !data.instances.contains(entry) {
            return Err(stale_message().into());
        }
        let root = PathBuf::from(entry.settings(&data.defaults()).root);
        Self::inspect(entry.clone(), root, None, cancel)
    }

    pub fn discarded(ticket: &Ticket, cancel: &Cancel) -> Result<Self> {
        Self::inspect(
            ticket.entry.clone(),
            ticket.root.clone(),
            Some(ticket.clone()),
            cancel,
        )
    }

    fn inspect(
        entry: Entry,
        root: PathBuf,
        ticket: Option<Ticket>,
        cancel: &Cancel,
    ) -> Result<Self> {
        cancel.check()?;
        entry.validate()?;
        let dirs = Folders::source(&root, &entry.id, ticket.as_ref())?;
        let _guard = dirs.lock()?;
        if ticket.is_none() {
            worlds::recover_locked(&dirs.game)?;
            content::recover_locked(&dirs.game)?;
        }
        let snapshot = Snapshot::scan(&dirs, cancel)?;
        if let Some(item) = &ticket
            && item.backups != snapshot.copies.is_some()
        {
            return Err(tr!(relocate_incomplete_trash_entry_check_the).into());
        }
        let _sessions = snapshot.game.lock_sessions(&dirs.game, cancel)?;
        let saves = snapshot.saves(&dirs, cancel)?;
        Ok(Self {
            entry,
            root,
            ticket,
            snapshot,
            saves,
        })
    }

    pub fn entry(&self) -> &Entry {
        &self.entry
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn discarded_at(&self) -> Option<u64> {
        self.ticket.as_ref().map(|ticket| ticket.time)
    }
    pub fn directory(&self) -> PathBuf {
        if let Some(ticket) = &self.ticket {
            ticket.directory()
        } else {
            self.root.join("instances").join(&self.entry.id)
        }
    }
    pub fn saves(&self) -> &[Save] {
        &self.saves
    }
    pub fn backup_bytes(&self) -> u64 {
        self.snapshot.copies.as_ref().map_or(0, |v| v.bytes)
    }
    pub fn bytes(&self) -> u64 {
        self.snapshot.game.bytes + self.backup_bytes()
    }

    /// The temporary copy lives on the destination volume. It is never a
    /// discoverable instance until the application commits the result.
    pub fn prepare(
        self: &Arc<Self>,
        op: Operation,
        cancel: &Cancel,
        mut progress: impl FnMut(Progress),
    ) -> Result<Prepared> {
        cancel.check()?;
        if matches!(op, Operation::Restore) != self.ticket.is_some() {
            return Err(stale_message().into());
        }
        let source = Folders::source(&self.root, &self.entry.id, self.ticket.as_ref())?;
        let lock = source.lock()?;
        self.snapshot.verify(&source, cancel)?;
        let ticket = self.ticket.clone().unwrap_or_else(|| Ticket::new(self));
        let mut stage = None;
        let mut target_lock = None;
        let mut verified = None;
        if let Operation::Move(root) = &op {
            paths::check_destination(&self.root, root)?;
            Folders::active(root, &self.entry.id)?.require_free()?;
            storage::ensure_root(root)?;
            if fs2::available_space(root)? < self.bytes() {
                return Err(tr!(relocate_insufficient_space_on_the_selected).into());
            }
            let temp = tempfile::Builder::new()
                .prefix(&ticket.stage_name())
                .rand_bytes(0)
                .tempdir_in(root)?;
            let dirs = Folders::private(temp.path())?;
            let total = self.bytes();
            self.snapshot
                .game
                .copy(&source.game, &dirs.game, Phase::Copy, cancel, &mut |p| {
                    progress(Progress { total, ..p });
                })?;
            if let Some(backups) = &self.snapshot.copies {
                backups.copy(
                    &source.copies,
                    &dirs.copies,
                    Phase::Copy,
                    cancel,
                    &mut |p| {
                        progress(Progress {
                            total,
                            done: self.snapshot.game.bytes + p.done,
                            ..p
                        });
                    },
                )?;
            }
            target_lock = Some(dirs.lock()?);
            verified = Some(Snapshot::scan(&dirs, cancel)?);
            stage = Some(temp);
        } else if op == Operation::Restore {
            Folders::active(&self.root, &self.entry.id)?.require_free()?;
        }
        // Inventory::copy owns session handles during verification. Reacquire
        // them only afterwards, before comparing the complete source again.
        let sessions = self.snapshot.game.lock_sessions(&source.game, cancel)?;
        // The worker verifies both inventories again immediately before
        // publication, after the UI has checked for changed settings.
        cancel.check()?;
        Ok(Prepared {
            preview: Arc::clone(self),
            ticket,
            op,
            _source: lock,
            _sessions: sessions,
            _target: target_lock,
            verified,
            stage,
            cancel: cancel.clone(),
        })
    }
}

/// Dropping an uncommitted operation releases its locks and temporary copy.
#[derive(Debug)]
pub struct Prepared {
    preview: Arc<Preview>,
    ticket: Ticket,
    op: Operation,
    _source: File,
    _sessions: Vec<File>,
    _target: Option<File>,
    verified: Option<Snapshot>,
    stage: Option<tempfile::TempDir>,
    cancel: Cancel,
}

impl Prepared {
    fn next_library(&self, data: &Library) -> Result<Library> {
        let mut next = data.clone();
        let mut entry = self.preview.entry.clone();
        let pos = data
            .instances
            .iter()
            .position(|v| v.id.to_lowercase() == entry.id.to_lowercase());
        if self.op == Operation::Restore {
            if pos.is_some() {
                return Err(tr!(relocate_an_instance_with_this_id).into());
            }
            if entry.root.trim().is_empty() && Path::new(&data.root) != self.preview.root {
                entry.root = storage::path_string(&self.preview.root)?;
            }
            if !entry.overrides.profile.is_empty()
                && !next.profiles.contains(&entry.overrides.profile)
            {
                next.profiles.push(entry.overrides.profile.clone());
            }
            next.selected = Some(entry.id.clone());
            next.instances.push(entry);
        } else {
            let i = pos.ok_or(stale_message())?;
            if data.instances[i] != entry
                || Path::new(&entry.settings(&data.defaults()).root) != self.preview.root
            {
                return Err(stale_message().into());
            }
            if let Operation::Move(root) = &self.op {
                next.instances[i].root = if Path::new(&data.root) == root {
                    String::new()
                } else {
                    storage::path_string(root)?
                };
            } else {
                next.instances.remove(i);
                if data.selected.as_ref() == Some(&entry.id) {
                    next.selected = next
                        .instances
                        .get(i)
                        .or_else(|| next.instances.last())
                        .map(|v| v.id.clone());
                }
            }
        }
        next.validate()?;
        Ok(next)
    }

    pub fn commit(self, store: &Store, data: &mut Library) -> Result<Completion> {
        self.cancel.check()?;
        let next = self.next_library(data)?;
        journal::publish(self, store, data, next)
    }
}
