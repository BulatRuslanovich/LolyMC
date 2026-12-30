use super::*;
use crate::{
    content::{Inventory, Item, Metadata},
    loader::Loader,
};
use serde_json::{Value, json};

fn fabric() -> Target {
    let mut entry = Entry::new("one".into(), "Example".into(), "1.21".into());
    entry.loader = Some(Loader::new(LoaderKind::Fabric, "0.16").unwrap());
    Target::from_entry(&entry).unwrap()
}
use crate::loader::Kind as LoaderKind;

fn project(id: &str) -> Project {
    serde_json::from_value(json!({"project_id":id,"project_type":"mod","title":id,"description":"", "client_side":"required"})).unwrap()
}

fn version(project: &str, id: &str, deps: Value) -> Value {
    json!({
        "id":id, "project_id":project, "version_number":"1.0", "version_type":"release",
        "date_published":"2026-01-01T10:00:00Z", "status":"listed", "game_versions":["1.21"],
        "loaders":["fabric"], "dependencies":deps,
        "files":[{"url":format!("https://cdn.modrinth.com/data/{project}/versions/{id}/a%2Bx.jar"),
            "filename":format!("{project}+x.jar"),"primary":true,"size":123,"hashes":{"sha512":"a".repeat(128)}}]
    })
}

fn file(project_id: &str, id: &str, deps: Value) -> Selection {
    fabric()
        .select(
            &project(project_id),
            serde_json::from_value(version(project_id, id, deps)).unwrap(),
        )
        .unwrap()
}

fn req(project: &str) -> Value {
    json!({"dependency_type":"required","project_id":project})
}

#[test]
fn loader_facets_use_or_for_quilt_and_keep_vanilla_resource_packs() {
    let mut target = fabric();
    target.loader = Some(LoaderKind::Quilt);
    let groups = target.facets(Kind::Mod).unwrap();
    assert_eq!(groups[3], ["categories:quilt", "categories:fabric"]);
    assert_eq!(groups[1], ["versions:1.21"]);
    target.loader = None;
    assert!(target.facets(Kind::Mod).is_err());
    assert_eq!(target.facets(Kind::ResourcePack).unwrap().len(), 3);
    assert!(target.loaders(Kind::ShaderPack).unwrap().is_empty());
}

#[test]
fn verifies_file_identity_hash_and_game_even_after_api_filtering() {
    let target = fabric();
    let project = project("AAA");
    let base = version("AAA", "VVV", json!([]));
    let choice = |v: Value| target.select(&project, serde_json::from_value(v).unwrap());
    let selected = choice(base.clone()).unwrap();
    assert_eq!(
        selected.artifact.path,
        format!("cache/modrinth/{}", "a".repeat(128))
    );
    for (key, value) in [
        (
            "/files/0/url",
            json!("https://cdn.modrinth.com.evil/data/AAA/versions/VVV/test.jar"),
        ),
        (
            "/files/0/url",
            json!("https://cdn.modrinth.com/data/AAA/versions/other/test.jar"),
        ),
        (
            "/files/0/url",
            json!("https://cdn.modrinth.com/data/AAA/versions/VVV/x.jar?token=bad"),
        ),
        ("/files/0/filename", json!("../test.jar")),
        ("/files/0/filename", json!("test.exe")),
        ("/files/0/hashes/sha512", json!("a".repeat(127))),
        ("/files/0/size", json!(0)),
        ("/game_versions", json!(["1.21.1"])),
        ("/project_id", json!("wrong")),
        ("/loaders", json!(["forge"])),
        ("/status", json!("archived")),
    ] {
        let mut v = base.clone();
        *v.pointer_mut(key).unwrap() = value;
        assert!(choice(v).is_err(), "accepted {key}");
    }
    let mut ambiguous = base.clone();
    ambiguous["files"]
        .as_array_mut()
        .unwrap()
        .push(base["files"][0].clone());
    assert!(choice(ambiguous).is_err());
}

#[test]
fn picks_newest_nonduplicate_versions() {
    let one = version("a", "old", json!([]));
    let mut two = version("a", "new", json!([]));
    two["date_published"] = json!("2026-02-01T00:00:00Z");
    two["version_type"] = json!("beta");
    let mut bad = version("a", "hidden", json!([]));
    bad["status"] = json!("unlisted");
    let choices = fabric()
        .choices(
            &project("a"),
            serde_json::from_value(json!([one, two, one, bad])).unwrap(),
        )
        .unwrap();
    assert_eq!(choices.len(), 2);
    assert!(!choices[0].stable());
    assert_eq!(choices[1].version, "old");
}

