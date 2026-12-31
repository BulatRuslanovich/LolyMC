use lolymc_core::{
    content::Origin,
    install::Checksum,
    packs::{Format, MAX_FILE, Paths},
};
use lolymc_runtime::{
    content, downloads,
    launch::{Cancel, Progress},
    packs::{Export, Inclusion, Plan},
    storage::{self, Entry, instance_dir},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    for (name, data) in entries {
        z.start_file(*name, SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}
fn mod_file() -> Vec<u8> {
    zip(&[(
        "fabric.mod.json",
        br#"{"schemaVersion":1,"id":"testing","name":"Testing","version":"1"}"#,
    )])
}
fn mr(files: Vec<Value>) -> Vec<u8> {
    json!({"formatVersion":1,"game":"minecraft","versionId":"one","name":"Example",
        "dependencies":{"minecraft":"1.21.1","fabric-loader":"0.16.0"},"files":files})
    .to_string()
    .into_bytes()
}
fn remote(name: &str, data: &[u8]) -> Value {
    json!({"path":name,"fileSize":data.len(),
        "hashes":{"sha1":lolymc_runtime::hash(data),"sha512":format!("{:x}",Sha512::digest(data))},
        "downloads":["https://cdn.modrinth.com/data/proj/versions/version/mod.jar"]})
}
fn cf(files: Vec<Value>) -> Vec<u8> {
    json!({"manifestType":"minecraftModpack","manifestVersion":1,"name":"Pack",
        "version":"2","minecraft":{"version":"1.21.1","modLoaders":[{"id":"neoforge-21.1.269","primary":true}]},
        "files":files}).to_string().into_bytes()
}
fn apply(plan: &Plan, root: &Path) -> Entry {
    plan.apply(
        root,
        &plan.description().name,
        0,
        &Cancel::default(),
        |_| {},
    )
    .unwrap()
}

#[test]
fn mrpack_client_overrides_skip_servers_and_commands() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("игра с пробелами.mrpack");
    let mut server = remote("mods/server.jar", b"ignored");
    server["env"] = json!({"client":"unsupported","server":"required"});
    let mut optional = remote("mods/optional.jar", b"optional");
    optional["env"] = json!({"client":"optional","server":"unsupported"});
    let body = zip(&[
        ("modrinth.index.json", &mr(vec![server, optional])),
        ("client-overrides/config/file.toml", b"client"),
        ("overrides/config/file.toml", b"base"),
        ("server-overrides/config/server.toml", b"server"),
        ("overrides/config/cmd.bat", b"exit 1"),
        ("overrides/config/secret.key", b"secret"),
        ("overrides/.lolymc-content/journal.json", b"bad"),
        ("overrides/lolymc.instance.toml", b"unsafe"),
        ("overrides/mods/test.jar", &mod_file()),
    ]);
    fs::write(&file, &body).unwrap();
    let plan = Plan::inspect(&file, &Cancel::default()).unwrap();
    assert_eq!(plan.description().format, Format::Modrinth);
    assert_eq!(plan.files().len(), 1);
    assert!(!plan.files().next().unwrap().selected);
    assert_eq!(plan.overrides().len(), 2);
    assert!(!root.join("instances").exists());
    let entry = apply(&plan, root);
    let another = apply(&plan, root);
    assert_ne!(entry.id, another.id);
    let dir = instance_dir(root, &entry).unwrap();
    assert_eq!(fs::read(dir.join("config/file.toml")).unwrap(), b"client");
    assert_eq!(entry.loader.as_ref().unwrap().version, "0.16.0");
    assert_eq!(fs::read(dir.join("mods/test.jar")).unwrap(), mod_file());
    for name in [
        "config/server.toml",
        "config/cmd.bat",
        "config/secret.key",
        "mods/server.jar",
        "mods/optional.jar",
        ".lolymc-content/journal.json",
    ] {
        assert!(!dir.join(name).exists(), "{name}");
    }
    assert_eq!(fs::read(&file).unwrap(), body);
    assert_eq!(storage::discover(root).unwrap().0.len(), 2);
}

#[test]
fn manual_curseforge_checks_metadata_preserves_sources_and_retries() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("pack");
    let root = temp.path().join("target");
    fs::create_dir_all(source.join("overrides/config")).unwrap();
    fs::write(source.join("overrides/config/options"), b"base").unwrap();
    let jar = mod_file();
    let file = source.join("test.jar");
    fs::write(&file, &jar).unwrap();
    let data = cf(vec![
        json!({"projectID":10,"fileID":11,"required":true,"fileName":"test.jar",
        "fileLength":jar.len(),"hashes":[{"algo":1,"value":lolymc_runtime::hash(&jar)}]}),
        json!({"projectID":12,"fileID":13,"required":false}),
    ]);
    fs::write(source.join("manifest.json"), &data).unwrap();
    let c = Cancel::default();
    let mut plan = Plan::inspect(&source, &c).unwrap();
    assert_eq!(plan.missing().len(), 1);
    assert!(plan.select(0, false).is_err());
    let info = plan.files().next().unwrap();
    assert!(
        info.remote
            .author_page()
            .unwrap()
            .ends_with("/projects/10/files/11")
    );
    let pending = plan.save_missing(&root).unwrap();
    let text = fs::read_to_string(&pending).unwrap();
    assert!(text.contains("test.jar"));
    assert!(!text.contains(source.to_str().unwrap()));
    assert!(plan.apply(&root, "Test", 0, &c, |_| {}).is_err());
    let wrong = source.join("another.jar");
    fs::write(&wrong, &jar).unwrap();
    assert!(plan.choose(0, &wrong, &c).is_err());
    let mut broken = jar.clone();
    broken[35] ^= 1;
    fs::write(&file, &broken).unwrap();
    assert!(plan.choose(0, &file, &c).is_err());
    fs::write(&file, &jar).unwrap();
    plan.choose(0, &file, &c).unwrap();
    assert!(plan.missing().is_empty());
    assert!(plan.choose(1, &file, &c).is_err()); // same destination
    fs::write(&file, &broken).unwrap();
    assert!(plan.apply(&root, "Test", 0, &c, |_| {}).is_err());
    assert!(storage::discover(&root).unwrap().0.is_empty());
    fs::write(&file, &jar).unwrap();
    let entry = apply(&plan, &root);
    assert!(!pending.exists());
    let inventory = content::scan(&root, &entry, &c).unwrap();
    assert_eq!(
        inventory.files[0].origin,
        Origin::CurseForge {
            project: 10,
            file: 11
        }
    );
    assert_eq!(entry.loader.unwrap().version, "21.1.269");
    assert_eq!(fs::read(source.join("manifest.json")).unwrap(), data);
}

