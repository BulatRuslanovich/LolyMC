use super::*;
use lolymc_runtime::storage::{self, Store};
use std::fs;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

/// Synthetic untrusted bytes exercise the native review flow without downloading
/// a file, starting a game or touching a real launcher configuration.
pub(crate) fn with_preview(check: impl FnOnce(&mut App, Arc<Plan>)) {
    let path = std::env::temp_dir().join(format!("lolymc-content-{}", storage::new_id()));
    fs::create_dir(&path).unwrap();
    let scratch = Scratch(path);
    let (store, _) = Store::open(&scratch.0).unwrap();
    let mut data = store.initial().unwrap();
    for id in ["one", "two"] {
        data.instances
            .push(Entry::new(id.into(), id.into(), "1.21.1".into()));
    }
    let entry = &data.instances[0];
    let root = PathBuf::from(&data.root);
    storage::write_record(&root, entry).unwrap();
    let dir = storage::instance_dir(&root, entry).unwrap();
    fs::create_dir_all(dir.join("mods")).unwrap();
    let file = dir.join("mods/sample.jar");
    fs::write(&file, b"synthetic").unwrap();
    let plan = content::prepare(
        &root,
        entry,
        Operation::Remove("mods/sample.jar".into()),
        &Cancel::default(),
    )
    .unwrap();
    let mut app = App::empty(data);
    app.store = Some(store.into());
    check(&mut app, Arc::new(plan));
    assert_eq!(fs::read(file).unwrap(), b"synthetic");
}

#[test]
fn preview_survives_navigation_and_cannot_apply_while_another_task_is_running() {
    with_preview(|app, plan| {
        app.review_download(plan);
        assert!(app.content.review.is_some());
        app.go(Page::Library);
        let _ = app.open_content();
        assert_eq!(app.page, Page::Content);
        let _ = app.content_view();
        assert!(app.content.review.is_some());
        app.job = Some(Cancel::default());
        let _ = app.content_action(Action::Confirm);
        assert!(app.content.review.is_some());
        assert!(app.content.busy.is_none());
        app.job = None;
        app.data.selected = Some("two".into());
        let _ = app.content_action(Action::Confirm);
        assert!(app.content.review.is_some());
        assert!(app.content.busy.is_none());
    });
}

#[test]
fn apply_completion_releases_activity_after_selection_change_and_ignores_stale_replies() {
    with_preview(|app, plan| {
        let target = app.content_target().unwrap();
        let cancel = app.start_job(&target.1, Phase::Apply.label().into());
        app.content.target = Some(target);
        app.content.busy = Some((Phase::Apply, cancel));
        app.content.generation = 4;
        app.data.selected = Some("two".into());
        app.go(Page::Library);
        let _ = app.content_action(Action::Review(3, Ok(Response::Plan(plan))));
        assert!(app.job.is_some());
        assert!(app.content.review.is_none());
        let _ = app.update(Msg::Cancel);
        assert!(app.content.busy.as_ref().unwrap().1.check().is_err());
        let _ = app.content_action(Action::Review(4, Err("operation cancelled".into())));
        assert!(app.job.is_none() && app.content.busy.is_none());
        assert_eq!(app.status, "Операция отменена");
        assert_eq!(app.page, Page::Library);
        assert_eq!(app.current().unwrap().id, "two");
    });
}

#[test]
fn cancel_during_preview_ignores_a_queued_successful_reply() {
    with_preview(|app, plan| {
        app.go(Page::Content);
        app.content.target = app.content_target();
        app.content.busy = Some((Phase::Prepare, Cancel::default()));
        let _ = app.content_action(Action::Cancel);
        let _ = app.content_action(Action::Review(0, Ok(Response::Plan(plan))));
        assert!(app.content.can_review());
        assert_eq!(app.content.message, "Операция отменена");
    });
}

#[test]
fn filters_match_provider_ids_and_distinguish_modified_disabled_files() {
    let item = content::Item {
        path: "mods/sample.jar.disabled".into(),
        kind: Kind::Mod,
        enabled: false,
        origin: Origin::Modrinth {
            project: "ProjectId".into(),
            version: "VersionId".into(),
            url: String::new(),
        },
        modified: true,
        sha256: "1".repeat(64),
        size: 12,
        metadata: content::Metadata::named("Sample"),
    };
    let mut state = State::default();
    for query in ["sample", "projectid", "versionid", "modrinth"] {
        assert!(state.matches(&item, query));
    }
    state.status = Status::Modified;
    assert!(state.matches(&item, ""));
    state.status = Status::Enabled;
    assert!(!state.matches(&item, ""));
    state.status = Status::Disabled;
    assert!(state.matches(&item, ""));
    state.filter = Some(Kind::ShaderPack);
    assert!(!state.matches(&item, ""));
}
