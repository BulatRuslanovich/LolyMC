//! The library file is the commit point. Never infer success from a partially
//! populated destination, and never delete a tree during startup recovery.
use super::{Folders, Operation, Prepared, Preview, Snapshot, Ticket, paths, trash};
use crate::{
    Result,
    downloads::local_path,
    launch::Cancel,
    storage::{Library, Store, exclusive},
    worlds::rename_new,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

const JOURNAL: &str = ".lolymc-relocate.json";
const AMBIGUOUS: &str =
    "Не удалось безопасно определить состояние сборки после прерывания. Обе копии сохранены.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transaction {
    ticket: Ticket,
    op: Operation,
}

struct Layout {
    source: Folders,
    target: Folders,
    // Move only. Old and new data each have a private staging area on
    // their own volume, so all publication steps are no-replace renames.
    copies: Option<(Folders, Folders)>,
}

impl Transaction {
    // The configuration lock serializes changes in this launcher. Another
    // portable launcher can share either data root, so lock both roots too.
    fn lock_roots(&self) -> Result<Vec<fs::File>> {
        let mut guards = vec![exclusive(&local_path(
            &self.ticket.root,
            ".lolymc-relocate.lock",
        )?)?];
        if let Operation::Move(root) = &self.op {
            guards.push(exclusive(&local_path(root, ".lolymc-relocate.lock")?)?);
        }
        Ok(guards)
    }

    fn layout(&self) -> Result<Layout> {
        let ticket = &self.ticket;
        let active = Folders::active(&ticket.root, &ticket.entry.id)?;
        if let Operation::Move(root) = &self.op {
            paths::check_destination(&ticket.root, root)?;
            let target = Folders::active(root, &ticket.entry.id)?;
            let old = Folders::private(&ticket.old_copy()?)?;
            let stage = Folders::private(&local_path(root, &ticket.stage_name())?)?;
            Ok(Layout {
                source: active,
                target,
                copies: Some((old, stage)),
            })
        } else {
            let bin = Folders::private(&ticket.bin()?)?;
            let (source, target) = if self.op == Operation::Trash {
                (active, bin)
            } else {
                (bin, active)
            };
            Ok(Layout {
                source,
                target,
                copies: None,
            })
        }
    }

    fn committed(&self, data: &Library) -> Result<bool> {
        let wanted = &self.ticket.entry;
        let entry = data
            .instances
            .iter()
            .find(|it| it.id.to_lowercase() == wanted.id.to_lowercase());
        let Some(entry) = entry else {
            return match self.op {
                Operation::Trash => Ok(true),
                Operation::Restore => Ok(false),
                Operation::Move(_) => Err(AMBIGUOUS.into()),
            };
        };
        let mut original = entry.clone();
        original.root.clone_from(&wanted.root);
        if &original != wanted {
            return Err(AMBIGUOUS.into());
        }
        let root = PathBuf::from(entry.settings(&data.defaults()).root);
        if root == self.ticket.root {
            Ok(self.op == Operation::Restore)
        } else if self.op == Operation::Move(root) {
            Ok(true)
        } else {
            Err(AMBIGUOUS.into())
        }
    }

    fn marker(&self, dir: &Path) -> Result<PathBuf> {
        local_path(dir, &format!(".lolymc-publish-{}", self.ticket.token))
    }

    fn start(&self, layout: &Layout, config: &Path, default_root: &Path) -> Result<()> {
        let ticket = &self.ticket;
        layout.target.require_free()?;
        if self.op == Operation::Restore {
            ticket.check(config, default_root)?;
        } else if self.op == Operation::Trash {
            let index = ticket.index(config)?;
            if index.try_exists()? {
                return Err(AMBIGUOUS.into());
            }
            fs::create_dir_all(index.parent().unwrap())?;
            fs::create_dir_all(local_path(&ticket.root, ".lolymc-trash")?)?;
            fs::create_dir(ticket.bin()?)?;
        }
        if let Some((_, stage)) = &layout.copies {
            for path in stage.paths(ticket.backups) {
                fs::File::create_new(self.marker(path)?)?.sync_all()?;
            }
            fs::create_dir(ticket.old_copy()?)?;
        }
        let mut op = self.op.clone();
        if let Operation::Move(root) = &mut op
            && root == default_root
        {
            root.clear();
        }
        let record = Transaction {
            ticket: ticket.stored(default_root),
            op,
        };
        trash::write(&local_path(config, JOURNAL)?, &record)
    }