#[test]
fn cached_remote_import_and_export_preserve_hashes_and_user_privacy() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = root.join("source.mrpack");
    let jar = mod_file();
    let meta = remote("mods/mod.jar", &jar);
    let sha512 = meta["hashes"]["sha512"].as_str().unwrap();
    let cache = root.join(".lolymc-packs/cache").join(sha512);
    fs::create_dir_all(cache.parent().unwrap()).unwrap();
    fs::write(&cache, &jar).unwrap();
    fs::write(
        &source,
        zip(&[
            ("modrinth.index.json", &mr(vec![meta.clone()])),
            ("overrides/config/normal.txt", b"ok"),
            ("overrides/saves/world/level.dat", b"world"),
            ("overrides/mods/private.jar", &jar),
        ]),
    )
    .unwrap();
    let c = Cancel::default();
    let entry = apply(&Plan::inspect(&source, &c).unwrap(), root);
    let dir = instance_dir(root, &entry).unwrap();
    fs::write(dir.join("config/passwords.json"), "private").unwrap();
    let data = Export::inspect(root, &entry, &c).unwrap();
    assert_eq!(data.files().len(), 3);
    let target = root.join("links.mrpack");
    data.save(&target, "2", Inclusion::default(), &c, |_| {})
        .unwrap();
    let round = Plan::inspect(&target, &c).unwrap();
    assert_eq!(round.files().len(), 1);
    assert_eq!(round.overrides().len(), 0);
    assert_eq!(round.description().loader, entry.loader);
    assert_eq!(
        round.files().next().unwrap().remote.expected(),
        vec![
            Checksum::Sha512(sha512.into()),
            Checksum::Sha1(lolymc_runtime::hash(&jar))
        ]
    );
    assert!(
        data.save(&target, "2", Inclusion::default(), &c, |_| {})
            .is_err()
    );
    let local = root.join("copy.mrpack");
    let all = Inclusion {
        local: true,
        settings: true,
    };
    data.save(&local, "2", all, &c, |_| {}).unwrap();
    let round = Plan::inspect(&local, &c).unwrap();
    let copy = instance_dir(root, &apply(&round, root)).unwrap();
    assert_eq!(fs::read(copy.join("mods/private.jar")).unwrap(), jar);
    assert_eq!(fs::read(copy.join("config/normal.txt")).unwrap(), b"ok");
    assert!(!copy.join("config/passwords.json").exists());
    assert!(!copy.join("saves").exists());
    fs::write(dir.join("mods/mod.jar"), b"changed").unwrap();
    let failed = root.join("changed.mrpack");
    assert!(data.save(&failed, "2", all, &c, |_| {}).is_err());
    assert!(!failed.exists());
    assert!(
        Export::inspect(root, &entry, &c)
            .unwrap()
            .files()
            .iter()
            .all(|f| f.url.is_none())
    );
}

