//! Native images are read only for the current page. Rendering never opens a file.
//! A preview owns the decoded image so a subsequent change of the source file
//! cannot change what the user confirmed.
use crate::{
    App, Msg, Page,
    ui::{action, bold, colors, note},
};
use iced::{
    Alignment, Element, Fill, Task, border, color,
    futures::channel::oneshot,
    widget::{column, container, image, image::Handle, row, space, text},
};
use lolymc_core::launch::offline_id;
use lolymc_runtime::visuals::{Pixels, Prepared, Slot};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

type Key = (Slot, bool);
type Picture = Result<Option<Handle>, String>;

#[derive(Default)]
pub struct State {
    cache: HashMap<Key, Picture>,
    skin_faces: std::collections::HashSet<Slot>,
    stale: std::collections::HashSet<Key>,
    loading: bool,
    revision: u64,
    request: u64,
    editing: Option<Slot>,
    reading: bool,
    saving: bool,
    preview: Option<Arc<Prepared>>,
    image: Option<Handle>,
    error: String,
    nick: String,
}

#[derive(Clone, Debug)]
pub enum Action {
    Loaded(u64, Vec<(Key, Picture, bool)>),
    Pick,
    Chosen(u64, Option<PathBuf>),
    Prepared(u64, Result<Arc<Prepared>, String>),
    Reset,
    Confirm,
    Saved(Slot, Result<(), String>),
    Discard,
    Nick(String),
    Add,
}

fn handle(pixels: Pixels) -> Handle {
    Handle::from_rgba(pixels.width(), pixels.height(), pixels.into_raw())
}

fn avatar_picture(handle: Handle, edge: u32) -> iced::widget::Image {
    image(handle).width(edge).height(edge)
}

fn background(run: impl FnOnce() -> Action + Send + 'static) -> Task<Msg> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(run());
    });
    Task::perform(rx, |result| Msg::Visuals(result.unwrap_or(Action::Discard)))
}

impl State {
    pub fn invalidate(&mut self) {
        self.stale = self.cache.keys().cloned().collect();
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn discard(&mut self) -> bool {
        self.request = self.request.wrapping_add(1);
        self.reading = false;
        self.preview = None;
        self.image = None;
        self.error.clear();
        self.editing.take().is_some()
    }
    fn cached(&self, slot: Slot, small: bool) -> Option<Handle> {
        self.cache
            .get(&(slot, small))
            .and_then(|v| v.as_ref().ok())
            .cloned()
            .flatten()
    }
}

impl App {
    fn avatar_slot(&self, nick: &str) -> Option<Slot> {
        Some(Slot::Avatar {
            config: self.store.as_ref()?.config_dir().to_owned(),
            nick: nick.into(),
        })
    }
    fn cover_slot(&self, index: usize) -> Option<Slot> {
        let item = self.data.instances.get(index)?;
        let root = if item.root.is_empty() {
            &self.data.root
        } else {
            &item.root
        };
        Some(Slot::Cover {
            root: root.into(),
            id: item.id.clone(),
        })
    }
    fn editing_slot(&self) -> Option<Slot> {
        match self.page {
            Page::Details => self.cover_slot(self.selected()),
            Page::Profiles => self.avatar_slot(&self.data.nick),
            _ => None,
        }
    }
    pub fn refresh_visuals(&mut self) -> Task<Msg> {
        if self.demo || self.store.is_none() || self.page == Page::Welcome {
            return Task::none();
        }
        if self.visuals.editing.is_some() && self.visuals.editing != self.editing_slot() {
            self.visuals.discard();
        }
        // Serialize page reads, even while the user is typing a search. On
        // completion we re-evaluate the viewport before doing any more work.
        if self.visuals.loading {
            return Task::none();
        }
        let mut wanted = Vec::new();
        if let Some(slot) = self.avatar_slot(&self.data.nick) {
            wanted.push((slot, false));
        }
        if (self.page == Page::Details
            || (self.page == Page::Library && self.data.instances.len() == 1))
            && let Some(slot) = self.cover_slot(self.selected())
        {
            wanted.push((slot, false));
        }
        if self.page == Page::Edit
            && let Some(slot) = self.cover_slot(self.selected())
        {
            wanted.push((slot, true));
        }
        if self.page == Page::Library && self.data.instances.len() > 1 {
            let (visible, _) = self.visible_entries();
            for &index in visible {
                if let Some(slot) = self.cover_slot(index) {
                    wanted.push((slot, true));
                }
            }
        }
        if matches!(self.page, Page::Create | Page::Edit) {
            let profile = self.form.profile.trim();
            if profile != self.data.nick
                && self.data.profiles.iter().any(|nick| nick == profile)
                && let Some(slot) = self.avatar_slot(profile)
            {
                wanted.push((slot, false));
            }
        }
        if self.page == Page::Profiles {
            for nick in self
                .data
                .profiles
                .iter()
                .filter(|n| *n != &self.data.nick)
                .take(32)
            {
                if let Some(slot) = self.avatar_slot(nick) {
                    wanted.push((slot, false));
                }
            }
        }
        self.visuals.cache.retain(|key, _| wanted.contains(key));
        self.visuals.stale.retain(|key| wanted.contains(key));
        self.visuals
            .skin_faces
            .retain(|slot| wanted.iter().any(|(s, _)| s == slot));
        wanted.retain(|key| {
            self.visuals.stale.contains(key) || !self.visuals.cache.contains_key(key)
        });
        if wanted.is_empty() {
            return Task::none();
        }
        self.visuals.loading = true;
        let revision = self.visuals.revision;
        background(move || {
            let mut rows = vec![];
            // Paint the first pictures promptly even when the rest live on a slow disk.
            for key in wanted.into_iter().take(6) {
                let mut image = key.0.load(key.1);
                let mut face = false;
                if let Slot::Avatar { config, nick } = &key.0
                    && matches!(image, Ok(None))
                    && let Ok(Some(skin)) = lolymc_runtime::skins::Skin::load(config, nick)
                {
                    image = Ok(Some(skin.head()));
                    face = true;
                }
                rows.push((
                    key,
                    image.map(|p| p.map(handle)).map_err(|e| e.to_string()),
                    face,
                ));
            }
            Action::Loaded(revision, rows)
        })
    }

