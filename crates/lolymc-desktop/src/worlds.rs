//! Local saves, pictures and offline restore points for the selected instance.
use crate::{
    App, Msg, Page,
    installer::size,
    ui::{BASE, LILAC, MUTED, Motif, PANEL, action, bold, empty, note, tab},
};
use iced::{
    Alignment, Element, Fill, Task, border, color,
    futures::channel::mpsc::{self, UnboundedSender},
    widget::{column, container, image, progress_bar, row, space, text},
};
use lolymc_runtime::{
    launch::Cancel,
    worlds::{
        Backup, BackupKind, Catalog, Location, Operation, Outcome, Phase, Picture, Progress, Vault,
    },
};
use std::{collections::HashMap, sync::Arc};

const PER_PAGE: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Worlds,
    Screenshots,
    Copies(BackupKind),
}

#[derive(Default)]
pub struct State {
    target: Option<Vault>,
    active: Option<Vault>,
    tab: Tab,
    page: usize,
    catalog: Arc<Catalog>,
    pending: Option<Operation>,
    scan: Option<Cancel>,
    thumbnails: Cancel,
    pictures: HashMap<Picture, Option<image::Handle>>,
    sequence: u64,
    message: String,
}

#[derive(Clone, Debug)]
pub enum Action {
    Refresh,
    Loaded(u64, Result<Arc<Catalog>, String>),
    Picture(u64, Picture, Option<image::Handle>),
    Switch(Tab, usize),
    Open(Location),
    Opened(u64, Result<(), String>),
    Prepare(Operation),
    Confirm,
    Dismiss,
    Progress(Progress),
    Finished(Result<(Tab, String), String>),
}

fn task(run: impl FnOnce(UnboundedSender<Action>) + Send + 'static) -> Task<Msg> {
    let (sender, events) = mpsc::unbounded();
    std::thread::spawn(move || run(sender));
    Task::run(events, Msg::Worlds)
}

fn summary(outcome: Outcome) -> (Tab, String) {
    match outcome {
        Outcome::Saved(backup) => (
            Tab::Copies(backup.kind),
            format!("Сохранено локально   ·   {}", size(backup.bytes)),
        ),
        Outcome::World { folder } => (
            Tab::Worlds,
            format!("Мир добавлен в папку «{folder}». В игре его название останется прежним."),
        ),
        Outcome::RestoredMods { undo } => (
            Tab::Copies(BackupKind::Mods),
            if undo.is_some() {
                "Моды восстановлены. Предыдущий набор доступен в снимках."
            } else {
                "Моды восстановлены."
            }
            .into(),
        ),
    }
}

impl State {
    fn count(&self) -> usize {
        match self.tab {
            Tab::Worlds => self.catalog.worlds.len(),
            Tab::Screenshots => self.catalog.screenshots.len(),
            Tab::Copies(kind) => self
                .catalog
                .backups
                .iter()
                .filter(|b| b.kind == kind)
                .count(),
        }
    }

    fn reset(&mut self) {
        if let Some(scan) = self.scan.take() {
            scan.request();
        }
        self.thumbnails.request();
        self.pictures.clear();
        self.sequence = self.sequence.wrapping_add(1);
        self.page = 0;
        self.pending = None;
    }

    fn refresh(&mut self, target: Vault) -> Task<Msg> {
        self.reset();
        self.target = Some(target.clone());
        self.catalog = Arc::default();
        let sequence = self.sequence;
        let cancel = Cancel::default();
        self.scan = Some(cancel.clone());
        task(move |send| {
            let result = target
                .list(&cancel)
                .map(Arc::new)
                .map_err(|e| e.to_string());
            let _ = send.unbounded_send(Action::Loaded(sequence, result));
        })
    }

