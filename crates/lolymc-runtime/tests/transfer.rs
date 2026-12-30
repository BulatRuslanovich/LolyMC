//! End-to-end transfers use a synthetic launcher tree, never the default store.
use lolymc_core::{
    content::{Code, Origin, Severity},
    packs::distinct_name,
};
use lolymc_runtime::{
    content,
    launch::Cancel,
    storage::{self, Entry, exclusive, instance_dir, write_record},
    transfer::{Outcome, Plan},
    worlds::Phase,
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Cursor, Write},
    path::{Path, PathBuf},
};
use tempfile::tempdir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn put(root: &Path, path: &str, data: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn visit(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for child in fs::read_dir(dir).unwrap() {
            let path = child.unwrap().path();
            let relative = path.strip_prefix(root).unwrap().to_owned();
            if path.is_dir() {
                files.insert(relative, None);
                visit(root, &path, files);
            } else {
                files.insert(relative, Some(fs::read(path).unwrap()));
            }
        }
    }
    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}

fn jar(id: &str, dependencies: serde_json::Value) -> Vec<u8> {
    let mut out = ZipWriter::new(Cursor::new(vec![]));
    out.start_file("fabric.mod.json", SimpleFileOptions::default())
        .unwrap();
    out.write_all(
        serde_json::json!({"schemaVersion":1,"id":id,"version":"1.0.0","depends":dependencies})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    out.finish().unwrap().into_inner()
}

fn source(base: &Path, child: &str, game: &str) -> (PathBuf, PathBuf) {
    let parent = base.join("Prism/instances/Внешняя сборка");
    let dir = parent.join(child);
    put(
        &parent,
        "instance.cfg",
        concat!(
            "[General]\nname=../../Новый мир\nOverrideMemory=true\nMaxMemAlloc=6144\niconKey=planet\n",
            "OverrideJava=true\nJavaPath=C:/ignored.exe\nJvmArgs=-Dtoken=DO_NOT_LOG\n",
            "PreLaunchCommand=ignored\nPostExitCommand=ignored\nWrapperCommand=ignored\n",
            "[other]\nname=ignored\nMaxMemAlloc=777\n"
        ),
    );
    put(
        &parent,
        "mmc-pack.json",
        serde_json::json!({"formatVersion":1, "components":[
            {"uid":"net.minecraft","version":game},
            {"uid":"net.fabricmc.fabric-loader","cachedVersion":"0.16.10"},
            {"uid":"org.lwjgl3","version":"3.3.2"}
        ]})
        .to_string(),
    );
    put(
        &dir,
        "mods/добавка.jar",
        jar("sample", serde_json::json!({"minecraft":"1.21.1"})),
    );
    put(&dir, "options.txt", "language:ru_ru");
    put(&dir, "config/mini.toml", "map = true");
    put(
        &dir,
        "config/game.json",
        r#"{"account":{"access_token":"DO_NOT_LOG"}}"#,
    );
    put(&dir, "config/run.cfg", "PreLaunchCommand=DO_NOT_LOG");
    put(&dir, "config/login.properties", "auth.apiKey=DO_NOT_LOG");
    put(&dir, "config/key.toml", "refresh_token=DO_NOT_LOG");
    put(&dir, "config/credentials.json", "DO_NOT_LOG");
    put(&dir, "config/binary.json", [0, 0xff]);
    put(
        &dir,
        "config/oversized.txt",
        vec![b'a'; 2 * 1024 * 1024 + 1],
    );
    put(&dir, "config/exec.js", "DO_NOT_LOG");
    put(&dir, ".lolymc-content/state.json", "DO_NOT_LOG");
    put(&dir, "accounts.json", "DO_NOT_LOG");
    put(&dir, "launcher_profiles.json", "DO_NOT_LOG");
    put(&dir, "logs/latest.log", "DO_NOT_LOG");
    put(&dir, "saves/Logs/level.dat", b"world");
    put(&dir, "saves/Logs/session.lock", b"lock");
    put(
        &dir,
        "saves/Logs/serverconfig/client.toml",
        "session_id=DO_NOT_LOG",
    );
    put(&dir, "saves/Мой мир/region/r.0.0.mca", b"region");
    put(&dir, "screenshots/Фотография.PNG", b"photo");
    put(&dir, "screenshots/run.cmd", b"ignore");
    (parent, dir)
}

fn local(root: &Path) -> (Entry, PathBuf) {
    let mut entry = Entry::new("source".into(), "Игровая сборка".into(), "1.21.1".into());
    entry.loader = Some("fabric:0.16.10".parse().unwrap());
    entry.favorite = true;
    entry.root = storage::path_string(root).unwrap();
    entry.group = "Любимые".into();
    entry.overrides.profile = "Alex".into();
    entry.overrides.memory_mib = Some(6144);
    entry.overrides.java = "custom-java".into();
    entry.overrides.jvm = vec!["-Dlocal=1".into()];
    write_record(root, &entry).unwrap();
    let dir = instance_dir(root, &entry).unwrap();
    put(&dir, ".lolymc.lock", b"");
    put(&dir, ".lolymc-cover.png", "local cover");
    put(&dir, "saves/Мир/level.dat", b"original world");
    put(&dir, "saves/Мир/session.lock", b"session");
    put(&dir, "logs/latest.log", b"old log");
    put(&dir, "config/options.cfg", b"local settings");
    put(
        &dir,
        "mods/active.jar",
        jar("sample", serde_json::json!({"minecraft":"1.21.1"})),
    );
    put(
        &dir,
        "mods/off.jar.disabled",
        jar("other", serde_json::json!({})),
    );
    content::record_import(
        &dir,
        BTreeMap::from([(
            "mods/active.jar".to_owned(),
            Origin::CurseForge {
                project: 42,
                file: 10,
            },
        )]),
        &Cancel::default(),
    )
    .unwrap();
    (entry, dir)
}

fn created(plan: &Plan, root: &Path, name: &str, disable: bool) -> Entry {
    let mut progress = vec![];
    let result = plan
        .apply(root, name, disable, &Cancel::default(), |event| {
            progress.push(event)
        })
        .unwrap();
    let Outcome::Created(entry) = result else {
        panic!("expected a new instance");
    };
    assert_eq!(progress.first().unwrap().phase, Phase::Copy);
    assert_eq!(progress.first().unwrap().done, 0);
    assert_eq!(progress.last().unwrap().done, plan.bytes());
    assert_eq!(progress.last().unwrap().total, plan.bytes());
    *entry
}

fn unpublished(root: &Path) {
    assert!(storage::discover(root).unwrap().0.is_empty());
    if root.join("instances").is_dir() {
        assert_eq!(fs::read_dir(root.join("instances")).unwrap().count(), 0);
    }
}

#[test]
fn prism_import_has_an_independent_id_and_ignores_commands_secrets_and_foreign_state() {
    let tmp = tempdir().unwrap();
    let (parent, dir) = source(tmp.path(), ".minecraft", "1.21.1");
    let icon = tmp.path().join("Prism/icons/planet.png");
    fs::create_dir_all(icon.parent().unwrap()).unwrap();
    image::RgbImage::from_pixel(8, 8, image::Rgb([7, 42, 82]))
        .save(&icon)
        .unwrap();
    let before = snapshot(&parent);
    let cancel = Cancel::default();
    let plan = Plan::import(&parent, false, &cancel).unwrap();
    assert_eq!(plan.name, "../../Новый мир");
    assert_eq!(plan.directory(), dir);
    assert_eq!(
        plan.target().unwrap().loader,
        Some("fabric:0.16.10".parse().unwrap())
    );
    assert_eq!(plan.target().unwrap().overrides.memory_mib, Some(6144));
    assert!(plan.has_cover());
    assert!(plan.skipped() >= 10);
    assert!(!format!("{plan:?}").contains("DO_NOT_LOG"));
    assert_eq!(plan.count(), plan.files().count() as u64);
    assert_eq!(
        plan.bytes(),
        plan.files().map(|(_, bytes)| bytes).sum::<u64>()
    );
    assert_eq!(snapshot(&parent), before);
    let root = tmp.path().join("LolyMC");
    let name = distinct_name(&plan.name, ["../../новый мир", "../../Новый мир (2)"]);
    let entry = created(&plan, &root, &name, false);
    assert_eq!(entry.name, "../../Новый мир (3)");
    assert!(entry.overrides.java.is_empty() && entry.overrides.jvm.is_empty());
    assert!(entry.overrides.profile.is_empty());
    let copy = instance_dir(&root, &entry).unwrap();
    assert_eq!(copy.parent(), Some(root.join("instances").as_path()));
    assert_eq!(entry.id.len(), 32);
    assert_eq!(entry.root, storage::path_string(&root).unwrap());
    assert!(!copy.join("saves/Logs/session.lock").exists());
    for name in [
        "saves/Logs/level.dat",
        "saves/Мой мир/region/r.0.0.mca",
        "screenshots/Фотография.PNG",
        "mods/добавка.jar",
        "options.txt",
        "config/mini.toml",
    ] {
        assert_eq!(
            fs::read(copy.join(name)).unwrap(),
            fs::read(dir.join(name)).unwrap(),
            "{name}"
        );
    }
    assert!(image::open(copy.join(".lolymc-cover.png")).is_ok());
    assert_eq!(fs::read_dir(copy.join("config")).unwrap().count(), 1);
    assert!(!copy.join("screenshots/run.cmd").exists());
    assert!(
        !snapshot(&copy)
            .values()
            .flatten()
            .any(|bytes| String::from_utf8_lossy(bytes).contains("DO_NOT_LOG"))
    );
    let inventory = content::scan(&root, &entry, &cancel).unwrap();
    assert_eq!(inventory.files[0].origin, Origin::Local);
    assert!(!inventory.can_undo);
    assert_eq!(storage::discover(&root).unwrap().0[0].id, entry.id);
    assert!(
        plan.apply(&root, "Другое имя", false, &cancel, |_| {})
            .is_err()
    );
    put(&copy, "saves/Logs/level.dat", b"changed copy");
    assert_eq!(snapshot(&parent), before);
}

#[test]
fn unsupported_legacy_and_opt_in_personal_export_do_not_create_installation_records() {
    for case in ["legacy", "unsupported", "corrupt", "voluntary"] {
        let tmp = tempdir().unwrap();
        let game = if case == "legacy" { "1.12.2" } else { "1.21.1" };
        let (parent, dir) = source(tmp.path(), "minecraft", game);
        match case {
            "unsupported" => put(
                &parent,
                "mmc-pack.json",
                r#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"custom.plugin","version":"1"}]}"#,
            ),
            "corrupt" => put(&parent, "mmc-pack.json", b"{"),
            _ => {}
        }
        let before = snapshot(&parent);
        let cancel = Cancel::default();
        let plan = Plan::import(&dir, case == "voluntary", &cancel).unwrap();
        assert!(plan.target().is_none());
        assert!(!plan.has_cover());
        assert!(plan.notes.iter().any(|s| s.contains("новой версии")));
        let root = tmp.path().join("Экспорт");
        let Outcome::Exported(copy) = plan.apply(&root, "", false, &cancel, |_| {}).unwrap() else {
            panic!()
        };
        assert_eq!(copy.parent(), Some(root.as_path()));
        assert!(copy.join("saves/Logs/level.dat").is_file());
        assert!(copy.join("screenshots/Фотография.PNG").is_file());
        assert!(!copy.join("saves/Logs/session.lock").exists());
        assert!(!copy.join("saves/Logs/serverconfig/client.toml").exists());
        assert!(!copy.join("config").exists());
        assert!(!copy.join("mods").exists());
        assert!(!copy.join("lolymc.instance.toml").exists());
        assert!(!root.join("instances").exists());
        assert_eq!(snapshot(&parent), before);
    }
}

#[test]
fn ambiguous_folders_require_explicit_selection_and_empty_exports_are_refused() {
    let tmp = tempdir().unwrap();
    let parent = tmp.path().join("instance");
    put(&parent, "instance.cfg", "name=Тест\nIntendedVersion=1.21.1");
    put(&parent, ".minecraft/options.txt", "fov=90");
    put(&parent, "minecraft/options.txt", "fov=100");
    let cancel = Cancel::default();
    assert!(Plan::import(&parent, false, &cancel).is_err());
    let src = parent.join("minecraft");
    let plan = Plan::import(&src, false, &cancel).unwrap();
    assert_eq!(plan.directory(), src);
    assert_eq!(plan.target().unwrap().version, "1.21.1");
    assert!(plan.target().unwrap().loader.is_none());
    let root = tmp.path().join("destination");
    let entry = created(&plan, &root, "Моя сборка", false);
    assert_eq!(
        fs::read(instance_dir(&root, &entry).unwrap().join("options.txt")).unwrap(),
        b"fov=100"
    );
    let empty = Plan::import(&src, true, &cancel).unwrap();
    assert!(empty.apply(&root, "", false, &cancel, |_| {}).is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn same_version_clone_keeps_local_overrides_content_origin_and_an_independent_world() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("old");
    let (entry, dir) = local(&root);
    let cancel = Cancel::default();
    let before = snapshot(&dir);
    let plan = Plan::duplicate(&root, &entry, entry.loader.clone(), &cancel).unwrap();
    assert_eq!(plan.source_entry(), Some((root.as_path(), &entry)));
    assert!(plan.has_cover());
    assert!(plan.incompatible().is_empty());
    let new_root = tmp.path().join("отдельная библиотека");
    let copy = created(&plan, &new_root, &plan.name, false);
    assert_ne!(copy.id, entry.id);
    assert_eq!(copy.root, storage::path_string(&new_root).unwrap());
    assert_eq!(copy.version, entry.version);
    assert_eq!(copy.loader, entry.loader);
    assert_eq!(copy.overrides, entry.overrides);
    assert_eq!(copy.group, entry.group);
    assert!(!copy.favorite);
    let copy_dir = instance_dir(&new_root, &copy).unwrap();
    for path in [
        "saves/Мир/level.dat",
        "config/options.cfg",
        "mods/off.jar.disabled",
        ".lolymc-cover.png",
    ] {
        assert_eq!(
            fs::read(copy_dir.join(path)).unwrap(),
            fs::read(dir.join(path)).unwrap()
        );
    }
    assert!(!copy_dir.join("saves/Мир/session.lock").exists());
    assert!(!copy_dir.join("logs/latest.log").exists());
    let inventory = content::scan(&new_root, &copy, &cancel).unwrap();
    assert_eq!(
        inventory.files[0].origin,
        Origin::CurseForge {
            project: 42,
            file: 10
        }
    );
    assert!(!inventory.can_undo);
    let recovered = storage::discover(&new_root).unwrap().0.remove(0);
    assert_eq!(recovered.id, copy.id);
    assert!(recovered.overrides.jvm.is_empty() && recovered.overrides.java.is_empty());
    put(&copy_dir, "saves/Мир/level.dat", "new world");
    fs::remove_file(copy_dir.join("mods/active.jar")).unwrap();
    assert_eq!(snapshot(&dir), before);
}

#[test]
fn changing_game_version_warns_only_about_new_incompatibilities_and_compares_the_result() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let (entry, dir) = local(root);
    put(
        &dir,
        "mods/old.jar",
        jar("old", serde_json::json!({"missing":"*"})),
    );
    put(
        &dir,
        "mods/works.jar",
        jar("works", serde_json::json!({"minecraft":">=1.20"})),
    );
    put(
        &dir,
        "mods/needs.jar",
        jar("needs", serde_json::json!({"sample":"*"})),
    );
    let before = snapshot(&dir);
    let cancel = Cancel::default();
    assert!(Plan::duplicate_as(root, &entry, "1.7.10", None, &cancel).is_err());
    let plan = Plan::duplicate_as(root, &entry, "1.21.4", entry.loader.clone(), &cancel).unwrap();
    assert_eq!(
        plan.incompatible().iter().collect::<Vec<_>>(),
        ["mods/active.jar"]
    );
    assert!(
        plan.issues
            .iter()
            .any(|i| i.code == Code::Version && i.path == "mods/active.jar")
    );
    assert!(
        plan.after_disabling
            .iter()
            .any(|i| i.code == Code::Missing && i.path == "mods/needs.jar")
    );
    assert!(
        !plan
            .after_disabling
            .iter()
            .any(|i| i.path == "mods/active.jar" && i.severity == Severity::Error)
    );
    let copied = created(&plan, root, "Обновление", true);
    let new = instance_dir(root, &copied).unwrap();
    assert_eq!(copied.version, "1.21.4");
    assert!(!new.join("mods/active.jar").exists());
    assert!(new.join("mods/active.jar.disabled").is_file());
    assert!(new.join("mods/off.jar.disabled").is_file());
    assert!(new.join("mods/works.jar").is_file());
    assert_eq!(
        content::scan(root, &copied, &cancel).unwrap().files[0].origin,
        Origin::CurseForge {
            project: 42,
            file: 10
        }
    );
    assert_eq!(snapshot(&dir), before);
}

#[test]
fn changing_loader_is_optional_never_clobbers_disabled_names_and_handles_vanilla() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let (entry, dir) = local(root);
    let cancel = Cancel::default();
    let neo = Some("neoforge:21.1.269".parse().unwrap());
    let incompatible = Plan::duplicate(root, &entry, neo.clone(), &cancel).unwrap();
    assert_eq!(incompatible.incompatible().len(), 1);
    assert!(
        incompatible
            .issues
            .iter()
            .any(|issue| issue.code == Code::Loader)
    );
    let before = snapshot(&dir);
    let keep = created(&incompatible, root, "Тест", false);
    assert_eq!(keep.loader, neo);
    assert!(
        instance_dir(root, &keep)
            .unwrap()
            .join("mods/active.jar")
            .exists()
    );
    let vanilla = Plan::duplicate(root, &entry, None, &cancel).unwrap();
    assert_eq!(vanilla.incompatible().len(), 1);
    let off = created(&vanilla, root, "Без загрузчика", true);
    assert!(off.loader.is_none());
    assert!(
        instance_dir(root, &off)
            .unwrap()
            .join("mods/active.jar.disabled")
            .exists()
    );
    assert_eq!(snapshot(&dir), before);
    put(
        &dir,
        "mods/active.jar.disabled",
        jar("spare", serde_json::json!({})),
    );
    let conflict = Plan::duplicate(root, &entry, None, &cancel).unwrap();
    assert!(conflict.incompatible().is_empty());
    assert!(
        conflict
            .notes
            .iter()
            .any(|note| note.contains("active.jar.disabled"))
    );
    let copy = created(&conflict, root, "Конфликт имён", true);
    for path in ["mods/active.jar", "mods/active.jar.disabled"] {
        assert_eq!(
            fs::read(instance_dir(root, &copy).unwrap().join(path)).unwrap(),
            fs::read(dir.join(path)).unwrap()
        );
    }
}