    fn apply(&self, layout: &Layout, config: &Path, default_root: &Path) -> Result<()> {
        let ticket = &self.ticket;
        if self.op == Operation::Trash {
            trash::write(&ticket.index(config)?, &ticket.stored(default_root))?;
        }
        if let Some((old, stage)) = &layout.copies {
            layout.source.transfer(old, ticket.backups)?;
            stage.transfer(&layout.target, ticket.backups)
        } else {
            layout.source.transfer(&layout.target, ticket.backups)
        }
    }

    fn rollback(&self, layout: &Layout) -> Result<()> {
        let backups = self.ticket.backups;
        let hidden = layout
            .copies
            .as_ref()
            .map_or(&layout.target, |(old, _)| old);
        for (src, dst) in layout.source.paths(backups).zip(hidden.paths(backups)) {
            if !src.try_exists()? {
                if !dst.is_dir() {
                    return Err(AMBIGUOUS.into());
                }
                rename_new(dst, src)?;
            } else if !src.is_dir() || dst.try_exists()? {
                return Err(AMBIGUOUS.into());
            }
        }
        if let Some((_, stage)) = &layout.copies {
            for (dst, tmp) in layout.target.paths(backups).zip(stage.paths(backups)) {
                if self.marker(dst)?.try_exists()? {
                    rename_new(dst, tmp)?;
                }
            }
        }
        Ok(())
    }

    fn settle(
        &self,
        layout: &Layout,
        config: &Path,
        default_root: &Path,
        committed: bool,
    ) -> Result<()> {
        if !committed {
            self.rollback(layout)?;
        }
        let live = if committed {
            &layout.target
        } else {
            &layout.source
        };
        for path in live.paths(self.ticket.backups) {
            if !path.is_dir() {
                return Err(AMBIGUOUS.into());
            }
            if committed && layout.copies.is_some() {
                let marker = self.marker(path)?;
                if marker.try_exists()? {
                    fs::remove_file(marker)?;
                }
            }
        }
        if layout.copies.is_none() {
            if (self.op == Operation::Trash) == committed {
                self.ticket.check(config, default_root)?;
            } else {
                let index = self.ticket.index(config)?;
                if index.try_exists()? {
                    self.ticket.check(config, default_root)?;
                    fs::remove_file(index)?;
                }
                let _ = fs::remove_dir(self.ticket.bin()?);
            }
        } else if !committed {
            let _ = fs::remove_dir(self.ticket.old_copy()?);
        }
        fs::remove_file(local_path(config, JOURNAL)?)?;
        Ok(())
    }
}

/// Call after opening the settings store, before discovering any instances.
/// A conflict or disconnected disk keeps the journal for a later retry.
pub fn recover(store: &Store, data: &Library) -> Result<()> {
    let config = store.config_dir();
    let path = local_path(config, JOURNAL)?;
    if !path.try_exists()? {
        return Ok(());
    }
    if !config.join("lolymc.toml").is_file() {
        return Err(AMBIGUOUS.into());
    }
    let default_root = PathBuf::from(store.initial()?.root);
    let mut tx: Transaction = trash::read(&path)?;
    tx.ticket.resolve(&default_root)?;
    if let Operation::Move(root) = &mut tx.op
        && root.as_os_str().is_empty()
    {
        root.clone_from(&default_root);
    }
    let layout = tx.layout()?;
    let _roots = tx.lock_roots()?;
    let committed = tx.committed(data)?;
    let owner = if committed {
        &layout.target
    } else if layout.source.game.try_exists()? {
        &layout.source
    } else {
        layout
            .copies
            .as_ref()
            .map_or(&layout.target, |(old, _)| old)
    };
    let _guard = owner.lock()?;
    let _new_guard =
        if !committed && layout.copies.is_some() && tx.marker(&layout.target.game)?.try_exists()? {
            Some(layout.target.lock()?)
        } else {
            None
        };
    #[cfg(windows)]
    drop((_guard, _new_guard));
    tx.settle(&layout, config, &default_root, committed)
}

