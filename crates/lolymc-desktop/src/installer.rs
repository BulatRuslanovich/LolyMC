//! Only explicit user actions may contact providers. Launch uses the pinned local installation.
use crate::{App, Msg, Page};
use iced::{
    Task,
    futures::channel::mpsc::{self, UnboundedSender},
};
use lolymc_core::loader::{Kind, Loader, Release};
use lolymc_runtime::{
    install::{self, Plan, Version},
    launch::{self, Cancel, Progress},
    storage::Entry,
};
use std::{
    collections::VecDeque,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    #[default]
    Other,
    Prepare,
    Install,
    Launch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Primary {
    Demo,
    Install,
    Review,
    Installing,
    Starting,
    Running,
    Locked,
    Play,
    Retry,
    Repair,
}

#[derive(Default)]
pub struct Throttle(Option<Instant>);
impl Throttle {
    pub fn ready(&mut self) -> bool {
        if self
            .0
            .is_some_and(|t| t.elapsed() < Duration::from_millis(100))
        {
            return false;
        }
        self.0 = Some(Instant::now());
        true
    }
}

// Batch live output on the producer thread. A terminal result always follows
// the last buffered messages, even when the process exits between ticks.
pub struct Reporter<'a> {
    sender: &'a UnboundedSender<Msg>,
    throttle: Throttle,
    logs: VecDeque<String>,
    latest: Option<Progress>,
}
impl<'a> Reporter<'a> {
    pub fn new(sender: &'a UnboundedSender<Msg>) -> Self {
        Self {
            sender,
            throttle: Throttle::default(),
            logs: VecDeque::new(),
            latest: None,
        }
    }
    pub fn send(&mut self, event: Progress) {
        match event {
            Progress::Log(line) => {
                if self.logs.len() == 500 {
                    self.logs.pop_front();
                }
                self.logs.push_back(line);
            }
            Progress::Running => {
                self.latest = None;
                let _ = self.sender.unbounded_send(Msg::Progress(Progress::Running));
                return;
            }
            _ => self.latest = Some(event),
        }
        if self.throttle.ready() {
            self.flush();
        }
    }
    fn flush(&mut self) {
        if let Some(event) = self.latest.take() {
            let _ = self.sender.unbounded_send(Msg::Progress(event));
        }
        if !self.logs.is_empty() {
            let _ = self
                .sender
                .unbounded_send(Msg::LogBatch(std::mem::take(&mut self.logs)));
        }
    }
}
impl Drop for Reporter<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination {
    pub id: String,
    pub version: String,
    pub loader: Option<Loader>,
    pub root: String,
    pub java: String,
}

#[derive(Default)]
pub struct Installer {
    pub job: Job,
    pub failed: bool,
    pub origin: Option<Page>,
    meter: Option<(Instant, u64)>,
    pub speed: String,
    pub versions: Vec<Version>,
    pub snapshots: bool,
    pub loading: bool,
    pub target: Option<Destination>,
    pub preview: Option<Arc<Plan>>,
    pub offset: usize,
    pub transfer: String,
    pub installed: Vec<lolymc_runtime::storage::Installation>,
    pub loader_choices: Option<(Kind, String, Vec<Release>)>,
    pub loader_busy: bool,
    pub prereleases: bool,
    pub complete: bool,
}

#[derive(Debug, Clone)]
pub enum Action {
    Refresh,
    Versions {
        root: String,
        result: Result<Vec<Version>, String>,
    },
    Snapshots(bool),
    LoaderList,
    Loaders(Kind, String, Result<Vec<Release>, String>),
    Prereleases(bool),
    Prepare,
    Review(Result<Arc<Plan>, String>),
    Files(usize),
    Apply,
    Applied(Result<(), String>),
    Dismiss,
}

fn thread(work: impl FnOnce(UnboundedSender<Msg>) + Send + 'static) -> Task<Msg> {
    let (sender, receiver) = mpsc::unbounded();
    std::thread::spawn(move || work(sender));
    Task::run(receiver, std::convert::identity)
}

pub fn size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        tr!(
            installer_gib,
            format_args!("{:.2}", bytes as f64 / 1073741824.)
        )
    } else if bytes >= 1024 * 1024 {
        tr!(
            installer_mib,
            format_args!("{:.1}", bytes as f64 / 1048576.)
        )
    } else if bytes >= 1024 {
        tr!(installer_kib, format_args!("{:.1}", bytes as f64 / 1024.))
    } else {
        tr!(installer_b, [bytes])
    }
}

