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
    entry: Entry,
    root: String,
}
impl Instance {
    fn current(app: &App) -> Option<Self> {
        let entry = app.current()?.clone();
        let root = entry.settings(&app.data.defaults()).root;
        Some(Self { entry, root })
    }
}

pub struct State {
    instance: Option<Instance>,
    kind: Kind,
    query: String,
    order: Order,
    hits: Option<Search>,
    offset: usize,
    details: Option<Details>,
    replace: Option<Replacement>,
    prerelease: bool,
    expanded: bool,
    versions: usize,
    plan: Option<Arc<Plan>>,
    error: String,
    request: u64,
    busy: Option<(&'static str, Cancel)>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            instance: None,
            kind: Kind::Mod,
            query: String::new(),
            order: Order::default(),
            hits: None,
            offset: 0,
            details: None,
            replace: None,
            prerelease: false,
            expanded: false,
            versions: PAGE_SIZE,
            plan: None,
            error: String::new(),
            request: 0,
            busy: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Action {
    Query(String),
    Kind(Kind),
    Order(Order),
    Search(usize),
    Project(String),
    Back,
    Prerelease,
    Expand,
    More,
    Select(usize),
    Download,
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

impl State {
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
        let cancel = Cancel::default();
        self.busy = Some((label, cancel.clone()));
        let (tx, rx) = oneshot::channel();
        std::thread::spawn(move || {
            let result = (|| {
                let api = Catalog::new(Target::from_entry(&instance.entry)?, cancel.clone())?;
                work(api, instance, cancel)
            })();
            let _ = tx.send(result.map(Box::new).map_err(|e| e.to_string()));
        });
        Task::perform(rx, move |result| {
            Msg::Modrinth(Action::Fetched(
                request,
                result.unwrap_or_else(|_| Err("Запрос прерван.".into())),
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
            "Получаю описание и версии…",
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
                Response::Details(details) => self.details = Some(details),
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
        self.modrinth.details(project, Some(replace))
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
            let current = same
                && self.same_target()
                && id == self.modrinth.request
                && self.modrinth.plan.is_some();
            let (preview, status) = match result {
                Ok(plan) => (Some(plan), Ok(())),
                Err(e) => (None, Err(e)),
            };
            self.finish_job(
                status,
                "Файлы Modrinth проверены и сохранены в кэше.",
                "Не удалось подготовить файлы Modrinth",
            );
            if current
                && matches!(self.page, Page::Activity | Page::Modrinth)
                && let Some(plan) = preview
            {
                self.modrinth.plan = None;
                self.review_download(plan);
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
        if state.busy.is_some() && !matches!(action, Action::Cancel) {
            return Task::none();
        }
        state.error.clear();
        match action {
            Action::Cancel => state.reset(),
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
                return state.fetch("Ищу в Modrinth…", move |api, _, _| {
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
                    "Проверяю установленные файлы и зависимости…",
                    move |api, instance, cancel| {
                        let inventory =
                            content::scan(Path::new(&instance.root), &instance.entry, &cancel)?;
                        if let Some(old) = &replace
                            && !old.still_installed(&inventory)
                        {
                            return Err("Исходный файл изменился. Обновите список файлов.".into());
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
            Action::Download if self.job.is_none() => {
                let (Some(plan), Some(instance)) = (state.plan.clone(), state.instance.clone())
                else {
                    return Task::none();
                };
                state.reset();
                let id = state.request;
                let limit = self.data.limit_kib;
                let cancel = self.start_job(&instance.entry, "Проверяю кэш Modrinth…".into());
                let (tx, rx) = mpsc::unbounded();
                std::thread::spawn(move || {
                    let result = modrinth::prepare(
                        Path::new(&instance.root),
                        &instance.entry,
                        &plan,
                        limit,
                        &cancel,
                        |event| {
                            let _ = tx.unbounded_send(Msg::Progress(event));
                        },
                    )
                    .map(Arc::new)
                    .map_err(|e| e.to_string());
                    let _ = tx.unbounded_send(Msg::Modrinth(Action::Cached(id, result)));
                });
                return Task::run(rx, std::convert::identity);
            }
            _ => {}
        }
        Task::none()
    }
}
