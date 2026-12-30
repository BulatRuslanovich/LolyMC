use super::*;
use lolymc_runtime::{install::Version, storage::Store, worlds::Phase};
use std::fs;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn with_copy(test: impl FnOnce(&mut App, Plan)) {
    let path = std::env::temp_dir().join(format!("lolymc-transfer-{}", storage::new_id()));
    fs::create_dir(&path).unwrap();
    let scratch = Scratch(path);
    let (store, _) = Store::open(&scratch.0).unwrap();
    let mut data = store.initial().unwrap();
    let mut entry = Entry::new("source".into(), "Тест".into(), "1.21.1".into());
    entry.loader = Some("fabric:0.16.10".parse().unwrap());
    let root = Path::new(&data.root);
    storage::write_record(root, &entry).unwrap();
    let dir = storage::instance_dir(root, &entry).unwrap();
    fs::create_dir(dir.join("mods")).unwrap();
    fs::write(dir.join("mods/local.jar"), b"synthetic").unwrap();
    let plan = Plan::duplicate(root, &entry, None, &Cancel::default()).unwrap();
    data.instances.push(entry);
    data.instances.push(Entry::new(
        "other".into(),
        "Тест — копия".into(),
        "1.20.1".into(),
    ));
    let mut app = App::empty(data);
    app.installer.versions.push(Version {
        id: "1.21.1".into(),
        release: true,
    });
    app.store = Some(store.into());
    let _ = app.open_transfer(true);
    assert_eq!(app.page, Page::Transfer);
    test(&mut app, plan);
    assert_eq!(fs::read(dir.join("mods/local.jar")).unwrap(), b"synthetic");
}

#[test]
fn edit_versions_refreshes_review_and_name_conflicts_cannot_start_a_copy() {
    with_copy(|app, plan| {
        let _ = app.transfer_view();
        assert_eq!(
            app.transfer.loader_choice().unwrap(),
            Some("fabric:0.16.10".parse().unwrap())
        );
        let _ = app.transfer_action(Action::Game("1.12.2".into()));
        assert!(app.transfer.loader_choice().is_err());
        let _ = app.transfer_action(Action::Game("1.21.1".into()));
        let _ = app.transfer_action(Action::Kind(Some(Kind::NeoForge)));
        assert!(app.transfer.loader.is_empty());
        assert!(app.transfer.loader_choice().is_err());
        let _ = app.transfer_action(Action::Loader("21.1.269".into()));
        assert!(app.transfer.loader_choice().is_ok());
        let _ = app.transfer_action(Action::Kind(None));
        let _ = app.transfer_result(Ok(Update::review(plan)));
        assert!(app.transfer.active());
        assert_eq!(app.transfer.name, "Тест — копия (2)");
        let _ = app.transfer_action(Action::Name("тест".into()));
        let _ = app.transfer_action(Action::Apply);
        assert!(app.job.is_none());
        assert!(!app.transfer.message.is_empty());
        let _ = app.transfer_action(Action::SuggestName);
        assert_eq!(app.transfer.name, "тест (2)");
        let _ = app.transfer_action(Action::Disable(true));
        for section in [
            Section::Summary,
            Section::Files,
            Section::Disabled,
            Section::Issues,
        ] {
            let _ = app.transfer_action(Action::List(section, usize::MAX));
            let _ = app.transfer_view();
        }
        let _ = app.transfer_action(Action::Game("1.21.4".into()));
        assert!(app.transfer.review.is_none());
        assert!(!app.transfer.disable);
    });
}

#[test]
fn navigation_preserves_the_review_and_stale_sources_cannot_be_applied() {
    with_copy(|app, plan| {
        let _ = app.transfer_result(Ok(Update::review(plan)));
        app.go(Page::Library);
        let _ = app.transfer_action(Action::Apply);
        assert!(app.job.is_none());
        assert!(app.transfer.active());
        app.go(Page::Transfer);
        let _ = app.transfer_view();
        app.data.instances[0].version = "1.21.2".into();
        let _ = app.transfer_action(Action::Apply);
        assert!(app.job.is_none());
        assert!(!app.transfer_source_current());
        assert!(app.transfer.message.contains("изменилась"));
        let _ = app.transfer_view();
    });
}