#[test]
fn required_only_with_cycles_shared_dependencies_and_pins() {
    let root = file(
        "a",
        "v1",
        json!([req("b"),req("c"),{"dependency_type":"embedded","project_id":"d"},
        {"dependency_type":"optional","project_id":"e"},{"dependency_type":"required","version_id":"v3","project_id":"c"}]),
    );
    let inventory = Inventory::default();
    let mut r = Resolver::new(root, None, &inventory).unwrap();
    assert!(matches!(r.advance(None).unwrap(),Resolution::Need(Request::Version(v)) if v=="v3"));
    let c = file("c", "v3", json!([req("a"), req("b")]));
    assert!(matches!(r.advance(Some(c)).unwrap(),Resolution::Need(Request::Project(p)) if p=="b"));
    let b = file("b", "v2", json!([req("c")]));
    let Resolution::Complete(plan) = r.advance(Some(b)).unwrap() else {
        panic!()
    };
    assert_eq!(plan.files.len(), 3);
    assert_eq!(plan.files[0].project, "a");
    assert_eq!(plan.notes.len(), 1);
    assert_eq!(plan.bytes(), 369);
}

#[test]
fn rejects_inconsistent_or_external_dependencies() {
    let inventory = Inventory::default();
    let ask = |dep: Value| Resolver::new(file("a", "v1", json!([dep])), None, &inventory);
    assert!(ask(json!({"dependency_type":"required","file_name":"external.jar"})).is_err());
    assert!(ask(req("../a")).is_err());
    let mut pinned =
        ask(json!({"dependency_type":"required","project_id":"b","version_id":"v2"})).unwrap();
    pinned.advance(None).unwrap();
    assert!(pinned.advance(Some(file("b", "v3", json!([])))).is_err());
    let mut cycle = ask(req("b")).unwrap();
    cycle.advance(None).unwrap();
    let bad = file(
        "b",
        "v2",
        json!([{"dependency_type":"required","project_id":"a","version_id":"other"}]),
    );
    assert!(cycle.advance(Some(bad)).is_err());
}

#[test]
fn installed_dependencies_are_preserved_and_manually_changed_files_are_protected() {
    let item = Item {
        path: "mods/b.jar".into(),
        kind: Kind::Mod,
        enabled: true,
        modified: false,
        metadata: Metadata::named("b"),
        origin: file("b", "v2", json!([])).origin(),
        sha256: "a".repeat(64),
        size: 123,
    };
    let mut inv = Inventory {
        files: vec![item],
        ..Inventory::default()
    };
    let selected = file("a", "v1", json!([req("b")]));
    let resolve = |i: &Inventory| {
        Resolver::new(selected.clone(), None, i)
            .unwrap()
            .advance(None)
    };
    assert!(
        matches!(resolve(&inv),Ok(Resolution::Complete(p)) if p.files.len()==1 && p.notes.len()==1)
    );
    let conflict = file(
        "a",
        "v1",
        json!([{"dependency_type":"incompatible","project_id":"b"}]),
    );
    assert!(
        Resolver::new(conflict, None, &inv)
            .unwrap()
            .advance(None)
            .is_err()
    );
    let update = file("b", "v3", json!([]));
    assert!(Resolver::new(update.clone(), None, &inv).is_err());
    assert!(Resolver::new(update.clone(), Some("mods/not-b.jar".into()), &inv).is_err());
    assert!(Resolver::new(update.clone(), Some("mods/b.jar".into()), &inv).is_ok());
    inv.files[0].modified = true;
    assert!(resolve(&inv).is_err());
    assert!(Resolver::new(update, Some("mods/b.jar".into()), &inv).is_err());
    inv.files[0].modified = false;
    inv.files[0].enabled = false;
    assert!(resolve(&inv).is_err());
}

