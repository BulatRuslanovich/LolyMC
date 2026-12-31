use lolymc_runtime::{
    content::{self, Code, Input, Kind, Operation, Origin},
    launch::Cancel,
    storage::{Entry, exclusive, instance_dir, write_record},
};
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(vec![]));
    for (name, data) in files {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}
fn make(root: &Path) -> Entry {
    let mut entry = Entry::new("one".into(), "Тест".into(), "1.21.1".into());
    entry.loader = Some("fabric:0.20.1".parse().unwrap());
    write_record(root, &entry).unwrap();
    entry
}
fn jar(id: &str) -> Vec<u8> {
    zip(&[(
        "fabric.mod.json",
        format!(r#"{{"id":"{id}","version":"1"}}"#).as_bytes(),
    )])
}
#[test]
fn preview_then_apply_toggle_remove_and_undo_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let entry = make(root);
    let cancel = Cancel::default();
    let source = root.join("Тест мода.jar");
    let bytes = jar("hello");
    fs::write(&source, &bytes).unwrap();
    let dir = instance_dir(root, &entry).unwrap();
    let world = dir.join("saves/one");
    fs::create_dir_all(&world).unwrap();
    fs::write(world.join("level.dat"), b"unchanged").unwrap();
    let plan = content::prepare(
        root,
        &entry,
        Operation::Add(vec![Input::local(source.clone())]),
        &cancel,
    )
    .unwrap();
    assert!(!dir.join("mods").exists());
    assert_eq!(plan.additions().next().unwrap().path, "mods/Тест мода.jar");
    assert!(plan.issues.is_empty());
    plan.apply(&cancel).unwrap();
    assert!(plan.apply(&cancel).is_err());
    let inv = content::scan(root, &entry, &cancel).unwrap();
    let item = &inv.files[0];
    assert!(inv.can_undo && item.enabled && !item.modified);
    assert_eq!(item.metadata.id.as_deref(), Some("hello"));
    assert_eq!(item.origin, Origin::Local);
    assert!(
        fs::read_to_string(dir.join(".lolymc-content/state.json"))
            .unwrap()
            .contains("\"version\":\"1\"")
    );
    let apply = |op| {
        content::prepare(root, &entry, op, &cancel)
            .unwrap()
            .apply(&cancel)
            .unwrap()
    };
    apply(Operation::Toggle(item.path.clone()));
    let disabled = format!("{}.disabled", item.path);
    assert!(!dir.join(&item.path).exists());
    assert_eq!(fs::read(dir.join(&disabled)).unwrap(), bytes);
    apply(Operation::Remove(disabled.clone()));
    assert!(!dir.join(&disabled).exists());
    apply(Operation::Undo);
    assert_eq!(fs::read(dir.join(&disabled)).unwrap(), bytes);
    assert_eq!(fs::read(source).unwrap(), bytes);
    assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"unchanged");
}
#[test]
fn active_game_modification_and_changed_input_block_writes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let entry = make(root);
    let cancel = Cancel::default();
    let dir = instance_dir(root, &entry).unwrap();
    let source = root.join("a.jar");
    fs::write(&source, jar("first")).unwrap();
    let install = || {
        content::prepare(
            root,
            &entry,
            Operation::Add(vec![Input::local(source.clone())]),
            &cancel,
        )
    };
    let guard = exclusive(&dir.join(".lolymc.lock")).unwrap();
    assert!(install().is_err());
    drop(guard);
    let plan = install().unwrap();
    fs::write(&source, jar("second")).unwrap();
    assert!(plan.apply(&cancel).is_err());
    assert!(!dir.join("mods/a.jar").exists());
    install().unwrap().apply(&cancel).unwrap();
    assert!(install().is_err());
    let removal = content::prepare(
        root,
        &entry,
        Operation::Remove("mods/a.jar".into()),
        &cancel,
    )
    .unwrap();
    fs::write(dir.join("mods/a.jar"), jar("third")).unwrap();
    assert!(removal.apply(&cancel).is_err());
    let inv = content::scan(root, &entry, &cancel).unwrap();
    assert!(inv.files[0].modified && !inv.can_undo);
    let replace = Input::local(source).replacing("mods/a.jar".into());
    assert!(content::prepare(root, &entry, Operation::Add(vec![replace]), &cancel).is_err());
    assert!(content::prepare(root, &entry, Operation::Undo, &cancel).is_err());
    assert_eq!(fs::read(dir.join("mods/a.jar")).unwrap(), jar("third"));
}
#[test]
fn detects_zip_kinds_and_nested_mod_dependencies_without_execution() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let entry = make(root);
    let cancel = Cancel::default();
    let mut inputs = vec![];
    for (name,data) in [
        ("shader.zip",zip(&[("shaders/test.fsh",b"shader")])),
        ("resources.zip",zip(&[("pack.mcmeta",br#"{"pack":{"pack_format":34}}"#)])),
        ("both.zip",zip(&[("pack.mcmeta",br#"{"pack":{}}"#),("shaders/x",b"x")])),
        ("outer.jar",zip(&[
            ("fabric.mod.json",br#"{"id":"outer","jars":[{"file":"libs/inner.jar"}],"depends":{"inner":"*","other":"*"},"entrypoints":{"main":["NoSuchClass"]}}"#),
            ("libs/inner.jar",&jar("inner"))
        ])),
    ]{
        fs::write(root.join(name),data).unwrap();
        inputs.push(Input::local(root.join(name)));
    }
    assert_eq!(content::identify(&mut inputs, &cancel).unwrap(), [2]);
    assert_eq!(inputs[0].kind, Some(Kind::ShaderPack));
    assert_eq!(inputs[1].kind, Some(Kind::ResourcePack));
    inputs[2].kind = Some(Kind::ResourcePack);
    let plan = content::prepare(root, &entry, Operation::Add(inputs), &cancel).unwrap();
    let missing = plan
        .issues
        .iter()
        .filter(|i| i.code == Code::Missing)
        .collect::<Vec<_>>();
    assert_eq!(missing.len(), 1);
    assert!(missing[0].message.contains("other"));
    plan.apply(&cancel).unwrap();
    let inv = content::scan(root, &entry, &cancel).unwrap();
    assert_eq!(inv.files.len(), 4);
    assert!(inv.files[0].metadata.mods[1].embedded);
    assert_eq!(inv.files[2].metadata.pack_format, Some(34));
}

#[test]
fn dropped_zips_route_packs_separately_from_content() {
    let tmp = tempfile::tempdir().unwrap();
    let cancel = Cancel::default();
    let path = tmp.path().join("pack.zip");
    let local = || Input::local(path.clone());
    for index in ["manifest.json", "modrinth.index.json"] {
        fs::write(&path, zip(&[(index, b"{}")])).unwrap();
        assert_eq!(
            content::classify(&mut [local()], &cancel).unwrap(),
            content::Selection::Modpack(path.clone())
        );
        assert!(content::identify(&mut [local()], &cancel).is_err());
        assert!(content::classify(&mut [local(), local()], &cancel).is_err());
        assert!(
            content::classify(
                &mut [local().replacing("resourcepacks/test.zip".into())],
                &cancel
            )
            .is_err()
        );
    }
    fs::write(
        &path,
        zip(&[("manifest.json", b"{}"), ("pack.mcmeta", b"{}")]),
    )
    .unwrap();
    let mut inputs = [local()];
    assert!(matches!(
        content::classify(&mut inputs, &cancel).unwrap(),
        content::Selection::Content { ambiguous } if ambiguous.is_empty()
    ));
    assert_eq!(inputs[0].kind, Some(Kind::ResourcePack));
}

#[test]
fn external_scan_neither_reads_nor_creates_launcher_state() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Игровая папка");
    let entry = make(tmp.path());
    fs::create_dir_all(dir.join("mods")).unwrap();
    let file = dir.join("mods/example.jar");
    fs::write(&file, jar("example")).unwrap();
    let cancel = Cancel::default();
    let scan = || content::scan_external(&dir, &entry, &cancel).unwrap();
    let inv = scan();
    assert_eq!(inv.files.len(), 1);
    assert_eq!(inv.files[0].origin, Origin::Local);
    assert_eq!(inv.files[0].metadata.id.as_deref(), Some("example"));
    assert!(!inv.can_undo);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::create_dir(dir.join(".lolymc-content")).unwrap();
    let foreign = [
        ".lolymc-content/state.json",
        ".lolymc-content/journal.json",
        ".lolymc-mods-restore",
    ];
    for path in foreign {
        fs::write(dir.join(path), b"foreign").unwrap();
    }
    assert_eq!(scan().files, inv.files);
    for path in foreign {
        assert_eq!(fs::read(dir.join(path)).unwrap(), b"foreign");
    }
    assert_eq!(fs::read(file).unwrap(), jar("example"));
    assert!(!dir.join(".lolymc.lock").exists());
    #[cfg(unix)]
    {
        let link = tmp.path().join("linked");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(content::scan_external(&link, &entry, &cancel).is_err());
        std::os::unix::fs::symlink(&dir, dir.join("resourcepacks")).unwrap();
        assert!(content::scan_external(&dir, &entry, &cancel).is_err());
    }
}

#[test]
fn failed_batch_restores_original_and_keeps_external_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let entry = make(root);
    let cancel = Cancel::default();
    let dir = instance_dir(root, &entry).unwrap();
    fs::create_dir_all(dir.join("mods/z.jar")).unwrap();
    fs::write(dir.join("mods/z.jar/user"), b"protected").unwrap();
    fs::write(dir.join("mods/a.jar"), jar("old")).unwrap();
    fs::write(root.join("a.jar"), jar("new")).unwrap();
    fs::write(root.join("z.jar"), jar("z")).unwrap();
    let plan = content::prepare(
        root,
        &entry,
        Operation::Add(vec![
            Input::local(root.join("a.jar")).replacing("mods/a.jar".into()),
            Input::local(root.join("z.jar")),
        ]),
        &cancel,
    )
    .unwrap();
    assert!(plan.apply(&cancel).is_err());
    assert_eq!(fs::read(dir.join("mods/a.jar")).unwrap(), jar("old"));
    assert_eq!(fs::read(dir.join("mods/z.jar/user")).unwrap(), b"protected");
    assert!(!dir.join(".lolymc-content/journal.json").exists());
}

#[test]
fn manual_edit_keeps_its_provenance_and_protection_across_toggle_remove_and_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let entry = make(root);
    let cancel = Cancel::default();
    let dir = instance_dir(root, &entry).unwrap();
    let path = "mods/managed.jar";
    let disabled = format!("{path}.disabled");
    let origin = Origin::Modrinth {
        project: "example".into(),
        version: "original".into(),
        url: "https://cdn.modrinth.com/data/example/versions/original/managed.jar".into(),
    };
    fs::create_dir_all(dir.join("mods")).unwrap();
    fs::write(dir.join(path), jar("original")).unwrap();
    content::record_import(&dir, [(path.to_owned(), origin.clone())].into(), &cancel).unwrap();
    let scan = || content::scan(root, &entry, &cancel).unwrap();
    let prepare = |op| content::prepare(root, &entry, op, &cancel);
    let original = scan().files.remove(0);
    assert!(!original.modified);
    let edited = zip(&[("fabric.mod.json", br#"{"id":"edited","version":"2"}"#)]);
    fs::write(dir.join(path), &edited).unwrap();

    let preview = prepare(Operation::Toggle(path.into())).unwrap();
    let old = preview.originals().next().unwrap();
    let new = preview.additions().next().unwrap();
    assert!(old.modified && new.modified);
    assert_eq!(old.origin, origin);
    assert_eq!(new.origin, old.origin);
    assert_eq!(new.sha256, old.sha256);
    assert_eq!(new.replaces.as_deref(), Some(path));
    assert_eq!(new.path, disabled);
    preview.apply(&cancel).unwrap();

    let disabled_item = scan().files.remove(0);
    assert!(disabled_item.modified && !disabled_item.enabled);
    assert_eq!(disabled_item.origin, origin);
    assert_eq!(disabled_item.metadata.version.as_deref(), Some("2"));
    fs::write(root.join("other.jar"), jar("other")).unwrap();
    let replace = || {
        Operation::Add(vec![
            Input::local(root.join("other.jar")).replacing(disabled.clone()),
        ])
    };
    assert!(prepare(replace()).is_err());
    let undo = prepare(Operation::Undo).unwrap();
    assert_eq!(
        undo.additions().next().unwrap().replaces.as_ref(),
        Some(&disabled)
    );
    undo.apply(&cancel).unwrap();
    assert!(scan().files[0].modified);
    prepare(Operation::Undo).unwrap().apply(&cancel).unwrap();
    assert_eq!(scan().files[0], disabled_item);
    prepare(Operation::Remove(disabled.clone()))
        .unwrap()
        .apply(&cancel)
        .unwrap();
    let restore = prepare(Operation::Undo).unwrap();
    assert!(restore.additions().next().unwrap().modified);
    restore.apply(&cancel).unwrap();
    assert_eq!(scan().files[0], disabled_item);
    assert_eq!(fs::read(dir.join(&disabled)).unwrap(), edited);
    assert!(prepare(replace()).is_err());
    fs::write(dir.join(&disabled), jar("original")).unwrap();
    let restored = scan().files.remove(0);
    assert_eq!(restored.sha256, original.sha256);
    assert!(!restored.modified);
    assert_eq!(restored.origin, origin);
}

#[test]
fn local_add_reserves_both_toggle_names_and_links_renamed_updates_to_the_original() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let entry = make(root);
    let cancel = Cancel::default();
    let dir = instance_dir(root, &entry).unwrap();
    fs::create_dir_all(dir.join("mods")).unwrap();
    let old = "mods/old.jar.disabled";
    fs::write(dir.join(old), jar("old")).unwrap();
    fs::write(root.join("Old.JAR"), jar("second")).unwrap();
    fs::write(root.join("new.jar"), jar("new")).unwrap();
    let prepare = |op| content::prepare(root, &entry, op, &cancel);
    assert!(prepare(Operation::Add(vec![Input::local(root.join("Old.JAR"))])).is_err());
    let plan = prepare(Operation::Add(vec![
        Input::local(root.join("new.jar")).replacing(old.into()),
    ]))
    .unwrap();
    let new = plan.additions().next().unwrap();
    assert_eq!(new.path, "mods/new.jar.disabled");
    assert_eq!(new.replaces.as_deref(), Some(old));
    plan.apply(&cancel).unwrap();
    let undo = prepare(Operation::Undo).unwrap();
    let restored = undo.additions().next().unwrap();
    assert_eq!(restored.path, old);
    assert_eq!(restored.replaces, Some(new.path));
    undo.apply(&cancel).unwrap();
    assert_eq!(fs::read(dir.join(old)).unwrap(), jar("old"));
}

#[test]
fn offline_icons_are_bounded_and_invalidated_on_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let entry = make(root);
    let dir = instance_dir(root, &entry).unwrap().join("mods");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("icon.jar");
    let descriptor =
        br#"{"id":"gallery","icon":"icon.png","description":"First revision","authors":["Sam"]}"#;
    let bytes = include_bytes!("../../../assets/lolymc.png");
    fs::write(
        &file,
        zip(&[("fabric.mod.json", descriptor), ("icon.png", bytes)]),
    )
    .unwrap();
    let scan = || {
        content::scan(root, &entry, &Cancel::default())
            .unwrap()
            .files
            .remove(0)
    };
    let original = scan();
    let read = |item: &content::Item, path: &str| {
        content::thumbnail(root, &entry, &item.path, &item.sha256, path)
    };
    let icon = read(&original, "icon.png").unwrap();
    assert!(icon.width() <= 96 && icon.height() <= 96);
    assert!(read(&original, "../icon.png").is_err());
    assert!(read(&original, "missing.png").is_err());
    let mut huge = Cursor::new(Vec::new());
    image::RgbaImage::new(1025, 1)
        .write_to(&mut huge, image::ImageFormat::Png)
        .unwrap();
    for invalid in [
        b"invalid".to_vec(),
        huge.into_inner(),
        vec![0; 1024 * 1024 + 1],
    ] {
        fs::write(
            &file,
            zip(&[("fabric.mod.json", descriptor), ("icon.png", &invalid)]),
        )
        .unwrap();
        let updated = scan();
        assert_eq!(
            updated.metadata.description.as_deref(),
            Some("First revision")
        );
        assert!(read(&updated, "icon.png").is_err());
    }
    fs::write(&file, jar("replacement")).unwrap();
    assert!(read(&original, "icon.png").is_err());
    let updated = scan();
    assert_eq!(updated.metadata.id.as_deref(), Some("replacement"));
    assert_ne!(original.sha256, updated.sha256);
    assert!(updated.metadata.description.is_none());
}
