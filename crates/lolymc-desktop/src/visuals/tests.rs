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
fn editing_loads_the_saved_thumbnail_and_the_chosen_profile_without_saving_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    send(&mut app, Msg::Go(Page::Profiles));
    send(&mut app, Msg::Visuals(Action::Nick("Birch".into())));
    send(&mut app, Msg::Visuals(Action::Add));
    let file = picture_file(tmp.path());
    let task = app.drop_picture(file.clone());
    finish(&mut app, task);
    send(&mut app, Msg::Visuals(Action::Confirm));
    send(&mut app, Msg::SwitchProfile("Steve".into()));
    send(&mut app, Msg::Select(0));
    let task = app.drop_picture(file);
    finish(&mut app, task);
    send(&mut app, Msg::Visuals(Action::Confirm));
    let saved = app.data.clone();
    let cover = app.cover_slot(0).unwrap();
    let avatar = app.avatar_slot("Birch").unwrap();
    send(&mut app, Msg::Go(Page::Edit));
    assert!(app.visuals.cached(cover.clone(), true).is_some());
    assert!(app.visuals.cached(cover.clone(), false).is_none());
    send(&mut app, Msg::Edit(Change::Profile("Birch".into())));
    assert!(app.visuals.cached(avatar.clone(), false).is_some());
    send(&mut app, Msg::Back);
    assert_eq!(app.page, Page::Details);
    assert_eq!(app.data, saved);
    assert!(app.visuals.cached(cover, false).is_some());
    assert!(app.visuals.cached(avatar, false).is_none());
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

#[test]
fn cover_preview_never_paints_over_the_buttons_or_page_margins() {
    use iced::{
        Color, Font, Pixels, Renderer, Size, Theme,
        advanced::{mouse, renderer::Headless},
    };

    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    send(&mut app, Msg::Select(0));
    let path = tmp.path().join("Обложка.png");
    let green = [0, 255, 0, 255];
    for (width, height) in [(64, 512), (1024, 48)] {
        ::image::RgbaImage::from_pixel(width, height, ::image::Rgba(green))
            .save(&path)
            .unwrap();
        let task = app.drop_picture(path.clone());
        finish(&mut app, task);
        assert!(app.visuals.preview.is_some());

        // Exercise the real raster backend. Layout bounds alone cannot detect
        // an image that spills out of its widget when the renderer paints it.
        let mut renderer = Renderer::new(Font::DEFAULT, Pixels(16.));
        let mut ui = iced_runtime::UserInterface::build(
            container(app.cover_controls()).padding(32),
            Size::new(544., 360.),
            Default::default(),
            &mut renderer,
        );
        ui.draw(
            &mut renderer,
            &Theme::Dark,
            &Default::default(),
            mouse::Cursor::Unavailable,
        );
        let pixels = renderer.screenshot(Size::new(544, 360), 1., Color::BLACK);
        // A 32 px inset surrounds the controls. The 40 px action row and
        // 10 px gap must remain clear, including for a portrait source.
        let top = 32 + 40 + 10;
        let mut painted = 0;
        for (i, &pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            if pixel == green {
                let (x, y) = (i % 544, i / 544);
                assert!(
                    (32..512).contains(&x) && (top..top + 204).contains(&y),
                    "{width} × {height} preview overflow at ({x}, {y})"
                );
                painted += 1;
            }
        }
        // Leave room for antialiasing and the rounded corners.
        assert!(painted > 480 * 204 * 95 / 100);
    }
}

#[test]
fn skins_preview_save_and_reload_by_profile_without_overwriting_avatars() {
    use crate::skins::Action as S;
    use lolymc_runtime::skins::{Model, Skin};
    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    let file = picture_file(tmp.path());
    let active = app.data.nick.clone();
    send(&mut app, Msg::Go(Page::Profiles));
    let task = app.drop_picture(file.clone());
    finish(&mut app, task);
    send(&mut app, Msg::Visuals(Action::Confirm));
    let avatar = app.avatar_slot(&active).unwrap();
    let original = avatar.load(false).unwrap().unwrap();
    ::image::RgbaImage::from_pixel(64, 64, ::image::Rgba([10, 130, 110, 255]))
        .save(&file)
        .unwrap();
    send(&mut app, Msg::Skin(S::Import));
    let task = app.import_skin(file.clone());
    finish(&mut app, task);
    std::fs::remove_file(file).unwrap();
    assert!(Skin::load(tmp.path(), &active).unwrap().is_none());
    send(&mut app, Msg::Skin(S::Model(Model::Slim)));
    for _ in 0..12 {
        send(&mut app, Msg::Skin(S::Rotate));
    }
    send(&mut app, Msg::Skin(S::Save));
    let saved = Skin::load(tmp.path(), &active).unwrap().unwrap();
    assert_eq!(saved.model(), Model::Slim);
    assert_eq!(saved.texture()[(0, 0)].0, [10, 130, 110, 255]);
    assert!(saved.command().is_none());
    assert_eq!(avatar.load(false).unwrap().unwrap(), original);
    send(&mut app, Msg::Skin(S::Remove));
    send(&mut app, Msg::Back);
    assert_eq!(app.page, Page::Profiles);
    assert!(Skin::load(tmp.path(), &active).unwrap().is_some());
    send(&mut app, Msg::Skin(S::Remove));
    send(&mut app, Msg::Skin(S::Confirm));
    assert!(Skin::load(tmp.path(), &active).unwrap().is_none());
    assert_eq!(avatar.load(false).unwrap().unwrap(), original);
}

#[test]
fn delayed_skin_import_cannot_write_to_a_different_player() {
    use crate::skins::Action as S;
    let tmp = tempfile::tempdir().unwrap();
    let mut app = library(tmp.path());
    let nick = app.data.nick.clone();
    let file = picture_file(tmp.path());
    ::image::RgbaImage::from_pixel(64, 32, ::image::Rgba([10, 130, 110, 255]))
        .save(&file)
        .unwrap();
    send(&mut app, Msg::Go(Page::Profiles));
    send(&mut app, Msg::Skin(S::Import));
    let late = app.import_skin(file);
    send(&mut app, Msg::Visuals(Action::Nick("Pine".into())));
    send(&mut app, Msg::Visuals(Action::Add));
    finish(&mut app, late);
    send(&mut app, Msg::Skin(S::Save));
    for name in [&nick, "Pine"] {
        assert!(
            lolymc_runtime::skins::Skin::load(tmp.path(), name)
                .unwrap()
                .is_none()
        );
    }
}
