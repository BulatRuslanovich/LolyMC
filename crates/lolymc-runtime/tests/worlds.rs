use lolymc_runtime::{
    launch::Cancel,
    storage::{Entry, exclusive},
    worlds::{
        Backup, BackupKind, Location, Operation, Outcome, Phase, Picture, Vault, recover_locked,
    },
};
use std::{fs, path::PathBuf};
use tempfile::{TempDir, tempdir};

const WORLD: &str = "Мой мир";
// Do not fork the process while a parallel test has a flock open. Even
// CLOEXEC handles can briefly keep locks alive in the child before exec.
static FORK: std::sync::RwLock<()> = std::sync::RwLock::new(());
struct Fixture {
    _guard: std::sync::RwLockReadGuard<'static, ()>,
    _temp: TempDir,
    vault: Vault,
    instance: PathBuf,
    world: PathBuf,
    copies: PathBuf,
}
#[test]
#[ignore = "opens a synthetic screenshot in the system viewer"]
fn open_original_screenshot() {
    let f = Fixture::new();
    let dir = f.instance.join("screenshots");
    fs::create_dir(&dir).unwrap();
    let name = "LolyMC QA оригинал.png";
    let path = dir.join(name);
    image::RgbImage::from_pixel(800, 450, image::Rgb([147, 112, 219]))
        .save(&path)
        .unwrap();
    let before = fs::read(&path).unwrap();
    let target = Location::Picture(Picture::Screenshot(name.into()));
    f.vault.open(&target).unwrap();
    // The external viewer needs time to read the temporary original.
    std::thread::sleep(std::time::Duration::from_secs(8));
    assert_eq!(fs::read(path).unwrap(), before);
}

impl Fixture {
    fn new() -> Self {
        let temp = tempdir().unwrap();
        let root = temp.path().join("Игры 1");
        let entry = Entry::new("one".into(), "Тест".into(), "1.21.1".into());
        let instance = root.join("instances/one");
        let copies = root.join("backups/one");
        fs::create_dir_all(&instance).unwrap();
        let world = instance.join("saves").join(WORLD);
        Self {
            _guard: FORK.read().unwrap(),
            _temp: temp,
            vault: Vault::new(root, entry),
            instance,
            world,
            copies,
        }
    }
    fn with_save() -> Self {
        let fixture = Self::new();
        fs::create_dir_all(fixture.world.join("region")).unwrap();
        fs::create_dir(fixture.world.join("empty")).unwrap();
        fs::write(fixture.world.join("level.dat"), b"level").unwrap();
        fs::write(fixture.world.join("region/r.0.0.mca"), b"chunks").unwrap();
        fs::write(fixture.world.join("session.lock"), b"lock").unwrap();
        fixture
    }
    fn apply(&self, op: Operation) -> Outcome {
        self.vault.apply(&op, &Cancel::default(), |_| {}).unwrap()
    }
    fn saved(&self, op: Operation) -> Backup {
        let Outcome::Saved(backup) = self.apply(op) else {
            panic!("expected a backup")
        };
        backup
    }
}

