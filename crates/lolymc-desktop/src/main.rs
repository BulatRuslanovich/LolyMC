#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod art;
mod content;
mod diagnostics;
mod forms;
mod installer;
mod modrinth;
mod packs;
mod ui;
mod worlds;
use forms::{Change, Form};
use iced::{Element, Task, Theme};
use lolymc_runtime::{
    Result as RuntimeResult,
    launch::{Cancel, Progress},
    storage::{self, Entry, Library, Store},
};
use std::{collections::VecDeque, path::Path};

fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .title("LolyMC")
        .subscription(App::subscription)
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
    Welcome,
    Library,
    Create,
    Details,
    Edit,
    Settings,
    Activity,
    Content,
    Worlds,
    Diagnostics,
    Packs,
    Modrinth,
}

#[derive(Clone, Debug)]
enum Msg {
    Go(Page),
    Select(usize),
    Search(String),
    Layout(bool),
    Edit(Change),
    Submit,
    Favorite,
    FilterFavorites,
    SwitchProfile(String),
    Rescan,
    Install(installer::Action),
    Content(content::Action),
    Worlds(worlds::Action),
    Diagnostics(diagnostics::Action),
    Packs(packs::Action),
    Modrinth(modrinth::Action),
    Dropped(std::path::PathBuf),
    FlushDrops,
    BrowseRoot,
    BrowseJava,
    Chosen(Option<Change>),
    Back,
    Focus(bool),
    Play,
    Cancel,
    Progress(Progress),
    Finished(Result<(), String>),
}

struct App {
    installer: installer::Installer,
    content: content::State,
    worlds: worlds::State,
    diagnostics: diagnostics::State,
    packs: packs::State,
    modrinth: modrinth::State,
    dropped: Vec<std::path::PathBuf>,
    store: Option<Store>,
    storage_error: String,
    demo: bool,
    page: Page,
    data: Library,
    form: Form,
    query: String,
    favorites: bool,
    job: Option<Cancel>,
    running: bool,
    progress: Option<f32>,
    status: String,
    logs: VecDeque<String>,
}

