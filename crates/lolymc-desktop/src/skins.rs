//! Skin selection, local drafts and optional server publication are separate steps.
mod model;
mod view;

use crate::{App, Msg, Page};
use iced::{Task, clipboard, futures::channel::oneshot, widget::image::Handle};
use lolymc_runtime::skins::{Link, Model, Skin, publish};
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
enum Mode {
    #[default]
    Idle,
    Import,
    Remove,
    Pair,
    Consent(Option<Link>),
}

#[derive(Default)]
pub struct State {
    owner: Option<String>,
    epoch: u64,
    saved: Option<Arc<Skin>>,
    draft: Option<Skin>,
    mode: Mode,
    turn: u8,
    image: Option<Handle>,
    loading: bool,
    writing: Option<String>,
    status: String,
    error: String,
}

type Read = Result<Option<Arc<Skin>>, String>;

#[derive(Clone, Debug)]
pub struct Saved {
    skin: Option<Arc<Skin>>,
    delivery: Result<String, String>,
}

#[derive(Clone, Debug)]
pub enum Action {
    Import,
    Browse,
    Chosen(u64, Option<PathBuf>),
    Loaded(u64, Read),
    Prepared(u64, Result<Arc<Skin>, String>),
    Rotate,
    Model(Model),
    Save,
    Remove,
    Pair,
    Paste,
    Linked(u64, Result<Link, String>),
    Command,
    Confirm,
    Finished(String, Result<Saved, String>),
    Cancel,
}

fn work(job: impl FnOnce() -> Action + Send + 'static) -> Task<Msg> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    Task::perform(rx, |v| Msg::Skin(v.unwrap_or(Action::Cancel)))
}

impl State {
    fn skin(&self) -> Option<&Skin> {
        self.draft.as_ref().or(self.saved.as_deref())
    }
    fn render(&mut self) {
        self.image = self.skin().map(|skin| model::render(skin, self.turn));
    }
    pub fn importing(&self) -> bool {
        matches!(self.mode, Mode::Import)
    }
    pub fn cancel(&mut self) -> bool {
        if self.writing.is_some() || (matches!(self.mode, Mode::Idle) && self.draft.is_none()) {
            return false;
        }
        self.epoch = self.epoch.wrapping_add(1);
        self.mode = Mode::Idle;
        self.draft = None;
        self.error.clear();
        self.status.clear();
        self.loading = false;
        self.render();
        true
    }
}

impl App {
    pub fn sync_skin(&mut self) -> Task<Msg> {
        let owner = (self.page == Page::Profiles && !self.demo && self.store.is_some())
            .then_some(&self.data.nick);
        if self.skins.owner.as_ref() == owner {
            return Task::none();
        }
        self.skins = State {
            owner: owner.cloned(),
            epoch: self.skins.epoch.wrapping_add(1),
            writing: self.skins.writing.take(),
            turn: 1,
            ..Default::default()
        };
        let Some(nick) = owner.cloned() else {
            return Task::none();
        };
        let config = self.store.as_ref().unwrap().config_dir().to_owned();
        self.skins.loading = true;
        let epoch = self.skins.epoch;
        work(move || {
            Action::Loaded(
                epoch,
                Skin::load(&config, &nick)
                    .map(|s| s.map(Arc::new))
                    .map_err(|e| e.to_string()),
            )
        })
    }