#[test]
fn empty_instances_and_corrupt_pictures_are_browsable() {
    let f = Fixture::new();
    let cancel = Cancel::default();
    let empty = f.vault.list(&cancel).unwrap();
    assert!(
        empty.worlds.is_empty()
            && empty.screenshots.is_empty()
            && empty.backups.is_empty()
            && empty.warnings.is_empty()
    );
    assert_eq!(fs::read_dir(&f.instance).unwrap().count(), 0);
    let shots = f.instance.join("screenshots");
    fs::create_dir(&shots).unwrap();
    image::RgbImage::new(720, 440)
        .save(shots.join("a.png"))
        .unwrap();
    image::RgbImage::new(48, 40)
        .save(shots.join("b.JPEG"))
        .unwrap();
    fs::write(shots.join("c.png"), b"broken").unwrap();
    fs::write(shots.join("ignored.gif"), b"GIF").unwrap();
    fs::create_dir_all(&f.world).unwrap();
    fs::write(f.world.join("level.dat_old"), b"old").unwrap();
    image::RgbImage::new(64, 64)
        .save(f.world.join("icon.png"))
        .unwrap();
    let list = f.vault.list(&cancel).unwrap();
    assert_eq!(list.screenshots.len(), 3);
    assert_eq!(list.worlds.len(), 1);
    assert!(list.worlds[0].icon);
    assert!(list.worlds[0].modified > 0);
    let icon = f
        .vault
        .thumbnail(&Picture::WorldIcon(WORLD.into()))
        .unwrap();
    assert_eq!((icon.width, icon.height), (64, 64));
    let thumb = |name: &str| f.vault.thumbnail(&Picture::Screenshot(name.into()));
    let image = thumb("a.png").unwrap();
    assert!(image.width <= 480 && image.height <= 270);
    assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
    assert_eq!(thumb("b.JPEG").unwrap().width, 48);
    for name in ["c.png", "ignored.gif", "../a.png", "not-there.jpg"] {
        assert!(thumb(name).is_err());
    }
    image::RgbImage::new(8193, 1)
        .save(shots.join("wide.png"))
        .unwrap();
    assert!(thumb("wide.png").is_err());
    assert!(
        f.vault
            .open(&Location::Picture(Picture::Screenshot(
                "../unsafe.jpg".into()
            )))
            .is_err()
    );
    cancel.request();
    assert!(f.vault.list(&cancel).is_err());
}

#[test]
fn restored_world_is_a_new_independent_directory_without_a_session_lock() {
    let f = Fixture::with_save();
    let record = f.saved(Operation::BackUp(WORLD.into()));
    assert_eq!((record.files, record.bytes), (2, 11));
    assert_eq!(record.kind, BackupKind::World);
    assert_eq!(
        f.vault.list(&Cancel::default()).unwrap().backups,
        vec![record.clone()]
    );
    fs::write(f.world.join("level.dat"), b"later").unwrap();
    for suffix in ["", " 2"] {
        let Outcome::World { folder } = f.apply(Operation::Restore(record.kind, record.id.clone()))
        else {
            panic!()
        };
        assert_eq!(folder, format!("{WORLD} — восстановлено{suffix}"));
        let target = f.instance.join("saves").join(folder);
        assert!(target.join("empty").is_dir());
        assert_eq!(fs::read(target.join("level.dat")).unwrap(), b"level");
        assert!(!target.join("session.lock").exists());
        fs::write(target.join("level.dat"), b"new").unwrap();
    }
    let Outcome::World { folder } = f.apply(Operation::Duplicate(WORLD.into())) else {
        panic!()
    };
    let duplicate = f.instance.join("saves").join(folder);
    assert_eq!(fs::read(duplicate.join("level.dat")).unwrap(), b"later");
    assert!(!duplicate.join("session.lock").exists());
    assert_eq!(fs::read(f.world.join("level.dat")).unwrap(), b"later");
    assert_eq!(fs::read(f.world.join("session.lock")).unwrap(), b"lock");
}

#[test]
fn manual_mod_rollback_keeps_an_undo_copy_and_never_touches_saves() {
    let f = Fixture::with_save();
    let mods = f.instance.join("mods");
    let empty = f.saved(Operation::SnapshotMods);
    assert_eq!(empty.bytes, 0);
    fs::create_dir_all(&mods).unwrap();
    fs::write(mods.join("a.jar.disabled"), b"old").unwrap();
    let old = f.saved(Operation::SnapshotMods);
    fs::remove_file(mods.join("a.jar.disabled")).unwrap();
    fs::write(mods.join("b.jar"), b"latest").unwrap();
    let Outcome::RestoredMods { undo: Some(undo) } =
        f.apply(Operation::Restore(BackupKind::Mods, old.id))
    else {
        panic!()
    };
    assert!(undo.before_restore);
    assert_eq!(fs::read(mods.join("a.jar.disabled")).unwrap(), b"old");
    assert!(!mods.join("b.jar").exists());
    f.apply(Operation::Restore(BackupKind::Mods, undo.id));
    assert_eq!(fs::read(mods.join("b.jar")).unwrap(), b"latest");
    f.apply(Operation::Restore(BackupKind::Mods, empty.id));
    assert_eq!(fs::read_dir(&mods).unwrap().count(), 0);
    assert_eq!(fs::read(f.world.join("level.dat")).unwrap(), b"level");
    assert_eq!(
        fs::read(f.world.join("region/r.0.0.mca")).unwrap(),
        b"chunks"
    );
    assert!(!f.instance.join(".lolymc-mods-restore").exists());
}

