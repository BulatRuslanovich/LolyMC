//! One worker and at most 64 cached icons plus one batch. A file revision, never
//! its display name or path alone, identifies an installed icon.
use crate::{
    App, Msg, Page,
    ui::{SEMIBOLD, colors},
};
use iced::{
    Element, Task, border, color,
    widget::{container, image, image::Handle, text},
};
use lolymc_core::{content::Item, modrinth::Project};
use lolymc_runtime::{content, modrinth, storage::Entry};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

#[derive(Default)]
pub struct State {
    cache: HashMap<String, Option<Handle>>,
    active: bool,
}
pub enum Request {
    Local(Arc<(PathBuf, Entry)>, String, String, String),
    Catalog(String, String),
}

impl Request {
    fn key(&self) -> &str {
        match self {
            Self::Local(_, _, hash, _) => hash,
            Self::Catalog(_, url) => url,
        }
    }
    fn load(&self) -> Option<Handle> {
        let pixels = match self {
            Self::Local(target, path, hash, icon) => {
                content::thumbnail(&target.0, &target.1, path, hash, icon)
            }
            Self::Catalog(id, url) => modrinth::thumbnail(id, url),
        }
        .ok()?;
        Some(Handle::from_rgba(
            pixels.width(),
            pixels.height(),
            pixels.into_raw(),
        ))
    }
    pub fn local(target: &Arc<(PathBuf, Entry)>, item: &Item) -> Option<Self> {
        let icon = item
            .metadata
            .mods
            .iter()
            .find(|m| !m.embedded)?
            .icon
            .clone()?;
        Some(Self::Local(
            target.clone(),
            item.path.clone(),
            item.sha256.clone(),
            icon,
        ))
    }
    pub fn catalog(project: &Project) -> Option<Self> {
        let url = project.icon_url.as_ref()?;
        modrinth::icon_url(&project.id, url).then(|| Self::Catalog(project.id.clone(), url.clone()))
    }
}

impl State {
    pub fn complete(&mut self, values: Vec<(String, Option<Handle>)>) {
        self.active = false;
        self.cache.extend(values);
    }
    pub fn icon<'a>(&self, key: &str, name: &str, edge: u32) -> Element<'a, Msg> {
        if let Some(Some(handle)) = self.cache.get(key) {
            return image(handle.clone())
                .width(edge)
                .height(edge)
                .content_fit(iced::ContentFit::Contain)
                .into();
        }
        let initials = name
            .split_whitespace()
            .filter_map(|s| s.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        container(
            text(initials)
                .font(SEMIBOLD)
                .size(edge * 2 / 5)
                .color(colors().accent),
        )
        .center(edge)
        .style(|_| container::background(color!(0x3c3157)).border(border::rounded(8)))
        .into()
    }
}
impl App {
    pub fn refresh_icons(&mut self) -> Task<Msg> {
        if self.thumbnails.active {
            return Task::none();
        }
        let mut requested = match self.page {
            Page::Content => self.content.icons(),
            Page::Modrinth => self.modrinth.icons(),
            _ => return Task::none(),
        };
        if self.thumbnails.cache.len() > 64 {
            self.thumbnails
                .cache
                .retain(|key, _| requested.iter().any(|r| r.key() == key));
        }
        requested.retain(|request| !self.thumbnails.cache.contains_key(request.key()));
        if requested.is_empty() {
            return Task::none();
        }
        let batch = if self.page == Page::Modrinth { 1 } else { 4 };
        self.thumbnails.active = true;
        let (send, recv) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let icons = requested
                .into_iter()
                .take(batch)
                .map(|request| (request.key().to_owned(), request.load()))
                .collect();
            let _ = send.send(icons);
        });
        Task::perform(recv, |result| Msg::Thumbnails(result.unwrap_or_default()))
    }
}