impl App {
    pub fn primary(&self, item: &Entry) -> Primary {
        use Primary::*;
        if self.demo {
            return Demo;
        }
        let same = self.installer.target.as_ref() == Some(&self.destination(item));
        if self.job.is_some() {
            if !same {
                return Locked;
            }
            return match self.installer.job {
                Job::Launch if self.running => Running,
                Job::Launch => Starting,
                _ => Installing,
            };
        }
        if same && self.installer.preview.is_some() {
            return Review;
        }
        let ready = self.installed(item);
        if same && self.installer.failed {
            match self.installer.job {
                Job::Launch if ready => return Retry,
                Job::Install | Job::Prepare => return Repair,
                _ => {}
            }
        }
        if ready { Play } else { Install }
    }
    pub fn can_cancel(&self) -> bool {
        !self.running
            && !self.relocate.committing()
            && self.job.as_ref().is_some_and(|c| c.check().is_ok())
    }
    fn destination(&self, item: &Entry) -> Destination {
        let settings = item.settings(&self.data.defaults());
        Destination {
            id: item.id.clone(),
            version: item.version.clone(),
            loader: item.loader.clone(),
            root: settings.root,
            java: settings.java,
        }
    }
    pub fn same_target(&self) -> bool {
        self.current()
            .is_some_and(|it| Some(&self.destination(it)) == self.installer.target.as_ref())
    }
    pub fn installed(&self, it: &Entry) -> bool {
        let dest = self.destination(it);
        self.installer.installed.iter().any(|(root, id, loader)| {
            *root == dest.root && *id == dest.version && *loader == dest.loader
        })
    }
    pub fn scan_pins(&mut self) {
        if self.demo {
            return;
        }
        self.library.revision = self.library.revision.wrapping_add(1);
        self.installer.installed = self.data.installations(&[]);
    }
    pub fn get_versions(&mut self, online: bool) -> Task<Msg> {
        if self.demo || self.installer.loading || self.store.is_none() {
            return Task::none();
        }
        let root = self.data.root.clone();
        self.installer.loading = true;
        thread(move |send| {
            let result = install::versions(Path::new(&root), online).map_err(|e| e.to_string());
            let _ = send.unbounded_send(Msg::Install(Action::Versions { root, result }));
        })
    }
    pub fn begin_task(&mut self, status: String) -> Cancel {
        let cancel = Cancel::default();
        self.job = Some(cancel.clone());
        self.installer.target = None;
        self.installer.job = Job::Other;
        self.installer.failed = false;
        self.installer.speed.clear();
        self.installer.meter = None;
        self.installer.offset = 0;
        self.installer.complete = false;
        self.installer.preview = None;
        self.installer.transfer.clear();
        self.status = status;
        self.progress = None;
        self.logs.clear();
        cancel
    }
    pub fn start_job(&mut self, item: &Entry, status: String) -> Cancel {
        let cancel = self.begin_task(status);
        self.installer.target = Some(self.destination(item));
        self.go(Page::Activity);
        cancel
    }
    pub fn play(&mut self) -> Task<Msg> {
        if self.job.is_some() || self.demo || self.store.is_none() {
            return Task::none();
        }
        let Some(item) = self.current().cloned() else {
            return Task::none();
        };
        let settings = item.settings(&self.data.defaults());
        if !matches!(self.primary(&item), Primary::Play | Primary::Retry) {
            return Task::none();
        }
        let page = self.page;
        let cancel = self.start_job(&item, tr!(installer_checking_minecraft, item.version));
        self.installer.job = Job::Launch;
        self.page = page;
        thread(move |send| {
            let source = Path::new(&settings.root).join("metadata/mojang");
            let mut reporter = Reporter::new(&send);
            let result = launch::launch_from("play", &item, &settings, &source, &cancel, |event| {
                reporter.send(event);
            });
            drop(reporter);
            let _ = send.unbounded_send(Msg::Finished(result.map_err(|e| e.to_string())));
        })
    }
    pub fn finish_job(&mut self, result: Result<(), String>, success: &str, failure: &str) {
        self.progress = None;
        self.running = false;
        self.job = None;
        self.installer.transfer.clear();
        self.installer.failed = matches!(&result,Err(error) if error!="operation cancelled");
        self.status = match result {
            Ok(()) => success.into(),
            Err(e) if e == "operation cancelled" => tr!(content_operation_cancelled).into(),
            Err(e) => format!("{failure} — {e}"),
        };
    }
    pub fn install_action(&mut self, action: Action) -> Task<Msg> {
        match action {
            Action::Refresh => return self.get_versions(true),
            Action::Versions { root, result } => {
                self.installer.loading = false;
                if root != self.data.root {
                    return Task::none();
                }
                match result {
                    Ok(versions) => self.installer.versions = versions,
                    Err(e) => {
                        self.storage_error = tr!(installer_could_not_load_versions_enter, [e])
                    }
                }
            }
            Action::Snapshots(show) => self.installer.snapshots = show,
            Action::Prereleases(show) => self.installer.prereleases = show,
            Action::LoaderList => {
                let Some(kind) = self.form.kind else {
                    return Task::none();
                };
                if self.demo || self.installer.loader_busy {
                    return Task::none();
                }
                let game = self.form.version.clone();
                if !lolymc_core::loader::valid_token(&game) {
                    self.storage_error = tr!(installer_enter_a_minecraft_version_first).into();
                    return Task::none();
                }
                self.installer.loader_busy = true;
                return thread(move |send| {
                    let result =
                        lolymc_runtime::loader::list(kind, &game).map_err(|e| e.to_string());
                    let _ = send.unbounded_send(Msg::Install(Action::Loaders(kind, game, result)));
                });
            }
            Action::Loaders(kind, game, result) => {
                self.installer.loader_busy = false;
                if self.page != Page::Create
                    || self.form.kind != Some(kind)
                    || self.form.version != game
                {
                    return Task::none();
                }
                match result {
                    Ok(versions) => {
                        if self.form.loader_version.is_empty()
                            && let Some(v) = versions.iter().find(|r| r.stable)
                        {
                            self.form.loader_version = v.version.clone()
                        }
                        self.installer.loader_choices = Some((kind, game, versions))
                    }
                    Err(e) => {
                        self.storage_error = tr!(
                            installer_cannot_list_versions_for_minecraft,
                            [e, game, kind]
                        )
                    }
                }
            }
            Action::Prepare if self.job.is_none() && !self.demo && self.store.is_some() => {
                let Some(item) = self.current().cloned() else {
                    return Task::none();
                };
                let options = item.settings(&self.data.defaults());
                let page = self.page;
                let cancel = self.start_job(&item, tr!(installer_checking_installation).into());
                self.installer.job = Job::Prepare;
                self.installer.origin = Some(page);
                self.page = page;
                return thread(move |send| {
                    let mut reporter = Reporter::new(&send);
                    let result = install::prepare_for(
                        Path::new(&options.root),
                        &item.version,
                        &options.java,
                        item.loader.as_ref(),
                        &cancel,
                        |event| {
                            reporter.send(event);
                        },
                    )
                    .map(Arc::new)
                    .map_err(|e| e.to_string());
                    drop(reporter);
                    let _ = send.unbounded_send(Msg::Install(Action::Review(result)));
                });
            }
            Action::Review(result) => {
                let result = result.map(|plan| self.installer.preview = Some(plan));
                self.finish_job(
                    result,
                    tr!(installer_review_installation),
                    tr!(installer_could_not_prepare_installation),
                )
            }
            Action::Files(page) => self.installer.offset = page,
            Action::Apply if self.job.is_none() && !self.demo && self.store.is_some() => {
                if !self.same_target() {
                    self.storage_error = tr!(installer_the_instance_or_its_settings).into();
                    return Task::none();
                }
                let Some(item) = self.current().cloned() else {
                    return Task::none();
                };
                let Some(plan) = self.installer.preview.take() else {
                    return Task::none();
                };
                let limit = self.data.limit_kib;
                let cancel = self.start_job(&item, tr!(installer_installing_minecraft, plan.id()));
                self.installer.job = Job::Install;
                if let Some(page @ (Page::Library | Page::Details)) = self.installer.origin {
                    self.page = page;
                }
                return thread(move |send| {
                    let mut reporter = Reporter::new(&send);
                    let result = plan
                        .apply(limit, &cancel, |event| {
                            reporter.send(event);
                        })
                        .map_err(|e| e.to_string());
                    drop(reporter);
                    let _ = send.unbounded_send(Msg::Install(Action::Applied(result)));
                });
            }
            Action::Applied(result) => {
                self.installer.complete = result.is_ok();
                self.scan_pins();
                self.finish_job(
                    result,
                    tr!(installer_installation_complete_you_can_play),
                    tr!(installer_could_not_finish_installation),
                )
            }
            Action::Dismiss if self.job.is_none() => {
                self.installer.preview = None;
                self.status.clear();
                self.go(Page::Details);
            }
            _ => {}
        }
        Task::none()
    }
    pub fn report(&mut self, event: Progress) {
        match event {
            Progress::Assets(done, total) => {
                self.status = tr!(installer_checking_files, [done, total]);
                self.progress = Some(done as f32 / total.max(1) as f32);
            }
            Progress::Running => {
                self.running = true;
                self.progress = None;
                self.status = tr!(installer_game_running).into()
            }
            Progress::Log(line) => {
                if self.logs.len() >= 500 {
                    self.logs.pop_front();
                }
                self.logs.push_back(line);
            }
            Progress::Stage(s) => {
                self.status = s;
                self.installer.speed.clear();
                self.installer.meter = None;
                self.installer.transfer.clear();
                self.progress = None;
            }
            Progress::Download(info) => {
                if let Some((at, bytes)) = self.installer.meter {
                    let seconds = at.elapsed().as_secs_f64();
                    if seconds >= 0.3 || bytes > info.bytes {
                        self.installer.speed = tr!(
                            installer_s,
                            size((info.bytes.saturating_sub(bytes) as f64 / seconds) as u64)
                        );
                        self.installer.meter = Some((Instant::now(), info.bytes));
                    }
                } else {
                    self.installer.meter = Some((Instant::now(), info.bytes));
                }
                self.status = tr!(
                    installer_downloading_of_files_of,
                    size(info.bytes),
                    size(info.total_bytes),
                    info.files,
                    info.total_files
                );
                self.installer.transfer = info.current;
                self.progress = Some((info.bytes as f32 / info.total_bytes.max(1) as f32).min(1.));
            }
        }
        if !self.running && self.job.as_ref().is_some_and(|c| c.check().is_err()) {
            self.status = tr!(content_cancelling).into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lolymc_runtime::{downloads::Transfer, storage::Library};

    #[test]
    fn stale_review_does_not_follow_changed_selection_or_jvm() {
        let mut app = App::demo();
        app.installer.target = Some(app.destination(app.current().unwrap()));
        assert!(app.same_target());
        app.data.selected = Some(app.data.instances[1].id.clone());
        assert!(!app.same_target());
        app.data.selected = None;
        app.data.java = "/new/java".into();
        assert!(!app.same_target());
    }

    #[test]
    fn cancel_clears_the_current_file_and_progress() {
        let mut app = App::demo();
        app.job = Some(Cancel::default());
        app.report(Progress::Download(Transfer {
            files: 2,
            total_files: 10,
            bytes: 1024,
            total_bytes: 2048,
            current: "abc.jar".into(),
        }));
        assert_eq!(app.progress, Some(0.5));
        assert_eq!(app.installer.transfer, "abc.jar");
        let _ = app.update(Msg::Cancel);
        assert!(app.job.as_ref().unwrap().check().is_err());
        let _ = app.update(Msg::Install(Action::Applied(Err(
            "operation cancelled".into()
        ))));
        assert!(app.installer.transfer.is_empty());
        assert!(app.job.is_none());
        assert!(!app.installer.complete);
        assert_eq!(app.status, "Операция отменена");
    }

    #[test]
    fn no_install_or_edit_without_the_store_lock() {
        let mut app = App::empty(Library::new("unavailable".into()));
        let _ = app.update(Msg::Go(Page::Create));
        let _ = app.update(Msg::Install(Action::Refresh));
        let _ = app.update(Msg::Install(Action::Prepare));
        assert!(!app.installer.loading);
        assert!(app.job.is_none());
        assert_eq!(app.page, Page::Library);
    }
}
