//! The preview belongs to a single instance. Neither picking files nor
//! following an update from the catalogue confirms a disk write.
mod review;
use crate::{
    App, Msg, Page,
    installer::size,
    ui::{LILAC, MUTED, PANEL, action, bold, note},
};
use iced::{
    Element, Fill, Task, color,
    widget::{column, container, pick_list, row, space, text, text_input},
};
use lolymc_core::modrinth::Replacement;
use lolymc_runtime::{
    content::{self, Input, Inventory, Kind, Operation, Origin, Plan, Severity},
    launch::Cancel,
    storage::Entry,
};
use std::{collections::VecDeque, fmt, path::PathBuf, sync::Arc};

const PER_PAGE: usize = 24;
type Target = (PathBuf, Entry);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Scan,
    Prepare,
    Apply,
}

impl Phase {
    fn label(self) -> &'static str {
        match self {
            Self::Scan => "Проверяю установленные файлы…",
            Self::Prepare => "Проверяю файлы и зависимости…",
            Self::Apply => "Применяю изменения в сборке…",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    #[default]
    All,
    Enabled,
    Disabled,
    Modified,
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::All => "Все файлы",
            Self::Enabled => "Включённые",
            Self::Disabled => "Отключённые",
            Self::Modified => "Изменены вручную",
        })
    }
}

#[derive(Default)]
pub struct State {
    target: Option<Target>,
    busy: Option<(Phase, Cancel)>,
    query: String,
    status: Status,
    generation: u64,
    inventory: Inventory,
    review: Option<review::Review>,
    ambiguous: Option<(Vec<Input>, VecDeque<usize>)>,
    filter: Option<Kind>,
    offset: usize,
    expanded: Option<String>,
    message: String,
}

impl State {
    fn matches(&self, item: &content::Item, query: &str) -> bool {
        if self.filter.is_some_and(|k| k != item.kind) {
            return false;
        }
        let visible = match self.status {
            Status::All => true,
            Status::Enabled => item.enabled,
            Status::Disabled => !item.enabled,
            Status::Modified => item.modified,
        };
        visible
            && (query.is_empty()
                || item.path.to_lowercase().contains(query)
                || item.metadata.display_name.to_lowercase().contains(query)
                || review::provider(&item.origin)
                    .to_lowercase()
                    .contains(query)
                || item.metadata.mods.iter().any(|m| {
                    m.id.to_lowercase().contains(query) || m.name.to_lowercase().contains(query)
                }))
    }

    pub(super) fn can_review(&self) -> bool {
        self.busy.is_none() && self.review.is_none() && self.ambiguous.is_none()
    }
}

#[derive(Clone, Debug)]
pub enum Response {
    Inventory(Inventory, bool),
    Plan(Arc<Plan>),
    Choose(Vec<Input>, VecDeque<usize>),
    Modpack(PathBuf),
}

#[derive(Clone, Debug)]
pub enum Action {
    Scan,
    Browse(Option<String>),
    Picked(u64, Vec<Input>),
    Type(Kind),
    Prepare(Operation),
    Review(u64, Result<Response, String>),
    Preview(review::Control),
    Confirm,
    Cancel,
    Filter(Option<Kind>),
    Search(String),
    Status(Status),
    Offset(usize),
    Expand(String),
    Update(String),
    FilePage(String),
}

fn button(label: &str, cmd: Action, active: bool) -> Element<'_, Msg> {
    action(label, Msg::Content(cmd), active).into()
}