#[test]
fn loader_version_changes_respect_mod_requirements_even_with_the_same_kind() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let (entry, dir) = local(root);
    put(
        &dir,
        "mods/recent.jar",
        jar("latest", serde_json::json!({"fabricloader":">=0.16.0"})),
    );
    let plan = Plan::duplicate(
        root,
        &entry,
        Some("fabric:0.15.0".parse().unwrap()),
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(
        plan.incompatible().iter().collect::<Vec<_>>(),
        ["mods/recent.jar"]
    );
}

#[test]
fn cancellation_before_preview_mid_copy_and_before_publish_never_exposes_partial_instances() {
    let tmp = tempdir().unwrap();
    let (parent, _) = source(tmp.path(), ".minecraft", "1.21.1");
    let before = snapshot(&parent);
    let stopped = Cancel::default();
    stopped.request();
    assert!(Plan::import(&parent, false, &stopped).is_err());
    let plan = Plan::import(&parent, false, &Cancel::default()).unwrap();
    let root = tmp.path().join("destination");
    for when in [0, plan.bytes()] {
        let cancel = Cancel::default();
        assert!(
            plan.apply(&root, "Попытка", false, &cancel, |event| {
                if event.done == when {
                    cancel.request();
                }
            })
            .is_err()
        );
        assert!(cancel.check().is_err());
        unpublished(&root);
        assert_eq!(snapshot(&parent), before);
    }
    created(&plan, &root, "Повтор", false);
    assert_eq!(snapshot(&parent), before);
}

