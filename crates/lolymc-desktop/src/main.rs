mod art;
use lolymc_runtime::launch::Progress;
use lolymc_runtime::storage::{Entry, Library, Store};
mod ui;
use iced::{Element, Task, Theme};
use std::path::Path;

fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .title("LolyMC   /   Прототип")
        .window(iced::window::Settings {
            size: iced::Size::new(1160., 760.),
            min_size: Some(iced::Size::new(920., 620.)),
            ..Default::default()
        })
        .theme(|_: &App| Theme::Dark)
        .run()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Page {
    Library,
    Create,
    Details,
    Settings,
    Activity,
}
#[derive(Clone, Debug)]
enum Msg {
    Go(Page),
    Select(usize),
    Search(String),
    Layout(bool),
    Name(String),
    Version(String),
    Create,
    Root(String),
    Java(String),
    Nick(String),
    Play,
    Progress(Progress),
    Finished(Result<(), String>),
}
#[derive(Clone)]
struct Instance {
    name: String,
    version: String,
    mods: Vec<&'static str>,
    demo: bool,
}
struct App {
    store: Option<Store>,
    storage_error: String,
    page: Page,
    items: Vec<Instance>,
    selected: usize,
    query: String,
    compact: bool,
    name: String,
    version: String,
    root: String,
    java: String,
    nick: String,
    busy: bool,
    progress: Option<f32>,
    status: String,
}