#[test]
fn unsupported_hosts_can_only_be_supplied_manually_and_require_both_hashes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = root.join("one.mrpack");
    let jar = mod_file();
    let input = root.join("selected.jar");
    fs::write(&input, &jar).unwrap();
    let c = Cancel::default();
    let mut item = remote("mods/ok.jar", &jar);
    item["downloads"] = json!([
        "https://example.net/test.jar",
        "https://cdn.modrinth.com/test.jar?key=secret"
    ]);
    for key in ["sha1", "sha512"] {
        let mut bad = item.clone();
        bad["hashes"][key] = json!("0".repeat(if key == "sha1" { 40 } else { 128 }));
        fs::write(&path, zip(&[("modrinth.index.json", &mr(vec![bad]))])).unwrap();
        let mut plan = Plan::inspect(&path, &c).unwrap();
        assert_eq!(plan.missing(), ["mods/ok.jar"]);
        assert!(plan.choose(0, &input, &c).is_err());
    }
    fs::write(&path, zip(&[("modrinth.index.json", &mr(vec![item]))])).unwrap();
    let mut plan = Plan::inspect(&path, &c).unwrap();
    plan.choose(0, &input, &c).unwrap();
    let entry = apply(&plan, root);
    assert_eq!(
        content::scan(root, &entry, &c).unwrap().files[0].origin,
        Origin::Local
    );
}

