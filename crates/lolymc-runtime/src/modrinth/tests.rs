use super::*;
use crate::storage::write_record;
use lolymc_core::content::{Item, Metadata, Origin};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use std::{
    fs,
    io::{BufRead, BufReader, Cursor, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn fabric() -> Entry {
    let mut entry = Entry::new("one".into(), "Example".into(), "1.21.1".into());
    entry.loader = Some("fabric:0.20.1".parse().unwrap());
    entry
}

fn fixture(responses: Vec<Value>) -> (Catalog, thread::JoinHandle<Vec<Url>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut api = Catalog::new(Target::from_entry(&fabric()).unwrap(), Cancel::default()).unwrap();
    let addr = listener.local_addr().unwrap();
    api.base = Url::parse(&format!("http://{addr}/v2/")).unwrap();
    let server = thread::spawn(move || {
        let mut routes = vec![];
        for body in responses {
            let deadline = Instant::now() + Duration::from_secs(8);
            let mut client = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!(
                        "missing catalog request after {} replies: {e}",
                        routes.len()
                    ),
                }
            };
            client.set_nonblocking(false).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let headers: Vec<_> = BufReader::new(&client)
                .lines()
                .map(|l| l.unwrap())
                .take_while(|line| !line.is_empty())
                .collect();
            let path = headers[0].split_whitespace().nth(1).unwrap();
            assert!(headers[0].starts_with("GET "));
            assert!(
                headers
                    .iter()
                    .any(|header| header.to_lowercase().starts_with("user-agent: lolymc/"))
            );
            assert!(
                !headers
                    .iter()
                    .any(|header| header.to_lowercase().starts_with("authorization:"))
            );
            routes.push(Url::parse(&format!("http://{addr}{path}")).unwrap());
            let status = if body.is_null() {
                "429 Too Many Requests"
            } else {
                "200 OK"
            };
            let bytes = body.to_string();
            write!(client,"HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\nRetry-After: 6\r\n\r\n{bytes}",bytes.len()).unwrap();
        }
        routes
    });
    (api, server)
}

/// Seed the content-addressed cache with a generated descriptor-only JAR.
/// The test API references the canonical CDN, but no CDN request is needed.
fn cached_version(root: &Path, project: &str, id: &str, dependency: Option<&str>) -> Value {
    let mut metadata = json!({"id":project, "version":id, "name":project});
    let mut deps = vec![];
    if let Some(pin) = dependency {
        metadata["depends"] = json!({"helper":"*"});
        let mut dep = json!({"project_id":"helper", "dependency_type":"required"});
        if !pin.is_empty() {
            dep["version_id"] = json!(pin);
        }
        deps.push(dep);
    }
    let mut writer = ZipWriter::new(Cursor::new(vec![]));
    writer
        .start_file("fabric.mod.json", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(metadata.to_string().as_bytes()).unwrap();
    let archive = writer.finish().unwrap().into_inner();
    let hash = format!("{:x}", Sha512::digest(&archive));
    let cache = root.join("cache/modrinth");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join(&hash), &archive).unwrap();
    let mut doc = version(project, id, json!(deps));
    let filename = format!("{project}-{id}.jar");
    doc["version_number"] = json!(id);
    doc["files"][0] = json!({
        "filename": filename, "primary": true, "size": archive.len(),
        "hashes":{"sha512":hash},
        "url": format!("https://cdn.modrinth.com/data/{project}/versions/{id}/{filename}")
    });
    doc
}

