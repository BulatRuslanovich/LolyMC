use lolymc_core::minecraft::Target;
use lolymc_runtime::{
    hash,
    vanilla::{check_files, unpack},
};
use serde_json::{Value, json};
use std::{fs, io::Write};

#[test]
fn verifies_libraries_client_index_and_objects() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut doc: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/vanilla.json")).unwrap();
    let digest = hash(b"test");
    doc["libraries"] = json!([{"downloads":{"artifact":{"path":"common.jar","sha1":digest}}}]);
    doc["downloads"]["client"]["sha1"] = json!(digest);
    let index = json!({"objects":{"key":{"hash":digest}}}).to_string();
    doc["assetIndex"]["sha1"] = json!(hash(index.as_bytes()));
    assert_eq!(
        check_files(root, Target::WindowsX64, &doc).unwrap().len(),
        3
    );
    let object = format!("assets/objects/{}/{digest}", &digest[..2]);
    for item in [
        "libraries/common.jar",
        "versions/fixture/fixture.jar",
        object.as_str(),
        "assets/indexes/fixture.json",
    ] {
        let p = root.join(item);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(
            p,
            if item.ends_with("json") {
                &index
            } else {
                "test"
            },
        )
        .unwrap();
    }
    assert!(
        check_files(root, Target::WindowsX64, &doc)
            .unwrap()
            .is_empty()
    );
    fs::write(root.join(object), "bad").unwrap();
    assert_eq!(
        check_files(root, Target::WindowsX64, &doc).unwrap().len(),
        1
    );
}
#[test]
fn native_archives_are_confined() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("archive.jar");
    let mut writer = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for name in [
        "META-INF/test.dll",
        "folder/test.dll",
        "test.txt",
        "../escape.dll",
    ] {
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"test").unwrap();
    }
    writer.finish().unwrap();
    let dest = tmp.path().join("output");
    assert!(unpack(&path, &dest).is_err());
    assert!(dest.join("folder/test.dll").exists());
    assert!(!dest.join("META-INF/test.dll").exists());
    assert!(!dest.join("test.txt").exists());
    assert!(!tmp.path().join("escape.dll").exists());
}