    fn show(&mut self, target: Vault, tab: Tab, page: usize) -> Task<Msg> {
        self.reset();
        self.tab = tab;
        self.page = page.min(self.count().saturating_sub(1) / PER_PAGE);
        let start = self.page * PER_PAGE;
        let pictures: Vec<Picture> = match self.tab {
            Tab::Worlds => self
                .catalog
                .worlds
                .iter()
                .skip(start)
                .take(PER_PAGE)
                .filter(|w| w.icon)
                .map(|w| Picture::WorldIcon(w.folder.clone()))
                .collect(),
            Tab::Screenshots => self
                .catalog
                .screenshots
                .iter()
                .skip(start)
                .take(PER_PAGE)
                .map(|s| Picture::Screenshot(s.name.clone()))
                .collect(),
            Tab::Copies(_) => vec![],
        };
        if pictures.is_empty() {
            return Task::none();
        }
        let sequence = self.sequence;
        let cancel = Cancel::default();
        self.thumbnails = cancel.clone();
        task(move |send| {
            for picture in pictures {
                if cancel.check().is_err() {
                    break;
                }
                let handle = target
                    .thumbnail(&picture)
                    .ok()
                    .map(|t| image::Handle::from_rgba(t.width, t.height, t.rgba));
                if send
                    .unbounded_send(Action::Picture(sequence, picture, handle))
                    .is_err()
                {
                    break;
                }
            }
        })
    }
}

impl App {
    fn selected_vault(&self) -> Option<Vault> {
        let entry = self.current()?;
        Some(Vault::new(
            entry.settings(&self.data.defaults()).root,
            entry.clone(),
        ))
    }
    pub fn open_worlds(&mut self) -> Task<Msg> {
        if self.demo || self.store.is_none() {
            return Task::none();
        }
        let Some(target) = self.selected_vault() else {
            return Task::none();
        };
        self.go(Page::Worlds);
        if self.worlds.target.as_ref() != Some(&target) {
            self.worlds.tab = Tab::Worlds;
        }
        self.worlds.message.clear();
        self.worlds.refresh(target)
    }

    fn apply_world_action(&mut self, target: Vault, operation: Operation) -> Task<Msg> {
        if self.job.is_some() || self.worlds.active.is_some() {
            return Task::none();
        }
        let Some(entry) = self.current().cloned() else {
            return Task::none();
        };
        let cancel = self.start_job(&entry, "Проверка файлов…".into());
        self.go(Page::Worlds);
        self.worlds.pending = None;
        self.worlds.message.clear();
        self.worlds.active = Some(target.clone());
        task(move |send| {
            let mut throttle = crate::installer::Throttle::default();
            let outcome = target
                .apply(&operation, &cancel, |event| {
                    if !throttle.ready() {
                        return;
                    }
                    let _ = send.unbounded_send(Action::Progress(event));
                })
                .map(summary)
                .map_err(|e| e.to_string());
            let _ = send.unbounded_send(Action::Finished(outcome));
        })
    }