#[test]
fn archives_reject_traversal_links_duplicates_and_oversized_members() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("source.zip");
    let data = cf(vec![]);
    let c = Cancel::default();
    for path in [
        "../escape",
        "overrides/../../tmp",
        "/root",
        "C:/tmp/file",
        "overrides/aux.txt",
        "overrides/config/a\\b",
        "overrides/config/./abc",
        "overrides//mods/a.jar",
    ] {
        fs::write(&file, zip(&[("manifest.json", &data), (path, b"bad")])).unwrap();
        assert!(Plan::inspect(&file, &c).is_err(), "{path}");
    }
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    z.start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    z.write_all(&data).unwrap();
    z.add_symlink(
        "overrides/config/evil",
        "../../../outside",
        SimpleFileOptions::default(),
    )
    .unwrap();
    fs::write(&file, z.finish().unwrap().into_inner()).unwrap();
    assert!(Plan::inspect(&file, &c).is_err());
    let mut bytes = zip(&[
        ("manifest.json", &data),
        ("overrides/config/x", b"a"),
        ("overrides/config/X", b"b"),
    ]);
    fs::write(&file, &bytes).unwrap();
    assert!(Plan::inspect(&file, &c).is_err());
    let needle = b"overrides/config/X";
    while let Some(i) = bytes.windows(needle.len()).position(|v| v == needle) {
        bytes[i + needle.len() - 1] = b'x';
    }
    fs::write(&file, &bytes).unwrap();
    assert!(Plan::inspect(&file, &c).is_err());
    assert!(
        Paths::default()
            .add("mods/huge.jar", false, MAX_FILE + 1)
            .is_err()
    );
    assert!(!temp.path().join("instances").exists());
}

#[test]
fn interruption_and_stale_preview_never_register_an_instance() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = root.join("pack.zip");
    let c = Cancel::default();
    let source = zip(&[
        ("manifest.json", &cf(vec![])),
        ("overrides/config/options", b"first"),
    ]);
    fs::write(&path, &source).unwrap();
    let plan = Plan::inspect(&path, &c).unwrap();
    let result = plan.apply(root, "name", 0, &c, |report| {
        if matches!(report, Progress::Stage(_)) {
            c.request()
        }
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), source);
    assert!(
        fs::read_dir(root.join("instances"))
            .unwrap()
            .next()
            .is_none()
    );
    fs::write(
        &path,
        zip(&[
            ("manifest.json", &cf(vec![])),
            ("overrides/config/options", b"other"),
        ]),
    )
    .unwrap();
    assert!(
        plan.apply(root, "name", 0, &Cancel::default(), |_| {})
            .is_err()
    );
    assert!(storage::discover(root).unwrap().0.is_empty());
    let sum = downloads::sha256(&path, &Cancel::default()).unwrap();
    assert_ne!(sum.hex(), "");
}

#[cfg(unix)]
#[test]
fn loose_package_cannot_follow_links_or_skip_copy_checks() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = root.join("manifest.json");
    fs::write(&path, cf(vec![])).unwrap();
    fs::create_dir_all(root.join("overrides/config")).unwrap();
    let target = root.join("overrides/config/x");
    fs::write(&target, b"first").unwrap();
    let c = Cancel::default();
    let plan = Plan::inspect(&path, &c).unwrap();
    fs::write(&target, b"other").unwrap();
    assert!(plan.apply(root, "test", 0, &c, |_| {}).is_err());
    fs::remove_file(&target).unwrap();
    symlink(&path, &target).unwrap();
    assert!(Plan::inspect(&path, &c).is_err());
    assert!(plan.apply(root, "test", 0, &c, |_| {}).is_err());
    assert!(storage::discover(root).unwrap().0.is_empty());
}