impl App {
    fn content_target(&self) -> Option<Target> {
        let entry = self.current()?;
        let root = entry.settings(&self.data.defaults()).root;
        Some((root.into(), entry.clone()))
    }
    fn content_job(
        &mut self,
        phase: Phase,
        work: impl FnOnce(Target, Cancel) -> lolymc_runtime::Result<Response> + Send + 'static,
    ) -> Task<Msg> {
        if self.content.busy.is_some() {
            return Task::none();
        }
        let Some(target) = self.content_target() else {
            return Task::none();
        };
        if self.content.target.as_ref() != Some(&target) {
            return Task::none();
        }
        let cancel = if phase == Phase::Apply {
            if self.job.is_some() {
                return Task::none();
            }
            let cancel = self.start_job(&target.1, phase.label().into());
            self.go(Page::Content);
            cancel
        } else {
            Cancel::default()
        };
        self.content.busy = Some((phase, cancel.clone()));
        self.content.message.clear();
        self.content.generation += 1;
        let generation = self.content.generation;
        let (send, recv) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let result = work(target, cancel).map_err(|e| e.to_string());
            let _ = send.send(result);
        });
        Task::perform(recv, move |r| {
            Msg::Content(Action::Review(
                generation,
                r.unwrap_or_else(|_| Err("Проверка прервана".into())),
            ))
        })
    }

    fn enter_content(&mut self) -> bool {
        if self.demo || self.store.is_none() {
            return false;
        }
        let Some(target) = self.content_target() else {
            self.storage_error = "Выберите сборку в библиотеке".into();
            return false;
        };
        if self.content.busy.is_some() {
            self.storage_error = "Дождитесь завершения операции с файлами".into();
            if self.content.target.as_ref() == Some(&target) {
                self.go(Page::Content);
            }
            return false;
        }
        let generation = self.content.generation + 1;
        self.content = State {
            target: Some(target),
            generation,
            ..State::default()
        };
        self.go(Page::Content);
        true
    }

    pub fn open_content(&mut self) -> Task<Msg> {
        if self.content.target == self.content_target() && !self.content.can_review() {
            self.go(Page::Content);
            return Task::none();
        }
        if !self.enter_content() {
            return Task::none();
        }
        self.content_action(Action::Scan)
    }
    pub fn drop_content(&mut self, paths: Vec<PathBuf>) -> Task<Msg> {
        self.preview_content(paths.into_iter().map(Input::local).collect())
    }
    fn preview_content(&mut self, inputs: Vec<Input>) -> Task<Msg> {
        if inputs.is_empty() || !self.enter_content() {
            return Task::none();
        }
        self.content_action(Action::Prepare(Operation::Add(inputs)))
    }
    pub fn review_download(&mut self, plan: Arc<Plan>) {
        if self
            .content_target()
            .is_some_and(|(root, entry)| plan.target() == (&root, &entry))
            && self.enter_content()
        {
            self.content.review = Some(review::Review::new(plan));
        }
    }
    pub fn content_action(&mut self, cmd: Action) -> Task<Msg> {
        if self.demo || self.store.is_none() {
            return Task::none();
        }
        if let Action::Review(id, result) = cmd {
            if id != self.content.generation {
                return Task::none();
            }
            let Some((phase, cancel)) = self.content.busy.take() else {
                return Task::none();
            };
            // Release global activity for the original instance, even after navigation.
            // A cancellation arriving after the atomic commit cannot undo that commit.
            if phase == Phase::Apply {
                self.finish_job(
                    result.as_ref().map(|_| ()).map_err(Clone::clone),
                    "Изменения в сборке сохранены.",
                    "Проверка изменений в сборке",
                );
            }
            if phase != Phase::Apply && cancel.check().is_err() {
                self.content.message = "Операция отменена".into();
                return Task::none();
            }
            match result {
                Err(e) => {
                    self.content.message = if e == "operation cancelled" {
                        "Операция отменена".into()
                    } else {
                        e
                    };
                    self.content.review = None;
                }
                Ok(Response::Inventory(inventory, changed)) => {
                    self.content.inventory = inventory;
                    self.content.expanded = None;
                    self.content.offset = 0;
                    if changed {
                        if let Some((root, entry)) = &self.content.target {
                            self.modrinth.invalidate_inventory(root, entry);
                        }
                        self.content.message = "Изменения сохранены".into()
                    }
                }
                Ok(Response::Plan(plan)) => self.content.review = Some(review::Review::new(plan)),
                Ok(Response::Choose(inputs, i)) => self.content.ambiguous = Some((inputs, i)),
                Ok(Response::Modpack(path))
                    if self.page == Page::Content
                        && self.content.target == self.content_target() =>
                {
                    return self.drop_pack(path);
                }
                Ok(Response::Modpack(_)) => {}
            }
            return Task::none();
        }
        if self.page != Page::Content || self.content.target != self.content_target() {
            return Task::none();
        }
        if let Some((_, cancel)) = &self.content.busy {
            if matches!(cmd, Action::Cancel) {
                cancel.request()
            }
            return Task::none();
        }
        match cmd {
            Action::Scan | Action::Cancel => {
                self.content.review = None;
                self.content.ambiguous = None;
                return self.content_job(Phase::Scan, |(root, entry), cancel| {
                    Ok(Response::Inventory(
                        content::scan(&root, &entry, &cancel)?,
                        false,
                    ))
                });
            }
            Action::Browse(replace) => {
                let id = self.content.generation;
                return Task::perform(
                    async move {
                        let picker = rfd::AsyncFileDialog::new()
                            .set_title("Моды и ресурсы")
                            .add_filter("JAR и ZIP", &["jar", "zip"]);
                        if let Some(path) = replace {
                            picker
                                .pick_file()
                                .await
                                .into_iter()
                                .map(|f| Input::local(f.path().to_owned()).replacing(path.clone()))
                                .collect()
                        } else {
                            picker
                                .pick_files()
                                .await
                                .unwrap_or_default()
                                .into_iter()
                                .map(|f| Input::local(f.path().to_owned()))
                                .collect()
                        }
                    },
                    move |files| Msg::Content(Action::Picked(id, files)),
                );
            }
            Action::Picked(id, files) if id == self.content.generation && !files.is_empty() => {
                return self.content_action(Action::Prepare(Operation::Add(files)));
            }
            Action::Type(kind) => {
                if let Some((mut files, mut remaining)) = self.content.ambiguous.take()
                    && let Some(i) = remaining.pop_front()
                {
                    files[i].kind = Some(kind);
                    if remaining.is_empty() {
                        return self.content_action(Action::Prepare(Operation::Add(files)));
                    }
                    self.content.ambiguous = Some((files, remaining));
                }
            }
            Action::Prepare(mut op) => {
                self.content.review = None;
                return self.content_job(Phase::Prepare, move |(root, entry), cancel| {
                    if let Operation::Add(inputs) = &mut op {
                        match content::classify(inputs, &cancel)? {
                            content::Selection::Modpack(path) => {
                                return Ok(Response::Modpack(path));
                            }
                            content::Selection::Content { ambiguous } => {
                                if !ambiguous.is_empty() {
                                    return Ok(Response::Choose(
                                        std::mem::take(inputs),
                                        ambiguous.into(),
                                    ));
                                }
                            }
                        }
                    }
                    Ok(Response::Plan(Arc::new(content::prepare(
                        &root, &entry, op, &cancel,
                    )?)))
                });
            }
            Action::Preview(control) => {
                if let Some(review) = &mut self.content.review {
                    review.adjust(control);
                }
            }
            Action::Confirm
                if self.job.is_none()
                    && self
                        .content
                        .review
                        .as_ref()
                        .is_some_and(review::Review::confirmed) =>
            {
                let Some(review) = self.content.review.take() else {
                    return Task::none();
                };
                let plan = review.plan;
                return self.content_job(Phase::Apply, move |(root, entry), cancel| {
                    if plan.target() != (root.as_path(), &entry) {
                        return Err("Параметры сборки изменились".into());
                    }
                    plan.apply(&cancel)?;
                    let inventory =
                        content::scan(&root, &entry, &Cancel::default()).map_err(|e| {
                            format!("Изменения сохранены, но перечитать список не удалось. {e}")
                        })?;
                    Ok(Response::Inventory(inventory, true))
                });
            }
            Action::Filter(kind) => {
                self.content.filter = kind;
                self.content.offset = 0;
            }
            Action::Status(status) => {
                self.content.status = status;
                self.content.offset = 0;
            }
            Action::Search(query) => {
                self.content.query = query;
                self.content.offset = 0;
            }
            Action::Offset(n) => self.content.offset = n,
            Action::Expand(path) => {
                self.content.expanded =
                    (self.content.expanded.as_ref() != Some(&path)).then_some(path)
            }
            Action::FilePage(path) => {
                if let Some(item) = self.content.inventory.files.iter().find(|i| i.path == path)
                    && let Origin::CurseForge { project, file } = item.origin
                    && project != 0
                    && file != 0
                    && let Err(error) = lolymc_runtime::external::open_url(&format!(
                        "https://www.curseforge.com/projects/{project}/files/{file}"
                    ))
                {
                    self.storage_error = error.to_string();
                }
            }
            Action::Update(path) => {
                if let Some(item) = self.content.inventory.files.iter().find(|i| i.path == path)
                    && let Origin::Modrinth { project, .. } = &item.origin
                    && let Some(previous) = Replacement::from_item(item)
                {
                    return self.open_project(project.clone(), previous);
                }
            }
            _ => {}
        }
        Task::none()
    }
    pub fn content_view(&self) -> Element<'_, Msg> {
        let state = &self.content;
        let Some((_, entry)) = &state.target else {
            return note("Выберите сборку").into();
        };
        let mut col = column![
            row![
                bold("Моды и ресурсы", 28),
                space::horizontal(),
                action("К сборке", Msg::Back, false)
            ]
            .spacing(10),
            text(&entry.name).size(17).color(LILAC)
        ]
        .spacing(13);
        if let Some((phase, cancel)) = &state.busy {
            let busy: Element<'_, Msg> = if cancel.check().is_err() {
                note("Отмена…").into()
            } else {
                let cancel: Element<'_, Msg> = if *phase == Phase::Apply {
                    action("Отмена", Msg::Cancel, false).into()
                } else {
                    button("Отмена", Action::Cancel, false)
                };
                row![note(phase.label()), cancel].spacing(16).into()
            };
            return col.push(busy).into();
        }
        if !state.message.is_empty() {
            col = col.push(text(&state.message).color(LILAC))
        }
        if let Some((inputs, remaining)) = &state.ambiguous
            && let Some(i) = remaining.front()
        {
            return col
                .push(bold("Что находится в архиве?", 20))
                .push(text(inputs[*i].filename().unwrap_or("ZIP")))
                .push(note(
                    "Не удалось однозначно определить тип. Выберите папку для установки.",
                ))
                .push(
                    row![
                        button("Ресурспак", Action::Type(Kind::ResourcePack), true),
                        button("Шейдеры", Action::Type(Kind::ShaderPack), false),
                        button("Отмена", Action::Cancel, false)
                    ]
                    .spacing(8),
                )
                .into();
        }
        if let Some(review) = &state.review {
            return col.push(review.view(self.job.is_some())).into();
        }
        let mut controls = row![
            button("Добавить файлы", Action::Browse(None), true),
            action("Modrinth", Msg::Go(Page::Modrinth), false),
            button("Обновить список", Action::Scan, false)
        ]
        .spacing(8);
        if state.inventory.can_undo {
            controls = controls.push(button("Откат", Action::Prepare(Operation::Undo), false))
        }
        col = col.push(controls).push(note(
            "Перетащите JAR или ZIP в окно. Откат хранит одну последнюю операцию на диске.",
        ));
        let mut kinds =
            row![button("Все", Action::Filter(None), state.filter.is_none())].spacing(8);
        for kind in Kind::ALL {
            kinds = kinds.push(button(
                kind.title(),
                Action::Filter(Some(kind)),
                state.filter == Some(kind),
            ))
        }
        col = col.push(kinds).push(
            row![
                text_input("Название, ID, источник или имя файла", &state.query)
                    .on_input(|s| Msg::Content(Action::Search(s)))
                    .padding(11)
                    .width(Fill),
                pick_list(
                    [
                        Status::All,
                        Status::Enabled,
                        Status::Disabled,
                        Status::Modified
                    ],
                    Some(state.status),
                    |s| Msg::Content(Action::Status(s))
                )
                .padding(11)
            ]
            .spacing(10),
        );
        for warning in &state.inventory.warnings {
            col = col.push(note(warning))
        }
        let query = state.query.trim().to_lowercase();
        let files = state
            .inventory
            .files
            .iter()
            .filter(|item| state.matches(item, &query))
            .collect::<Vec<_>>();
        let count = files.len();
        if count == 0 {
            return col
                .push(note(if state.inventory.files.is_empty() {
                    "В сборке пока нет файлов"
                } else {
                    "Совпадений нет"
                }))
                .into();
        }
        if count <= PER_PAGE {
            col = col.push(
                text(format!(
                    "Показано {count} из {}",
                    state.inventory.files.len()
                ))
                .size(14)
                .color(MUTED),
            );
        } else {
            let mut pages = row![text(format!(
                "{}–{} из {count}",
                state.offset + 1,
                (state.offset + PER_PAGE).min(count)
            ))]
            .spacing(10);
            if state.offset > 0 {
                pages = pages.push(button(
                    "Назад",
                    Action::Offset(state.offset.saturating_sub(PER_PAGE)),
                    false,
                ))
            }
            if state.offset + PER_PAGE < count {
                pages = pages.push(button(
                    "Далее",
                    Action::Offset(state.offset + PER_PAGE),
                    false,
                ))
            }
            col = col.push(pages)
        }
        for item in files.into_iter().skip(state.offset).take(PER_PAGE) {
            let path = &item.path;
            let info = &item.metadata;
            let expanded = state.expanded.as_ref() == Some(path);
            let mut card = column![
                row![
                    column![
                        bold(&info.display_name, 17),
                        text(format!(
                            "{}   ·   {}   ·   {}   ·   {}",
                            item.kind,
                            info.version.as_deref().unwrap_or("Без версии"),
                            item.origin.label(),
                            size(item.size)
                        ))
                        .size(14)
                        .color(MUTED)
                    ]
                    .width(Fill)
                    .spacing(4),
                    button(
                        if item.enabled {
                            "Отключить"
                        } else {
                            "Включить"
                        },
                        Action::Prepare(Operation::Toggle(path.clone())),
                        false
                    ),
                    button("Подробнее", Action::Expand(path.clone()), expanded)
                ]
                .spacing(8),
                note(path)
            ]
            .spacing(9);
            if !item.enabled {
                card = card.push(text("Отключён").size(14).color(LILAC));
            }
            let related = state.inventory.issues.iter().filter(|i| &i.path == path);
            for issue in related.take(if expanded { usize::MAX } else { 3 }) {
                card = card.push(text(&issue.message).size(14).color(
                    if issue.severity == Severity::Error {
                        color!(0xff9999)
                    } else {
                        color!(0xffcc88)
                    },
                ))
            }
            if expanded {
                let mut provider = review::provider(&item.origin);
                if item.modified {
                    provider = format!("Исходный файл   ·   {provider}");
                }
                card = card.push(text(provider).size(14).color(LILAC));
                if let Some(description) = &info.description {
                    card = card.push(note(description))
                }
                if let Some(format) = info.pack_format {
                    card = card.push(text(format!("Формат ресурсов {format}")))
                }
                for m in &info.mods {
                    card = card.push(
                        text(format!(
                            "{}   ·   {}{}",
                            m.id,
                            m.loader,
                            if m.embedded {
                                "   ·   вложенный"
                            } else {
                                ""
                            }
                        ))
                        .size(14),
                    )
                }
                card = card.push(
                    text(format!("SHA-256   {}", item.sha256))
                        .size(13)
                        .color(MUTED),
                );
                let mut actions = row![].spacing(8);
                if let Origin::CurseForge { .. } = item.origin {
                    actions = actions.push(button(
                        "Файл на CurseForge",
                        Action::FilePage(path.clone()),
                        false,
                    ));
                }
                if !item.modified {
                    if let Origin::Modrinth { .. } = &item.origin {
                        actions =
                            actions.push(button("Версии", Action::Update(path.clone()), false))
                    }
                    actions = actions.push(button(
                        "Заменить",
                        Action::Browse(Some(path.clone())),
                        false,
                    ))
                }
                card = card.push(actions.push(button(
                    "Убрать",
                    Action::Prepare(Operation::Remove(path.clone())),
                    false,
                )))
            }
            col = col.push(
                container(card)
                    .width(Fill)
                    .padding(14)
                    .style(|_| container::background(PANEL).border(iced::border::rounded(12))),
            )
        }
        col.into()
    }
}

#[cfg(test)]
pub(super) mod tests;