    pub fn worlds_action(&mut self, action: Action) -> Task<Msg> {
        if self.demo || self.store.is_none() {
            return Task::none();
        }
        // A copy can finish while the user is browsing a different instance.
        if let Action::Finished(result) = action {
            let Some(target) = self.worlds.active.take() else {
                return Task::none();
            };
            let (tab, message, result) = match result {
                Ok((tab, message)) => (tab, message, Ok(())),
                Err(error) => (self.worlds.tab, String::new(), Err(error)),
            };
            self.finish_job(result, &message, "Не удалось завершить операцию");
            if self.page == Page::Worlds && self.selected_vault().as_ref() == Some(&target) {
                self.worlds.message = self.status.clone();
                self.worlds.tab = tab;
                return self.worlds.refresh(target);
            }
            return Task::none();
        }
        if let Action::Progress(p) = action {
            if self.worlds.active.is_some()
                && self.job.as_ref().is_some_and(|job| job.check().is_ok())
            {
                let stage = match p.phase {
                    Phase::Inspect => "Проверка файлов",
                    Phase::Copy => "Копирование",
                    Phase::Undo => "Снимок текущих модов",
                    Phase::Restore => "Восстановление",
                };
                self.status = if p.total == 0 {
                    format!("{stage}…")
                } else {
                    format!("{stage}   ·   {} из {}", size(p.done), size(p.total))
                };
                self.progress = (p.total > 0).then_some(p.done as f32 / p.total.max(1) as f32);
            }
            return Task::none();
        }
        let Some(target) = self.selected_vault() else {
            return Task::none();
        };
        if self.page != Page::Worlds || self.worlds.target.as_ref() != Some(&target) {
            return Task::none();
        }
        let state = &mut self.worlds;
        match action {
            Action::Refresh => {
                state.message.clear();
                return state.refresh(target);
            }
            Action::Loaded(seq, result) if seq == state.sequence => {
                state.scan = None;
                match result {
                    Ok(catalog) => {
                        state.catalog = catalog;
                        return state.show(target, state.tab, 0);
                    }
                    Err(e) => state.message = format!("Не удалось прочитать папку. {e}"),
                }
            }
            Action::Picture(seq, picture, thumb) if seq == state.sequence => {
                state.pictures.insert(picture, thumb);
            }
            Action::Switch(tab, page) if state.scan.is_none() => {
                state.message.clear();
                return state.show(target, tab, page);
            }
            Action::Open(location) => {
                let seq = state.sequence;
                return task(move |send| {
                    let _ = send.unbounded_send(Action::Opened(
                        seq,
                        target.open(&location).map_err(|e| e.to_string()),
                    ));
                });
            }
            Action::Opened(seq, Err(e)) if seq == state.sequence => {
                state.message = format!("Не удалось открыть. {e}")
            }
            Action::Prepare(op) if self.job.is_none() && state.scan.is_none() => {
                if let Operation::Restore(kind, id) = &op {
                    if state
                        .catalog
                        .backups
                        .iter()
                        .any(|b| b.kind == *kind && &b.id == id)
                    {
                        state.pending = Some(op);
                    }
                } else {
                    return self.apply_world_action(target, op);
                }
            }
            Action::Confirm if self.job.is_none() => {
                if let Some(op) = state.pending.take() {
                    return self.apply_world_action(target, op);
                }
            }
            Action::Dismiss => state.pending = None,
            _ => {}
        }
        Task::none()
    }
}

fn control(label: &str, message: Action, selected: bool) -> Element<'_, Msg> {
    action(label, Msg::Worlds(message), selected).into()
}
fn card<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(content)
        .width(Fill)
        .padding(16)
        .style(|_| container::background(PANEL).border(border::rounded(12)))
        .into()
}
fn details<'a>(date_time: u64, bytes: u64) -> Element<'a, Msg> {
    text(format!(
        "{}    ·    {}",
        crate::dates::world(date_time),
        size(bytes)
    ))
    .size(14)
    .color(MUTED)
    .into()
}

