#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[macro_use]
extern crate lolymc_core;
use lolymc_core::i18n;
mod art;
mod artwork;
mod brand;
mod content;
mod control;
mod dates;
mod diagnostics;
mod forms;
mod icons;
mod installer;
mod label;
mod library;
mod modrinth;
mod packs;
mod relocate;
mod skins;
mod thumbnails;
mod transfer;
mod ui;
mod updates;
mod visuals;
mod worlds;
use forms::{Change, Form};
use iced::{Element, Task};
use lolymc_runtime::{
    Result as RuntimeResult,
    launch::{Cancel, Progress},
    storage::{self, Entry, Library, Store},
};
use std::{collections::VecDeque, path::Path};

fn main() -> iced::Result {
    iced::application(
        || {
            let mut app = App::new();
            app.apply_motion();
            let task = if app.page == Page::Welcome {
                Task::batch([
                    iced::widget::operation::focus("profile-nick"),
                    iced::widget::operation::select_all("profile-nick"),
                ])
            } else {
                app.refresh_visuals()
            };
            app.apply_preferences();
            let task = if app.data.check_updates {
                Task::batch([task, app.check_update()])
            } else {
                task
            };
            (app, task)
        },
        App::update,
        App::view,
    )
    .title("LolyMC")
    .font(&include_bytes!("../../../assets/fonts/Inter-400.ttf")[..])
    .font(&include_bytes!("../../../assets/fonts/Inter-500.ttf")[..])
    .font(&include_bytes!("../../../assets/fonts/Inter-600.ttf")[..])
    .default_font(ui::REGULAR)
    .subscription(App::subscription)
    .window(iced::window::Settings {
        size: iced::Size::new(1160., 760.),
        icon: icons::window_icon(),
        min_size: Some(iced::Size::new(920., 620.)),
        ..Default::default()
    })
    .theme(ui::theme)
    .run()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    Transfer,
    Relocate,
    Profiles,
}

