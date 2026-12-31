use super::{
    BackupKind, MOD_JOURNAL, Operation, Outcome, Phase, Progress, Vault, filename, id_ok,
    recover_locked, rename_new, tree::Inventory,
};
use crate::{
    Result,
    downloads::{is_link, local_path},
    launch::Cancel,
    storage::{atomic_write, exclusive, new_id},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MANIFEST: &str = "backup.json";
const MANIFEST_LIMIT: u64 = 32 * 1024;
fn invalid_message() -> &'static str {
    tr!(backup_corrupt_backup_or_backup_from)
}
fn damaged_message() -> &'static str {
    tr!(backup_backup_contents_or_checksum_changed)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Backup {
    pub id: String,
    pub kind: BackupKind,
    pub folder: String,
    pub version: String,
    pub loader: Option<String>,
    pub created: u64,
    pub bytes: u64,
    pub files: u64,
    pub before_restore: bool,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    schema: u32,
    instance: String,
    backup: Backup,
    sha256: String,
    seal: String,
}

impl Manifest {
    fn seal(&self) -> Result<String> {
        let header =
            serde_json::to_vec(&(self.schema, &self.instance, &self.backup, &self.sha256))?;
        Ok(format!("{:x}", Sha256::digest(header)))
    }

    fn write(&mut self, dir: &Path) -> Result<()> {
        self.seal = self.seal()?;
        let data = serde_json::to_vec_pretty(self)?;
        if data.len() as u64 > MANIFEST_LIMIT {
            return Err(tr!(backup_backup_description_too_long).into());
        }
        atomic_write(&dir.join(MANIFEST), &data)
    }

    fn read(path: &Path, instance: &str, kind: BackupKind, id: &str) -> Result<Self> {
        let path = local_path(path, MANIFEST)?;
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > MANIFEST_LIMIT {
            return Err(invalid_message().into());
        }
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MANIFEST_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MANIFEST_LIMIT {
            return Err(invalid_message().into());
        }
        let manifest: Self = serde_json::from_slice(&bytes).map_err(|_| invalid_message())?;
        let backup = &manifest.backup;
        if manifest.schema != 1
            || manifest.instance != instance
            || backup.id != id
            || backup.kind != kind
            || !filename(&backup.folder)
            || (kind == BackupKind::Mods && backup.folder != "mods")
            || manifest.sha256.len() != 64
            || !manifest.sha256.bytes().all(|c| c.is_ascii_hexdigit())
            || manifest.seal != manifest.seal()?
        {
            return Err(invalid_message().into());
        }
        Ok(manifest)
    }
}

impl Vault {
    pub(super) fn backup_dir(&self, kind: BackupKind) -> Result<PathBuf> {
        local_path(
            &self.root,
            &format!("backups/{}/{}", self.entry.id, kind.folder()),
        )
    }

    fn read_backup(&self, kind: BackupKind, id: &str) -> Result<(Manifest, PathBuf)> {
        if !id_ok(id) {
            return Err(invalid_message().into());
        }
        let parent = self.backup_dir(kind)?;
        let folder = local_path(&parent, id)?;
        let manifest = Manifest::read(&folder, &self.entry.id, kind, id)?;
        let data = local_path(&folder, "data")?;
        if !data.is_dir() {
            return Err(invalid_message().into());
        }
        Ok((manifest, data))
    }

    pub(super) fn metadata(&self, kind: BackupKind, id: &str) -> Result<Backup> {
        Ok(self.read_backup(kind, id)?.0.backup)
    }

    /// The caller holds the instance lock. Keep the world's lock for the entire snapshot.
    fn save(
        &self,
        kind: BackupKind,
        folder: &str,
        source: &Path,
        before_restore: bool,
        cancel: &Cancel,
        report: &mut impl FnMut(Progress),
    ) -> Result<(Backup, Inventory)> {
        let world = kind == BackupKind::World;
        let (tree, _session) = Inventory::for_copy(source, world, cancel)?;
        let parent = self.backup_dir(kind)?;
        fs::create_dir_all(&parent)?;
        let temp = tempfile::Builder::new()
            .prefix(".pending-")
            .tempdir_in(&parent)?;
        let phase = if before_restore {
            Phase::Undo
        } else {
            Phase::Copy
        };
        let sha256 = tree.copy(source, &temp.path().join("data"), phase, cancel, report)?;
        let backup = Backup {
            id: new_id(),
            kind,
            folder: folder.to_owned(),
            version: self.entry.version.clone(),
            loader: self.entry.loader.as_ref().map(ToString::to_string),
            created: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
            bytes: tree.bytes,
            files: tree.files,
            before_restore,
        };
        let mut manifest = Manifest {
            schema: 1,
            instance: self.entry.id.clone(),
            backup,
            sha256,
            seal: String::new(),
        };
        manifest.write(temp.path())?;
        cancel.check()?;
        rename_new(temp.path(), &parent.join(&manifest.backup.id))?;
        // Now owned by the backup store, never by the temporary directory.
        let _ = temp.keep();
        Ok((manifest.backup, tree))
    }