impl State {
    fn picture(&self, picture: &Picture, screen: bool) -> Element<'_, Msg> {
        let preview: Element<'_, Msg> = match self.pictures.get(picture) {
            Some(Some(handle)) => image(handle.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(iced::ContentFit::Contain)
                .into(),
            Some(None) => note("Нет превью").into(),
            None => note("…").into(),
        };
        container(preview)
            .center_y(if screen { 156 } else { 84 })
            .center_x(if screen {
                Fill
            } else {
                iced::Length::Fixed(84.)
            })
            .style(|_| container::background(BASE).border(border::rounded(8)))
            .into()
    }
    fn backup_card<'a>(&'a self, backup: &'a Backup, enabled: bool) -> Element<'a, Msg> {
        let op = Operation::Restore(backup.kind, backup.id.clone());
        let world = backup.kind == BackupKind::World;
        let title = if world {
            &backup.folder
        } else if backup.before_restore {
            "Перед откатом"
        } else {
            "Снимок модов"
        };
        let mut line = row![
            column![
                bold(title, 18),
                details(backup.created, backup.bytes),
                text(format!(
                    "Minecraft {}    ·    {}    ·    Файлов {}",
                    backup.version,
                    backup.loader.as_deref().unwrap_or("Vanilla"),
                    backup.files
                ))
                .size(14)
                .color(MUTED),
            ]
            .width(Fill)
            .spacing(6)
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if enabled && self.pending.as_ref() != Some(&op) {
            line = line.push(control("Восстановить", Action::Prepare(op.clone()), false))
        }
        let mut body = column![line].spacing(12);
        if enabled && self.pending.as_ref() == Some(&op) {
            body=body.push(text(if world{
                "Создать новую папку в saves? Существующие миры останутся без изменений. Проверьте версию Minecraft перед входом в мир."
            } else {
                "Заменить содержимое папки mods? Перед заменой сохраним снимок текущих файлов. Миры и настройки останутся без изменений."
            }).color(color!(0xffce98))).push(row![
                control(if world{"Создать мир из копии"}else{"Вернуть моды"},Action::Confirm,true),
                control("Отмена",Action::Dismiss,false)
            ].spacing(10));
        }
        card(body)
    }

    fn entries(&self, enabled: bool) -> Element<'_, Msg> {
        let mut body = column![].spacing(12);
        let start = self.page * PER_PAGE;
        match self.tab {
            Tab::Worlds => {
                if self.catalog.worlds.is_empty() {
                    body = body.push(empty(
                    Motif::Island,
                    "Миров пока нет",
                    "Сохраните мир в игре и обновите список. Здесь вы сможете открыть его папку или создать резервную копию.",
                ))
                }
                for world in self.catalog.worlds.iter().skip(start).take(PER_PAGE) {
                    let name = &world.folder;
                    let mut controls = row![control(
                        "Папка",
                        Action::Open(Location::World(name.clone())),
                        false
                    )]
                    .spacing(8);
                    if enabled {
                        controls = controls
                            .push(control(
                                "Сделать дубликат",
                                Action::Prepare(Operation::Duplicate(name.clone())),
                                false,
                            ))
                            .push(control(
                                "В резерв",
                                Action::Prepare(Operation::BackUp(name.clone())),
                                true,
                            ));
                    }
                    let mut item = row![].spacing(18).align_y(Alignment::Center);
                    if world.icon {
                        item = item.push(self.picture(&Picture::WorldIcon(name.clone()), false))
                    }
                    item = item.push(
                        column![
                            bold(name, 18),
                            details(world.modified, world.bytes),
                            controls
                        ]
                        .spacing(6)
                        .width(Fill),
                    );
                    body = body.push(card(item))
                }
            }
            Tab::Screenshots => {
                if self.catalog.screenshots.is_empty() {
                    body = body.push(empty(
                        Motif::Island,
                        "Скриншотов пока нет",
                        "Нажмите F2 в игре и обновите список, чтобы увидеть первый снимок.",
                    ))
                }
                let end = (start + PER_PAGE).min(self.catalog.screenshots.len());
                for pair in self.catalog.screenshots[start..end].chunks(2) {
                    let mut line = row![].spacing(12);
                    for shot in pair {
                        let picture = Picture::Screenshot(shot.name.clone());
                        let mut info = column![
                            self.picture(&picture, true),
                            bold(&shot.name, 16),
                            details(shot.modified, shot.bytes)
                        ]
                        .spacing(8);
                        if self.pictures.get(&picture).is_some_and(Option::is_none) {
                            info = info
                                .push(note("Файл повреждён или превышает ограничение размера."));
                        }
                        line = line.push(card(info.push(control(
                            "Открыть оригинал",
                            Action::Open(Location::Picture(picture)),
                            false,
                        ))));
                    }
                    if pair.len() == 1 {
                        line = line.push(space::horizontal())
                    }
                    body = body.push(line)
                }
            }
            Tab::Copies(kind) => {
                let total = self
                    .catalog
                    .backups
                    .iter()
                    .filter(|b| b.kind == kind)
                    .fold(0u64, |sum, b| sum.saturating_add(b.bytes));
                let mut controls = row![
                    text(format!("Копий {}    ·    {}", self.count(), size(total)))
                        .color(LILAC)
                        .width(Fill)
                ]
                .spacing(10)
                .align_y(Alignment::Center);
                if self.count() > 0 {
                    controls = controls.push(control(
                        "Папка",
                        Action::Open(Location::Backups(kind)),
                        false,
                    ))
                }
                if enabled && kind == BackupKind::Mods {
                    controls = controls.push(control(
                        "Создать снимок",
                        Action::Prepare(Operation::SnapshotMods),
                        true,
                    ));
                }
                body=body.push(controls).push(note("Хранятся на этом компьютере до ручного удаления. Перед восстановлением проверим целостность файлов."));
                if self.count() == 0 {
                    body = body.push(empty(
                        Motif::Parcel,
                        "Резервных копий пока нет",
                        if kind == BackupKind::World {
                            "Для создания копии выберите мир во вкладке «Миры»."
                        } else {
                            "Снимок сохраняет всю папку mods, включая отключённые файлы."
                        },
                    ))
                }
                for backup in self
                    .catalog
                    .backups
                    .iter()
                    .filter(|b| b.kind == kind)
                    .skip(start)
                    .take(PER_PAGE)
                {
                    body = body.push(self.backup_card(backup, enabled));
                }
            }
        }
        body.into()
    }
}

