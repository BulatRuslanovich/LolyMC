use super::*;
use lolymc_runtime::storage::{self, Entry, Store};
use std::fs;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn with_preview(test: impl FnOnce(&mut App)) {
    let dir = std::env::temp_dir().join(format!("lolymc-relocate-{}", storage::new_id()));
    fs::create_dir(&dir).unwrap();
    let scratch = Scratch(dir);
    let (store, _) = Store::open(&scratch.0).unwrap();
    let mut data = store.initial().unwrap();
    let root = PathBuf::from(&data.root);
    for id in ["first", "other"] {
        let entry = Entry::new(id.into(), id.into(), "1.21".into());
        storage::write_record(&root, &entry).unwrap();
        data.instances.push(entry);
    }
    let save = root.join("instances/first/saves/Мир");
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("level.dat"), b"data").unwrap();
    store.save(&data).unwrap();
    let preview = Preview::active(&data, &data.instances[0], &Cancel::default()).unwrap();
    let mut app = App::empty(data);
    app.store = Some(store.into());
    app.go(Page::Relocate);
    let (generation, _) = app.relocate.reset(false);
    let _ = app.relocate_action(Action::Inspected(generation, Ok(Arc::new(preview))));
    test(&mut app);
    assert_eq!(fs::read(save.join("level.dat")).unwrap(), b"data");
}

#[test]
fn trash_confirmation_is_explicit_and_bound_to_the_selected_instance() {
    with_preview(|app| {
        let _ = app.relocate_view();
        let _ = app.update(Msg::Relocate(Action::AskTrash));
        assert_eq!(app.relocate.pending, Some(Operation::Trash));
        let _ = app.relocate_view();
        let _ = app.update(Msg::Relocate(Action::Dismiss));
        let _ = app.update(Msg::Relocate(Action::Confirm));
        assert!(app.job.is_none());
        let _ = app.update(Msg::Relocate(Action::AskTrash));
        app.job = Some(Cancel::default());
        let _ = app.update(Msg::Relocate(Action::Confirm));
        assert!(app.relocate.active.is_none());
        app.job = None;
        app.data.selected = Some("other".into());
        let _ = app.update(Msg::Relocate(Action::Confirm));
        assert!(app.job.is_none());
        assert!(!app.relocate.error.is_empty());
    });
}

#[test]
fn stale_folder_selection_is_ignored_and_library_changes_wait_for_commit() {
    with_preview(|app| {
        let current = app.relocate.generation;
        let target = PathBuf::from(&app.data.root).join("destination");
        let _ = app.update(Msg::Relocate(Action::Picked(
            current - 1,
            Some(target.clone()),
        )));
        assert!(app.relocate.pending.is_none());
        let _ = app.update(Msg::Relocate(Action::Picked(current, Some(target.clone()))));
        assert_eq!(app.relocate.pending, Some(Operation::Move(target)));
        let _ = app.relocate_view();
        app.relocate.active = app.relocate.pending.take();
        app.relocate.publishing = true;
        app.job = Some(Cancel::default());
        let _ = app.update(Msg::Favorite);
        assert!(!app.current().unwrap().favorite);
        let _ = app.update(Msg::Relocate(Action::Published(Err("cancelled".into()))));
        assert!(!app.relocate.publishing());
        assert!(app.job.is_none());
        let _ = app.relocate_view();
    });
}