impl App {
    fn new() -> Self {
        let mut app = Self::demo();
        if std::env::args().any(|a| a == "--demo") {
            return app;
        }
        app.items.clear();
        match Store::local() {
            Ok((store, state)) => {
                app.store = Some(store);
                if let Some(state) = state {
                    app.root = state.root;
                    app.java = state.java;
                    app.nick = state.nick;
                    app.compact |= state.compact;
                    app.items = state
                        .instances
                        .into_iter()
                        .map(|i| Instance {
                            name: i.name,
                            version: i.version,
                            mods: vec![],
                            demo: false,
                        })
                        .collect();
                    app.selected = app
                        .items
                        .iter()
                        .position(|i| Some(&i.version) == state.selected.as_ref())
                        .unwrap_or(0);
                }
            }
            Err(e) => {
                app.storage_error = format!("Настройки недоступны. Изменения не сохранятся. {e}")
            }
        }
        app
    }
    fn save(&mut self) {
        let Some(store) = &self.store else { return };
        let data = Library {
            schema: 1,
            root: self.root.clone(),
            java: self.java.clone(),
            nick: self.nick.clone(),
            compact: self.compact,
            selected: self.items.get(self.selected).map(|i| i.version.clone()),
            instances: self
                .items
                .iter()
                .filter(|i| !i.demo)
                .map(|i| Entry {
                    name: i.name.clone(),
                    version: i.version.clone(),
                })
                .collect(),
        };
        self.storage_error = match store.save(&data) {
            Ok(()) => String::new(),
            Err(e) => format!("Не удалось сохранить настройки. {e}"),
        };
    }
    fn demo() -> Self {
        let mut items = Vec::new();
        for (name, version, mods) in [
            (
                "Тихая долина",
                "1.21.1",
                vec!["Sodium", "Iris", "Mod Menu", "Lithium"],
            ),
            ("Северный лес", "1.20.1", vec!["Create", "Flywheel", "JEI"]),
            (
                "Красные пески",
                "1.16.5",
                vec!["Biomes O’ Plenty", "JourneyMap"],
            ),
            (
                "Звёздный край",
                "1.18.2",
                vec!["Xaero’s Minimap", "AppleSkin"],
            ),
        ] {
            items.push(Instance {
                name: name.into(),
                version: version.into(),
                mods,
                demo: true,
            })
        }
        Self {
            items,
            store: None,
            storage_error: String::new(),
            page: Page::Library,
            selected: 0,
            query: String::new(),
            compact: std::env::args().any(|arg| arg == "--compact"),
            name: String::new(),
            version: String::new(),
            root: String::new(),
            java: "java".into(),
            nick: "Steve".into(),
            busy: false,
            progress: None,
            status: String::new(),
        }
    }
    fn go(&mut self, page: Page) {
        if self.page == Page::Settings {
            self.save()
        }
        self.page = page;
        self.query.clear()
    }
    fn can_create(&self) -> bool {
        !self.name.trim().is_empty()
            && self.name.chars().count() <= 28
            && !self.version.is_empty()
            && self.version.len() <= 40
            && self
                .version
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
            && self
                .items
                .iter()
                .all(|i| i.demo || i.version != self.version)
    }
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Go(page) => self.go(page),
            Msg::Select(i) => {
                self.selected = i;
                self.save();
                self.go(Page::Details)
            }
            Msg::Search(v) => self.query = v,
            Msg::Layout(v) => {
                self.compact = v;
                self.save();
            }
            Msg::Root(v) => self.root = v,
            Msg::Java(v) => self.java = v,
            Msg::Nick(v) => self.nick = v,
            Msg::Name(v) => self.name = v,
            Msg::Version(v) => self.version = v,
            Msg::Create if self.can_create() => {
                self.items.push(Instance {
                    name: self.name.trim().into(),
                    version: self.version.clone(),
                    mods: vec![],
                    demo: false,
                });
                self.name.clear();
                self.version.clear();
                self.selected = self.items.len() - 1;
                self.save();
                self.go(Page::Library)
            }
            Msg::Play if !self.busy && self.items.get(self.selected).is_some_and(|i| !i.demo) => {
                if !Path::new(&self.root).is_absolute()
                    || self.java.is_empty()
                    || self.nick.is_empty()
                {
                    self.go(Page::Settings);
                    return Task::none();
                }
                let (id, root, java, nick) = (
                    self.items[self.selected].version.clone(),
                    self.root.clone(),
                    self.java.clone(),
                    self.nick.clone(),
                );
                self.status =
                    format!("Проверка файлов и запуск Minecraft {id}. Ожидание завершения игры…");
                self.busy = true;
                self.go(Page::Activity);
                let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
                std::thread::spawn(move || {
                    let result = lolymc_runtime::launch::launch_with_progress(
                        "play",
                        &id,
                        &root,
                        &java,
                        &nick,
                        |event| {
                            let _ = sender.unbounded_send(Msg::Progress(event));
                        },
                    );
                    let _ = sender.unbounded_send(Msg::Finished(result.map_err(|e| e.to_string())));
                });
                return Task::run(receiver, std::convert::identity);
            }
            Msg::Progress(Progress::Assets(done, total)) => {
                self.status = format!("Проверка ресурсов   {done} / {total}");
                self.progress = Some(done as f32 / total.max(1) as f32);
            }
            Msg::Progress(Progress::Running) => {
                self.progress = None;
                self.status = "Процесс Java запущен. Ожидание завершения игры…".into()
            }
            Msg::Finished(result) => {
                self.progress = None;
                self.busy = false;
                self.status = match result {
                    Ok(()) => "Игра завершена".into(),
                    Err(e) => format!("Ошибка запуска — {e}"),
                };
            }
            _ => {}
        }
        Task::none()
    }
    fn view(&self) -> Element<'_, Msg> {
        self.shell()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_resets_on_failure() {
        let mut app = App::demo();
        app.busy = true;
        let _ = app.update(Msg::Progress(Progress::Assets(32, 64)));
        assert_eq!(app.progress, Some(0.5));
        let _ = app.update(Msg::Finished(Err("test".into())));
        assert_eq!(app.progress, None);
        assert!(!app.busy);
    }
    #[test]
    fn demo_cannot_launch() {
        let mut app = App::demo();
        let _ = app.update(Msg::Play);
        assert!(!app.busy);
    }
    #[test]
    fn creation_is_local_and_rejects_duplicate_versions() {
        let mut app = App::demo();
        for msg in [
            Msg::Name("Моя игра".into()),
            Msg::Version("26.3".into()),
            Msg::Create,
        ] {
            let _ = app.update(msg);
        }
        assert_eq!(app.items.len(), 5);
        assert!(!app.items[app.selected].demo);
        app.name = "Другая".into();
        app.version = "26.3".into();
        assert!(!app.can_create());
        let _ = app.update(Msg::Play);
        assert_eq!(app.page, Page::Settings);
    }
}