#[test]
fn cached_install_pinned_upgrade_disable_and_offline_undo() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let entry = fabric();
    let cancel = Cancel::default();
    write_record(root, &entry).unwrap();
    let initial = cached_version(root, "example", "one", Some(""));
    let base = cached_version(root, "helper", "a", None);
    let update = cached_version(root, "example", "two", Some("b"));
    let pinned = cached_version(root, "helper", "b", None);
    let third = cached_version(root, "example", "three", Some("b"));
    let (api, requests) = fixture(vec![
        json!({"hits":[project("example")], "total_hits":1}),
        project("example"),
        json!([initial]),
        project("helper"),
        json!([base]),
        project("example"),
        json!([update]),
        pinned,
        project("helper"),
        project("example"),
        json!([third]),
    ]);
    let root_id = api
        .search("example", Kind::Mod, Order::Relevance, 0)
        .unwrap()
        .hits
        .remove(0)
        .id;
    let scan = || content::scan(root, &entry, &cancel).unwrap();
    let select = |previous: Option<&str>| {
        let file = api.details(&root_id).unwrap().choices.remove(0);
        api.resolve(file, previous.map(str::to_owned), &scan(), false)
            .unwrap()
    };
    let review = |plan| {
        prepare(root, &entry, plan, 0, &cancel, |progress| {
            assert!(!matches!(progress, Progress::Download(_)));
        })
        .unwrap()
    };
    let local = |op| {
        content::prepare(root, &entry, op, &cancel)
            .unwrap()
            .apply(&cancel)
            .unwrap()
    };
    let first = select(None);
    assert_eq!(first.files.len(), 2);
    let preview = review(&first);
    assert!(preview.issues.is_empty());
    assert_eq!(preview.additions().count(), 2);
    assert!(scan().files.is_empty());
    preview.apply(&cancel).unwrap();
    let before = scan();
    assert_eq!(before.files.len(), 2);
    assert!(
        before
            .files
            .iter()
            .all(|i| !i.modified && matches!(i.origin, Origin::Modrinth { .. }))
    );

    let next = select(Some("mods/example-one.jar"));
    assert_eq!(next.replacement("example").unwrap().version, "one");
    assert_eq!(next.replacement("helper").unwrap().version, "a");
    let preview = review(&next);
    assert_eq!(preview.removed().count(), 2);
    assert_eq!(preview.additions().count(), 2);
    assert_eq!(
        preview
            .additions()
            .map(|change| (change.path, change.replaces))
            .collect::<Vec<_>>(),
        [
            (
                "mods/example-two.jar".into(),
                Some("mods/example-one.jar".into())
            ),
            ("mods/helper-b.jar".into(), Some("mods/helper-a.jar".into())),
        ]
    );
    let stop = Cancel::default();
    stop.request();
    assert!(preview.apply(&stop).is_err());
    assert_eq!(scan().files, before.files);
    // Both files remain at the old versions if even one cache entry changes.
    let staged = root.join(&next.files[1].artifact.path);
    let original = fs::read(&staged).unwrap();
    fs::write(&staged, vec![0; original.len()]).unwrap();
    assert!(preview.apply(&cancel).is_err());
    assert_eq!(scan().files, before.files);
    fs::write(&staged, original).unwrap();
    preview.apply(&cancel).unwrap();
    let updated = scan();
    assert_eq!(updated.files[0].path, "mods/example-two.jar");
    assert_eq!(updated.files[1].path, "mods/helper-b.jar");
    local(Operation::Undo);
    assert_eq!(scan().files, before.files);
    local(Operation::Undo);
    assert_eq!(scan().files, updated.files);
    local(Operation::Toggle(updated.files[0].path.clone()));
    let disabled = scan();
    assert!(!disabled.files[0].enabled);

    let next = select(Some("mods/example-two.jar.disabled"));
    assert_eq!(next.files.len(), 1);
    assert!(!next.replacement("example").unwrap().enabled);
    let routes = requests.join().unwrap();
    assert_eq!(routes.len(), 11);
    assert_eq!(routes[7].path(), "/v2/version/b");
    drop(api);
    // The local API is gone. Checking and applying the plan stays offline.
    review(&next).apply(&cancel).unwrap();
    let final_state = scan();
    assert_eq!(final_state.files[0].path, "mods/example-three.jar.disabled");
    assert_eq!(final_state.files[1], updated.files[1]);
    local(Operation::Undo);
    assert_eq!(scan().files, disabled.files);
    // Toggling a previously satisfied dependency between cache and preview
    // invalidates the plan instead of installing an incomplete set.
    let err = prepare(root, &entry, &next, 0, &cancel, |event| {
        if matches!(event, Progress::Stage(_)) {
            local(Operation::Toggle(updated.files[1].path.clone()));
        }
    })
    .unwrap_err();
    assert!(err.to_string().contains("Состав сборки изменился"));
    let now = scan();
    assert_eq!(now.files[0], disabled.files[0]);
    assert!(!now.files[1].enabled);
}