fn checklist(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn folder_recovery_requires_matching_hashes_and_keeps_id_only_files_manual() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("data");
    let downloads = temp.path().join("загрузки пользователя");
    fs::create_dir(&downloads).unwrap();
    let jar = mod_file();
    let md5 = format!("{:x}", md5::Md5::digest(&jar));
    let sha1 = lolymc_runtime::hash(&jar);
    let source = temp.path().join("pack.zip");
    let manifest = cf(vec![
        json!({"projectID":10,"fileID":11,"fileName":"one.jar","sha1":sha1,
            "hashes":[{"algo":2,"value":md5.to_uppercase()},{"algo":1,"value":sha1}]}),
        json!({"projectID":20,"fileID":21,"fileName":"two.jar"}),
        json!({"projectID":30,"fileID":31,"required":false}),
        json!({"projectID":40,"fileID":41}),
    ]);
    fs::write(&source, zip(&[("manifest.json", &manifest)])).unwrap();
    for file in ["one.jar", "two.jar", "three.jar", "four.jar"] {
        fs::write(downloads.join(file), &jar).unwrap();
    }
    let c = Cancel::default();
    let mut plan = Plan::inspect(&source, &c).unwrap();
    assert_eq!(plan.find_files(&root, &downloads, &c).unwrap(), 1);
    assert_eq!(plan.missing().len(), 2);
    assert!(!root.exists());
    plan.choose(1, &downloads.join("two.jar"), &c).unwrap();
    plan.choose(2, &downloads.join("three.jar"), &c).unwrap();
    let journal = plan.save_missing(&root).unwrap();
    let saved = checklist(&journal);
    assert_eq!(
        saved["remaining"],
        json!([plan.files().nth(3).unwrap().remote.label()])
    );
    assert_eq!(saved["optional"], json!([2]));
    assert_eq!(saved["approved"]["2"]["name"], "three.jar");
    assert!(!saved.to_string().contains("загрузки пользователя"));

    // A changed but still valid JAR must not inherit the earlier approval.
    let mut again = Plan::inspect(&source, &c).unwrap();
    fs::write(downloads.join("three.jar"), zip(&[("other.txt", b"new")])).unwrap();
    assert!(again.find_files(&root, &downloads, &c).is_err());
    assert!(again.files().all(|f| f.manual.is_none()));
    assert!(!again.files().nth(2).unwrap().selected);
    fs::write(downloads.join("three.jar"), &jar).unwrap();
    assert_eq!(again.find_files(&root, &downloads, &c).unwrap(), 3);
    assert_eq!(again.missing().len(), 1);
    assert!(again.files().nth(2).unwrap().selected);
    again.choose(3, &downloads.join("four.jar"), &c).unwrap();
    let entry = apply(&again, &root);
    assert_eq!(content::scan(&root, &entry, &c).unwrap().files.len(), 4);
    assert!(!journal.exists());
}

#[test]
fn curseforge_validates_both_checksums_even_when_sha1_matches() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("manifest.json");
    let input = temp.path().join("selected.jar");
    let jar = mod_file();
    fs::write(&input, &jar).unwrap();
    let sha1 = lolymc_runtime::hash(&jar);
    let mut item = json!({"projectID":1,"fileID":2,"fileName":"selected.jar","sha1":sha1,
        "hashes":[{"algo":2,"value":"0".repeat(32)}]});
    let c = Cancel::default();
    fs::write(&path, cf(vec![item.clone()])).unwrap();
    let mut plan = Plan::inspect(&path, &c).unwrap();
    assert!(
        plan.choose(0, &input, &c)
            .unwrap_err()
            .to_string()
            .contains("MD5")
    );
    assert_eq!(plan.missing().len(), 1);
    item["hashes"] = json!([{"algo":1,"value":"0".repeat(40)}]);
    fs::write(&path, cf(vec![item.clone()])).unwrap();
    assert!(Plan::inspect(&path, &c).is_err());
    item["hashes"] = json!([{"algo":2,"value":"invalid"}]);
    fs::write(&path, cf(vec![item])).unwrap();
    assert!(Plan::inspect(&path, &c).is_err());
}

