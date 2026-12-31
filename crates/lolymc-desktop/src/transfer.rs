//! Native, read-only review before a separate instance or export is published.
#[cfg(test)]
mod tests;
mod view;

use crate::{App, Msg, Page, installer::size};
use iced::{Task, futures::channel::mpsc, widget::image::Handle};
use lolymc_core::{
    loader::{Kind, Loader, Release},
    packs::distinct_name,
    transfer::check_components,
};
use lolymc_runtime::{
    Result as RuntimeResult, external,
    launch::Cancel,
    storage::{self, Entry},
    transfer::{Outcome, Plan},
    worlds::Progress,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Default)]
pub struct State {
    // For a clone the source is the root containing the original instance.
    // For a foreign import it is the user's folder selection, kept verbatim.
    source: PathBuf,
    original: Option<Box<Entry>>,
    destination: PathBuf,
    game: String,
    kind: Option<Kind>,
    loader: String,
    releases: Vec<Release>,
    snapshots: bool,
    personal: bool,
    name: String,
    disable: bool,
    review: Option<Arc<Plan>>,
    preview: Option<Handle>,
    section: Section,
    offset: usize,
    sequence: u64,
    busy: bool,
    message: String,
    // If library persistence fails, retry registration without recopying.
    receipt: Option<Outcome>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Summary,
    Files,
    Issues,
    Disabled,
}

#[derive(Clone, Debug)]
pub enum Update {
    Reviewed(Arc<Plan>, Option<Handle>),
    Versions(Vec<Release>),
    Published(Outcome),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Source,
    Destination,
}

#[derive(Clone, Debug)]
pub enum Action {
    Browse(Folder),
    Picked(u64, Folder, Option<PathBuf>),
    Game(String),
    Kind(Option<Kind>),
    Loader(String),
    Snapshots(bool),
    FetchLoaders,
    Personal(bool),
    Inspect,
    Edit,
    Name(String),
    SuggestName,
    Disable(bool),
    List(Section, usize),
    Apply,
    Progress(u64, Progress),
    Done(u64, Result<Update, String>),
    OpenFolder,
    Register,
    Reset,
}

impl Update {
    fn review(plan: Plan) -> Self {
        let handle = plan
            .foreign_preview()
            .map(|image| Handle::from_rgba(image.width(), image.height(), image.into_raw()));
        Self::Reviewed(Arc::new(plan), handle)
    }
}

impl State {
    pub fn active(&self) -> bool {
        self.busy || self.review.is_some() || self.receipt.is_some()
    }

    fn next(&mut self) -> u64 {
        self.sequence = self.sequence.wrapping_add(1);
        self.sequence
    }

    fn loader_choice(&self) -> Result<Option<Loader>, String> {
        let loader = self
            .kind
            .map(|kind| Loader::new(kind, self.loader.trim()))
            .transpose()
            .map_err(|_| tr!(transfer_enter_an_exact_loader_version))?;
        check_components(self.game.trim(), loader.as_ref())?;
        Ok(loader)
    }

    fn edit(&mut self) {
        self.review = None;
        self.preview = None;
        self.disable = false;
        self.offset = 0;
        self.section = Section::Summary;
        self.message.clear();
    }

    fn receipt_path(&self) -> Option<PathBuf> {
        match self.receipt.as_ref()? {
            Outcome::Exported(path) => Some(path.clone()),
            Outcome::Created(item) => Some(Path::new(&item.root).join("instances").join(&item.id)),
        }
    }
}

impl App {
    pub fn open_transfer(&mut self, duplicate: bool) -> Task<Msg> {
        if self.demo || self.store.is_none() {
            return Task::none();
        }
        self.go(Page::Transfer);
        if self.transfer.busy || matches!(self.transfer.receipt, Some(Outcome::Created(_))) {
            return Task::none();
        }
        let mut next = State {
            sequence: self.transfer.next(),
            destination: PathBuf::from(&self.data.root),
            ..Default::default()
        };
        if duplicate {
            let Some(entry) = self.current() else {
                self.go(Page::Library);
                return Task::none();
            };
            next.source = PathBuf::from(entry.settings(&self.data.defaults()).root);
            next.destination = next.source.clone();
            next.original = Some(Box::new(entry.clone()));
            next.game = entry.version.clone();
            if let Some(loader) = &entry.loader {
                next.kind = Some(loader.kind);
                next.loader = loader.version.clone();
            }
        }
        self.transfer = next;
        if duplicate && self.installer.versions.is_empty() {
            return self.get_versions(false);
        }
        Task::none()
    }

