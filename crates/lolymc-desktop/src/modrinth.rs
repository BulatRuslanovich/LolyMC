//! Native Modrinth catalog scoped to one instance. The first page is local.
//! Search, metadata, caching and committing to the instance are separate steps.
mod view;
use crate::{App, Msg, Page};
use iced::{
    Task,
    futures::channel::{mpsc, oneshot},
};
use lolymc_core::{
    content::Kind,
    modrinth::{PAGE_SIZE, Plan, Replacement, Search, Target},
};
use lolymc_runtime::{
    Result as RuntimeResult, content,
    launch::Cancel,
    modrinth::{self, Catalog, Details, Order},
    storage::Entry,
};
use std::{path::Path, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Instance {
    config: std::path::PathBuf,
    entry: Entry,
    root: String,
}
impl Instance {
    fn current(app: &App) -> Option<Self> {
        let entry = app.current()?.clone();
        let root = entry.settings(&app.data.defaults()).root;
        Some(Self {
            entry,
            root,
            config: app.store.as_ref()?.config_dir().to_owned(),
        })
    }
}

pub struct State {
    instance: Option<Instance>,
    kind: Kind,
    curse: bool,
    query: String,
    order: Order,
    hits: Option<Search>,
    offset: usize,
    details: Option<Details>,
    replace: Option<Replacement>,
    prerelease: bool,
    expanded: bool,
    compact: bool,
    body: Vec<iced::widget::markdown::Item>,
    versions: usize,
    plan: Option<Arc<Plan>>,
    error: String,
    request: u64,
    busy: Option<(&'static str, Cancel)>,
    // Browsing another catalog can replace all metadata, never this transfer.
    transfer: Option<u64>,
    ready: Option<Arc<content::Plan>>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            instance: None,
            kind: Kind::Mod,
            curse: false,
            query: String::new(),
            order: Order::default(),
            hits: None,
            offset: 0,
            details: None,
            replace: None,
            prerelease: false,
            expanded: false,
            compact: false,
            body: vec![],
            versions: PAGE_SIZE,
            plan: None,
            error: String::new(),
            request: 0,
            busy: None,
            transfer: None,
            ready: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Action {
    Query(String),
    Provider(bool),
    Kind(Kind),
    Order(Order),
    Search(usize),
    Project(String),
    Back,
    Prerelease,
    Expand,
    Compact,
    More,
    Select(usize),
    Download,
    Resume,
    Dismiss,
    Cancel,
    Fetched(u64, Result<Box<Response>, String>),
    Cached(u64, Result<Arc<content::Plan>, String>),
}

#[derive(Clone, Debug)]
pub enum Response {
    Hits(usize, Search),
    Details(Details),
    Plan(Plan),
}

// Iced builds a nested widget tree for lists and tables. Fall back to
// literal text for unusually deep or very fragmented provider documents.
fn description(body: &str) -> Vec<iced::widget::markdown::Item> {
    use pulldown_cmark::{Event, Options, Parser};
    let mut depth = 0usize;
    for (count, event) in Parser::new_ext(
        body,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    )
    .enumerate()
    {
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > 16 || count >= 2048 {
            return vec![];
        }
    }
    iced::widget::markdown::parse(body).collect()
}

impl State {
    pub fn icons(&self) -> Vec<crate::thumbnails::Request> {
        let mut icons = vec![];
        if let Some(details) = &self.details {
            icons.extend(crate::thumbnails::Request::catalog(&details.project));
        } else if let Some(results) = &self.hits {
            icons.extend(
                results
                    .hits
                    .iter()
                    .filter_map(crate::thumbnails::Request::catalog),
            );
        }
        icons
    }
    pub fn loading(&self) -> bool {
        self.busy.is_some()
    }
    pub fn project_focus(&self) -> Option<String> {
        self.details
            .as_ref()
            .map(|d| format!("project-{}", d.project.id))
    }
    pub fn detail_level(&self) -> u8 {
        if self.plan.is_some() {
            2
        } else {
            u8::from(self.details.is_some())
        }
    }
    pub(super) fn invalidate_inventory(&mut self, root: &Path, entry: &Entry) {
        if self
            .ready
            .as_ref()
            .is_some_and(|p| p.target() == (root, entry))
        {
            self.ready = None;
        }
        if self
            .instance
            .as_ref()
            .is_some_and(|instance| Path::new(&instance.root) == root && instance.entry == *entry)
        {
            self.reset();
            self.replace = None;
            self.plan = None;
            self.details = None;
        }
    }

    fn reset(&mut self) {
        if let Some((_, cancel)) = self.busy.take() {
            cancel.request()
        }
        self.request = self.request.wrapping_add(1);
        self.error.clear();
    }

    fn fetch(
        &mut self,
        label: &'static str,
        work: impl FnOnce(Catalog, Instance, Cancel) -> RuntimeResult<Response> + Send + 'static,
    ) -> Task<Msg> {
        let Some(instance) = self.instance.clone() else {
            return Task::none();
        };
        self.reset();
        let request = self.request;
        let curse = self.curse;
        let missing_key = tr!(catalog_key);
        let cancel = Cancel::default();
        self.busy = Some((label, cancel.clone()));
        let (tx, rx) = oneshot::channel();
        std::thread::spawn(move || {
            let result = (|| {
                let api = Catalog::new(Target::from_entry(&instance.entry)?, cancel.clone())?;
                let api = if curse {
                    api.curseforge(&instance.config).map_err(|e| {
                        if e.downcast_ref::<std::io::Error>()
                            .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                        {
                            missing_key.into()
                        } else {
                            e
                        }
                    })?
                } else {
                    api
                };
                work(api, instance, cancel)
            })();
            let _ = tx.send(result.map(Box::new).map_err(|e| e.to_string()));
        });
        Task::perform(rx, move |result| {
            Msg::Modrinth(Action::Fetched(
                request,
                result.unwrap_or_else(|_| Err(tr!(modrinth_request_interrupted).into())),
            ))
        })
    }

    fn details(&mut self, id: String, replace: Option<Replacement>) -> Task<Msg> {
        self.plan = None;
        self.details = None;
        self.replace = replace;
        self.expanded = false;
        self.versions = PAGE_SIZE;
        self.fetch(
            tr!(modrinth_loading_description_and_versions),
            move |api, _, _| Ok(Response::Details(api.details(&id)?)),
        )
    }

    fn receive(&mut self, id: u64, result: Result<Box<Response>, String>) {
        if id != self.request || self.busy.is_none() {
            return;
        }
        self.busy = None;
        match result {
            Ok(value) => match *value {
                Response::Hits(offset, hits) => {
                    self.offset = offset;
                    self.hits = Some(hits);
                }
                Response::Details(mut details) => {
                    let p = &mut details.project;
                    if let Some(hit) = self
                        .hits
                        .as_ref()
                        .and_then(|results| results.hits.iter().find(|hit| hit.id == p.id))
                    {
                        p.author = p.author.take().or_else(|| hit.author.clone());
                        p.icon_url = p.icon_url.take().or_else(|| hit.icon_url.clone());
                    }
                    self.body = description(&p.body);
                    self.details = Some(details);
                }
                Response::Plan(plan) => self.plan = Some(Arc::new(plan)),
            },
            Err(e) => self.error = e,
        }
    }
}

impl App {
    pub fn open_modrinth(&mut self) -> Task<Msg> {
        if self.demo || self.store.is_none() {
            return Task::none();
        }
        let instance = Instance::current(self);
        if instance != self.modrinth.instance {
            self.modrinth.reset();
            let kind = if instance
                .as_ref()
                .is_some_and(|it| it.entry.loader.is_some())
            {
                Kind::Mod
            } else {
                Kind::ResourcePack
            };
            self.modrinth = State {
                instance,
                kind,
                request: self.modrinth.request,
                transfer: self.modrinth.transfer.take(),
                ready: self.modrinth.ready.take(),
                ..State::default()
            };
        }
        self.go(Page::Modrinth);
        Task::none()
    }

    pub fn open_project(&mut self, project: String, replace: Replacement) -> Task<Msg> {
        if self.demo || self.store.is_none() || self.current().is_none() {
            return Task::none();
        }
        let _ = self.open_modrinth();
        if replace.curse != self.modrinth.curse {
            self.modrinth.curse = replace.curse;
            self.modrinth.hits = None;
        }
        self.modrinth.details(project, Some(replace))
    }

    pub fn pending_modrinth_review(&self) -> bool {
        self.modrinth.ready.as_ref().is_some_and(|plan| {
            self.current().is_some_and(|entry| {
                let root = entry.settings(&self.data.defaults()).root;
                plan.target() == (Path::new(&root), entry)
            })
        })
    }

    fn resume_modrinth_review(&mut self) {
        if self.pending_modrinth_review() {
            if !self.content.can_review() {
                self.storage_error = tr!(modrinth_finish_the_current_review_under).into();
                return;
            }
            if let Some(plan) = self.modrinth.ready.take() {
                self.review_download(plan);
            }
        }
    }

    pub fn modrinth_action(&mut self, action: Action) -> Task<Msg> {
        if self.demo || self.store.is_none() {
            return Task::none();
        }
        let same =
            self.modrinth.instance.is_some() && self.modrinth.instance == Instance::current(self);
        // A transfer owns the global activity until its result arrives. Leaving
        // the page must never redirect files into the newly selected instance.
        if let Action::Cached(id, result) = action {
            if self.modrinth.transfer != Some(id) {
                return Task::none();
            }
            self.modrinth.transfer = None;
            let Some(cancel) = &self.job else {
                return Task::none();
            };
            let current = same && self.same_target() && id == self.modrinth.request;
            let reviewing = self.page == Page::Activity
                || (self.page == Page::Modrinth && self.modrinth.plan.is_some());
            let result = if cancel.check().is_err() {
                Err("operation cancelled".into())
            } else {
                result
            };
            let success = result.is_ok();
            let status = result.map(|plan| {
                self.modrinth.ready = Some(plan);
                if current {
                    self.modrinth.plan = None;
                }
            });
            self.finish_job(
                status,
                tr!(modrinth_files_cached_review_catalog_changes),
                tr!(modrinth_could_not_prepare_catalog_files),
            );
            if current {
                if !success {
                    self.modrinth.error = self.status.clone();
                } else if reviewing && self.content.can_review() {
                    self.resume_modrinth_review();
                }
            }
            return Task::none();
        }
        if matches!(action, Action::Resume) {
            if matches!(self.page, Page::Modrinth | Page::Activity) && self.job.is_none() {
                self.resume_modrinth_review();
            }
            return Task::none();
        }
        // A metadata request may complete while another instance is open.
        // The request id binds the response to its original catalog state.
        if let Action::Fetched(id, answer) = action {
            self.modrinth.receive(id, answer);
            return Task::none();
        }
        if !same {
            return Task::none();
        }
        let state = &mut self.modrinth;
        if self.page != Page::Modrinth {
            return Task::none();
        }
        if state.busy.is_some() && !matches!(action, Action::Cancel | Action::Dismiss) {
            return Task::none();
        }
        state.error.clear();
        match action {
            Action::Cancel => state.reset(),
            Action::Provider(curse) => {
                if curse != state.curse
                    && state.details.is_none()
                    && state.plan.is_none()
                    && state.transfer.is_none()
                {
                    state.reset();
                    state.curse = curse;
                    state.hits = None;
                    state.offset = 0;
                    state.replace = None;
                }
            }
            Action::Query(q) => {
                state.query = q;
                state.hits = None;
            }
            Action::Kind(kind) => {
                state.kind = kind;
                state.hits = None;
            }
            Action::Order(order) => {
                state.order = order;
                state.hits = None;
            }
            Action::Search(offset) => {
                let kind = state.kind;
                let query = state.query.clone();
                let order = state.order;
                state.replace = None;
                return state.fetch(tr!(modrinth_searching_catalog), move |api, _, _| {
                    Ok(Response::Hits(
                        offset,
                        api.search(&query, kind, order, offset)?,
                    ))
                });
            }
            Action::Project(id) => return state.details(id, None),
            Action::Back => {
                if state.plan.take().is_none() {
                    state.details = None;
                    if state.replace.take().is_some() {
                        return self.open_content();
                    }
                }
            }
            Action::Compact => state.compact = !state.compact,
            Action::Expand => state.expanded = !state.expanded,
            Action::More => state.versions = state.versions.saturating_add(PAGE_SIZE),
            Action::Prerelease => {
                state.prerelease = !state.prerelease;
                state.versions = PAGE_SIZE;
            }
            Action::Select(index) => {
                let Some(file) = state
                    .details
                    .as_ref()
                    .and_then(|d| d.choices.get(index))
                    .cloned()
                else {
                    return Task::none();
                };
                let previews = state.prerelease;
                if !previews && !file.stable() {
                    return Task::none();
                }
                let replace = state.replace.clone();
                return state.fetch(
                    tr!(modrinth_checking_installed_files_and_dependencies),
                    move |api, instance, cancel| {
                        let inventory =
                            content::scan(Path::new(&instance.root), &instance.entry, &cancel)?;
                        if let Some(old) = &replace
                            && !old.still_installed(&inventory)
                        {
                            return Err(tr!(modrinth_source_file_changed_refresh_the).into());
                        }
                        Ok(Response::Plan(api.resolve(
                            file,
                            replace.map(|old| old.path),
                            &inventory,
                            previews,
                        )?))
                    },
                );
            }
            Action::Dismiss => state.ready = None,
            Action::Download if self.job.is_none() && state.ready.is_none() => {
                let (Some(plan), Some(instance)) = (state.plan.clone(), state.instance.clone())
                else {
                    return Task::none();
                };
                state.reset();
                let id = state.request;
                state.transfer = Some(id);
                let limit = self.data.limit_kib;
                let cancel =
                    self.start_job(&instance.entry, tr!(modrinth_checking_catalog_cache).into());
                let (tx, rx) = mpsc::unbounded();
                let (complete, result) = oneshot::channel();
                std::thread::spawn(move || {
                    let mut reporter = crate::installer::Reporter::new(&tx);
                    let result = modrinth::prepare(
                        Path::new(&instance.root),
                        &instance.entry,
                        &plan,
                        limit,
                        &cancel,
                        |event| {
                            reporter.send(event);
                        },
                    )
                    .map(Arc::new)
                    .map_err(|e| e.to_string());
                    drop(reporter);
                    let _ = complete.send(result);
                });
                // Drain progress first. A disconnected worker must release the activity too.
                return Task::run(rx, std::convert::identity).chain(Task::perform(
                    result,
                    move |r| {
                        Msg::Modrinth(Action::Cached(
                            id,
                            r.unwrap_or_else(|_| Err(tr!(modrinth_download_interrupted).into())),
                        ))
                    },
                ));
            }
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests;