#[test]
fn cancellation_retains_only_unverified_downloads_and_retries_offline() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = root.join("source.mrpack");
    let first = mod_file();
    let second = zip(&[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n")]);
    let a = remote("mods/one.jar", &first);
    let b = remote("mods/two.jar", &second);
    let cache = root.join(".lolymc-packs/cache");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join(a["hashes"]["sha512"].as_str().unwrap()), &first).unwrap();
    let missing = cache.join(b["hashes"]["sha512"].as_str().unwrap());
    fs::write(&missing, vec![0; second.len()]).unwrap();
    fs::write(&path, zip(&[("modrinth.index.json", &mr(vec![a, b]))])).unwrap();
    let c = Cancel::default();
    let plan = Plan::inspect(&path, &c).unwrap();
    let journal = plan.save_missing(root).unwrap();
    let error = plan
        .apply(root, "name", 0, &c, |progress| {
            if let Progress::Stage(_) = progress {
                c.request();
            }
        })
        .unwrap_err();
    assert_eq!(error.to_string(), "operation cancelled");
    assert_eq!(checklist(&journal)["remaining"], json!(["mods/two.jar"]));
    assert!(storage::discover(root).unwrap().0.is_empty());

    fs::write(&missing, &second).unwrap();
    let c = Cancel::default();
    let error = plan
        .apply(root, "name", 0, &c, |progress| {
            if let Progress::Stage(stage) = progress
                && stage.starts_with("Регистрация")
            {
                c.request();
            }
        })
        .unwrap_err();
    assert_eq!(error.to_string(), "operation cancelled");
    assert_eq!(checklist(&journal)["remaining"], json!([]));
    assert!(storage::discover(root).unwrap().0.is_empty());
    let created = apply(&plan, root);
    assert_eq!(
        fs::read(instance_dir(root, &created).unwrap().join("mods/two.jar")).unwrap(),
        second
    );
    assert!(!journal.exists());
}

#[test]
fn tampered_checklist_cannot_supply_external_paths_or_disable_validation() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("manifest.json");
    let root = temp.path().join("data");
    let folder = temp.path().join("files");
    fs::create_dir_all(&folder).unwrap();
    let path = temp.path().join("outside.jar");
    fs::write(&path, mod_file()).unwrap();
    fs::write(&source, cf(vec![json!({"projectID":1,"fileID":2})])).unwrap();
    let c = Cancel::default();
    let mut original = Plan::inspect(&source, &c).unwrap();
    original.choose(0, &path, &c).unwrap();
    let journal = original.save_missing(&root).unwrap();
    let saved = checklist(&journal);
    for value in [
        "../outside.jar",
        "C:/outside.jar",
        "a\\..\\outside.jar",
        "/tmp/outside.jar",
    ] {
        let mut modified = saved.clone();
        modified["approved"]["0"]["name"] = json!(value);
        fs::write(&journal, modified.to_string()).unwrap();
        let mut fresh = Plan::inspect(&source, &c).unwrap();
        assert!(fresh.find_files(&root, &folder, &c).is_err());
        assert_eq!(fresh.missing().len(), 1);
    }
    let mut foreign = saved;
    foreign["sha256"] = json!("0".repeat(64));
    fs::write(&journal, foreign.to_string()).unwrap();
    assert!(
        Plan::inspect(&source, &c)
            .unwrap()
            .find_files(&root, &folder, &c)
            .is_err()
    );
    assert_eq!(fs::read(path).unwrap(), mod_file());
}

#[test]
fn combined_layout_and_unknown_manual_destinations_obey_limits() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("pack.mrpack");
    let c = Cancel::default();
    for target in [
        "config/file.toml",
        "config/File.toml",
        "config/file.toml/child",
    ] {
        let index = mr(vec![remote(target, b"value")]);
        fs::write(
            &path,
            zip(&[
                ("modrinth.index.json", &index),
                ("overrides/config/file.toml", b"override"),
            ]),
        )
        .unwrap();
        assert!(Plan::inspect(&path, &c).is_err(), "{target}");
    }
    let mut second = remote("mods/b.jar", b"value");
    second["fileSize"] = json!(7);
    let index = mr(vec![remote("mods/a.jar", b"value"), second]);
    fs::write(&path, zip(&[("modrinth.index.json", &index)])).unwrap();
    assert!(Plan::inspect(&path, &c).is_err());
    let count = lolymc_core::packs::MAX_TOTAL / MAX_FILE + 1;
    let items = (1..=count)
        .map(|i| json!({"projectID":i,"fileID":i,"fileLength":MAX_FILE}))
        .collect();
    fs::write(&path, zip(&[("manifest.json", &cf(items))])).unwrap();
    assert!(Plan::inspect(&path, &c).is_err());
    assert!(!temp.path().join("instances").exists());
}

