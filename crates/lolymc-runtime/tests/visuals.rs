use image::{ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use lolymc_core::{instances::Entry, launch::offline_id};
use lolymc_runtime::{
    storage::{self, Store},
    visuals::{Slot, foreign_cover},
};
use std::{fs, path::Path};

fn png(path: &Path) {
    RgbaImage::from_pixel(19, 17, Rgba([180, 90, 255, 190]))
        .save(path)
        .unwrap();
}

#[test]
fn profile_images_and_bound_nicknames_survive_a_switch_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = Store::open(dir.path()).unwrap();
    let mut library = store.initial().unwrap();
    library.profiles.push("Alex".into());
    let mut first = Entry::new("one".into(), "Первый".into(), "1.21".into());
    first.overrides.profile = "Alex".into();
    let other = Entry::new("two".into(), "Второй".into(), "1.21".into());
    library.instances = vec![first, other];
    let image = dir.path().join("Фото игрока.jpg");
    RgbImage::from_pixel(800, 640, Rgb([120, 100, 64]))
        .save(&image)
        .unwrap();
    let avatar = |store: &Store, nick: &str| Slot::Avatar {
        config: store.config_dir().to_owned(),
        nick: nick.into(),
    };
    let active = avatar(&store, "Alex");
    let prepared = active.prepare(&image).unwrap();
    assert_eq!(prepared.preview().dimensions(), (160, 160));
    assert!(active.load(false).unwrap().is_none());
    assert!(avatar(&store, "Steve").apply(Some(&prepared)).is_err());
    active.apply(Some(&prepared)).unwrap();
    assert!(
        store
            .config_dir()
            .join("avatars")
            .join(format!("{}.png", offline_id("Alex").unwrap()))
            .is_file()
    );
    store.save(&library).unwrap();
    drop(store);
    fs::remove_file(image).unwrap();

    let (store, library) = Store::open(dir.path()).unwrap();
    let mut library = library.unwrap();
    for index in [0, 1, 0] {
        let nick = library.instances[index].settings(&library.defaults()).nick;
        assert_eq!(nick, if index == 0 { "Alex" } else { "Steve" });
        assert_eq!(
            avatar(&store, &nick).load(false).unwrap().is_some(),
            index == 0
        );
    }
    library.nick = "Alex".into();
    assert_eq!(
        library.instances[1].settings(&library.defaults()).nick,
        "Alex"
    );
    active.apply(None).unwrap();
    assert!(active.load(false).unwrap().is_none());
}

#[test]
fn missing_instance_keeps_cover_preview_for_retry_without_recreating_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let slot = Slot::Cover {
        root: root.into(),
        id: "travel".into(),
    };
    let input = root.join("original.png");
    png(&input);
    let preview = slot.prepare(&input).unwrap();
    fs::remove_file(input).unwrap();
    let error = slot.apply(Some(&preview)).unwrap_err();
    assert_eq!(
        error.to_string(),
        lolymc_core::tr!(visuals_instance_missing)
    );
    assert!(!root.join("instances").exists());

    fs::create_dir_all(root.join("instances/travel")).unwrap();
    slot.apply(Some(&preview)).unwrap();
    assert_eq!(slot.load(false).unwrap().as_ref(), Some(preview.preview()));
}