#[test]
fn dependency_updates_require_exact_pins_and_preserve_local_choices() {
    let mut inv = Inventory::default();
    let old = file("b", "v1", json!([]));
    inv.files.push(Item {
        path: "mods/b-v1.jar".into(),
        kind: Kind::Mod,
        enabled: true,
        modified: false,
        metadata: Metadata::named("b"),
        origin: old.origin(),
        sha256: "1".repeat(64),
        size: 123,
    });
    let pin = |version| json!({"dependency_type":"required","project_id":"b","version_id":version});
    let root = file("a", "new", json!([req("b"), pin("v2")]));
    let mut resolver = Resolver::new(root.clone(), None, &inv).unwrap();
    assert!(
        matches!(resolver.advance(None).unwrap(), Resolution::Need(Request::Version(v)) if v == "v2")
    );
    let Resolution::Complete(plan) = resolver.advance(Some(file("b", "v2", json!([])))).unwrap()
    else {
        panic!()
    };
    assert_eq!(plan.files.len(), 2);
    assert!(plan.notes.is_empty());
    let previous = plan.replacement("b").unwrap();
    assert_eq!(previous.version, "v1");
    assert_eq!(previous.path, "mods/b-v1.jar");
    assert!(previous.still_installed(&inv));
    plan.check_inventory(&inv).unwrap();

    // Both pins are required, even if the currently installed one is seen first.
    let mut conflict =
        Resolver::new(file("c", "one", json!([pin("v2"), pin("v1")])), None, &inv).unwrap();
    assert!(conflict.advance(None).is_err());

    inv.files[0].enabled = false;
    assert!(!previous.still_installed(&inv));
    assert!(plan.check_inventory(&inv).is_err());
    assert!(
        Resolver::new(root.clone(), None, &inv)
            .unwrap()
            .advance(None)
            .is_err()
    );
    inv.files[0].enabled = true;
    inv.files[0].modified = true;
    assert!(
        Resolver::new(root, None, &inv)
            .unwrap()
            .advance(None)
            .is_err()
    );

    // No download proposal may take over a local name, including a disabled file.
    inv.files[0].path = "mods/A+x.JAR.disabled".into();
    inv.files[0].origin = Origin::Local;
    assert!(Resolver::new(file("a", "v1", json!([])), None, &inv).is_err());
}

#[test]
fn late_transitive_pin_replaces_only_a_candidate_and_prunes_its_entire_branch() {
    let inventory = Inventory::default();
    let root = file("root", "r", json!([req("helper"), req("addon")]));
    let mut resolver = Resolver::new(root, None, &inventory).unwrap();
    let ask = |step: Resolution| match step {
        Resolution::Need(request) => request,
        Resolution::Complete(_) => panic!("missing lookup"),
    };
    assert_eq!(
        ask(resolver.advance(None).unwrap()),
        Request::Project("helper".into())
    );
    let automatic = file(
        "helper",
        "latest",
        json!([
            {"dependency_type":"required","project_id":"orphan","version_id":"unused"},
            {"dependency_type":"optional","project_id":"oldoptional"},
            {"dependency_type":"incompatible","project_id":"root"}
        ]),
    );
    assert_eq!(
        ask(resolver.advance(Some(automatic)).unwrap()),
        Request::Version("unused".into())
    );
    let orphan = file("orphan", "unused", json!([req("unreachable")]));
    assert_eq!(
        ask(resolver.advance(Some(orphan)).unwrap()),
        Request::Project("addon".into())
    );
    let addon = file(
        "addon",
        "a",
        json!([
            {"dependency_type":"required","project_id":"helper","version_id":"pinned"}
        ]),
    );
    assert_eq!(
        ask(resolver.advance(Some(addon)).unwrap()),
        Request::Version("pinned".into())
    );
    let pinned = file("helper", "pinned", json!([req("active")]));
    assert_eq!(
        ask(resolver.advance(Some(pinned)).unwrap()),
        Request::Project("active".into())
    );
    let active = file("active", "v", json!([req("root")]));
    let Resolution::Complete(plan) = resolver.advance(Some(active)).unwrap() else {
        panic!()
    };
    assert!(plan.notes.is_empty());
    assert_eq!(
        plan.files
            .iter()
            .map(|f| f.version.as_str())
            .collect::<Vec<_>>(),
        ["r", "pinned", "a", "v"]
    );
}

#[test]
fn explicit_pins_still_conflict_after_an_automatic_choice() {
    let inventory = Inventory::default();
    let root = file("root", "r", json!([req("helper"), req("addon")]));
    let mut resolver = Resolver::new(root, None, &inventory).unwrap();
    resolver.advance(None).unwrap();
    resolver
        .advance(Some(file("helper", "latest", json!([]))))
        .unwrap();
    let addon = file(
        "addon",
        "a",
        json!([
            {"dependency_type":"required","project_id":"helper","version_id":"other"},
            {"dependency_type":"required","project_id":"helper","version_id":"latest"}
        ]),
    );
    assert!(resolver.advance(Some(addon)).is_err());
}