#[test]
fn export_respects_running_game_cancellation_and_changed_inputs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let item = Entry::new(storage::new_id(), "Пример".into(), "1.21".into());
    storage::write_record(root, &item).unwrap();
    let dir = instance_dir(root, &item).unwrap();
    fs::create_dir(dir.join("mods")).unwrap();
    fs::create_dir_all(dir.join("config/credentials")).unwrap();
    let jar = mod_file();
    fs::write(dir.join("mods/one.jar"), &jar).unwrap();
    fs::write(dir.join("mods/two.jar.disabled"), &jar).unwrap();
    fs::write(dir.join("config/credentials/local.json"), b"private").unwrap();
    fs::write(dir.join("config/main.toml"), b"before").unwrap();
    let c = Cancel::default();
    let review = Export::inspect(root, &item, &c).unwrap();
    assert_eq!(
        review
            .files()
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        ["config/main.toml", "mods/one.jar"]
    );
    let target = root.join("export.mrpack");
    let choice = Inclusion {
        local: true,
        settings: true,
    };
    let lock = storage::exclusive(&dir.join(".lolymc.lock")).unwrap();
    assert!(Export::inspect(root, &item, &c).is_err());
    assert!(review.save(&target, "1", choice, &c, |_| {}).is_err());
    drop(lock);
    assert!(
        review
            .save(&dir.join("self.mrpack"), "1", choice, &c, |_| {})
            .is_err()
    );
    assert!(!dir.join("self.mrpack").exists());
    let result = review.save(&target, "1", choice, &c, |_| c.request());
    assert_eq!(result.unwrap_err().to_string(), "operation cancelled");
    assert!(!target.exists());

    // A settings file with a different value and the same length is stale.
    fs::write(dir.join("config/main.toml"), b"change").unwrap();
    assert!(
        review
            .save(&target, "1", choice, &Cancel::default(), |_| {})
            .is_err()
    );
    assert!(!target.exists());
    assert_eq!(fs::read(dir.join("mods/one.jar")).unwrap(), jar);
}

#[test]
fn corrupted_override_crc_cannot_publish_a_partial_instance() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("pack.zip");
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    z.start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    z.write_all(&cf(vec![])).unwrap();
    z.start_file(
        "overrides/config/file",
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )
    .unwrap();
    z.write_all(b"unchanged").unwrap();
    let mut bytes = z.finish().unwrap().into_inner();
    let pos = bytes.windows(9).position(|s| s == b"unchanged").unwrap();
    bytes[pos] = b'x';
    fs::write(&source, &bytes).unwrap();
    let c = Cancel::default();
    let plan = Plan::inspect(&source, &c).unwrap();
    assert!(plan.apply(temp.path(), "Pack", 0, &c, |_| {}).is_err());
    assert!(storage::discover(temp.path()).unwrap().0.is_empty());
    assert_eq!(fs::read(&source).unwrap(), bytes);
}