    pub fn drop_picture(&mut self, path: PathBuf) -> Task<Msg> {
        if self.demo || self.visuals.saving || self.editing_slot().is_none() {
            return Task::none();
        }
        self.visuals.discard();
        self.visuals.editing = self.editing_slot();
        self.visuals_action(Action::Chosen(self.visuals.request, Some(path)))
    }

    pub fn visuals_action(&mut self, msg: Action) -> Task<Msg> {
        use Action::*;
        match msg {
            Loaded(revision, rows) => {
                self.visuals.loading = false;
                if revision == self.visuals.revision {
                    for (key, value, face) in rows {
                        if face {
                            self.visuals.skin_faces.insert(key.0.clone());
                        } else {
                            self.visuals.skin_faces.remove(&key.0);
                        }
                        self.visuals.stale.remove(&key);
                        // Reuse the handle when F5 found the same pixels. A new
                        // handle would start a fade even for an unchanged cover.
                        if let (
                            Some(Ok(Some(Handle::Rgba {
                                width: w,
                                height: h,
                                pixels: old,
                                ..
                            }))),
                            Ok(Some(Handle::Rgba {
                                width,
                                height,
                                pixels,
                                ..
                            })),
                        ) = (self.visuals.cache.get(&key), &value)
                            && (w, h) == (width, height)
                            && old == pixels
                        {
                            continue;
                        }
                        self.visuals.cache.insert(key, value);
                    }
                }
                return self.refresh_visuals();
            }
            Saved(slot, result) => {
                self.visuals.saving = false;
                self.visuals.invalidate();
                if let Err(message) = result {
                    if self.editing_slot().as_ref() == Some(&slot) {
                        self.visuals.error = message;
                    } else {
                        self.storage_error = message;
                    }
                } else {
                    self.visuals.discard();
                }
                return self.refresh_visuals();
            }
            Nick(nick) => {
                self.visuals.nick = nick;
                self.visuals.error.clear()
            }
            Add if self.page == Page::Profiles => {
                let nick = self.visuals.nick.trim();
                if offline_id(nick).is_err() {
                    self.visuals.error = tr!(visuals_use_1_16_latin_letters).into();
                } else if self.data.profiles.iter().any(|existing| existing == nick) {
                    self.visuals.error = tr!(visuals_this_profile_already_exists_select).into();
                } else {
                    let mut next = self.data.clone();
                    next.nick = nick.to_owned();
                    next.profiles.push(next.nick.clone());
                    if let Err(err) = self.persist(next) {
                        self.visuals.error = err.to_string();
                    } else {
                        self.visuals.nick.clear();
                        self.visuals.discard();
                        return self.refresh_visuals();
                    }
                }
            }
            Discard => {
                self.visuals.discard();
            }
            _ if self.demo || self.visuals.saving => {}
            Pick | Reset if self.editing_slot().is_some() => {
                self.visuals.discard();
                self.visuals.editing = self.editing_slot();
                if matches!(msg, Pick) {
                    let request = self.visuals.request;
                    self.visuals.reading = true;
                    return Task::perform(
                        async move {
                            let file = rfd::AsyncFileDialog::new()
                                .set_title(tr!(visuals_profile_or_instance_image))
                                .add_filter("PNG, JPEG", &["png", "jpg", "jpeg"])
                                .pick_file()
                                .await;
                            file.map(|f| f.path().to_owned())
                        },
                        move |path| Msg::Visuals(Chosen(request, path)),
                    );
                }
            }
            Chosen(request, path)
                if request == self.visuals.request
                    && self.visuals.editing == self.editing_slot() =>
            {
                if let (Some(slot), Some(path)) = (self.editing_slot(), path) {
                    self.visuals.reading = true;
                    return background(move || {
                        Prepared(
                            request,
                            slot.prepare(&path).map(Arc::new).map_err(|e| e.to_string()),
                        )
                    });
                }
                self.visuals.discard();
            }
            Prepared(request, result)
                if self.visuals.request == request
                    && self.visuals.editing == self.editing_slot() =>
            {
                self.visuals.reading = false;
                match result {
                    Ok(prepared) => {
                        self.visuals.image = Some(handle(prepared.preview().clone()));
                        self.visuals.preview = Some(prepared);
                    }
                    Err(e) => {
                        self.visuals.discard();
                        self.visuals.error = e;
                    }
                }
            }
            Confirm if !self.visuals.reading => {
                if let Some(slot) = self.visuals.editing.clone()
                    && self.editing_slot().as_ref() == Some(&slot)
                {
                    let image = self.visuals.preview.clone();
                    self.visuals.saving = true;
                    return background(move || {
                        let result = slot.apply(image.as_deref()).map_err(|e| e.to_string());
                        Saved(slot, result)
                    });
                }
            }
            _ => {}
        }
        Task::none()
    }
    pub fn cover(&self, index: usize, height: u32) -> Element<'_, Msg> {
        let handle = self
            .cover_slot(index)
            .and_then(|slot| self.visuals.cached(slot, (1..=120).contains(&height)));
        crate::artwork::cover(index, handle, height)
    }