fn project(id: &str) -> Value {
    json!({"id":id,"project_type":"mod","title":id,"description":"Short description","client_side":"required","body":"**Author notes**"})
}
fn version(project: &str, id: &str, deps: Value) -> Value {
    json!({"id":id,"project_id":project,"version_number":"1.0","version_type":"release","date_published":"2026-01-01T10:00:00Z",
    "status":"listed","game_versions":["1.21.1"],"loaders":["fabric"],"dependencies":deps,
    "files":[{"url":format!("https://cdn.modrinth.com/data/{project}/versions/{id}/example.jar"),"primary":true,
       "filename":format!("{project}.jar"),"hashes":{"sha512":format!("{:x}",Sha512::digest(b"verified"))},"size":8}]})
}

#[test]
fn filters_and_pinned_dependencies_over_local_http() {
    let mut wrong = project("other");
    wrong["client_side"] = json!("unsupported");
    let (api, requests) = fixture(vec![
        json!({"hits":[project("AAA"),wrong],"total_hits":2}),
        project("AAA"),
        json!([version(
            "AAA",
            "VVV",
            json!([{"dependency_type":"required","project_id":"BBB","version_id":"YYY"}])
        )]),
        version("BBB", "YYY", json!([])),
        project("BBB"),
    ]);
    let search = api
        .search("my & #мод", Kind::Mod, Order::Downloads, 12)
        .unwrap();
    assert_eq!(search.hits.len(), 1);
    let mut details = api.details(&search.hits[0].id).unwrap();
    assert_eq!(details.project.body, "**Author notes**");
    let plan = api
        .resolve(
            details.choices.remove(0),
            None,
            &Inventory::default(),
            false,
        )
        .unwrap();
    assert_eq!(plan.files.len(), 2);
    assert_eq!(plan.files[1].version, "YYY");
    let routes = requests.join().unwrap();
    let paths: Vec<_> = routes.iter().map(Url::path).collect();
    assert_eq!(
        paths,
        [
            "/v2/search",
            "/v2/project/AAA",
            "/v2/project/AAA/version",
            "/v2/version/YYY",
            "/v2/project/BBB"
        ]
    );
    let query: BTreeMap<_, _> = routes[0].query_pairs().collect();
    assert_eq!(query["index"], "downloads");
    assert_eq!(query["query"], "my & #мод");
    assert_eq!(query["offset"], "12");
    assert!(query["facets"].contains("categories:fabric"));
    let options: BTreeMap<_, _> = routes[2].query_pairs().collect();
    assert_eq!(options["loaders"], r#"["fabric"]"#);
    assert_eq!(options["game_versions"], r#"["1.21.1"]"#);
    assert_eq!(options["include_changelog"], "false");
}

#[test]
fn handles_limit_and_invalid_project_without_further_requests() {
    let (api, requests) = fixture(vec![Value::Null]);
    assert!(api.details("../bad").is_err());
    let err = api
        .search("", Kind::Mod, Order::Newest, 0)
        .unwrap_err()
        .to_string();
    assert!(err.contains("429") && err.contains("6 с"));
    assert_eq!(requests.join().unwrap().len(), 1);
    api.cancel.request();
    assert!(
        api.details("okay")
            .unwrap_err()
            .to_string()
            .contains("cancelled")
    );
}

#[test]
fn offline_cache_yields_inputs_without_changing_the_instance() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let target = Target::from_entry(&fabric()).unwrap();
    let file = target
        .select(
            &serde_json::from_value(project("AAA")).unwrap(),
            serde_json::from_value(version("AAA", "VVV", json!([]))).unwrap(),
        )
        .unwrap();
    let inv = Inventory {
        files: vec![Item {
            path: "mods/old.jar".into(),
            enabled: true,
            modified: false,
            kind: Kind::Mod,
            origin: Origin::Modrinth {
                project: "AAA".into(),
                version: "OLD".into(),
                url: "https://cdn.modrinth.com/data/AAA/versions/OLD/old.jar".into(),
            },
            metadata: Metadata::named("old.jar"),
            sha256: "f".repeat(64),
            size: 10,
        }],
        ..Inventory::default()
    };
    let Resolution::Complete(plan) = Resolver::new(file, Some("mods/old.jar".into()), &inv)
        .unwrap()
        .advance(None)
        .unwrap()
    else {
        panic!()
    };
    let path = root.join(&plan.files[0].artifact.path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"verified").unwrap();
    let cancel = Cancel::default();
    let inputs = cache(root, &plan, 0, &cancel, |_| panic!("cache miss")).unwrap();
    assert_eq!(inputs[0].replace.as_deref(), Some("mods/old.jar"));
    assert_eq!(inputs[0].path, path);
    assert!(
        matches!(&inputs[0].origin,Origin::Modrinth{project,version,..} if project=="AAA" && version=="VVV")
    );
    assert!(!root.join("instances").exists());
    cancel.request();
    assert!(cache(root, &plan, 0, &cancel, |_| {}).is_err());
}

fn live_sodium_extra_plan(entry: &Entry, cancel: &Cancel) -> Plan {
    let api = Catalog::new(Target::from_entry(entry).unwrap(), cancel.clone()).unwrap();
    let projects = api
        .search("Sodium Extra", Kind::Mod, Order::Relevance, 0)
        .unwrap();
    assert!(projects.hits.iter().any(|p| p.id == "PtjYWJkn"));
    let details = api.details("PtjYWJkn").unwrap();
    let selected = details.choices.into_iter().find(Selection::stable).unwrap();
    let plan = api
        .resolve(selected, None, &Inventory::default(), false)
        .unwrap();
    assert!(plan.files.iter().any(|f| f.project == "AANobbMI"));
    for file in &plan.files {
        eprintln!("{} {} {}", file.title, file.version, file.filename);
    }
    plan
}

/// Exercise the real metadata API without requesting any CDN files.
#[test]
#[ignore = "requires live Modrinth metadata"]
fn live_sodium_extra_metadata() {
    live_sodium_extra_plan(&fabric(), &Cancel::default());
}

/// Explicit, disposable network smoke test. Never loads or executes the JARs.
#[test]
#[ignore = "requires live Modrinth metadata and CDN"]
fn live_sodium_extra_with_required_dependency() {
    let root = tempfile::tempdir().unwrap();
    let entry = fabric();
    let cancel = Cancel::default();
    let plan = live_sodium_extra_plan(&entry, &cancel);
    write_record(root.path(), &entry).unwrap();
    let preview = prepare(root.path(), &entry, &plan, 0, &cancel, |_| {}).unwrap();
    let before = content::scan(root.path(), &entry, &cancel).unwrap();
    assert!(before.files.is_empty());
    preview.apply(&cancel).unwrap();
    let after = content::scan(root.path(), &entry, &cancel).unwrap();
    assert_eq!(after.files.len(), plan.files.len());
    assert!(
        after
            .files
            .iter()
            .all(|i| !i.modified && matches!(i.origin, Origin::Modrinth { .. }))
    );
}

#[test]
#[ignore = "requires live Modrinth metadata"]
fn live_resource_and_shader_metadata() {
    let mut entry = fabric();
    entry.loader = None;
    let api = Catalog::new(Target::from_entry(&entry).unwrap(), Cancel::default()).unwrap();
    for kind in [Kind::ResourcePack, Kind::ShaderPack] {
        let projects = api.search("", kind, Order::Downloads, 0).unwrap();
        assert!(!projects.hits.is_empty());
        assert!(projects.hits.iter().all(|p| p.kind() == Ok(kind)));
        let mut found = false;
        for project in projects.hits.into_iter().take(3) {
            let details = api.details(&project.id).unwrap();
            if let Some(file) = details.choices.first() {
                assert_eq!(file.kind, kind);
                assert!(kind.accepts(&file.filename));
                eprintln!("{kind} {} {}", project.id, file.version);
                found = true;
                break;
            }
        }
        assert!(
            found,
            "no compatible file among the first three {kind} results"
        );
    }
}

#[test]
fn curseforge_review_verifies_cached_bytes_and_preserves_provenance() {
    use lolymc_core::modrinth::curseforge::{Mod, Release};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let entry = fabric();
    let cancel = Cancel::default();
    write_record(root, &entry).unwrap();
    let mut writer = ZipWriter::new(Cursor::new(vec![]));
    writer
        .start_file("fabric.mod.json", SimpleFileOptions::default())
        .unwrap();
    writer
        .write_all(br#"{"id":"sample","version":"1","name":"Sample"}"#)
        .unwrap();
    let bytes = writer.finish().unwrap().into_inner();
    let checksum = crate::hash(&bytes);
    let project=serde_json::from_value::<Mod>(json!({"id":88,"name":"Sample","gameId":432,"classId":6,
        "isAvailable":true,"allowModDistribution":true,"downloadCount":9,"authors":[],"summary":"Description"}))
        .unwrap().project().unwrap();
    let release=serde_json::from_value::<Release>(json!({
        "id":1500,"gameId":432,"modId":88,"fileDate":"2026-01-02","fileLength":bytes.len(),
        "isAvailable":true,"fileName":"sample.jar","displayName":"Sample 1","releaseType":1,
        "gameVersions":["1.21.1","Fabric"],"downloadUrl":"https://edge.forgecdn.net/files/1/500/sample.jar",
        "hashes":[{"algo":1,"value":checksum}],"dependencies":[] })).unwrap();
    let file = release
        .select(&Target::from_entry(&entry).unwrap(), &project)
        .unwrap();
    let cached = root.join(&file.artifact.path);
    fs::create_dir_all(cached.parent().unwrap()).unwrap();
    fs::write(&cached, &bytes).unwrap();
    assert!(crate::downloads::allowed(
        &url::Url::parse(&file.artifact.url).unwrap()
    ));
    let config = tempfile::tempdir().unwrap();
    fs::write(config.path().join("curseforge.key"), "test-only").unwrap();
    let catalog = Catalog::new(Target::from_entry(&entry).unwrap(), cancel.clone())
        .unwrap()
        .curseforge(config.path())
        .unwrap();
    let plan = catalog
        .resolve(file, None, &Inventory::default(), false)
        .unwrap();
    let preview = prepare(root, &entry, &plan, 0, &cancel, |_| {}).unwrap();
    let dest = root.join("instances/one/mods/sample.jar");
    assert!(!dest.exists());
    preview.apply(&cancel).unwrap();
    let saved = fs::read(&dest).unwrap();
    assert_eq!(crate::hash(&saved), checksum);
    let provenance =
        fs::read_to_string(root.join("instances/one/.lolymc-content/state.json")).unwrap();
    assert!(!provenance.contains("test-only"));
    let inventory = content::scan(root, &entry, &cancel).unwrap();
    assert_eq!(
        inventory.files[0].origin,
        Origin::CurseForge {
            project: 88,
            file: 1500
        }
    );
}