    pub fn apply(
        &self,
        op: &Operation,
        cancel: &Cancel,
        mut report: impl FnMut(Progress),
    ) -> Result<Outcome> {
        cancel.check()?;
        let dir = self.instance()?;
        let lock = local_path(&dir, ".lolymc.lock")?;
        let _instance =
            exclusive(&lock).map_err(|e| tr!(content_instance_busy_close_the_game, [e]))?;
        recover_locked(&dir)?;
        crate::content::recover_locked(&dir)?;
        report(Progress {
            phase: Phase::Inspect,
            done: 0,
            total: 0,
        });
        match op {
            Operation::BackUp(name) => {
                let world = self.world(name)?;
                let (backup, _) =
                    self.save(BackupKind::World, name, &world, false, cancel, &mut report)?;
                Ok(Outcome::Saved(backup))
            }
            Operation::Duplicate(name) => {
                let world = self.world(name)?;
                let (tree, _session) = Inventory::for_copy(&world, true, cancel)?;
                let parent = local_path(&dir, "saves")?;
                let temp = tempfile::Builder::new()
                    .prefix(".pending-")
                    .tempdir_in(&parent)?;
                let dest = temp.path().join("data");
                tree.copy(&world, &dest, Phase::Copy, cancel, &mut report)?;
                publish_world(&dest, &parent, name, tr!(backup_copy))
            }
            Operation::SnapshotMods => {
                let mods = local_path(&dir, "mods")?;
                // Empty mod sets are valid rollback points.
                let empty;
                let source = if mods.try_exists()? {
                    mods.as_path()
                } else {
                    empty = tempfile::tempdir_in(&dir)?;
                    empty.path()
                };
                let (backup, _) =
                    self.save(BackupKind::Mods, "mods", source, false, cancel, &mut report)?;
                Ok(Outcome::Saved(backup))
            }
            Operation::Restore(kind, id) => {
                let (manifest, data) = self.read_backup(*kind, id)?;
                let world = *kind == BackupKind::World;
                let inventory = Inventory::scan(&data, world, cancel)?;
                if inventory.files != manifest.backup.files
                    || inventory.bytes != manifest.backup.bytes
                    || inventory.has_session()
                {
                    return Err(damaged_message().into());
                }
                let parent = if world {
                    local_path(&dir, "saves")?
                } else {
                    dir.clone()
                };
                fs::create_dir_all(&parent)?;
                let temp = tempfile::Builder::new()
                    .prefix(".pending-")
                    .tempdir_in(&parent)?;
                let incoming = temp.path().join("data");
                let hash = inventory.copy(&data, &incoming, Phase::Restore, cancel, &mut report)?;
                if hash != manifest.sha256 {
                    return Err(damaged_message().into());
                }
                if world {
                    return publish_world(
                        &incoming,
                        &parent,
                        &manifest.backup.folder,
                        tr!(backup_restored),
                    );
                }
                let current = local_path(&dir, "mods")?;
                if !current.try_exists()? {
                    rename_new(&incoming, &current)?;
                    return Ok(Outcome::RestoredMods { undo: None });
                }
                let (undo, original) = self.save(
                    BackupKind::Mods,
                    "mods",
                    &current,
                    true,
                    cancel,
                    &mut report,
                )?;
                cancel.check()?;
                swap_mods(&dir, &current, &incoming, &original)?;
                Ok(Outcome::RestoredMods { undo: Some(undo) })
            }
        }
    }
}

fn publish_world(staged: &Path, parent: &Path, folder: &str, label: &str) -> Result<Outcome> {
    if !filename(folder) {
        return Err(invalid_message().into());
    }
    let mut end = folder.len().min(175);
    while !folder.is_char_boundary(end) {
        end -= 1
    }
    let base = &folder[..end];
    for n in 1..=10000 {
        let name = if n == 1 {
            format!("{base} — {label}")
        } else {
            format!("{base} — {label} {n}")
        };
        let path = local_path(parent, &name)?;
        if path.try_exists()? {
            continue;
        }
        rename_new(staged, &path)?;
        return Ok(Outcome::World { folder: name });
    }
    Err(tr!(backup_could_not_find_an_available).into())
}

/// Move the old tree aside only after the new tree and a durable undo copy
/// have both been validated. Avoid cancellation between the two renames.
fn swap_mods(instance: &Path, current: &Path, incoming: &Path, original: &Inventory) -> Result<()> {
    let id = new_id();
    let stash = local_path(instance, &format!(".lolymc-swap-{id}"))?;
    fs::create_dir(&stash)?;
    let previous = stash.join("previous");
    let journal = local_path(instance, MOD_JOURNAL)?;
    atomic_write(&journal, id.as_bytes())?;
    if let Err(e) = rename_new(current, &previous) {
        let _ = fs::remove_file(journal);
        let _ = fs::remove_dir(stash);
        return Err(e);
    }
    // If another program touched the old files after the snapshot, roll back
    // instead of deleting a newer tree than the one the undo copy contains.
    if !Inventory::scan(&previous, false, &Cancel::default()).is_ok_and(|found| &found == original)
    {
        recover_locked(instance)?;
        let _ = fs::remove_dir(stash);
        return Err(tr!(backup_mods_changed_after_the_snapshot).into());
    }
    if let Err(e) = rename_new(incoming, current) {
        // The journal and original are deliberately kept if rollback fails.
        if current.try_exists()? {
            return Err(tr!(backup_the_mods_folder_is_occupied, [e], previous.display()).into());
        }
        recover_locked(instance)?;
        let _ = fs::remove_dir(stash);
        return Err(e);
    }
    fs::remove_file(journal)?;
    // The verified undo snapshot is retained in the backup store. Remove
    // only this operation's private stash, never a path taken from a journal.
    let metadata = stash.symlink_metadata()?;
    if metadata.is_dir() && !is_link(&metadata) && !is_link(&previous.symlink_metadata()?) {
        let _ = fs::remove_dir_all(stash);
    }
    Ok(())
}
