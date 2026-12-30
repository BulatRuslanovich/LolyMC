//! All paths live inside independent temporary stores, including the backups.
use lolymc_runtime::{
    launch::Cancel,
    relocate::{self, Catalog, Operation, Preview},
    storage::{self, Entry, Library, Store},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::tempdir;

fn put(dir: &Path, file: &str, data: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn fixture(config: &Path) -> (Store, Library, PathBuf) {
    let (store, _) = Store::open(config).unwrap();
    let mut data = store.initial().unwrap();
    let root = PathBuf::from(&data.root);
    let mut entry = Entry::new("one".into(), "Тихая долина".into(), "1.21".into());
    entry.group = "Мир".into();
    entry.favorite = true;
    entry.overrides.java = "/local/java".into();
    entry.overrides.memory_mib = Some(4096);
    entry.overrides.jvm = vec!["-Dprivate=local".into()];
    entry.overrides.profile = "Alex".into();
    storage::write_record(&root, &entry).unwrap();
    data.selected = Some(entry.id.clone());
    data.instances.push(entry);
    data.profiles.push("Alex".into());
    store.save(&data).unwrap();
    let game = root.join("instances/one");
    put(&game, "saves/А/level.dat", "abc");
    put(&game, "saves/А/region/one.mca", "012345");
    put(&game, "saves/А/session.lock", "game");
    fs::create_dir_all(game.join("saves/Б")).unwrap();
    put(&game, "logs/latest.log", "log");
    put(&game, "mods/one.jar", "mod");
    put(&game, ".lolymc-cover.png", "cover");
    put(&game, "options.txt", "opts");
    put(&root, "backups/one/worlds/old.dat", "backup");
    put(&root, "libraries/shared.jar", "lib");
    (store, data, root)
}

fn preview(data: &Library) -> Arc<Preview> {
    Arc::new(Preview::active(data, &data.instances[0], &Cancel::default()).unwrap())
}

fn catalog(store: &Store) -> Catalog {
    Catalog::read(
        store.config_dir(),
        Path::new(&store.initial().unwrap().root),
        &Cancel::default(),
    )
    .unwrap()
}

fn run(plan: &Arc<Preview>, op: Operation, store: &Store, data: &mut Library) {
    plan.prepare(op, &Cancel::default(), |_| {})
        .unwrap()
        .commit(store, data)
        .unwrap()
        .finish()
        .unwrap();
}

#[test]
fn move_preserves_custom_settings_and_backups_without_moving_shared_files() {
    let temp = tempdir().unwrap();
    let config = temp.path().join("config");
    let (store, mut data, root) = fixture(&config);
    // Set this to a writable directory on a second disk for the same
    // assertions across physical volumes. Both generated trees are private.
    let other = std::env::var_os("LOLYMC_TEST_VOLUME")
        .map(tempfile::tempdir_in)
        .transpose()
        .unwrap();
    let target = other.as_ref().unwrap_or(&temp).path().join("новая папка");
    let mut expected = data.clone();
    expected.instances[0].root = target.to_str().unwrap().into();
    let plan = preview(&data);
    assert_eq!(plan.saves().len(), 2);
    assert_eq!(plan.saves()[0].bytes, 9);
    assert_eq!(plan.saves()[1].bytes, 0);
    assert_eq!(plan.backup_bytes(), 6);
    let mut copied = 0;
    let prepared = plan
        .prepare(Operation::Move(target.clone()), &Cancel::default(), |p| {
            assert!(p.done >= copied);
            copied = p.done;
        })
        .unwrap();
    assert_eq!(copied, plan.bytes());
    assert!(root.join("instances/one").is_dir());
    assert!(!target.join("instances/one").exists());
    assert!(storage::exclusive(&root.join("instances/one/.lolymc.lock")).is_err());
    prepared
        .commit(&store, &mut data)
        .unwrap()
        .finish()
        .unwrap();
    assert_eq!(expected, data);
    assert!(!root.join("instances/one").exists());
    assert!(!root.join("backups/one").exists());
    assert!(root.join("libraries/shared.jar").is_file());
    assert!(!target.join("libraries/shared.jar").exists());
    let game = target.join("instances/one");
    for (path, bytes) in [
        ("saves/А/level.dat", "abc"),
        ("logs/latest.log", "log"),
        ("mods/one.jar", "mod"),
        (".lolymc-cover.png", "cover"),
        ("options.txt", "opts"),
    ] {
        assert_eq!(fs::read_to_string(game.join(path)).unwrap(), bytes);
    }
    assert!(game.join("saves/Б").is_dir());
    assert_eq!(
        fs::read_to_string(target.join("backups/one/worlds/old.dat")).unwrap(),
        "backup"
    );
    assert!(!game.join("saves/А/session.lock").exists());
    let record = fs::read_to_string(game.join("lolymc.instance.toml")).unwrap();
    assert!(!record.contains("private") && !record.contains("/local/java"));
    drop(store);
    let (store, saved) = Store::open(&config).unwrap();
    relocate::recover(&store, &data).unwrap();
    assert_eq!(saved, Some(data.clone()));
    run(
        &preview(&data),
        Operation::Move(root.clone()),
        &store,
        &mut data,
    );
    assert!(data.instances[0].root.is_empty());
    assert!(root.join("backups/one/worlds/old.dat").is_file());
}

#[test]
fn trash_survives_restart_and_changed_defaults_without_losing_overrides() {
    let temp = tempdir().unwrap();
    let config = temp.path().join("config");
    let (store, mut data, root) = fixture(&config);
    let mut old = data.instances[0].clone();
    run(&preview(&data), Operation::Trash, &store, &mut data);
    assert!(data.instances.is_empty());
    assert!(data.selected.is_none());
    assert!(storage::discover(&root).unwrap().0.is_empty());
    assert!(!root.join("backups/one").exists());
    data.root = temp.path().join("other").to_str().unwrap().into();
    store.save(&data).unwrap();
    drop(store);
    let (store, saved) = Store::open(&config).unwrap();
    let mut data = saved.unwrap();
    relocate::recover(&store, &data).unwrap();
    let bin = catalog(&store);
    assert_eq!(bin.items.len(), 1);
    let item = &bin.items[0];
    assert_eq!(item.save_count(), 2);
    assert_eq!(item.entry(), &old);
    assert!(item.directory().join("saves/А/session.lock").is_file());
    let restore = Arc::new(Preview::discarded(item, &Cancel::default()).unwrap());
    run(&restore, Operation::Restore, &store, &mut data);
    assert!(catalog(&store).items.is_empty());
    old.root = root.to_str().unwrap().into();
    assert_eq!(data.instances, vec![old]);
    assert_eq!(data.selected.as_deref(), Some("one"));
    assert!(root.join("instances/one/saves/А/level.dat").is_file());
    assert!(root.join("backups/one/worlds/old.dat").is_file());
}

#[test]
fn locks_stale_preview_and_cancellation_leave_the_original_intact() {
    let temp = tempdir().unwrap();
    let (store, mut data, root) = fixture(temp.path());
    let game = root.join("instances/one");
    let path = temp.path().join("destination");
    let plan = preview(&data);
    for name in [".lolymc.lock", "saves/А/session.lock"] {
        let _lock = storage::exclusive(&game.join(name)).unwrap();
        assert!(
            plan.prepare(Operation::Trash, &Cancel::default(), |_| {})
                .is_err()
        );
    }
    let cancel = Cancel::default();
    let result = plan.prepare(Operation::Move(path.clone()), &cancel, |_| cancel.request());
    assert!(result.is_err());
    assert!(!path.join("instances/one").exists());
    let job = plan
        .prepare(Operation::Move(path.clone()), &Cancel::default(), |_| {})
        .unwrap();
    put(&game, "options.txt", "new options");
    assert!(job.commit(&store, &mut data).is_err());
    assert!(
        plan.prepare(Operation::Trash, &Cancel::default(), |_| {})
            .is_err()
    );
    assert!(!path.join("instances/one").exists());
    assert_eq!(
        fs::read_to_string(game.join("options.txt")).unwrap(),
        "new options"
    );
    assert!(catalog(&store).items.is_empty());
    assert_eq!(data.instances.len(), 1);
}

#[test]
fn changed_preferences_and_late_collisions_block_publication() {
    let temp = tempdir().unwrap();
    let (store, mut data, root) = fixture(temp.path());
    let target = temp.path().join("destination");
    let plan = preview(&data);
    let cancel = Cancel::default();
    let op = Operation::Move(target.clone());
    let job = plan.prepare(op.clone(), &cancel, |_| {}).unwrap();
    let mut edited = data.clone();
    edited.instances[0].overrides.jvm.clear();
    assert!(job.commit(&store, &mut edited).is_err());
    let settings = temp.path().join("lolymc.toml");
    let before = fs::read(&settings).unwrap();
    let job = plan.prepare(op.clone(), &cancel, |_| {}).unwrap();
    put(&target, "backups/ONE/prior.txt", "keep");
    assert!(job.commit(&store, &mut data).is_err());
    assert!(plan.prepare(op, &cancel, |_| {}).is_err());
    assert_eq!(fs::read(&settings).unwrap(), before);
    assert_eq!(
        fs::read_to_string(target.join("backups/ONE/prior.txt")).unwrap(),
        "keep"
    );
    assert!(root.join("instances/one/mods/one.jar").is_file());
    assert!(!target.join("instances/one").exists());
}

#[test]
fn refuse_nested_roots_and_the_same_location_before_creating_folders() {
    let temp = tempdir().unwrap();
    let (_store, data, root) = fixture(temp.path());
    let plan = preview(&data);
    for target in [
        root.clone(),
        root.join("instances/one/new"),
        root.join("backups/one/deeper"),
        root.join("other/../instances"),
        PathBuf::from("relative"),
    ] {
        assert!(
            plan.prepare(Operation::Move(target), &Cancel::default(), |_| {})
                .is_err()
        );
    }
    assert!(!root.join("instances/one/new").exists());
    assert!(!root.join("backups/one/deeper").exists());
}

#[test]
fn restore_rejects_both_id_and_folder_conflicts_then_retries() {
    let temp = tempdir().unwrap();
    let (store, mut data, root) = fixture(temp.path());
    run(&preview(&data), Operation::Trash, &store, &mut data);
    let cancel = Cancel::default();
    let bin = catalog(&store);
    let plan = Arc::new(Preview::discarded(&bin.items[0], &cancel).unwrap());
    let job = plan.prepare(Operation::Restore, &cancel, |_| {}).unwrap();
    let mut changed = data.clone();
    changed
        .instances
        .push(Entry::new("One".into(), "Тёзка".into(), "1.21".into()));
    assert!(job.commit(&store, &mut changed).is_err());
    put(&root, "instances/one/mods/do-not-touch.jar", "untouched");
    assert!(plan.prepare(Operation::Restore, &cancel, |_| {}).is_err());
    assert_eq!(
        fs::read_to_string(root.join("instances/one/mods/do-not-touch.jar")).unwrap(),
        "untouched"
    );
    fs::rename(root.join("instances/one"), root.join("instances/elsewhere")).unwrap();
    assert_eq!(catalog(&store).items.len(), 1);
    run(&plan, Operation::Restore, &store, &mut data);
    assert_eq!(data.instances.len(), 1);
    assert!(catalog(&store).items.is_empty());
}

#[test]
fn changed_or_missing_destination_never_erases_the_previous_copy() {
    let temp = tempdir().unwrap();
    let (store, mut data, root) = fixture(temp.path());
    let target = temp.path().join("destination");
    let op = Operation::Move(target.clone());
    let done = preview(&data)
        .prepare(op, &Cancel::default(), |_| {})
        .unwrap()
        .commit(&store, &mut data)
        .unwrap();
    fs::remove_file(target.join("instances/one/saves/А/level.dat")).unwrap();
    assert!(done.finish().is_err());
    let hidden = fs::read_dir(root)
        .unwrap()
        .filter_map(|item| item.ok())
        .find(|item| {
            item.file_name()
                .to_string_lossy()
                .starts_with(".lolymc-move-")
        })
        .unwrap();
    assert_eq!(
        fs::read_to_string(hidden.path().join("instance/saves/А/level.dat")).unwrap(),
        "abc"
    );
    assert!(hidden.path().join("backups/worlds/old.dat").is_file());
}

#[test]
fn trash_tracks_the_portable_root_and_ignores_broken_metadata() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("config");
    let moved = temp.path().join("relocated");
    let (store, mut data, _) = fixture(&source);
    run(&preview(&data), Operation::Trash, &store, &mut data);
    drop(store);
    fs::rename(&source, &moved).unwrap();
    put(&moved, ".lolymc-trash-index/broken.json", "{}");
    let (store, saved) = Store::open(&moved).unwrap();
    let mut data = saved.unwrap();
    let bin = catalog(&store);
    assert_eq!(bin.warnings.len(), 1);
    assert_eq!(bin.items.len(), 1);
    assert!(bin.items[0].directory().starts_with(&moved));
    let restore = Arc::new(Preview::discarded(&bin.items[0], &Cancel::default()).unwrap());
    run(&restore, Operation::Restore, &store, &mut data);
    assert!(moved.join("data/instances/one/saves/А/level.dat").is_file());
    assert!(!source.exists());
}

#[cfg(windows)]
#[test]
fn settings_publish_failure_rolls_back_both_renames_and_preserves_the_old_index() {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = tempdir().unwrap();
    let (store, mut data, root) = fixture(temp.path());
    let target = temp.path().join("destination");
    let settings = temp.path().join("lolymc.toml");
    let before = fs::read(&settings).unwrap();
    // Allow readers but refuse delete sharing so atomic persist fails.
    let _guard = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&settings)
        .unwrap();
    for op in [Operation::Trash, Operation::Move(target.clone())] {
        let job = preview(&data)
            .prepare(op, &Cancel::default(), |_| {})
            .unwrap();
        assert!(job.commit(&store, &mut data).is_err());
        assert_eq!(fs::read(&settings).unwrap(), before);
        assert!(root.join("instances/one/mods/one.jar").is_file());
        assert!(root.join("backups/one/worlds/old.dat").is_file());
        assert!(!target.join("instances/one").exists());
        assert!(catalog(&store).items.is_empty());
        assert!(!temp.path().join(".lolymc-relocate.json").exists());
    }
}

#[cfg(unix)]
#[test]
fn refuse_links_in_source_and_destination_without_touching_the_referent() {
    use std::os::unix::fs::symlink;
    let temp = tempdir().unwrap();
    let (_store, data, root) = fixture(temp.path());
    let outside = temp.path().join("outside");
    put(&outside, "keep", "safe");
    let alias = temp.path().join("alias");
    symlink(&outside, &alias).unwrap();
    assert!(
        preview(&data)
            .prepare(Operation::Move(alias), &Cancel::default(), |_| {})
            .is_err()
    );
    symlink(&outside, root.join("instances/one/link")).unwrap();
    assert!(Preview::active(&data, &data.instances[0], &Cancel::default()).is_err());
    assert_eq!(fs::read_to_string(outside.join("keep")).unwrap(), "safe");
    assert!(!outside.join("instances").exists());
}