    pub fn skin_action(&mut self, action: Action) -> Task<Msg> {
        use Action::*;
        let s = &mut self.skins;
        let current =
            s.owner.as_ref() == Some(&self.data.nick) && self.page == Page::Profiles && !self.demo;
        if let Finished(nick, result) = action {
            if s.writing.as_ref() != Some(&nick) {
                return Task::none();
            }
            s.writing = None;
            if current && self.data.nick == nick {
                s.epoch = s.epoch.wrapping_add(1);
                s.loading = false;
                s.status.clear();
                match result {
                    Ok(saved) => {
                        s.cancel();
                        s.saved = saved.skin;
                        match saved.delivery {
                            Ok(status) => s.status = status,
                            Err(e) => s.error = e,
                        }
                        s.render();
                    }
                    Err(e) => s.error = e,
                }
            }
            self.visuals.invalidate();
            return self.refresh_visuals();
        }
        let Some(store) = &self.store else {
            return Task::none();
        };
        if !current {
            return Task::none();
        }
        let nick = self.data.nick.clone();
        let epoch = s.epoch;
        match action {
            Loaded(key, result) if key == epoch => {
                s.loading = false;
                match result {
                    Ok(skin) => {
                        s.saved = skin;
                        s.render();
                    }
                    Err(e) => s.error = e,
                }
            }
            _ if s.writing.is_some() => {}
            Cancel => {
                s.cancel();
            }
            Chosen(key, path) if key == epoch && s.importing() => {
                if let Some(path) = path {
                    s.loading = true;
                    s.epoch = s.epoch.wrapping_add(1);
                    let key = s.epoch;
                    return work(move || {
                        Prepared(
                            key,
                            Skin::import(&path).map(Arc::new).map_err(|e| e.to_string()),
                        )
                    });
                }
                s.loading = false;
            }
            Prepared(key, result) if key == epoch && s.importing() => {
                s.loading = false;
                match result {
                    Ok(skin) => {
                        s.draft = Some(Arc::unwrap_or_clone(skin));
                        s.mode = Mode::Idle;
                        s.error.clear();
                        s.render();
                    }
                    Err(e) => s.error = e,
                }
            }
            _ if s.loading => {}
            Import => {
                s.mode = Mode::Import;
                s.status.clear();
                s.error.clear();
            }
            Browse if s.importing() => {
                s.loading = true;
                return Task::perform(
                    async move {
                        rfd::AsyncFileDialog::new()
                            .set_title(tr!(skins_minecraft_skin))
                            .add_filter("PNG", &["png"])
                            .pick_file()
                            .await
                            .map(|p| p.path().to_owned())
                    },
                    move |path| Msg::Skin(Chosen(epoch, path)),
                );
            }
            Rotate => {
                s.turn = (s.turn + 1) % 12;
                s.render();
            }
            Model(model) => {
                if let Some(skin) = s.skin()
                    && skin.model() != model
                    && skin.texture().height() == 64
                {
                    let mut skin = skin.clone();
                    skin.set_model(model);
                    s.draft = Some(skin);
                    s.status.clear();
                    s.render();
                }
            }
            Remove if s.saved.is_some() => {
                s.mode = Mode::Remove;
                s.status.clear();
                s.error.clear();
            }
            Pair if s.saved.is_some() && s.draft.is_none() => {
                s.mode = Mode::Pair;
                s.status.clear();
                s.error.clear();
            }
            Paste if matches!(s.mode, Mode::Pair) => {
                return clipboard::read().map(move |data| {
                    let link = Link::parse(data.as_deref().unwrap_or_default(), &nick)
                        .map_err(|e| e.to_string());
                    Msg::Skin(Linked(epoch, link))
                });
            }
            Linked(key, result) if key == epoch && matches!(s.mode, Mode::Pair) => match result {
                Ok(link) => {
                    s.mode = Mode::Consent(Some(link));
                    s.error.clear();
                }
                Err(e) => s.error = e,
            },
            Command
                if let Some(skin) = s.saved.as_ref()
                    && s.draft.is_none() =>
            {
                s.status.clear();
                s.error.clear();
                if let Some(cmd) = skin.command() {
                    s.status = tr!(skins_command_copied_paste_it_into).into();
                    return clipboard::write(cmd);
                }
                s.mode = Mode::Consent(None);
            }
            Save | Confirm => {
                let config = store.config_dir().to_owned();
                let save = matches!(action, Save);
                let mut skin = if save {
                    let Some(draft) = s.draft.as_ref() else {
                        return Task::none();
                    };
                    draft.clone()
                } else {
                    let Some(saved) = s.saved.as_ref() else {
                        return Task::none();
                    };
                    if !matches!(s.mode, Mode::Remove | Mode::Consent(_)) || s.draft.is_some() {
                        return Task::none();
                    }
                    (**saved).clone()
                };
                let remove = matches!(s.mode, Mode::Remove);
                let link = if let Mode::Consent(link) = &s.mode {
                    link.clone()
                } else {
                    None
                };
                s.writing = Some(nick.clone());
                s.error.clear();
                s.status = if save || remove {
                    tr!(skins_saving_changes)
                } else {
                    tr!(skins_preparing_skin_for_server)
                }
                .into();
                return work(move || {
                    let result = (|| -> lolymc_runtime::Result<_> {
                        if remove {
                            Skin::remove(&config, &nick)?;
                            return Ok(Saved {
                                skin: None,
                                delivery: Ok(tr!(skins_skin_removed_from_this_computer).into()),
                            });
                        }
                        if !save {
                            publish(&mut skin)?;
                        }
                        skin.save(&config, &nick)?;
                        // An expired pairing link must not lose the completed
                        // MineSkin generation or upload the PNG again on retry.
                        let delivery = if save {
                            Ok(tr!(skins_skin_saved_on_this_computer).into())
                        } else if let Some(link) = link {
                            link.apply(&nick, &skin)
                                .map(|_| tr!(skins_request_sent_to_chank_4).into())
                                .map_err(|e| e.to_string())
                        } else {
                            Ok(tr!(skins_skin_ready_copy_the_chat).into())
                        };
                        Ok(Saved {
                            skin: Some(Arc::new(skin)),
                            delivery,
                        })
                    })()
                    .map_err(|e| e.to_string());
                    Finished(nick, result)
                });
            }
            _ => {}
        }
        Task::none()
    }
    pub fn import_skin(&mut self, path: PathBuf) -> Task<Msg> {
        self.skin_action(Action::Chosen(self.skins.epoch, Some(path)))
    }
}
