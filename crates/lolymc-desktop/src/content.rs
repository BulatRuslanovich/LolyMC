//! The preview belongs to a single instance. Neither picking files nor
//! following an update from the catalogue confirms a disk write.
mod review;
use crate::{
    App, Msg, Page,
    control::{Control, Style},
    installer::size,
    thumbnails::Request,
    ui::{INK, REGULAR, SEMIBOLD, action, bold, colors, line, note, skeleton, summary},
};
use iced::{
    Alignment, Element, Fill, Task, color,
    widget::{column, container, row, space, text},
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
            Self::Scan => tr!(content_checking_installed_files),
            Self::Prepare => tr!(content_checking_files_and_dependencies),
            Self::Apply => tr!(content_applying_instance_changes),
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
            Self::All => tr!(content_all_files),
            Self::Enabled => tr!(content_enabled),
            Self::Disabled => tr!(content_disabled),
            Self::Modified => tr!(content_edited_manually),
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
    filtered: Vec<usize>,
    compact: bool,
    review: Option<review::Review>,
    ambiguous: Option<(Vec<Input>, VecDeque<usize>)>,
    filter: Option<Kind>,
    offset: usize,
    pub(super) expanded: Option<String>,
    message: String,
}

impl State {
    fn refilter(&mut self) {
        let query = self.query.trim().to_lowercase();
        self.filtered = self
            .inventory
            .files
            .iter()
            .enumerate()
            .filter(|(_, item)| self.matches(item, &query))
            .map(|(index, _)| index)
            .collect();
        self.offset = self.offset.min(self.filtered.len().saturating_sub(1)) / PER_PAGE * PER_PAGE;
    }
    fn visible(&self) -> impl Iterator<Item = &content::Item> {
        self.filtered
            .iter()
            .skip(self.offset)
            .take(PER_PAGE)
            .map(|&idx| &self.inventory.files[idx])
    }
    pub fn icons(&self) -> Vec<Request> {
        let Some(target) = self.target.as_ref().cloned().map(Arc::new) else {
            return vec![];
        };
        self.visible()
            .filter_map(|item| Request::local(&target, item))
            .collect()
    }
    pub fn loading(&self) -> bool {
        self.busy.is_some()
    }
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
                    m.authors.iter().any(|a| a.to_lowercase().contains(query))
                        || m.id.to_lowercase().contains(query)
                        || m.name.to_lowercase().contains(query)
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
    Compact,
    Reset,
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
                r.unwrap_or_else(|_| Err(tr!(content_check_interrupted).into())),
            ))
        })
    }

    fn enter_content(&mut self) -> bool {
        if self.demo || self.store.is_none() {
            return false;
        }
        let Some(target) = self.content_target() else {
            self.storage_error = tr!(content_choose_an_instance_in_the).into();
            return false;
        };
        if self.content.busy.is_some() {
            self.storage_error = tr!(content_wait_for_the_file_operation).into();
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
        if self.content.target.is_some()
            && self.content.target == self.content_target()
            && (!self.content.can_review() || self.page == Page::Modrinth)
        {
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
                    tr!(content_instance_changes_saved),
                    tr!(content_reviewing_instance_changes),
                );
            }
            if phase != Phase::Apply && cancel.check().is_err() {
                self.content.message = tr!(content_operation_cancelled).into();
                return Task::none();
            }
            match result {
                Err(e) => {
                    self.content.message = if e == "operation cancelled" {
                        tr!(content_operation_cancelled).into()
                    } else {
                        e
                    };
                    self.content.review = None;
                }
                Ok(Response::Inventory(inventory, changed)) => {
                    self.content.inventory = inventory;
                    self.content.expanded = None;
                    self.content.refilter();
                    if changed {
                        if let Some((root, entry)) = &self.content.target {
                            self.modrinth.invalidate_inventory(root, entry);
                        }
                        self.content.message = tr!(content_changes_saved).into()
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
                            .set_title(tr!(content_mods_and_resources))
                            .add_filter(tr!(content_jar_and_zip), &["jar", "zip"]);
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
                        return Err(tr!(content_instance_settings_changed).into());
                    }
                    plan.apply(&cancel)?;
                    let inventory = content::scan(&root, &entry, &Cancel::default())
                        .map_err(|e| tr!(content_changes_saved_could_not_reload, [e]))?;
                    Ok(Response::Inventory(inventory, true))
                });
            }
            Action::Filter(kind) => {
                self.content.filter = kind;
                self.content.offset = 0;
                self.content.refilter();
            }
            Action::Status(status) => {
                self.content.status = status;
                self.content.offset = 0;
                self.content.refilter();
            }
            Action::Search(query) => {
                self.content.query = query;
                self.content.offset = 0;
                self.content.refilter();
            }
            Action::Compact => self.content.compact = !self.content.compact,
            Action::Reset => {
                self.content.query.clear();
                self.content.status = Status::All;
                self.content.filter = None;
                self.content.offset = 0;
                self.content.refilter();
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
                    && let Some(previous) = Replacement::from_item(item)
                {
                    return self.open_project(previous.project.clone(), previous);
                }
            }
            _ => {}
        }
        Task::none()
    }
    pub fn content_view(&self) -> Element<'_, Msg> {
        let state = &self.content;
        let Some((_, entry)) = &state.target else {
            return note(tr!(content_choose_an_instance)).into();
        };
        let mut col = column![
            row![
                bold(tr!(content_mods_and_resources), 28),
                space::horizontal(),
                action(
                    if self.view_state.instance_parent() == Page::Library {
                        tr!(content_library)
                    } else {
                        tr!(content_instance)
                    },
                    Msg::Go(self.view_state.instance_parent()),
                    false
                )
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(&entry.name).size(16).color(colors().accent)
        ]
        .spacing(13);
        if let Some((phase, cancel)) = &state.busy {
            let busy: Element<'_, Msg> = if cancel.check().is_err() {
                note(tr!(content_cancelling)).into()
            } else {
                let cancel: Element<'_, Msg> = if *phase == Phase::Apply {
                    action(tr!(content_cancel), Msg::Cancel, false).into()
                } else {
                    button(tr!(content_cancel), Action::Cancel, false)
                };
                row![note(phase.label()), cancel].spacing(16).into()
            };
            if *phase != Phase::Scan || state.inventory.files.is_empty() {
                col = col.push(busy);
                if self.loading.visible {
                    col = col.push(skeleton(4));
                }
                return col.into();
            }
        }
        if !state.message.is_empty() {
            col = col.push(text(&state.message).color(colors().accent))
        }
        if let Some((inputs, remaining)) = &state.ambiguous
            && let Some(i) = remaining.front()
        {
            return col
                .push(bold(tr!(content_what_does_the_archive_contain), 20))
                .push(text(inputs[*i].filename().unwrap_or("ZIP")))
                .push(note(tr!(content_could_not_identify_the_file)))
                .push(
                    row![
                        button(
                            tr!(content_resource_pack),
                            Action::Type(Kind::ResourcePack),
                            true
                        ),
                        button(tr!(content_shaders), Action::Type(Kind::ShaderPack), false),
                        button(tr!(content_cancel), Action::Cancel, false)
                    ]
                    .spacing(8),
                )
                .into();
        }
        if let Some(review) = &state.review {
            return col.push(review.view(self.job.is_some())).into();
        }
        if let Some(path) = &state.expanded
            && let Some(item) = state.inventory.files.iter().find(|item| &item.path == path)
        {
            let details = self.mod_details(item);
            if self.layout().width >= 1100. {
                let mut list = column![].spacing(8);
                for other in state.visible() {
                    list = list.push(self.mod_row(other, true));
                }
                return col
                    .push(
                        row![
                            iced::widget::scrollable(list)
                                .width(380)
                                .height(self.height - 150.),
                            iced::widget::scrollable(details)
                                .width(Fill)
                                .height(self.height - 150.)
                        ]
                        .spacing(20),
                    )
                    .into();
            }
            return col.push(details).into();
        }
        let mut controls = row![
            crate::ui::icon_button(
                crate::icons::Glyph::Plus,
                tr!(content_add_files),
                Msg::Content(Action::Browse(None)),
                Style::Action(true)
            ),
            action(tr!(content_catalog), Msg::Go(Page::Modrinth), false),
            if let Some((Phase::Scan, cancel)) = &state.busy {
                if cancel.check().is_ok() {
                    button(tr!(content_stop_refreshing), Action::Cancel, false)
                } else {
                    note(tr!(content_cancelling)).into()
                }
            } else {
                button(tr!(content_refresh_list), Action::Scan, false)
            }
        ]
        .spacing(8);
        if state.inventory.can_undo {
            controls = controls.push(button(
                tr!(content_undo),
                Action::Prepare(Operation::Undo),
                false,
            ))
        }
        if state.inventory.files.is_empty() && state.busy.is_none() {
            for warning in &state.inventory.warnings {
                col = col.push(note(warning));
            }
            let prompt = column![
                bold(tr!(content_add_your_first_files), 20),
                note(tr!(content_drop_a_jar_or_zip)),
                controls
            ]
            .spacing(16);
            return col
                .push(crate::ui::feature(crate::ui::Motif::Parcel, prompt))
                .into();
        }
        col = col
            .push(controls)
            .push(note(tr!(content_drop_a_jar_or_zip_alt)));
        let mut kinds = row![crate::ui::tab(
            tr!(content_all),
            Msg::Content(Action::Filter(None)),
            state.filter.is_none()
        )]
        .spacing(8);
        for kind in Kind::ALL {
            kinds = kinds.push(crate::ui::tab(
                kind.title(),
                Msg::Content(Action::Filter(Some(kind))),
                state.filter == Some(kind),
            ))
        }
        kinds = kinds.push(space::horizontal()).push(button(
            if state.compact {
                tr!(content_descriptions)
            } else {
                tr!(content_compact)
            },
            Action::Compact,
            state.compact,
        ));
        col = col.push(kinds).push(
            row![
                crate::ui::field(tr!(content_name_id_source_or_file), &state.query)
                    .on_input(|s| Msg::Content(Action::Search(s)))
                    .padding(11)
                    .width(Fill),
                crate::ui::choice(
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
        let count = state.filtered.len();
        if count == 0 {
            return col
                .push(
                    row![
                        note(tr!(content_no_matches)),
                        button(tr!(content_reset_filters), Action::Reset, false)
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .into();
        }
        if count <= PER_PAGE {
            col = col.push(
                text(tr!(
                    content_showing_of,
                    [count],
                    state.inventory.files.len()
                ))
                .size(14)
                .color(colors().muted),
            );
        } else {
            let mut pages = row![text(tr!(
                content_of_alt,
                [count],
                state.offset + 1,
                (state.offset + PER_PAGE).min(count)
            ))]
            .spacing(10);
            if state.offset > 0 {
                pages = pages.push(button(
                    tr!(content_back),
                    Action::Offset(state.offset.saturating_sub(PER_PAGE)),
                    false,
                ))
            }
            if state.offset + PER_PAGE < count {
                pages = pages.push(button(
                    tr!(content_next),
                    Action::Offset(state.offset + PER_PAGE),
                    false,
                ))
            }
            col = col.push(pages)
        }
        for item in state.visible() {
            col = col.push(self.mod_row(item, false));
        }
        col.into()
    }
    fn mod_row<'a>(&'a self, item: &'a content::Item, side: bool) -> Element<'a, Msg> {
        let info = &item.metadata;
        let compact = side || self.content.compact;
        let author = info
            .mods
            .iter()
            .find(|m| !m.embedded)
            .map(|m| m.authors.join(", "))
            .unwrap_or_default();
        let version = info.version.as_deref().unwrap_or(tr!(content_no_version));
        let byline = if author.is_empty() {
            format!("{version}   ·   {}", item.origin.label())
        } else {
            format!("{version}   ·   {author}")
        };
        let icon = self.thumbnails.icon(&item.sha256, &info.display_name, 40);
        let state = if item.enabled {
            tr!(content_enabled_alt)
        } else {
            tr!(content_disabled_alt)
        };
        let warning = self
            .content
            .inventory
            .issues
            .iter()
            .find(|i| i.path == item.path);
        let mut name = column![line(&info.display_name, 16, SEMIBOLD, INK)]
            .width(Fill)
            .spacing(4);
        if !compact {
            name = name
                .push(line(byline.clone(), 14, REGULAR, colors().muted))
                .push(summary(info.description.as_deref().unwrap_or(&item.path)));
        }
        let mut row = row![icon, name].align_y(Alignment::Center).spacing(12);
        if compact && !side {
            row = row.push(line(byline, 14, REGULAR, colors().muted));
        }
        let mut panel = column![row.push(text(state).size(14).color(if item.enabled {
            color!(0x83e4bb)
        } else {
            colors().muted
        }))]
        .spacing(8)
        .width(Fill);
        if let Some(issue) = warning {
            panel = panel.push(line(
                &issue.message,
                14,
                REGULAR,
                if issue.severity == Severity::Error {
                    color!(0xff9999)
                } else {
                    color!(0xffcc88)
                },
            ));
        }
        let selected = self.content.expanded.as_ref() == Some(&item.path);
        let msg = Msg::Content(Action::Expand(item.path.clone()));
        let details = Control::new(
            &format!("{} · {}", info.display_name, item.path),
            container(panel)
                .width(Fill)
                .padding([if compact { 8 } else { 12 }, 16]),
            Some(msg),
            Style::Card(selected),
        )
        .id(format!("mod-{}", item.path))
        .tip();
        if side {
            return details.into();
        }
        row![
            details,
            button(
                if item.enabled {
                    tr!(content_disable)
                } else {
                    tr!(content_enable)
                },
                Action::Prepare(Operation::Toggle(item.path.clone())),
                false
            )
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into()
    }
    fn mod_details<'a>(&'a self, item: &'a content::Item) -> Element<'a, Msg> {
        use lolymc_core::content::Relation;
        let info = &item.metadata;
        let path = &item.path;
        let mut card = column![
            row![
                button(
                    tr!(content_back_to_list),
                    Action::Expand(path.clone()),
                    false
                ),
                space::horizontal(),
                button(
                    if item.enabled {
                        tr!(content_disable)
                    } else {
                        tr!(content_enable)
                    },
                    Action::Prepare(Operation::Toggle(path.clone())),
                    false
                )
            ]
            .spacing(12),
            row![
                self.thumbnails.icon(&item.sha256, &info.display_name, 80),
                column![
                    bold(&info.display_name, 22),
                    text(format!(
                        "{}   ·   {}   ·   {}",
                        if item.enabled {
                            tr!(content_enabled_alt)
                        } else {
                            tr!(content_disabled_alt)
                        },
                        info.version.as_deref().unwrap_or(tr!(content_no_version)),
                        size(item.size)
                    ))
                    .size(15)
                    .color(colors().accent),
                    note(path)
                ]
                .width(Fill)
                .spacing(6)
            ]
            .spacing(16)
            .align_y(Alignment::Center)
        ]
        .width(Fill)
        .spacing(16);
        let mut provider = review::provider(&item.origin);
        if item.modified {
            provider = tr!(content_file_edited_manually_original_source, [provider]);
        }
        card = card.push(text(provider).size(14).color(colors().muted));
        for issue in self
            .content
            .inventory
            .issues
            .iter()
            .filter(|i| i.path == *path)
        {
            card = card.push(text(&issue.message).size(14).color(
                if issue.severity == Severity::Error {
                    color!(0xff9999)
                } else {
                    color!(0xffcc88)
                },
            ));
        }
        if info.mods.is_empty()
            && let Some(description) = &info.description
        {
            card = card.push(text(description).size(15));
        }
        if let Some(format) = info.pack_format {
            card = card.push(text(tr!(content_pack_format, [format])));
        }
        for m in &info.mods {
            let mut section = column![
                text(format!(
                    "{}   ·   {}   ·   {}{}",
                    m.name,
                    m.id,
                    m.loader,
                    if m.embedded {
                        tr!(content_embedded)
                    } else {
                        ""
                    }
                ))
                .font(SEMIBOLD)
                .size(16)
            ]
            .spacing(8);
            if !m.authors.is_empty() {
                section = section.push(text(m.authors.join(", ")).color(colors().accent).size(15));
            }
            if let Some(description) = &m.description {
                section = section.push(text(description).size(15));
            }
            if let Some(url) = &m.homepage
                && lolymc_runtime::external::provider_url(url).is_ok()
            {
                section = section.push(action(
                    tr!(content_project_page),
                    Msg::Link(url.clone()),
                    false,
                ));
            }
            for dependency in &m.dependencies {
                let relation = match dependency.relation {
                    Relation::Required => tr!(content_required),
                    Relation::Optional => tr!(content_optional),
                    Relation::Incompatible => tr!(content_incompatible),
                    Relation::Discouraged => tr!(content_discouraged),
                };
                let constraints = |values: &[lolymc_core::content::Constraint]| {
                    values
                        .iter()
                        .map(|c| format!("{} {}", c.id, c.requirement))
                        .collect::<Vec<_>>()
                        .join(tr!(content_or))
                };
                let mut line =
                    format!("{relation}   ·   {}", constraints(&dependency.alternatives));
                if !dependency.unless.is_empty() {
                    line.push_str(&tr!(content_except, constraints(&dependency.unless)));
                }
                section = section.push(text(line).size(14).color(colors().muted));
            }
            card = card.push(container(section).padding(16).width(Fill).style(|_| {
                container::background(colors().panel).border(iced::border::rounded(12))
            }));
        }
        let mut actions = row![].spacing(8);
        if !item.modified {
            if let Origin::CurseForge { .. } = item.origin {
                actions = actions.push(button(
                    tr!(content_file_on_curseforge),
                    Action::FilePage(path.clone()),
                    false,
                ));
            }
            if let Some(source) = Replacement::from_item(item) {
                actions = actions.push(button(
                    if source.curse {
                        tr!(content_curseforge_versions)
                    } else {
                        tr!(content_modrinth_versions)
                    },
                    Action::Update(path.clone()),
                    false,
                ));
            }
            actions = actions.push(button(
                tr!(content_replace),
                Action::Browse(Some(path.clone())),
                false,
            ));
        }
        card.push(
            text(format!("SHA-256   {}", item.sha256))
                .size(13)
                .color(colors().muted),
        )
        .push(actions)
        .push(iced::widget::rule::horizontal(1))
        .push(Control::new(
            tr!(content_remove_file),
            container(text(tr!(content_remove_file)).size(15))
                .padding([0, 16])
                .center_y(40),
            Some(Msg::Content(Action::Prepare(Operation::Remove(
                path.clone(),
            )))),
            Style::Danger,
        ))
        .into()
    }
}

#[cfg(test)]
pub(super) mod tests;