#[test]
fn tampering_or_foreign_backups_are_never_published() {
    let f = Fixture::with_save();
    let record = f.saved(Operation::BackUp(WORLD.into()));
    let cancel = Cancel::default();
    let restore = Operation::Restore(record.kind, record.id.clone());
    let dir = f.copies.join("worlds").join(&record.id);
    // Same-size change must be rejected by the content digest.
    fs::write(dir.join("data/level.dat"), b"alter").unwrap();
    assert!(f.vault.apply(&restore, &cancel, |_| {}).is_err());
    fs::write(dir.join("data/level.dat"), b"level").unwrap();
    fs::write(dir.join("data/session.lock"), b"lock").unwrap();
    assert!(f.vault.apply(&restore, &cancel, |_| {}).is_err());
    fs::remove_file(dir.join("data/session.lock")).unwrap();
    let path = dir.join("backup.json");
    let body = fs::read_to_string(&path)
        .unwrap()
        .replace(WORLD, "modified");
    fs::write(path, body).unwrap();
    assert!(f.vault.apply(&restore, &cancel, |_| {}).is_err());
    let catalog = f.vault.list(&cancel).unwrap();
    assert_eq!(catalog.worlds.len(), 1);
    assert!(catalog.backups.is_empty() && !catalog.warnings.is_empty());
    for operation in [
        Operation::Duplicate("../other".into()),
        Operation::BackUp("parent/nested".into()),
        Operation::Restore(BackupKind::World, "../id".into()),
        Operation::Restore(BackupKind::Mods, record.id),
    ] {
        assert!(f.vault.apply(&operation, &cancel, |_| {}).is_err());
    }
}

#[test]
fn active_instance_or_active_world_refuses_a_snapshot() {
    let f = Fixture::with_save();
    let op = Operation::BackUp(WORLD.into());
    let instance = exclusive(&f.instance.join(".lolymc.lock")).unwrap();
    let cancel = Cancel::default();
    assert!(f.vault.apply(&op, &cancel, |_| {}).is_err());
    assert!(
        f.vault
            .apply(&Operation::SnapshotMods, &cancel, |_| {})
            .is_err()
    );
    drop(instance);
    let session = exclusive(&f.world.join("session.lock")).unwrap();
    assert!(f.vault.apply(&op, &cancel, |_| {}).is_err());
    assert!(
        f.vault
            .apply(&Operation::Duplicate(WORLD.into()), &cancel, |_| {})
            .is_err()
    );
    assert!(!f.copies.exists());
    drop(session);
    f.apply(op);
}

#[cfg(target_os = "linux")]
#[test]
fn java_style_record_lock_is_respected_across_processes() {
    use lolymc_runtime::worlds::lock_world;
    use rustix::fs::{FlockOperation, fcntl_lock};
    use std::fs::File;
    use std::{env, process::Command};
    const CHILD: &str = "LOLYMC_TEST_WORLD_LOCK_CHILD";
    if let Some(path) = env::var_os(CHILD) {
        assert!(lock_world(&PathBuf::from(path)).is_err());
        return;
    }
    let _guard = FORK.write().unwrap();
    let temp = tempdir().unwrap();
    let file = File::create_new(temp.path().join("session.lock")).unwrap();
    fcntl_lock(&file, FlockOperation::NonBlockingLockExclusive).unwrap();
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "java_style_record_lock_is_respected_across_processes",
        ])
        .env(CHILD, temp.path())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
}