    pub fn drop_transfer(&mut self, path: PathBuf) -> Task<Msg> {
        if self.demo || self.store.is_none() || self.page == Page::Welcome {
            return Task::none();
        }
        if self.transfer.busy || matches!(self.transfer.receipt, Some(Outcome::Created(_))) {
            self.go(Page::Transfer);
            return Task::none();
        }
        let _ = self.open_transfer(false);
        self.transfer.source = path;
        self.inspect_transfer()
    }

    fn transfer_source_current(&self) -> bool {
        self.transfer.original.as_deref().is_none_or(|entry| {
            self.data.instances.iter().any(|e| e == entry)
                && self.transfer.source == Path::new(&entry.settings(&self.data.defaults()).root)
        })
    }

    fn transfer_name(&self, name: &str) -> String {
        distinct_name(name, self.data.instances.iter().map(|e| e.name.as_str()))
    }

    fn transfer_problem(&self, plan: &Plan) -> Option<&'static str> {
        if !self.transfer_source_current() {
            return Some(tr!(transfer_source_instance_changed_start_copying));
        }
        if self.transfer.destination.as_os_str().is_empty() {
            return Some(tr!(transfer_choose_a_destination_folder));
        }
        if plan.target().is_some() {
            let name = self.transfer.name.trim();
            if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
                return Some(tr!(transfer_enter_a_name_of_1));
            }
            if self.transfer_name(name) != name {
                return Some(tr!(transfer_this_name_is_already_in));
            }
        } else if plan.count() == 0 {
            return Some(tr!(transfer_no_worlds_or_screenshots_to));
        }
        None
    }

    fn transfer_work(
        &mut self,
        status: &str,
        work: impl FnOnce(&Cancel, &mut dyn FnMut(Progress)) -> RuntimeResult<Update> + Send + 'static,
    ) -> Task<Msg> {
        if self.transfer.busy || self.job.is_some() {
            self.transfer.message = tr!(transfer_finish_the_current_operation_in).into();
            return Task::none();
        }
        let id = self.transfer.next();
        self.transfer.busy = true;
        self.transfer.message.clear();
        let cancel = self.begin_task(status.into());
        let (tx, rx) = mpsc::unbounded();
        std::thread::spawn(move || {
            let mut throttle = crate::installer::Throttle::default();
            let result = work(&cancel, &mut |event| {
                if !throttle.ready() {
                    return;
                }
                let _ = tx.unbounded_send(Action::Progress(id, event));
            })
            .map_err(|e| e.to_string());
            let _ = tx.unbounded_send(Action::Done(id, result));
        });
        Task::run(rx, Msg::Transfer)
    }

    fn inspect_transfer(&mut self) -> Task<Msg> {
        if !self.transfer_source_current() {
            self.transfer.message = tr!(transfer_source_instance_settings_changed_restart).into();
            return Task::none();
        }
        let source = self.transfer.source.clone();
        let personal = self.transfer.personal;
        if let Some(entry) = self.transfer.original.clone() {
            let loader = match self.transfer.loader_choice() {
                Ok(choice) => choice,
                Err(message) => {
                    self.transfer.message = message;
                    return Task::none();
                }
            };
            let game = self.transfer.game.trim().to_owned();
            self.transfer_work(
                tr!(transfer_comparing_versions_and_checking_mods),
                move |cancel, _| {
                    let plan = Plan::duplicate_as(&source, &entry, &game, loader, cancel)?;
                    Ok(Update::review(plan))
                },
            )
        } else {
            if source.as_os_str().is_empty() {
                return self.transfer_action(Action::Browse(Folder::Source));
            }
            self.transfer_work(
                tr!(transfer_reading_instance_files_and_checking),
                move |cancel, _| {
                    let plan = Plan::import(&source, personal, cancel)?;
                    Ok(Update::review(plan))
                },
            )
        }
    }

    fn register_transfer(&mut self, mut item: Entry) -> Task<Msg> {
        let root = item.root.clone();
        if Path::new(&root) == Path::new(&self.data.root) {
            item.root.clear();
        }
        let mut next = self.data.clone();
        let name = item.name.clone();
        if self.page == Page::Transfer {
            next.selected = Some(item.id.clone());
        }
        // A rescan during publication may already have registered the portable record.
        if let Some(existing) = next.instances.iter_mut().find(|e| e.id == item.id) {
            if Path::new(&existing.settings(&self.data.defaults()).root) != Path::new(&root) {
                self.transfer.message = tr!(transfer_another_instance_with_this_id).into();
                return Task::none();
            }
            *existing = item;
        } else {
            next.instances.push(item);
        }
        match self.persist(next) {
            Ok(()) => {
                self.transfer.receipt = None;
                self.transfer.message.clear();
                self.status = tr!(packs_instance_added_check_installation_before, [name]);
                self.scan_pins();
                if self.page == Page::Transfer {
                    self.reset_filter();
                    self.go(Page::Details);
                }
                self.refresh_visuals()
            }
            Err(error) => {
                self.status = tr!(transfer_copy_saved_in_could_not, [error, root]);
                self.transfer.message = self.status.clone();
                Task::none()
            }
        }
    }

    fn transfer_result(&mut self, result: Result<Update, String>) -> Task<Msg> {
        self.transfer.busy = false;
        self.job = None;
        self.progress = None;
        self.installer.transfer.clear();
        match result {
            Err(message) => {
                self.status = if message == "operation cancelled" {
                    tr!(content_operation_cancelled).into()
                } else {
                    tr!(transfer_could_not_finish_transfer, [message])
                };
                self.transfer.message = self.status.clone();
            }
            Ok(Update::Versions(list)) => {
                self.status = tr!(transfer_loader_versions_loaded).into();
                if list.is_empty() {
                    self.transfer.message =
                        tr!(transfer_no_compatible_loader_versions_found).into();
                }
                self.transfer.releases = list;
            }
            Ok(Update::Reviewed(plan, preview)) => {
                self.transfer.preview = preview;
                self.status = tr!(transfer_review_the_copy_before_transferring).into();
                if self.transfer.name.is_empty() {
                    self.transfer.name = self.transfer_name(&plan.name);
                }
                self.transfer.review = Some(plan);
            }
            Ok(Update::Published(outcome)) => {
                self.transfer.edit();
                self.transfer.receipt = Some(outcome.clone());
                match outcome {
                    Outcome::Created(entry) => return self.register_transfer(*entry),
                    Outcome::Exported(path) => {
                        self.status = tr!(transfer_worlds_and_screenshots_saved_to, path.display());
                    }
                }
            }
        }
        Task::none()
    }

    pub fn transfer_action(&mut self, action: Action) -> Task<Msg> {
        if self.demo || self.store.is_none() {
            return Task::none();
        }
        match action {
            Action::Done(id, result) if self.transfer.busy && id == self.transfer.sequence => {
                return self.transfer_result(result);
            }
            Action::Progress(id, progress)
                if self.transfer.busy && id == self.transfer.sequence =>
            {
                if self.job.as_ref().is_some_and(|c| c.check().is_ok()) {
                    self.progress = Some(progress.done as f32 / progress.total.max(1) as f32);
                    self.status = if progress.done == progress.total {
                        tr!(transfer_checking_copy_before_saving).into()
                    } else {
                        tr!(
                            transfer_copied_of,
                            size(progress.done),
                            size(progress.total)
                        )
                    };
                }
            }
            Action::Done(..) | Action::Progress(..) => {}
            _ if self.transfer.busy || self.page != Page::Transfer => {}
            Action::Browse(folder) => {
                let id = self.transfer.next();
                let title = match folder {
                    Folder::Source => tr!(transfer_polymc_or_prism_launcher_instance),
                    Folder::Destination => tr!(transfer_destination_folder),
                };
                return Task::perform(
                    async move {
                        rfd::AsyncFileDialog::new()
                            .set_title(title)
                            .pick_folder()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    move |path| Msg::Transfer(Action::Picked(id, folder, path)),
                );
            }
            Action::Picked(id, folder, Some(path)) if id == self.transfer.sequence => {
                self.transfer.next();
                self.transfer.message.clear();
                match folder {
                    Folder::Source => {
                        self.transfer.edit();
                        self.transfer.name.clear();
                        self.transfer.source = path;
                        return self.inspect_transfer();
                    }
                    Folder::Destination => self.transfer.destination = path,
                }
            }
            Action::Picked(..) => {}
            Action::Game(value) => {
                self.transfer.edit();
                self.transfer.game = value;
                self.transfer.releases.clear();
            }
            Action::Loader(value) => {
                self.transfer.edit();
                self.transfer.loader = value;
            }
            Action::Kind(kind) => {
                self.transfer.edit();
                if self.transfer.kind != kind {
                    self.transfer.kind = kind;
                    self.transfer.releases.clear();
                    self.transfer.loader = self
                        .transfer
                        .original
                        .as_ref()
                        .and_then(|entry| entry.loader.as_ref())
                        .filter(|loader| Some(loader.kind) == kind)
                        .map(|loader| loader.version.clone())
                        .unwrap_or_default();
                }
            }
            Action::Snapshots(show) => self.transfer.snapshots = show,
            Action::FetchLoaders => {
                let Some(kind) = self.transfer.kind else {
                    return Task::none();
                };
                let game = self.transfer.game.trim().to_owned();
                if let Err(message) = check_components(&game, None) {
                    self.transfer.message = message;
                } else {
                    return self.transfer_work(
                        tr!(transfer_loading_loader_versions),
                        move |cancel, _| {
                            cancel.check()?;
                            let list = lolymc_runtime::loader::list(kind, &game)?;
                            cancel.check()?;
                            Ok(Update::Versions(list))
                        },
                    );
                }
            }
            Action::Personal(value) => {
                self.transfer.edit();
                self.transfer.personal = value;
            }
            Action::Inspect => return self.inspect_transfer(),
            Action::Edit => self.transfer.edit(),
            Action::Name(value) => {
                self.transfer.message.clear();
                self.transfer.name = value;
            }
            Action::SuggestName => {
                self.transfer.name = self.transfer_name(self.transfer.name.trim());
            }
            Action::Disable(disable) => {
                self.transfer.disable = disable;
                self.transfer.offset = 0;
            }
            Action::List(section, offset) => {
                self.transfer.section = section;
                self.transfer.offset = offset;
            }
            Action::Apply => {
                let Some(plan) = self.transfer.review.clone() else {
                    return Task::none();
                };
                if let Some(problem) = self.transfer_problem(&plan) {
                    self.transfer.message = problem.into();
                    return Task::none();
                }
                let destination = self.transfer.destination.clone();
                let name = self.transfer.name.trim().to_owned();
                let disable = self.transfer.disable;
                return self.transfer_work(
                    tr!(transfer_copying_files_to_a_new),
                    move |cancel, report| {
                        plan.apply(&destination, &name, disable, cancel, report)
                            .map(Update::Published)
                    },
                );
            }
            Action::OpenFolder => {
                if let Some(path) = self.transfer.receipt_path()
                    && let Err(error) = external::open_path(&path)
                {
                    self.transfer.message = tr!(transfer_could_not_open_folder, [error]);
                }
            }
            Action::Register => {
                if let Some(Outcome::Created(item)) = self.transfer.receipt.clone() {
                    return self.transfer_work(
                        tr!(transfer_checking_saved_instance),
                        move |cancel, _| {
                            let (items, _) = storage::discover(Path::new(&item.root))?;
                            cancel.check()?;
                            if !items.iter().any(|e| {
                                e.id == item.id
                                    && e.version == item.version
                                    && e.loader == item.loader
                            }) {
                                return Err(tr!(transfer_could_not_find_the_original).into());
                            }
                            Ok(Update::Published(Outcome::Created(item)))
                        },
                    );
                }
            }
            Action::Reset => {
                self.transfer = State {
                    sequence: self.transfer.next(),
                    ..Default::default()
                };
                return self.open_transfer(false);
            }
        }
        Task::none()
    }
}