#[test]
fn changes_to_metadata_in_preview_or_during_copy_and_active_world_locks_abort() {
    let tmp = tempdir().unwrap();
    let (parent, dir) = source(tmp.path(), "minecraft", "1.21.1");
    let root = tmp.path().join("destination");
    let cancel = Cancel::default();
    let plan = Plan::import(&parent, false, &cancel).unwrap();
    let busy = exclusive(&dir.join("saves/Logs/session.lock")).unwrap();
    assert!(
        plan.apply(&root, &plan.name, false, &cancel, |_| {})
            .is_err()
    );
    drop(busy);
    unpublished(&root);
    let cfg = fs::read(parent.join("instance.cfg")).unwrap();
    put(&parent, "instance.cfg", "name=new");
    assert!(
        plan.apply(&root, &plan.name, false, &cancel, |_| {})
            .is_err()
    );
    unpublished(&root);
    put(&parent, "instance.cfg", cfg);
    assert!(
        plan.apply(&root, &plan.name, false, &cancel, |event| {
            if event.done == event.total {
                put(&parent, "mmc-pack.json", "{}");
            }
        })
        .is_err()
    );
    unpublished(&root);
    assert_eq!(fs::read(parent.join("mmc-pack.json")).unwrap(), b"{}");
}

#[test]
fn edited_managed_files_and_settings_cannot_bypass_preview_with_unchanged_timestamps() {
    for file in ["mods/добавка.jar", "config/mini.toml"] {
        let tmp = tempdir().unwrap();
        let (parent, dir) = source(tmp.path(), "minecraft", "1.21.1");
        let root = tmp.path().join("destination");
        let cancel = Cancel::default();
        let plan = Plan::import(&parent, false, &cancel).unwrap();
        let path = dir.join(file);
        let stamp = path.metadata().unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes[0] ^= 1;
        fs::write(&path, &bytes).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(stamp.modified().unwrap())
            .unwrap();
        assert!(
            plan.apply(&root, &plan.name, false, &cancel, |_| {})
                .is_err(),
            "{file}"
        );
        unpublished(&root);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn stale_local_record_busy_instance_and_pending_transactions_are_not_copied() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let (mut entry, dir) = local(root);
    let cancel = Cancel::default();
    let busy = exclusive(&dir.join(".lolymc.lock")).unwrap();
    assert!(Plan::duplicate(root, &entry, None, &cancel).is_err());
    drop(busy);
    let plan = Plan::duplicate(root, &entry, None, &cancel).unwrap();
    entry.name = "Изменённая".into();
    write_record(root, &entry).unwrap();
    assert!(
        plan.apply(root, &plan.name, false, &cancel, |_| {})
            .is_err()
    );
    assert_eq!(storage::discover(root).unwrap().0.len(), 1);
    put(&dir, ".lolymc-content/journal.json", "pending");
    assert!(Plan::duplicate(root, &entry, None, &cancel).is_err());
    assert_eq!(
        fs::read(dir.join(".lolymc-content/journal.json")).unwrap(),
        b"pending"
    );
}

#[test]
fn nested_roots_invalid_names_and_occupied_destination_are_rejected_without_overwrite() {
    let tmp = tempdir().unwrap();
    let (parent, dir) = source(tmp.path(), "minecraft", "1.21.1");
    let cancel = Cancel::default();
    let plan = Plan::import(&parent, false, &cancel).unwrap();
    let before = snapshot(&parent);
    let root = tmp.path().join("destination");
    for invalid in [
        parent.clone(),
        dir.join("new"),
        parent.join("new/folder"),
        PathBuf::from("relative"),
        root.join("../new"),
    ] {
        assert!(
            plan.apply(&invalid, "test", false, &cancel, |_| {})
                .is_err()
        );
    }
    assert!(plan.apply(&root, "", false, &cancel, |_| {}).is_err());
    assert!(
        plan.apply(&root, &"Ж".repeat(81), false, &cancel, |_| {})
            .is_err()
    );
    assert!(!root.exists());
    let dest = instance_dir(&root, plan.target().unwrap()).unwrap();
    put(&dest, "sentinel", "original");
    assert!(plan.apply(&root, "test", false, &cancel, |_| {}).is_err());
    assert_eq!(fs::read(dest.join("sentinel")).unwrap(), b"original");
    assert_eq!(snapshot(&parent), before);
}

#[cfg(unix)]
#[test]
fn symlinked_sources_and_nested_destinations_are_rejected() {
    use std::os::unix::fs::symlink;
    let tmp = tempdir().unwrap();
    let (parent, dir) = source(tmp.path(), "minecraft", "1.21.1");
    let cancel = Cancel::default();
    let plan = Plan::import(&parent, false, &cancel).unwrap();
    let alias = tmp.path().join("alias");
    symlink(&parent, &alias).unwrap();
    assert!(
        plan.apply(&alias.join("new"), "test", false, &cancel, |_| {})
            .is_err()
    );
    assert!(!parent.join("new").exists());
    assert!(Plan::import(&alias, false, &cancel).is_err());
    symlink(tmp.path(), dir.join("config/link")).unwrap();
    assert!(Plan::import(&parent, false, &cancel).is_err());
}

#[test]
fn the_normalized_cover_shown_in_review_must_still_match_at_publication() {
    let tmp = tempdir().unwrap();
    let (parent, _) = source(tmp.path(), "minecraft", "1.21.1");
    let icon = parent.join("icon.png");
    let paint = |rgb| {
        image::RgbImage::from_pixel(16, 16, image::Rgb(rgb))
            .save(&icon)
            .unwrap()
    };
    paint([80u8, 120, 255]);
    let cancel = Cancel::default();
    let plan = Plan::import(&parent, false, &cancel).unwrap();
    assert!(plan.cover_bytes() > 0);
    let preview = plan.foreign_preview().unwrap();
    assert_eq!(preview.get_pixel(0, 0).0, [80, 120, 255, 255]);
    paint([140, 60, 30]);
    let root = tmp.path().join("new");
    assert!(
        plan.apply(&root, "Проверка", false, &cancel, |_| {})
            .is_err()
    );
    unpublished(&root);
    let refreshed = Plan::import(&parent, false, &cancel).unwrap();
    assert_eq!(
        refreshed.foreign_preview().unwrap().get_pixel(0, 0).0,
        [140, 60, 30, 255]
    );
    let entry = created(&refreshed, &root, "Проверка", false);
    assert_eq!(
        image::open(
            instance_dir(&root, &entry)
                .unwrap()
                .join(".lolymc-cover.png")
        )
        .unwrap()
        .into_rgba8()
        .get_pixel(0, 0)
        .0,
        [140, 60, 30, 255]
    );
}

#[test]
fn destination_instances_folder_cannot_be_the_foreign_source_even_if_root_is_outside() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let parent = root.join("instances");
    put(
        &parent,
        "instance.cfg",
        "name=external\nIntendedVersion=1.21.1",
    );
    put(&parent, ".minecraft/options.txt", "fov=80");
    let before = snapshot(&parent);
    let cancel = Cancel::default();
    let plan = Plan::import(&parent, false, &cancel).unwrap();
    assert!(
        plan.apply(root, "Проверка", false, &cancel, |_| {})
            .is_err()
    );
    assert_eq!(snapshot(&parent), before);
}

#[test]
fn new_ambiguous_directory_invalidates_a_parent_selection_without_touching_either_tree() {
    let tmp = tempdir().unwrap();
    let (parent, _) = source(tmp.path(), ".minecraft", "1.21.1");
    let cancel = Cancel::default();
    let plan = Plan::import(&parent, false, &cancel).unwrap();
    put(&parent, "minecraft/options.txt", "fov=90");
    let before = snapshot(&parent);
    let root = tmp.path().join("new");
    assert!(
        plan.apply(&root, "Проверка", false, &cancel, |_| {})
            .is_err()
    );
    assert_eq!(snapshot(&parent), before);
    assert!(!root.exists());
}