#[derive(Clone, Debug)]
enum Msg {
    Go(Page),
    Select(usize),
    Search(String),
    SearchMods(String),
    OpenFirst,
    EscapeInput,
    Find,
    Resize(iced::Size),
    ResetFilter,
    Scrolled(f32),
    Reveal(f32),
    Link(String),
    CheckUpdate,
    Checked(Result<lolymc_core::releases::Update, String>),
    OpenReleases,
    Thumbnails(Vec<(String, Option<iced::widget::image::Handle>)>),
    Placeholder(u64),
    LogBatch(VecDeque<String>),
    LibraryPage(usize),
    Layout(bool),
    Edit(Change),
    Submit,
    Favorite,
    FilterFavorites,
    SwitchProfile(String),
    Rescan,
    Scanned(u64, Result<storage::Scan, String>),
    Install(installer::Action),
    Content(content::Action),
    Worlds(worlds::Action),
    Diagnostics(diagnostics::Action),
    Packs(packs::Action),
    Modrinth(modrinth::Action),
    Transfer(transfer::Action),
    Relocate(relocate::Action),
    StartTransfer(bool),
    StartRelocate(bool),
    Visuals(visuals::Action),
    Skin(skins::Action),
    Dropped(std::path::PathBuf),
    FlushDrops,
    BrowseRoot,
    BrowseJava,
    Chosen(Page, &'static str, Option<Change>),
    Back,
    Focus(bool),
    WindowFocused,
    MotionPreference(u64, bool),
    Play,
    Cancel,
    Progress(Progress),
    Finished(Result<(), String>),
}

struct App {
    updates: updates::State,
    installer: installer::Installer,
    content: content::State,
    worlds: worlds::State,
    diagnostics: diagnostics::State,
    packs: packs::State,
    modrinth: modrinth::State,
    transfer: transfer::State,
    relocate: relocate::State,
    visuals: visuals::State,
    skins: skins::State,
    thumbnails: thumbnails::State,
    dropped: Vec<std::path::PathBuf>,
    store: Option<std::sync::Arc<Store>>,
    storage_error: String,
    demo: bool,
    page: Page,
    data: Library,
    form: Form,
    query: String,
    mod_query: String,
    offset: usize,
    width: f32,
    height: f32,
    library: library::State,
    view_state: library::Navigation,
    loading: library::Loading,
    favorites: bool,
    job: Option<Cancel>,
    running: bool,
    motion_request: u64,
    system_reduced_motion: bool,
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
                app.storage_error = tr!(main_could_not_open_the_library, [e]);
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
        lolymc_runtime::relocate::recover(&store, &data)?;
        let mut app = Self::empty(data);
        app.store = Some(store.into());
        if first {
            app.go(Page::Welcome)
        } else if let Err(e) = app.rescan() {
            app.storage_error = e.to_string();
        }
        Ok(app)
    }
    fn empty(data: Library) -> Self {
        let mut app = Self {
            data,
            updates: Default::default(),
            installer: installer::Installer::default(),
            content: Default::default(),
            worlds: Default::default(),
            diagnostics: Default::default(),
            packs: Default::default(),
            modrinth: Default::default(),
            transfer: Default::default(),
            relocate: Default::default(),
            visuals: Default::default(),
            skins: Default::default(),
            thumbnails: Default::default(),
            dropped: vec![],
            store: None,
            storage_error: String::new(),
            demo: false,
            page: Page::Library,
            form: Form::default(),
            query: String::new(),
            mod_query: String::new(),
            offset: 0,
            width: 1160.,
            height: 760.,
            library: Default::default(),
            view_state: Default::default(),
            loading: Default::default(),
            favorites: false,
            job: None,
            running: false,
            motion_request: 0,
            system_reduced_motion: false,
            progress: None,
            status: String::new(),
            logs: VecDeque::new(),
        };
        app.reindex();
        app
    }
    fn demo() -> Self {
        let mut app = Self::empty(Library::new(String::new()));
        app.demo = true;
        app.data.compact = std::env::args_os().any(|a| a == "--compact");
        for (i, (name, version)) in [
            (tr!(main_quiet_valley), "1.21.1"),
            (tr!(main_northern_forest), "1.20.1"),
            (tr!(main_red_sands), "1.16.5"),
            (tr!(main_starry_edge), "1.18.2"),
        ]
        .into_iter()
        .enumerate()
        {
            app.data
                .instances
                .push(Entry::new(format!("demo-{i}"), name.into(), version.into()));
        }
        app.reindex();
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
                .ok_or(tr!(main_settings_storage_unavailable))?
                .save(&next)?
        }
        self.apply_library(next);
        Ok(())
    }
    fn apply_library(&mut self, next: Library) {
        let changed = self.data.instances != next.instances || self.data.root != next.root;
        self.data = next;
        if changed {
            self.reindex();
        }
    }
    fn rescan(&mut self) -> RuntimeResult<()> {
        if self.demo {
            return Ok(());
        }
        self.apply_scan(self.data.scan()?)
    }
    fn apply_scan(&mut self, scan: storage::Scan) -> RuntimeResult<()> {
        if !scan.added.is_empty() {
            let mut next = self.data.clone();
            next.instances.extend(scan.added);
            self.persist(next)?;
        }
        self.installer.installed = scan.installed;
        self.storage_error = scan.warnings.join("\n");
        Ok(())
    }
    fn apply_preferences(&self) {
        let preview = matches!(self.page, Page::Welcome | Page::Settings);
        ui::palette::activate(if preview {
            self.form.appearance
        } else {
            self.data.appearance
        });
        i18n::set_english(if preview {
            self.form.english
        } else {
            self.data.english
        });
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
        if page != Page::Details {
            self.mod_query.clear();
        }
        self.page = page;
    }
    fn store_item(&mut self, item: Entry) -> RuntimeResult<()> {
        let mut next = self.data.clone();
        let id = item.id.clone();
        if !item.overrides.profile.is_empty() && !next.profiles.contains(&item.overrides.profile) {
            next.profiles.push(item.overrides.profile.clone());
        }
        next.selected = Some(item.id.clone());
        if let Some(existing) = next.instances.iter_mut().find(|i| i.id == item.id) {
            *existing = item
        } else {
            next.instances.push(item)
        }
        if !self.demo {
            self.store
                .as_ref()
                .ok_or(tr!(main_settings_storage_unavailable))?
                .save_item(&next, &id)?;
        }
        self.apply_library(next);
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
                self.apply_motion();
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
                if self.page == Page::Create {
                    self.reset_filter();
                }
                self.go(Page::Details);
            }
            _ => {}
        }
        Ok(())
    }
    fn subscription(&self) -> iced::Subscription<Msg> {
        iced::event::listen_with(|event, status, _| match event {
            iced::Event::Window(
                iced::window::Event::Resized(size) | iced::window::Event::Opened { size, .. },
            ) => Some(Msg::Resize(size)),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Character(letter),
                modifiers,
                ..
            }) if modifiers.command() => match letter.as_str() {
                "f" | "а" => Some(Msg::Find),
                "n" | "т" => Some(Msg::Go(Page::Create)),
                _ => None,
            },
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) if status == iced::event::Status::Captured => Some(Msg::EscapeInput),
            iced::Event::Window(iced::window::Event::Focused) => Some(Msg::WindowFocused),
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
                    Named::ArrowLeft if modifiers.alt() => Some(Msg::Back),
                    Named::F5 => Some(Msg::Rescan),
                    _ => None,
                }
            }
            _ => None,
        })
    }
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        let icons = matches!(
            &msg,
            Msg::Content(_) | Msg::Modrinth(_) | Msg::Thumbnails(_)
        );
        let find = matches!(msg, Msg::Find);
        let before = self.screen();
        let clearing_search = self.page == Page::Library
            && !self.query.is_empty()
            && matches!(msg, Msg::Back | Msg::EscapeInput);
        let page_turn = clearing_search
            || matches!(
                msg,
                Msg::LibraryPage(_)
                    | Msg::Content(content::Action::Offset(_))
                    | Msg::Search(_)
                    | Msg::FilterFavorites
                    | Msg::ResetFilter
                    | Msg::Layout(_)
            );
        let mut clicked = match &msg {
            Msg::OpenFirst => Some("library-search".to_owned()),
            Msg::Select(i) => self
                .data
                .instances
                .get(*i)
                .map(|it| format!("card-{}", it.id)),
            Msg::Go(Page::Create) => Some("new-instance".into()),
            Msg::Go(Page::Profiles) => Some("profile".into()),
            Msg::Content(content::Action::Expand(path)) => Some(format!("mod-{path}")),
            Msg::Go(page @ (Page::Edit | Page::Content | Page::Worlds | Page::Diagnostics))
                if self.page == Page::Library =>
            {
                Some(format!("shortcut-{page:?}"))
            }
            _ => None,
        };
        let submitting = matches!(msg, Msg::Submit);
        let task = self.handle(msg).unwrap_or_else(|e| {
            self.storage_error = e.to_string();
            if submitting {
                // Validation errors appear above the form, even when Save is below the fold.
                self.view_state.y = 0.;
                iced::widget::operation::snap_to(
                    "page",
                    iced::widget::operation::RelativeOffset::START,
                )
            } else {
                Task::none()
            }
        });
        self.apply_preferences();
        let mut tasks = vec![task, self.sync_skin()];
        if before.page != self.page || page_turn {
            self.visuals.discard();
            tasks.push(self.refresh_visuals());
        }
        let after = self.screen();
        if before.page == Page::Modrinth
            && after.page == Page::Modrinth
            && before.level == 0
            && after.level == 1
        {
            clicked = self.modrinth.project_focus();
        }
        if before != after || page_turn {
            let navigation = self.view_state.navigate(before, after, clicked, page_turn);
            if find {
                // Ctrl+F takes precedence over the stored library focus.
                self.view_state.y = 0.;
            } else {
                tasks.push(navigation);
            }
        }
        if before.page != Page::Create && after.page == Page::Create {
            tasks.push(iced::widget::operation::focus("instance-name"));
        }
        if icons || before != after {
            tasks.push(self.refresh_icons());
        }
        tasks.push(self.update_loading());
        Task::batch(tasks)
    }
    fn handle(&mut self, msg: Msg) -> RuntimeResult<Task<Msg>> {
        if self.store.is_none() && !self.demo {
            return Ok(Task::none());
        }
        if self.relocate.publishing()
            && matches!(
                msg,
                Msg::Submit
                    | Msg::Select(_)
                    | Msg::Favorite
                    | Msg::Rescan
                    | Msg::SwitchProfile(_)
                    | Msg::Layout(_)
                    | Msg::Visuals(visuals::Action::Add | visuals::Action::Confirm)
            )
        {
            return Err(tr!(main_wait_for_the_library_changes).into());
        }
        if self.page == Page::Welcome && matches!(msg, Msg::Find | Msg::Go(_) | Msg::Rescan) {
            return Ok(Task::none());
        }
        if !matches!(
            msg,
            Msg::Progress(_)
                | Msg::Thumbnails(_)
                | Msg::Visuals(_)
                | Msg::Skin(_)
                | Msg::Resize(_)
                | Msg::Placeholder(_)
                | Msg::Scrolled(_)
                | Msg::Reveal(_)
                | Msg::Checked(_)
                | Msg::WindowFocused
                | Msg::MotionPreference(..)
                | Msg::Focus(_)
                | Msg::LogBatch(_)
        ) {
            self.storage_error.clear();
        }
        match msg {
            Msg::Thumbnails(values) => self.thumbnails.complete(values),
            Msg::CheckUpdate => return Ok(self.check_update()),
            Msg::Checked(result) => self.updates = updates::State::Done(result),
            Msg::OpenReleases => lolymc_runtime::updates::open_releases()?,
            Msg::Link(url) => lolymc_runtime::external::open_url(&url)?,
            Msg::Placeholder(id) => self.loading.show(id),
            Msg::Scrolled(y) => self.view_state.y = y,
            Msg::Reveal(y) => {
                return Ok(iced::widget::operation::scroll_by(
                    "page",
                    iced::widget::operation::AbsoluteOffset { x: 0., y },
                ));
            }
            Msg::ResetFilter => {
                self.reset_filter();
            }
            Msg::Go(Page::Modrinth) if !self.demo => return Ok(self.open_modrinth()),
            Msg::Go(Page::Content) if !self.demo => return Ok(self.open_content()),
            Msg::Go(Page::Worlds) if !self.demo => return Ok(self.open_worlds()),
            Msg::Go(Page::Diagnostics) if !self.demo => return Ok(self.open_diagnostics()),
            Msg::Go(Page::Packs) if !self.demo => return Ok(self.open_packs()),
            Msg::Go(Page::Create) if self.page == Page::Create => {
                return Ok(iced::widget::operation::focus("instance-name"));
            }
            Msg::Go(page) => {
                self.go(page);
                if page == Page::Create && self.installer.versions.is_empty() {
                    return Ok(self.get_versions(false));
                }
            }
            Msg::Install(action) => return Ok(self.install_action(action)),
            Msg::StartTransfer(duplicate) if !self.demo => return Ok(self.open_transfer(duplicate)),
            Msg::StartRelocate(trash) if !self.demo => return Ok(self.open_relocate(trash)),
            Msg::StartTransfer(_) | Msg::StartRelocate(_) => {}
            Msg::Transfer(action) => return Ok(self.transfer_action(action)),
            Msg::Relocate(action) => return Ok(self.relocate_action(action)),
            Msg::Skin(action) => return Ok(self.skin_action(action)),
            Msg::Visuals(action) => return Ok(self.visuals_action(action)),
            Msg::Content(action) => return Ok(self.content_action(action)),
            Msg::Worlds(action) => return Ok(self.worlds_action(action)),
            Msg::Diagnostics(action) => return Ok(self.diagnostics_action(action)),
            Msg::Modrinth(action) => return Ok(self.modrinth_action(action)),
            Msg::Packs(action) => return Ok(self.packs_action(action)),
            Msg::EscapeInput => {
                if self.page == Page::Library && !self.query.is_empty() {
                    return self.handle(Msg::Back);
                }
            }
            Msg::Back if self.skins.cancel() => {}
            Msg::Back if self.visuals.discard() => {}
            Msg::Back if self.page == Page::Content && self.content.expanded.is_some() => {
                self.content.expanded = None
            }
            Msg::Back if self.page == Page::Modrinth && self.modrinth.detail_level() > 0 => {
                return Ok(self.modrinth_action(modrinth::Action::Back));
            }
            Msg::Back if self.page == Page::Library && !self.query.is_empty() => {
                self.offset = 0;
                self.query.clear();
                self.refilter();
            }
            Msg::Back => match self.page {
                Page::Welcome | Page::Library => {}
                Page::Edit | Page::Worlds | Page::Content | Page::Diagnostics => {
                    self.go(self.view_state.instance_parent())
                }
                _ => self.go(Page::Library),
            },
            Msg::WindowFocused => {
                self.motion_request = self.motion_request.wrapping_add(1);
                let request = self.motion_request;
                return Ok(Task::perform(
                    lolymc_runtime::visuals::system_reduced_motion(),
                    move |reduced| Msg::MotionPreference(request, reduced),
                ));
            }
            Msg::MotionPreference(request, reduced) => {
                if request == self.motion_request {
                    self.system_reduced_motion = reduced;
                    self.apply_motion();
                }
            }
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
                if let [path] = paths.as_slice()
                    && matches!(self.page, Page::Profiles | Page::Details)
                    && path.extension().is_some_and(|s| {
                        ["png", "jpg", "jpeg"]
                            .iter()
                            .any(|v| s.eq_ignore_ascii_case(v))
                    })
                {
                    if self.page == Page::Profiles && self.skins.importing() {
                        return Ok(self.import_skin(paths.remove(0)));
                    }
                    return Ok(self.drop_picture(paths.remove(0)));
                }
                if let [path] = paths.as_slice()
                    && path.is_dir()
                    && (path.join("instance.cfg").is_file()
                        || path.join("mmc-pack.json").is_file()
                        || path
                            .file_name()
                            .is_some_and(|s| s == "minecraft" || s == ".minecraft")
                            && path
                                .parent()
                                .is_some_and(|p| p.join("instance.cfg").is_file()))
                {
                    return Ok(self.drop_transfer(paths.remove(0)));
                }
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
                    self.storage_error = tr!(main_choose_an_instance_to_add).into();
                } else if !paths.is_empty() {
                    return Ok(self.drop_content(paths));
                }
            }
            Msg::BrowseRoot => {
                let page = self.page;
                return Ok(Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title(tr!(main_lolymc_data_folder))
                            .pick_folder()
                            .await
                            .and_then(|f| f.path().to_str().map(|p| Change::Root(p.to_string())))
                    },
                    move |change| Msg::Chosen(page, "browse-root", change),
                ));
            }
            Msg::BrowseJava => {
                let page = self.page;
                return Ok(Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Java x64")
                            .pick_file()
                            .await
                            .and_then(|f| f.path().to_str().map(|p| Change::Java(p.to_string())))
                    },
                    move |change| Msg::Chosen(page, "browse-java", change),
                ));
            }
            Msg::Chosen(page, control, change) => {
                if self.page == page {
                    if let Some(change) = change {
                        self.form.edit(change);
                    }
                    return Ok(iced::widget::operation::focus(control));
                }
            }
            Msg::Select(i) => {
                if let Some(item) = self.data.instances.get(i) {
                    let mut next = self.data.clone();
                    next.selected = Some(item.id.clone());
                    self.persist(next)?;
                    self.go(Page::Details);
                    return Ok(self.refresh_visuals());
                }
            }
            Msg::Edit(change) => {
                let profile_changed = matches!(change, Change::Profile(_));
                self.form.edit(change);
                if profile_changed && matches!(self.page, Page::Create | Page::Edit) {
                    return Ok(self.refresh_visuals());
                }
            }
            Msg::Submit => {
                self.submit()?;
                return Ok(self.refresh_visuals());
            }
            Msg::Rescan => {
                if self.demo || self.library.scanning {
                    return Ok(Task::none());
                }
                self.library.scanning = true;
                let data = self.data.clone();
                let revision = self.library.revision;
                let (tx, rx) = iced::futures::channel::oneshot::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(data.scan().map_err(|e| e.to_string()));
                });
                return Ok(Task::perform(rx, move |result| {
                    Msg::Scanned(
                        revision,
                        result.unwrap_or_else(|_| Err(tr!(content_check_interrupted).into())),
                    )
                }));
            }
            Msg::Scanned(revision, result) => {
                self.library.scanning = false;
                if self.library.revision != revision || self.relocate.publishing() {
                    return Ok(Task::none());
                }
                self.apply_scan(result?)?;
                self.visuals.invalidate();
                return Ok(self.refresh_visuals());
            }
            Msg::Favorite => {
                if let Some(mut item) = self.current().cloned() {
                    item.favorite = !item.favorite;
                    self.store_item(item)?;
                }
            }
            Msg::FilterFavorites => {
                self.favorites = !self.favorites;
                self.refilter();
                self.offset = 0;
            }
            Msg::SwitchProfile(nick) => {
                if self.data.profiles.contains(&nick) {
                    lolymc_core::launch::offline_id(&nick)
                        .map_err(|_| tr!(main_check_your_player_name_use))?;
                    let mut next = self.data.clone();
                    next.nick = nick;
                    self.persist(next)?;
                    self.visuals.discard();
                    return Ok(self.refresh_visuals());
                }
            }
            Msg::SearchMods(v) => self.mod_query = v,
            Msg::OpenFirst => {
                if self.page == Page::Library
                    && let Some(&first) = self.visible_entries().0.first()
                {
                    return self.handle(Msg::Select(first));
                }
            }
            Msg::Search(v) => {
                self.query = v;
                self.refilter();
                self.offset = 0;
            }
            Msg::Find => {
                if self.page != Page::Library {
                    self.go(Page::Library);
                }
                self.view_state.y = 0.;
                return Ok(Task::batch([
                    iced::widget::operation::focus("library-search"),
                    iced::widget::operation::snap_to(
                        "page",
                        iced::widget::operation::RelativeOffset::START,
                    ),
                ]));
            }
            Msg::Resize(size) => {
                self.width = size.width;
                self.height = size.height;
            }
            Msg::LibraryPage(start) => {
                self.offset = start;
            }
            Msg::Layout(v) => {
                let mut next = self.data.clone();
                next.compact = v;
                self.persist(next)?
            }
            Msg::Play => return Ok(self.play()),
            Msg::Cancel if self.can_cancel() => {
                if let Some(cancel) = &self.job {
                    cancel.request();
                    self.status = tr!(content_cancelling).into()
                }
            }
            Msg::Cancel => {}
            Msg::Progress(event) => self.report(event),
            Msg::LogBatch(lines) => {
                for line in lines {
                    self.report(Progress::Log(line));
                }
            }
            Msg::Finished(result) => {
                self.finish_job(result, tr!(main_game_closed), tr!(diagnostics_launch_error))
            }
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
    fn refocusing_creation_preserves_the_draft_and_invalid_submit_reveals_the_error() {
        let mut app = App::demo();
        for msg in [
            Msg::Go(Page::Create),
            Msg::Edit(Change::Name("Draft".into())),
            Msg::Go(Page::Create),
            Msg::Scrolled(410.),
            Msg::Submit,
        ] {
            let _ = app.update(msg);
        }
        assert_eq!(app.page, Page::Create);
        assert_eq!(app.form.name, "Draft");
        assert!(!app.storage_error.is_empty());
        assert_eq!(app.view_state.y, 0.);
    }
    #[test]
    fn cancelled_and_late_file_choices_leave_the_current_form_intact() {
        let mut app = App::demo();
        let _ = app.update(Msg::Go(Page::Settings));
        let _ = app.update(Msg::Chosen(
            Page::Settings,
            "browse-java",
            Some(Change::Java("test".into())),
        ));
        let _ = app.update(Msg::Chosen(Page::Settings, "browse-java", None));
        assert_eq!(app.form.java, "test");
        let _ = app.update(Msg::Go(Page::Create));
        let _ = app.update(Msg::Chosen(
            Page::Settings,
            "browse-java",
            Some(Change::Java("stale".into())),
        ));
        assert!(app.form.java.is_empty());
    }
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