pub(super) fn publish(
    mut job: Prepared,
    store: &Store,
    data: &mut Library,
    next: Library,
) -> Result<Completion> {
    let config = store.config_dir();
    let default_root = PathBuf::from(store.initial()?.root);
    let tx = Transaction {
        ticket: job.ticket,
        op: job.op,
    };
    let layout = tx.layout()?;
    let _roots = tx.lock_roots()?;
    job.preview.snapshot.verify(&layout.source, &job.cancel)?;
    if let Some((_, stage)) = &layout.copies {
        job.verified
            .as_ref()
            .ok_or(AMBIGUOUS)?
            .verify(stage, &job.cancel)?;
    }
    let settings = config.canonicalize()?;
    for dir in layout.source.paths(tx.ticket.backups) {
        if settings.starts_with(dir.canonicalize()?) {
            return Err("Папка настроек находится внутри сборки.".into());
        }
    }
    if local_path(config, JOURNAL)?.try_exists()? {
        return Err("Сначала перезапустите LolyMC для завершения предыдущей операции.".into());
    }
    // Never rewrite the previous entry merely to start a transaction.
    let settings = local_path(config, "lolymc.toml")?;
    if !settings.try_exists()? {
        store.save(data)?;
    }
    let previous = fs::read_to_string(&settings)?;
    let mut saved: Library = toml::from_str(&previous)?;
    saved.migrate(&default_root)?;
    // The compact layout may be forced by a command-line switch.
    saved.compact = data.compact;
    if tx.committed(&saved)? || saved != *data {
        return Err(super::STALE.into());
    }
    job.cancel.check()?;
    tx.start(&layout, config, &default_root)?;
    // Windows refuses to rename a directory while any child handle is
    // open, including our own locks. Keep the root locks across publication.
    #[cfg(windows)]
    drop((job._source, job._sessions, job._target));
    let result = tx.apply(&layout, config, &default_root).and_then(|_| {
        if fs::read_to_string(&settings)? != previous {
            return Err(super::STALE.into());
        }
        store.save(&next)
    });
    if let Err(err) = result {
        if let Err(rollback) = tx.settle(&layout, config, &default_root, false) {
            if let Some(temp) = job.stage.take() {
                let _ = temp.keep();
            }
            return Err(format!(
                "{err}. Не удалось завершить откат — {rollback}. Перезапустите LolyMC."
            )
            .into());
        }
        return Err(err);
    }
    *data = next;
    // From here on the library points to the new, complete copy. Errors in
    // housekeeping must not be reported as a failed or rolled-back move.
    let warning = tx
        .settle(&layout, config, &default_root, true)
        .err()
        .map(|err| {
            format!("Данные сохранены. Для завершения операции перезапустите LolyMC. {err}")
        });
    let cleanup = job.verified.map(|snapshot| Cleanup {
        ticket: tx.ticket,
        preview: job.preview,
        snapshot,
        target: layout.target,
    });
    Ok(Completion { cleanup, warning })
}

/// Run on the worker after a successful commit. A crash, a newly opened
/// directory or a changed source leaves the previous copy intact for inspection.
#[derive(Debug)]
pub struct Completion {
    cleanup: Option<Cleanup>,
    warning: Option<String>,
}

#[derive(Debug)]
struct Cleanup {
    ticket: Ticket,
    preview: Arc<Preview>,
    snapshot: Snapshot,
    target: Folders,
}

impl Completion {
    pub fn finish(self) -> Result<()> {
        if let Some(warning) = self.warning {
            return Err(warning.into());
        }
        let Some(Cleanup {
            ticket,
            preview,
            snapshot,
            target,
        }) = self.cleanup
        else {
            return Ok(());
        };
        let old = ticket.old_copy()?;
        let clean = || -> Result<()> {
            let dirs = Folders::private(&old)?;
            let _target_lock = target.lock()?;
            let _lock = dirs.lock()?;
            let cancel = Cancel::default();
            let _sessions = preview.snapshot.game.lock_sessions(&dirs.game, &cancel)?;
            preview.snapshot.verify(&dirs, &cancel)?;
            // A missing or changed destination means this may be the last
            // complete copy. Keep it even after a successful library save.
            snapshot.verify(&target, &cancel)?;
            #[cfg(windows)]
            drop((_lock, _sessions));
            for path in dirs.paths(ticket.backups) {
                fs::remove_dir_all(path)?;
            }
            fs::remove_dir(&old)?;
            Ok(())
        };
        clean().map_err(|err| {
            format!(
                "Перенос завершён. Проверьте прежнюю копию в {} — {err}",
                old.display()
            )
            .into()
        })
    }
}

#[cfg(test)]
#[path = "recovery.rs"]
mod tests;