impl App {
    pub fn worlds_view(&self) -> Element<'_, Msg> {
        let state = &self.worlds;
        let mut body = column![
            row![
                bold("Миры и снимки", 28).width(Fill),
                control("Обновить", Action::Refresh, false),
                action("Назад", Msg::Back, false)
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(self.current().map_or("", |it| &it.name))
                .color(LILAC)
                .size(16),
        ]
        .width(Fill)
        .spacing(16);
        if state.active.is_some() && state.active == state.target {
            body = body.push(
                row![
                    text(&self.status).width(Fill),
                    self.can_cancel()
                        .then(|| action("Отменить", Msg::Cancel, false))
                ]
                .align_y(Alignment::Center),
            );
            if let Some(value) = self.progress {
                body = body.push(progress_bar(0.0..=1., value));
            }
        } else if self.job.is_some() {
            body = body.push(note(
                "Копирование и восстановление будут доступны после завершения текущей задачи.",
            ));
        }
        if !state.message.is_empty() {
            body = body.push(text(&state.message).color(LILAC))
        }
        if state.scan.is_some() {
            return body.push(note("Проверяем папки и размеры файлов…")).into();
        }
        let mut tabs = row![].spacing(8);
        for (label, kind) in [
            ("Миры", Tab::Worlds),
            ("Скриншоты", Tab::Screenshots),
            ("Копии миров", Tab::Copies(BackupKind::World)),
            ("Снимки модов", Tab::Copies(BackupKind::Mods)),
        ] {
            tabs = tabs.push(tab(
                label,
                Msg::Worlds(Action::Switch(kind, 0)),
                state.tab == kind,
            ));
        }
        body = body.push(tabs);
        if state.count() > PER_PAGE {
            let pages = state.count().div_ceil(PER_PAGE);
            let mut line =
                row![text(format!("Страница {} из {pages}", state.page + 1)).width(Fill)]
                    .spacing(8)
                    .align_y(Alignment::Center);
            if state.page > 0 {
                line = line.push(control(
                    "Предыдущая",
                    Action::Switch(state.tab, state.page - 1),
                    false,
                ));
            }
            if state.page + 1 < pages {
                line = line.push(control(
                    "Следующая",
                    Action::Switch(state.tab, state.page + 1),
                    false,
                ));
            }
            body = body.push(line);
        }
        body = body.push(state.entries(self.job.is_none()));
        for warning in &state.catalog.warnings {
            body = body.push(text(warning).size(14).color(color!(0xffce98)));
        }
        body.into()
    }
}
