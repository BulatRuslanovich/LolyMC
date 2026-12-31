use super::*;
use crate::{Change, Entry, Store};
use iced::futures::{StreamExt, executor::block_on};
use std::path::Path;

fn library(dir: &Path) -> App {
    let (store, existing) = Store::open(dir).unwrap();
    let mut app = App::empty(existing.unwrap_or(store.initial().unwrap()));
    app.store = Some(store.into());
    if app.data.instances.is_empty() {
        for id in ["first", "second"] {
            app.store_item(Entry::new(id.to_owned(), id.to_owned(), "1.21.1".into()))
                .unwrap();
        }
    }
    app
}

// Run the real background tasks without a window or a network. Widget effects
// (e.g. scroll-to-top) belong to the window and do not produce messages.
fn finish(app: &mut App, task: Task<Msg>) {
    if let Some(mut actions) = iced_runtime::task::into_stream(task) {
        while let Some(action) = block_on(actions.next()) {
            if let iced_runtime::Action::Output(msg) = action {
                send(app, msg);
            }
        }
    }
}
fn send(app: &mut App, msg: Msg) {
    let work = app.update(msg);
    finish(app, work);
}
fn picture_file(dir: &Path) -> PathBuf {
    let path = dir.join("Тестовое изображение.png");
    ::image::RgbaImage::from_pixel(32, 16, ::image::Rgba([90, 210, 165, 255]))
        .save(&path)
        .unwrap();
    path
}

#[test]
fn profiles_persist_without_retargeting_a_pinned_instance() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    for msg in [
        Msg::Go(Page::Profiles),
        Msg::Visuals(Action::Nick("  Mabel  ".into())),
        Msg::Visuals(Action::Add),
        Msg::Select(0),
        Msg::Go(Page::Edit),
        Msg::Edit(Change::Profile("Birch".into())),
        Msg::Submit,
        Msg::Go(Page::Profiles),
        Msg::SwitchProfile("Steve".into()),
    ] {
        send(&mut app, msg);
    }
    assert!(app.storage_error.is_empty(), "{}", app.storage_error);
    assert_eq!(app.data.profiles, ["Steve", "Mabel", "Birch"]);
    drop(app);
    let mut app = library(tmp.path());
    for (index, nick) in [(0, "Birch"), (1, "Steve"), (0, "Birch")] {
        send(&mut app, Msg::Select(index));
        assert_eq!(
            app.current().unwrap().settings(&app.data.defaults()).nick,
            nick
        );
    }
    send(&mut app, Msg::SwitchProfile("Mabel".into()));
    assert_eq!(
        app.current().unwrap().settings(&app.data.defaults()).nick,
        "Birch"
    );
    send(&mut app, Msg::Select(1));
    assert_eq!(
        app.current().unwrap().settings(&app.data.defaults()).nick,
        "Mabel"
    );
}

#[test]
fn invalid_and_repeated_profile_names_do_not_change_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    send(&mut app, Msg::Go(Page::Profiles));
    let before = app.data.clone();
    for nick in ["", "Иван", "Steve", "a/../b", "abcdefghijklmnopq"] {
        send(&mut app, Msg::Visuals(Action::Nick(nick.into())));
        send(&mut app, Msg::Visuals(Action::Add));
        assert!(!app.visuals.error.is_empty());
        assert_eq!(app.data, before);
    }
}

#[test]
fn avatar_and_cover_use_the_confirmed_preview_and_allow_cancelled_removal() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    for page in [Page::Profiles, Page::Details] {
        send(&mut app, Msg::Go(page));
        let target = app.editing_slot().unwrap();
        let file = picture_file(tmp.path());
        let task = app.drop_picture(file.clone());
        finish(&mut app, task);
        assert!(app.visuals.preview.is_some());
        assert!(target.load(false).unwrap().is_none());
        std::fs::remove_file(file).unwrap();
        send(&mut app, Msg::Visuals(Action::Confirm));
        assert!(app.visuals.cached(target.clone(), false).is_some());
        assert_eq!(
            target.load(false).unwrap().unwrap().get_pixel(0, 0).0,
            [90, 210, 165, 255]
        );
        send(&mut app, Msg::Visuals(Action::Reset));
        send(&mut app, Msg::Back);
        assert_eq!(app.page, page);
        assert!(target.load(false).unwrap().is_some());
        send(&mut app, Msg::Visuals(Action::Reset));
        send(&mut app, Msg::Visuals(Action::Confirm));
        assert!(target.load(false).unwrap().is_none());
    }
}

#[test]
fn delayed_preview_cannot_cross_instances_or_overwrite_a_new_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    send(&mut app, Msg::Select(0));
    let stale = app.drop_picture(picture_file(tmp.path()));
    send(&mut app, Msg::Select(1));
    finish(&mut app, stale);
    assert!(app.visuals.preview.is_none());
    send(&mut app, Msg::Visuals(Action::Confirm));
    for n in 0..2 {
        assert!(app.cover_slot(n).unwrap().load(false).unwrap().is_none());
    }
    let file = picture_file(tmp.path());
    std::fs::write(&file, b"broken").unwrap();
    let task = app.drop_picture(file);
    finish(&mut app, task);
    assert!(!app.visuals.error.is_empty());
    assert!(app.visuals.editing.is_none());
}

#[test]
fn browsing_five_hundred_instances_bounds_thumbnail_reads_and_preserves_search() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    let mut next = app.data.clone();
    next.instances = (0..500)
        .map(|i| {
            let mut item = Entry::new(
                format!("inst-{i}"),
                format!("Затерянная долина {i}"),
                "1.21.1".into(),
            );
            item.favorite = i % 2 == 0;
            item
        })
        .collect();
    app.persist(next).unwrap();
    send(&mut app, Msg::Search("ДОЛИНА".into()));
    assert_eq!(app.visible_entries().1, 500);
    // One avatar and one thumbnail per tile. The selection strip has no cover.
    assert_eq!(app.visuals.cache.len(), 25);
    send(&mut app, Msg::LibraryPage(480));
    assert_eq!(app.visible_entries().0.len(), 20);
    assert_eq!(app.visuals.cache.len(), 21);
    send(&mut app, Msg::OpenFirst);
    assert_eq!(app.current().unwrap().id, "inst-480");
    send(&mut app, Msg::Back);
    assert_eq!(app.visible_entries().0.first(), Some(&480));
    assert_eq!(app.query, "ДОЛИНА");
    send(&mut app, Msg::FilterFavorites);
    assert_eq!(app.visible_entries().1, 250);
    assert_eq!(app.offset, 0);
    send(&mut app, Msg::Search("Долина 498".into()));
    assert_eq!(app.visible_entries().0, [498]);
    assert_eq!(app.visuals.cache.len(), 2);
}

#[test]
fn refresh_does_not_replace_newer_edits_or_retarget_the_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    let scan = app.update(Msg::Rescan);
    assert!(app.library.scanning);
    send(&mut app, Msg::Select(1));
    send(&mut app, Msg::Favorite);
    finish(&mut app, scan);
    assert!(!app.library.scanning);
    assert_eq!(app.current().unwrap().id, "second");
    assert!(app.current().unwrap().favorite);
    send(&mut app, Msg::Go(Page::Library));
    send(&mut app, Msg::Go(Page::Edit));
    send(&mut app, Msg::Back);
    assert_eq!(app.page, Page::Library);
    send(&mut app, Msg::Select(1));
    send(&mut app, Msg::Go(Page::Edit));
    send(&mut app, Msg::Back);
    assert_eq!(app.page, Page::Details);
}