impl App {
    fn new() -> Self {
        if std::env::args_os().any(|a| a == "--demo") {
            return Self::demo();
        }
        let mut app = match Self::open() {
            Ok(app) => app,
            Err(e) => {
                let mut app = Self::empty(Library::new(String::new()));
                app.storage_error = format!("Не удалось открыть библиотеку. {e}");
                app
            }
        };
        if std::env::args_os().any(|a| a == "--compact") {
            app.data.compact = true
        }
        app
    }
    fn open() -> RuntimeResult<Self> {
        let (store, state) = Store::local()?;
        let first = state.is_none();
        let data = state.unwrap_or(store.initial()?);
        let mut app = Self::empty(data);
        app.store = Some(store);
        if first {
            app.go(Page::Welcome)
        } else if let Err(e) = app.rescan() {
            app.storage_error = e.to_string();
        }
        Ok(app)
    }
    fn empty(data: Library) -> Self {
        Self {
            data,
            installer: installer::Installer::default(),
            content: Default::default(),
            worlds: Default::default(),
            diagnostics: Default::default(),
            packs: Default::default(),
            modrinth: Default::default(),
            dropped: vec![],
            store: None,
            storage_error: String::new(),
            demo: false,
            page: Page::Library,
            form: Form::default(),
            query: String::new(),
            favorites: false,
            job: None,
            running: false,
            progress: None,
            status: String::new(),
            logs: VecDeque::new(),
        }
    }
    fn demo() -> Self {
        let mut app = Self::empty(Library::new(String::new()));
        app.demo = true;
        app.data.compact = std::env::args_os().any(|a| a == "--compact");
        for (i, (name, version)) in [
            ("Тихая долина", "1.21.1"),
            ("Северный лес", "1.20.1"),
            ("Красные пески", "1.16.5"),
            ("Звёздный край", "1.18.2"),
        ]
        .into_iter()
        .enumerate()
        {
            app.data
                .instances
                .push(Entry::new(format!("demo-{i}"), name.into(), version.into()));
        }
        app
    }
    fn selected(&self) -> usize {
        self.data
            .instances
            .iter()
            .position(|i| Some(&i.id) == self.data.selected.as_ref())
            .unwrap_or_default()
    }
    fn current(&self) -> Option<&Entry> {
        self.data.instances.get(self.selected())
    }
    fn persist(&mut self, next: Library) -> RuntimeResult<()> {
        if !self.demo {
            self.store
                .as_ref()
                .ok_or("Недоступно хранилище настроек")?
                .save(&next)?
        }
        self.data = next;
        Ok(())
    }
    fn rescan(&mut self) -> RuntimeResult<()> {
        if self.demo {
            return Ok(());
        }
        let (found, warnings) = storage::discover(Path::new(&self.data.root))?;
        let mut next = self.data.clone();
        let mut known: std::collections::HashSet<_> = next
            .instances
            .iter()
            .map(|item| item.id.to_lowercase())
            .collect();
        for entry in found {
            if known.insert(entry.id.to_lowercase()) {
                next.instances.push(entry)
            }
        }
        if next.instances.len() != self.data.instances.len() {
            self.persist(next)?
        }
        self.scan_pins();
        self.storage_error = warnings.join("\n");
        Ok(())
    }
    fn go(&mut self, page: Page) {
        match page {
            Page::Create => self.form = Form::default(),
            Page::Settings | Page::Welcome => self.form = Form::from_library(&self.data),
            Page::Edit => {
                if let Some(current) = self.current() {
                    self.form = Form::from_instance(current)
                } else {
                    return;
                }
            }
            Page::Details if self.current().is_none() => return,
            _ => {}
        }
        self.page = page;
        self.query.clear();
    }
    fn store_item(&mut self, item: Entry) -> RuntimeResult<()> {
        let mut next = self.data.clone();
        if !self.demo {
            let settings = item.settings(&next.defaults());
            storage::write_record(Path::new(&settings.root), &item)?;
        }
        next.selected = Some(item.id.clone());
        if let Some(existing) = next.instances.iter_mut().find(|i| i.id == item.id) {
            *existing = item
        } else {
            next.instances.push(item)
        }
        self.persist(next)?;
        self.scan_pins();
        Ok(())
    }
    fn submit(&mut self) -> RuntimeResult<()> {
        match self.page {
            Page::Welcome | Page::Settings => {
                let data = self
                    .form
                    .apply_defaults(&self.data, self.page == Page::Welcome)?;
                if !self.demo {
                    storage::ensure_root(Path::new(&data.root))?
                }
                if self.data.root != data.root {
                    self.installer.versions.clear()
                }
                self.persist(data)?;
                self.go(Page::Library);
                self.rescan()?;
            }
            Page::Create | Page::Edit => {
                let existing = if self.page == Page::Edit {
                    self.current()
                } else {
                    None
                };
                let item = self.form.instance(existing)?;
                self.store_item(item)?;
                self.favorites = false;
                self.go(Page::Details);
            }
            _ => {}
        }
        Ok(())
    }
    fn subscription(&self) -> iced::Subscription<Msg> {
        iced::event::listen_with(|event, status, _| match event {
            iced::Event::Window(iced::window::Event::FileDropped(path)) => Some(Msg::Dropped(path)),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(key),
                modifiers,
                ..
            }) if status == iced::event::Status::Ignored => {
                use iced::keyboard::key::Named;
                match key {
                    Named::Tab => Some(Msg::Focus(modifiers.shift())),
                    Named::Escape => Some(Msg::Back),
                    _ => None,
                }
            }
            _ => None,
        })
    }
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match self.handle(msg) {
            Ok(task) => task,
            Err(e) => {
                self.storage_error = e.to_string();
                Task::none()
            }
        }
    }
    fn handle(&mut self, msg: Msg) -> RuntimeResult<Task<Msg>> {
        if self.store.is_none() && !self.demo {
            return Ok(Task::none());
        }
        if !matches!(msg, Msg::Progress(_)) {
            self.storage_error.clear();
        }
        match msg {
            Msg::Go(Page::Modrinth) if !self.demo => return Ok(self.open_modrinth()),
            Msg::Go(Page::Content) if !self.demo => return Ok(self.open_content()),
            Msg::Go(Page::Worlds) if !self.demo => return Ok(self.open_worlds()),
            Msg::Go(Page::Diagnostics) if !self.demo => return Ok(self.open_diagnostics()),
            Msg::Go(Page::Packs) if !self.demo => return Ok(self.open_packs()),
            Msg::Go(page) => {
                self.go(page);
                if page == Page::Create && self.installer.versions.is_empty() {
                    return Ok(self.get_versions(false));
                }
            }
            Msg::Install(action) => return Ok(self.install_action(action)),
            Msg::Content(action) => return Ok(self.content_action(action)),
            Msg::Worlds(action) => return Ok(self.worlds_action(action)),
            Msg::Diagnostics(action) => return Ok(self.diagnostics_action(action)),
            Msg::Modrinth(action) => return Ok(self.modrinth_action(action)),
            Msg::Packs(action) => return Ok(self.packs_action(action)),
            Msg::Back => match self.page {
                Page::Welcome | Page::Library => {}
                Page::Edit | Page::Worlds | Page::Content | Page::Diagnostics => self.go(Page::Details),
                _ => self.go(Page::Library),
            },
            Msg::Focus(reverse) => {
                return Ok(if reverse {
                    iced::widget::operation::focus_previous()
                } else {
                    iced::widget::operation::focus_next()
                });
            }
            Msg::Dropped(path) if !self.demo && self.page != Page::Welcome => {
                self.dropped.push(path);
                if self.dropped.len() == 1 {
                    let (tx, rx) = iced::futures::channel::oneshot::channel();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(125));
                        let _ = tx.send(());
                    });
                    return Ok(Task::perform(rx, |_| Msg::FlushDrops));
                }
            }
            Msg::Dropped(_) => {}
            Msg::FlushDrops => {
                let mut paths = std::mem::take(&mut self.dropped);
                if paths.len() == 1
                    && (self.page == Page::Packs
                        || paths[0].is_dir()
                        || paths[0].extension().is_some_and(|v| {
                            v.eq_ignore_ascii_case("mrpack")
                                || (v.eq_ignore_ascii_case("zip") && self.current().is_none())
                        }))
                {
                    return Ok(self.drop_pack(paths.remove(0)));
                }
                if self.current().is_none() {
                    self.storage_error = "Выберите сборку для добавления модов или ресурсов".into();
                } else if !paths.is_empty() {
                    return Ok(self.drop_content(paths));
                }
            }
            Msg::BrowseRoot => {
                return Ok(Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Папка данных LolyMC")
                            .pick_folder()
                            .await
                            .and_then(|f| f.path().to_str().map(|p| Change::Root(p.to_string())))
                    },
                    Msg::Chosen,
                ));
            }
            Msg::BrowseJava => {
                return Ok(Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Java x64")
                            .pick_file()
                            .await
                            .and_then(|f| f.path().to_str().map(|p| Change::Java(p.to_string())))
                    },
                    Msg::Chosen,
                ));
            }
            Msg::Chosen(Some(change)) => self.form.edit(change),
            Msg::Chosen(None) => {}
            Msg::Select(i) => {
                if let Some(item) = self.data.instances.get(i) {
                    let mut next = self.data.clone();
                    next.selected = Some(item.id.clone());
                    self.persist(next)?;
                    self.go(Page::Details)
                }
            }
            Msg::Edit(change) => self.form.edit(change),
            Msg::Submit => self.submit()?,
            Msg::Rescan => self.rescan()?,
            Msg::Favorite => {
                if let Some(mut item) = self.current().cloned() {
                    item.favorite = !item.favorite;
                    self.store_item(item)?;
                }
            }
            Msg::FilterFavorites => self.favorites = !self.favorites,
            Msg::SwitchProfile(nick) => {
                if self.data.profiles.contains(&nick) {
                    let mut next = self.data.clone();
                    next.nick = nick;
                    self.persist(next)?
                }
            }
            Msg::Search(v) => self.query = v,
            Msg::Layout(v) => {
                let mut next = self.data.clone();
                next.compact = v;
                self.persist(next)?
            }
            Msg::Play => return Ok(self.play()),
            Msg::Cancel if !self.running => {
                if let Some(cancel) = &self.job {
                    cancel.request();
                    self.status = "Отмена…".into()
                }
            }
            Msg::Cancel => {}
            Msg::Progress(event) => self.report(event),
            Msg::Finished(result) => self.finish_job(result, "Игра завершена", "Ошибка запуска"),
        }
        Ok(Task::none())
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
        app.job = Some(Cancel::default());
        let _ = app.update(Msg::Progress(Progress::Assets(32, 64)));
        assert_eq!(app.progress, Some(0.5));
        let _ = app.update(Msg::Finished(Err("test".into())));
        assert_eq!(app.progress, None);
        assert!(app.job.is_none());
    }
    #[test]
    fn demo_cannot_launch() {
        let mut app = App::demo();
        let _ = app.update(Msg::Play);
        assert!(app.job.is_none());
    }
    #[test]
    fn create_rename_and_favorite_preserve_selection() {
        let mut app = App::demo();
        for msg in [
            Msg::Go(Page::Create),
            Msg::Edit(Change::Name("Моя игра".into())),
            Msg::Edit(Change::Version("1.21.1".into())),
            Msg::Submit,
            Msg::Favorite,
            Msg::Go(Page::Edit),
            Msg::Edit(Change::Name("Другая".into())),
            Msg::Submit,
        ] {
            let _ = app.update(msg);
        }
        assert_eq!(app.data.instances.len(), 5);
        assert_eq!(app.current().unwrap().name, "Другая");
        assert!(app.current().unwrap().favorite);
    }
}