#[test]
fn optional_manual_resource_and_shader_archives_have_distinct_destinations() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("manifest.json");
    let pack = temp.path().join("ресурсы.zip");
    let shader = temp.path().join("шейдеры.zip");
    fs::write(
        &source,
        cf(vec![
            json!({"projectID":10,"fileID":11,"required":false}),
            json!({"projectID":12,"fileID":13}),
        ]),
    )
    .unwrap();
    fs::write(
        &pack,
        zip(&[(
            "pack.mcmeta",
            br#"{"pack":{"pack_format":34,"description":"Test"}}"#,
        )]),
    )
    .unwrap();
    fs::write(&shader, zip(&[("shaders/test.fsh", b"// fixture")])).unwrap();
    let c = Cancel::default();
    let mut plan = Plan::inspect(&source, &c).unwrap();
    assert_eq!(
        plan.files()
            .next()
            .unwrap()
            .remote
            .project_page()
            .as_deref(),
        Some("https://www.curseforge.com/projects/10")
    );
    plan.choose(0, &pack, &c).unwrap();
    plan.choose(1, &shader, &c).unwrap();
    assert_eq!(
        plan.files().next().unwrap().manual,
        Some("resourcepacks/ресурсы.zip")
    );
    assert_eq!(
        plan.files().nth(1).unwrap().manual,
        Some("shaderpacks/шейдеры.zip")
    );
    plan.clear_manual(1);
    assert_eq!(plan.missing().len(), 1);
    plan.choose(1, &shader, &c).unwrap();
    plan.select(0, false).unwrap();
    let item = apply(&plan, temp.path());
    let dir = instance_dir(temp.path(), &item).unwrap();
    assert!(!dir.join("resourcepacks/ресурсы.zip").exists());
    assert_eq!(
        fs::read(dir.join("shaderpacks/шейдеры.zip")).unwrap(),
        fs::read(&shader).unwrap()
    );
}

#[test]
fn import_refuses_inconsistent_local_and_directory_names_before_review() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("pack.zip");
    let mut archive = zip(&[
        ("manifest.json", &cf(vec![])),
        ("overrides/config/settings.txt", b"custom"),
    ]);
    fs::write(&file, &archive).unwrap();
    let cancel = Cancel::default();
    Plan::inspect(&file, &cancel).unwrap();
    let entry = b"overrides/config/settings.txt";
    let at = archive
        .windows(entry.len())
        .position(|e| e == entry)
        .unwrap();
    archive[at + entry.len() - 1] = b'T';
    fs::write(&file, &archive).unwrap();
    assert!(Plan::inspect(&file, &cancel).is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
}

#[test]
#[ignore = "requires LOLYMC_TEST_VOLUME on an isolated 8–32 MiB test filesystem"]
fn disk_full_during_extraction_preserves_source_and_allows_retry() {
    let volume = std::env::var_os("LOLYMC_TEST_VOLUME").expect("missing test volume");
    let temp = tempfile::tempdir_in(volume).unwrap();
    let root = temp.path();
    assert!((8 * 1024 * 1024..=32 * 1024 * 1024).contains(&fs2::total_space(root).unwrap()));
    let source = zip(&[
        ("manifest.json", &cf(vec![])),
        ("overrides/config/data", &vec![0x42; 1024 * 1024]),
    ]);
    let file = root.join("pack.zip");
    fs::write(&file, &source).unwrap();
    let cancel = Cancel::default();
    let plan = Plan::inspect(&file, &cancel).unwrap();
    let pressure = root.join("pressure");
    let error = plan
        .apply(root, "name", 0, &cancel, |event| {
            if matches!(event, Progress::Stage(_)) && !pressure.exists() {
                let bytes = fs2::available_space(root)
                    .unwrap()
                    .checked_sub(128 * 1024)
                    .unwrap();
                fs::write(&pressure, vec![0x51; bytes as usize]).unwrap();
            }
        })
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<std::io::Error>().map(|e| e.kind()),
        Some(std::io::ErrorKind::StorageFull),
        "{error}"
    );
    fs::remove_file(pressure).unwrap();
    assert_eq!(fs::read(&file).unwrap(), source);
    assert!(
        fs::read_dir(root.join("instances"))
            .unwrap()
            .next()
            .is_none()
    );
    let entry = apply(&plan, root);
    assert_eq!(
        fs::read(instance_dir(root, &entry).unwrap().join("config/data")).unwrap(),
        vec![0x42; 1024 * 1024]
    );
}