#[test]
fn cancellation_and_concurrent_changes_leave_no_partial_save_or_published_backup() {
    let f = Fixture::with_save();
    for op in [
        Operation::BackUp(WORLD.into()),
        Operation::Duplicate(WORLD.into()),
    ] {
        let cancel = Cancel::default();
        let result = f.vault.apply(&op, &cancel, |progress| {
            if progress.phase == Phase::Copy && progress.done > 0 {
                cancel.request();
            }
        });
        assert!(result.is_err());
    }
    assert!(
        f.vault
            .apply(
                &Operation::BackUp(WORLD.into()),
                &Cancel::default(),
                |progress| {
                    if progress.phase == Phase::Copy && progress.done > 0 {
                        fs::write(f.world.join("level.dat"), b"changed").unwrap()
                    }
                }
            )
            .is_err()
    );
    let catalog = f.vault.list(&Cancel::default()).unwrap();
    assert!(catalog.backups.is_empty());
    assert_eq!(catalog.worlds.len(), 1);
    assert_eq!(fs::read_dir(f.copies.join("worlds")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(f.instance.join("saves")).unwrap().count(), 1);
}

#[test]
fn cancelling_restore_during_undo_snapshot_keeps_current_mods() {
    let f = Fixture::new();
    let record = f.saved(Operation::SnapshotMods);
    let mods = f.instance.join("mods");
    fs::create_dir(&mods).unwrap();
    fs::write(mods.join("current.jar"), b"latest").unwrap();
    let cancel = Cancel::default();
    assert!(
        f.vault
            .apply(
                &Operation::Restore(record.kind, record.id),
                &cancel,
                |progress| {
                    if progress.phase == Phase::Undo {
                        cancel.request()
                    }
                }
            )
            .is_err()
    );
    assert_eq!(fs::read(mods.join("current.jar")).unwrap(), b"latest");
    assert_eq!(f.vault.list(&Cancel::default()).unwrap().backups.len(), 1);
}

#[test]
fn interrupted_mod_swap_recovers_without_overwriting_a_finished_swap() {
    let f = Fixture::new();
    let id = "c".repeat(32);
    let journal = f.instance.join(".lolymc-mods-restore");
    let previous = f.instance.join(format!(".lolymc-swap-{id}/previous"));
    let mods = f.instance.join("mods");
    fs::create_dir_all(&previous).unwrap();
    fs::write(previous.join("old.jar"), b"old").unwrap();
    fs::write(&journal, &id).unwrap();
    recover_locked(&f.instance).unwrap();
    assert_eq!(fs::read(mods.join("old.jar")).unwrap(), b"old");
    assert!(!journal.exists());
    fs::create_dir(&previous).unwrap();
    fs::write(previous.join("other.jar"), b"other").unwrap();
    fs::write(&journal, &id).unwrap();
    recover_locked(&f.instance).unwrap();
    assert!(mods.join("old.jar").exists() && previous.join("other.jar").exists());
    fs::write(&journal, "../../not-an-id").unwrap();
    assert!(recover_locked(&f.instance).is_err());
    assert!(journal.exists());
}

#[cfg(unix)]
#[test]
fn links_and_case_collisions_are_rejected_without_following_external_files() {
    use std::os::unix::fs::symlink;
    let f = Fixture::with_save();
    let cancel = Cancel::default();
    symlink(f.instance.join("saves"), f.instance.join("screenshots")).unwrap();
    symlink("/nonexistent", f.world.join("escape")).unwrap();
    assert!(
        f.vault
            .apply(&Operation::BackUp(WORLD.into()), &cancel, |_| {})
            .is_err()
    );
    assert!(f.vault.list(&cancel).unwrap().warnings.len() >= 2);
    fs::remove_file(f.world.join("escape")).unwrap();
    fs::write(f.world.join("LEVEL.DAT"), b"case collision").unwrap();
    assert!(
        f.vault
            .apply(&Operation::Duplicate(WORLD.into()), &cancel, |_| {})
            .is_err()
    );
}