    pub fn avatar(&self, nick: &str, edge: u32) -> Element<'_, Msg> {
        let handle = self
            .avatar_slot(nick)
            .and_then(|slot| self.visuals.cached(slot, false));
        if let Some(handle) = handle {
            return avatar_picture(handle, edge)
                .border_radius(edge as f32 * 0.3)
                .into();
        }
        let letter = nick
            .chars()
            .next()
            .unwrap_or('?')
            .to_ascii_uppercase()
            .to_string();
        container(text(letter).size(edge / 2).color(colors().accent))
            .center_x(edge)
            .center_y(edge)
            .style(move |_| {
                container::background(color!(0x3c3157)).border(border::rounded(edge as f32 * 0.3))
            })
            .into()
    }

    pub fn cover_controls(&self) -> Element<'_, Msg> {
        let avatar = self.page == Page::Profiles;
        let mut controls = column![].spacing(10);
        if !self.visuals.error.is_empty() {
            controls = controls.push(text(&self.visuals.error).color(color!(0xffbc8a)).size(15));
        }
        if self.visuals.saving {
            return controls.push(note(tr!(visuals_saving))).into();
        }
        if self.visuals.reading {
            return controls
                .push(
                    row![
                        note(tr!(visuals_reading_image)),
                        action(tr!(content_cancel), Msg::Visuals(Action::Discard), false)
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .into();
        }
        if self.visuals.editing.is_some() && self.visuals.editing == self.editing_slot() {
            let actions = row![
                action(
                    if self.visuals.preview.is_some() {
                        tr!(visuals_save_image)
                    } else {
                        tr!(visuals_confirm)
                    },
                    Msg::Visuals(Action::Confirm),
                    true
                ),
                action(tr!(content_cancel), Msg::Visuals(Action::Discard), false)
            ]
            .spacing(10);
            if let Some(handle) = self.visuals.image.clone() {
                if !avatar {
                    // Use the same explicit clip as saved covers. ContentFit::Cover
                    // alone can draw outside the preview with tiny-skia.
                    let preview = crate::artwork::cover(self.selected(), Some(handle), 204);
                    return controls.push(actions).push(preview).into();
                }
                controls = controls.push(avatar_picture(handle, 112));
            } else {
                controls = controls.push(note(if avatar {
                    tr!(visuals_remove_this_profile_s_avatar)
                } else {
                    tr!(visuals_restore_default_cover)
                }));
            }
            return controls.push(actions).into();
        }
        let mut buttons = row![action(
            if avatar {
                tr!(visuals_choose_avatar)
            } else {
                tr!(visuals_choose_cover)
            },
            Msg::Visuals(Action::Pick),
            false
        )]
        .align_y(Alignment::Center)
        .spacing(10);
        if let Some(value) = self
            .editing_slot()
            .filter(|s| !self.visuals.skin_faces.contains(s))
            .and_then(|s| self.visuals.cache.get(&(s, false)))
        {
            if let Err(message) = value {
                controls = controls.push(text(message).size(14).color(color!(0xffbc8a)))
            }
            if !matches!(value, Ok(None)) {
                buttons =
                    buttons.push(action(tr!(packs_reset), Msg::Visuals(Action::Reset), false));
            }
        }
        controls
            .push(buttons)
            .push(note(tr!(visuals_drop_a_png_or_jpeg)))
            .into()
    }

    pub fn profiles_view(&self) -> Element<'_, Msg> {
        use crate::ui::{field, heading, panel};
        let active = row![
            self.avatar(&self.data.nick, 68),
            column![
                text(tr!(ui_active_profile)).size(14).color(colors().accent),
                bold(&self.data.nick, 22)
            ]
            .spacing(5)
            .width(Fill),
            (!self.demo).then(|| self.cover_controls())
        ]
        .spacing(16)
        .align_y(Alignment::Center);
        let mut list = column![
            row![
                bold(tr!(ui_profiles), 28),
                space::horizontal(),
                action(tr!(content_library), Msg::Go(Page::Library), false)
            ]
            .align_y(Alignment::Center),
            panel(active),
            (!self.demo).then(|| self.skins.view())
        ]
        .spacing(16);
        if let Some(entry) = self.current()
            && !entry.overrides.profile.is_empty()
        {
            list = list.push(
                text(tr!(
                    visuals_instance_uses_the_pinned_profile,
                    entry.name,
                    entry.overrides.profile
                ))
                .color(colors().accent)
                .size(15),
            );
        }
        list = list.push(panel(
            column![
                heading(crate::icons::Glyph::Plus, tr!(visuals_new_profile)),
                row![
                    field(tr!(ui_player_name), &self.visuals.nick)
                        .on_input(|s| Msg::Visuals(Action::Nick(s)))
                        .on_submit(Msg::Visuals(Action::Add)),
                    action(
                        tr!(visuals_create_and_select),
                        Msg::Visuals(Action::Add),
                        true
                    )
                ]
                .spacing(12),
                note(tr!(visuals_each_name_has_its_own))
            ]
            .spacing(12),
        ));
        if self.data.profiles.len() > 1 {
            list = list.push(bold(tr!(visuals_other_profiles), 20));
        }
        if self.demo && !self.visuals.error.is_empty() {
            list = list.push(text(&self.visuals.error).color(color!(0xffbc8a)).size(15));
        }
        for other in self
            .data
            .profiles
            .iter()
            .filter(|n| n.as_str() != self.data.nick)
        {
            list = list.push(panel(
                row![
                    self.avatar(other, 38),
                    text(other).color(colors().muted),
                    space::horizontal(),
                    action(
                        tr!(modrinth_select),
                        Msg::SwitchProfile(other.clone()),
                        false
                    )
                    .id(format!("profile-{other}"))
                ]
                .align_y(Alignment::Center)
                .spacing(12),
            ));
        }
        list.into()
    }
}

#[cfg(test)]
mod tests;