#[test]
fn cancelled_and_stale_results_leave_another_job_and_the_selected_target_untouched() {
    with_copy(|app, plan| {
        let _ = app.transfer_result(Ok(Update::review(plan)));
        let old = app.transfer.sequence;
        let id = app.transfer.next();
        app.transfer.busy = true;
        app.job = Some(Cancel::default());
        let event = Progress {
            phase: Phase::Copy,
            done: 7,
            total: 10,
        };
        let _ = app.transfer_action(Action::Progress(old, event));
        let _ = app.transfer_action(Action::Done(old, Err("stale".into())));
        assert!(app.transfer.busy && app.job.is_some());
        assert!(app.progress.is_none());
        let _ = app.transfer_action(Action::Progress(id, event));
        assert_eq!(app.progress, Some(0.7));
        let _ = app.transfer_view();
        let _ = app.update(Msg::Cancel);
        assert!(app.job.as_ref().unwrap().check().is_err());
        let _ = app.transfer_action(Action::Done(id, Err("operation cancelled".into())));
        assert!(app.job.is_none() && app.progress.is_none());
        assert!(app.transfer.review.is_some());
        assert_eq!(app.status, "Операция отменена");
        app.job = Some(Cancel::default());
        let _ = app.transfer_action(Action::Done(id, Err("stale".into())));
        let _ = app.transfer_action(Action::Apply);
        assert!(app.job.is_some() && !app.transfer.busy);
    });
}

#[test]
fn published_in_background_registers_the_actual_root_without_changing_selection() {
    with_copy(|app, plan| {
        let root = app.transfer.destination.clone();
        let outcome = plan
            .apply(&root, "Фоновая копия", true, &Cancel::default(), |_| {})
            .unwrap();
        app.go(Page::Library);
        app.data.selected = Some("other".into());
        app.data.root = root.join("changed").display().to_string();
        let _ = app.transfer_result(Ok(Update::Published(outcome)));
        assert_eq!(app.page, Page::Library);
        assert_eq!(app.current().unwrap().id, "other");
        assert_eq!(app.data.instances.len(), 3);
        assert_eq!(
            app.data.instances.last().unwrap().root,
            root.display().to_string()
        );
        assert!(!app.transfer.active());
    });
}

#[test]
fn registration_failure_preserves_a_recoverable_copy_and_retry_does_not_duplicate_it() {
    with_copy(|app, plan| {
        let root = app.transfer.destination.clone();
        let outcome = plan
            .apply(&root, "Сохранённая копия", true, &Cancel::default(), |_| {})
            .unwrap();
        let store = app.store.take();
        let _ = app.transfer_result(Ok(Update::Published(outcome)));
        assert_eq!(app.data.instances.len(), 2);
        assert_eq!(app.page, Page::Transfer);
        assert!(app.transfer.receipt_path().unwrap().is_dir());
        let _ = app.transfer_view();
        app.store = store;
        app.rescan().unwrap();
        assert_eq!(app.data.instances.len(), 3);
        let outcome = app.transfer.receipt.clone().unwrap();
        app.go(Page::Library);
        let _ = app.transfer_result(Ok(Update::Published(outcome)));
        assert_eq!(app.data.instances.len(), 3);
        assert!(app.data.instances.last().unwrap().root.is_empty());
        assert!(app.transfer.receipt.is_none());
    });
}

#[test]
fn personal_export_does_not_add_a_library_item_and_dismisses_cleanly() {
    let mut app = App::demo();
    let before = app.data.clone();
    app.go(Page::Transfer);
    let _ = app.transfer_view();
    let _ = app.transfer_result(Ok(Update::Published(Outcome::Exported("Export".into()))));
    assert_eq!(app.data, before);
    assert_eq!(app.page, Page::Transfer);
    assert_eq!(app.transfer.receipt_path(), Some(PathBuf::from("Export")));
    let _ = app.transfer_view();
}
