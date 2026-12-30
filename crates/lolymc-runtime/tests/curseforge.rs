//! Offline CurseForge import. No provider credentials, network or executable JARs.
use lolymc_runtime::{
    content::{self, Origin},
    launch::{Cancel, Progress},
    packs::Plan,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn descriptor(id: &str) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    zip.start_file("fabric.mod.json", SimpleFileOptions::default())
        .unwrap();
    let data = json!({"schemaVersion": 1, "id": id, "version": "1.0"});
    zip.write_all(data.to_string().as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

fn package(source: &Path, files: Value) {
    fs::create_dir_all(source.join("overrides/config")).unwrap();
    fs::write(source.join("overrides/config/settings.txt"), b"local").unwrap();
    let manifest = json!({
        "manifestType": "minecraftModpack", "manifestVersion": 1,
        "name": "Offline", "version": "1",
        "minecraft": {"version":"1.21.1", "modLoaders":[{"id":"fabric-0.16.0","primary":true}]},
        "files": files
    });
    fs::write(source.join("manifest.json"), manifest.to_string()).unwrap();
}

fn offline(progress: Progress) {
    assert!(!matches!(progress, Progress::Download(_)));
}

#[test]
fn fully_local_package_matches_manifest_checksums_and_records_the_selected_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("pack");
    let folder = temp.path().join("files");
    let root = temp.path().join("library");
    let jar = descriptor("sample");
    let sha1 = lolymc_runtime::hash(&jar);
    let md5 = format!("{:x}", md5::Md5::digest(&jar));
    let sha256 = format!("{:x}", Sha256::digest(&jar));
    package(
        &source,
        json!([
            {"projectID":10,"fileID":11,"fileName":"one.jar","fileLength":jar.len(),
                "hashes":[{"algo":1,"value":sha1}, {"algo":2,"value":md5}]},
            {"projectID":12,"fileID":13,"required":false}
        ]),
    );
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("one.jar"), &jar).unwrap();
    let cancel = Cancel::default();
    let mut plan = Plan::inspect(&source, &cancel).unwrap();
    assert!(plan.files().all(|f| f.download.is_none()));
    let log = plan.save_missing(&root).unwrap();
    let hints: Value = serde_json::from_slice(&fs::read(&log).unwrap()).unwrap();
    assert_eq!(
        hints["curseforge"],
        json!([
            {"project":10,"file":11,"name":"one.jar","size":jar.len(),"sha1":sha1,"md5":md5}
        ])
    );
    assert_eq!(plan.find_files(&root, &folder, &cancel).unwrap(), 1);
    assert_eq!(plan.manual_sha256(0), Some(sha256.as_str()));
    assert_eq!(plan.manual_sha256(1), None);
    assert_eq!(plan.manual_sha256(usize::MAX), None);
    assert!(plan.missing().is_empty());
    let entry = plan.apply(&root, "Complete", 0, &cancel, offline).unwrap();
    assert!(!log.exists());
    let inventory = content::scan(&root, &entry, &cancel).unwrap();
    assert_eq!(inventory.files.len(), 1);
    assert_eq!(inventory.files[0].sha256, sha256);
    assert_eq!(
        inventory.files[0].origin,
        Origin::CurseForge {
            project: 10,
            file: 11
        }
    );
    assert_eq!(fs::read(folder.join("one.jar")).unwrap(), jar);
}

#[test]
fn id_only_file_stays_manual_even_if_a_saved_hint_claims_a_checksum() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("pack");
    let folder = temp.path().join("manual");
    let root = temp.path().join("library");
    let first = descriptor("first");
    let second = descriptor("second");
    package(
        &source,
        json!([
            {"projectID":1,"fileID":2,"fileName":"first.jar","sha1":lolymc_runtime::hash(&first)},
            {"projectID":3,"fileID":4}
        ]),
    );
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("first.jar"), &first).unwrap();
    fs::write(folder.join("second.jar"), &second).unwrap();
    let cancel = Cancel::default();
    let mut plan = Plan::inspect(&source, &cancel).unwrap();
    assert_eq!(plan.find_files(&root, &folder, &cancel).unwrap(), 1);
    let journal = plan.save_missing(&root).unwrap();
    assert!(
        plan.apply(&root, "Incomplete", 0, &cancel, offline)
            .is_err()
    );
    let mut hints: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    assert_eq!(hints["curseforge"], json!([{"project":3,"file":4}]));
    assert!(!hints.to_string().contains("https:"));
    assert!(!hints.to_string().contains("manual"));
    hints["curseforge"][0]["name"] = json!("second.jar");
    hints["curseforge"][0]["sha1"] = json!(lolymc_runtime::hash(&second));
    fs::write(&journal, hints.to_string()).unwrap();
    let mut again = Plan::inspect(&source, &cancel).unwrap();
    assert_eq!(again.find_files(&root, &folder, &cancel).unwrap(), 1);
    assert!(again.files().nth(1).unwrap().missing());
    assert!(again.manual_sha256(1).is_none());
    again
        .choose(1, &folder.join("second.jar"), &cancel)
        .unwrap();
    assert!(again.manual_sha256(1).is_some());
    again.clear_manual(1);
    assert!(again.manual_sha256(1).is_none());
    again
        .choose(1, &folder.join("second.jar"), &cancel)
        .unwrap();
    let entry = again.apply(&root, "Restored", 0, &cancel, offline).unwrap();
    let inventory = content::scan(&root, &entry, &cancel).unwrap();
    assert_eq!(inventory.files.len(), 2);
    assert_eq!(
        inventory.files[1].origin,
        Origin::CurseForge {
            project: 3,
            file: 4
        }
    );
    assert!(!journal.exists());
}