#[test]
fn replacement_is_bound_to_the_reviewed_image_and_respects_the_instance_lock() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let game = root.join("instances/world");
    fs::create_dir_all(&game).unwrap();
    let input = root.join("original.png");
    png(&input);
    let slot = Slot::Cover {
        root: root.into(),
        id: "world".into(),
    };
    let prepared = slot.prepare(&input).unwrap();
    fs::write(&input, "changed").unwrap();
    assert!(slot.prepare(&input).is_err());
    assert!(slot.load(false).unwrap().is_none());
    let guard = storage::exclusive(&game.join(".lolymc.lock")).unwrap();
    assert!(slot.apply(Some(&prepared)).is_err());
    drop(guard);
    slot.apply(Some(&prepared)).unwrap();
    assert_eq!(slot.load(false).unwrap().unwrap(), *prepared.preview());
    assert_eq!(fs::read_to_string(&input).unwrap(), "changed");
    let cover = game.join(".lolymc-cover.png");
    assert_eq!(
        image::guess_format(&fs::read(&cover).unwrap()).unwrap(),
        ImageFormat::Png
    );

    RgbImage::from_pixel(1600, 900, Rgb([128, 24, 245]))
        .save(&input)
        .unwrap();
    let replacement = slot.prepare(&input).unwrap();
    slot.apply(Some(&replacement)).unwrap();
    assert_eq!(slot.load(false).unwrap().unwrap().dimensions(), (1280, 720));
    let thumb = slot.load(true).unwrap().unwrap();
    assert!(thumb.width() <= 208 && thumb.height() <= 112);
    slot.apply(None).unwrap();
    assert!(!cover.exists() && input.exists());
}

#[test]
fn migration_only_reads_expected_icons_strips_trailing_data_and_validates_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let parent = base.join("instances/Сборка");
    let common = base.join("icons/Долина.png");
    fs::create_dir_all(&parent).unwrap();
    fs::create_dir_all(base.join("icons")).unwrap();
    assert!(foreign_cover(&parent, None).unwrap().is_none());
    for name in ["..", "../outside", "mod/other", r"dir\secret", "x:y", "nul"] {
        assert!(foreign_cover(&parent, Some(name)).is_err());
    }
    png(&common);
    let mut original = fs::read(&common).unwrap();
    original.extend_from_slice(b"private metadata");
    fs::write(&common, &original).unwrap();
    let normalized = foreign_cover(&parent, Some("Долина")).unwrap().unwrap();
    assert_eq!(image::load_from_memory(&normalized).unwrap().width(), 19);
    assert!(!normalized.ends_with(b"private metadata"));
    assert_eq!(fs::read(&common).unwrap(), original);
    let other = base.join("custom/Сборка");
    fs::create_dir_all(&other).unwrap();
    assert!(foreign_cover(&other, Some("Долина")).unwrap().is_none());

    RgbImage::new(13, 11).save(parent.join("icon.png")).unwrap();
    let local = foreign_cover(&parent, Some("Долина")).unwrap().unwrap();
    assert_eq!(image::load_from_memory(&local).unwrap().width(), 13);
}

#[test]
fn damaged_or_oversized_images_cannot_replace_the_avatar() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("img.png");
    let slot = Slot::Avatar {
        config: dir.path().into(),
        nick: "Alex".into(),
    };
    png(&file);
    let valid = slot.prepare(&file).unwrap();
    slot.apply(Some(&valid)).unwrap();
    RgbImage::new(8193, 1).save(&file).unwrap();
    assert!(slot.prepare(&file).is_err());
    fs::write(&file, b"invalid").unwrap();
    assert!(slot.prepare(&file).is_err());
    fs::File::create(&file)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    assert!(slot.prepare(&file).is_err());
    assert_eq!(&slot.load(false).unwrap().unwrap(), valid.preview());
    assert!(
        Slot::Avatar {
            config: dir.path().into(),
            nick: "../outside".into()
        }
        .load(false)
        .is_err()
    );
}

#[cfg(unix)]
#[test]
fn symlinks_in_icon_folders_and_destinations_are_rejected() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let parent = base.join("instances/world");
    fs::create_dir_all(&parent).unwrap();
    let file = base.join("user.png");
    png(&file);
    symlink(base, base.join("icons")).unwrap();
    assert!(foreign_cover(&parent, Some("user")).is_err());
    symlink(&file, parent.join("icon.png")).unwrap();
    assert!(foreign_cover(&parent, None).is_err());
    symlink(&file, parent.join(".lolymc-cover.png")).unwrap();
    let slot = Slot::Cover {
        root: base.into(),
        id: "world".into(),
    };
    assert!(slot.apply(Some(&slot.prepare(&file).unwrap())).is_err());
    assert!(slot.apply(None).is_err());
    assert!(file.exists());
}
