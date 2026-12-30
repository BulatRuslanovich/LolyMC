//! A read-only snapshot of one instance, with a separate export review.
mod view;
use crate::{App, Msg, Page};
use iced::{Task, futures::channel::mpsc};
use lolymc_core::diagnostics::{Export, Level};
use lolymc_runtime::diagnostics::{self, Document, Snapshot, Source};
use std::{path::PathBuf, sync::Arc};

const PAGE: usize = 32;

#[derive(Default)]
pub struct State {
    target: Option<(String, String)>,
    sequence: u64,
    loading: bool,
    data: Arc<Snapshot>,
    source: Option<Source>,
    query: String,
    level: Option<Level>,
    matches: Vec<usize>,
    start: usize,
    review: Option<Arc<Export>>,
    saving: bool,
    message: String,
}

#[derive(Debug, Clone)]
pub enum Action {
    Refresh,
    Loaded(u64, Arc<Snapshot>),
    Show(Source),
    Search(String),
    Level(Option<Level>),
    Offset(usize),
    Review,
    Dismiss,
    Save,
    Picked(u64, Option<PathBuf>),
    Saved(u64, Result<PathBuf, String>),
}

fn background(job: impl FnOnce() -> Action + Send + 'static) -> Task<Msg> {
    let (send, receive) = mpsc::unbounded();
    std::thread::spawn(move || {
        let _ = send.unbounded_send(job());
    });
    Task::run(receive, Msg::Diagnostics)
}

impl State {
    fn document(&self) -> Option<&Document> {
        self.data
            .documents
            .iter()
            .find(|doc| Some(doc.source) == self.source)
    }

    fn filter(&mut self) {
        self.matches = self
            .document()
            .map(|doc| doc.journal.select(&self.query, self.level))
            .unwrap_or_default();
        self.start = if self.source == Some(Source::Crash) {
            0
        } else {
            self.matches.len().saturating_sub(PAGE)
        };
    }

    fn update(&mut self, action: Action) -> Task<Msg> {
        let seq = self.sequence;
        match action {
            Action::Loaded(id, data) if self.loading && seq == id => {
                self.loading = false;
                self.data = data;
                if self.document().is_none() {
                    self.source = self.data.documents.first().map(|doc| doc.source);
                }
                self.filter();
            }
            Action::Picked(id, path) if self.saving && seq == id => {
                if let (Some(path), Some(report)) = (path, self.review.clone()) {
                    return background(move || {
                        let outcome = diagnostics::save(&path, &report)
                            .map(|()| path)
                            .map_err(|e| e.to_string());
                        Action::Saved(id, outcome)
                    });
                }
                self.saving = false;
            }
            Action::Saved(id, result) if self.saving && seq == id => {
                self.saving = false;
                self.message = match result {
                    Ok(path) => {
                        self.review = None;
                        format!("Журнал сохранён в {}", path.display())
                    }
                    Err(e) => format!("Не удалось сохранить журнал. Выберите новый файл .txt. {e}"),
                };
            }
            _ if self.loading || self.saving => {}
            Action::Offset(start) => {
                self.start = start.min(self.matches.len().saturating_sub(PAGE));
            }
            Action::Dismiss => {
                self.review = None;
                self.message.clear();
            }
            Action::Save if self.review.is_some() => {
                self.saving = true;
                self.message.clear();
                self.sequence = seq.wrapping_add(1);
                let request = self.sequence;
                return Task::perform(
                    async move {
                        let name = chrono::Local::now()
                            .format("LolyMC-%Y%m%d-%H%M%S.txt")
                            .to_string();
                        rfd::AsyncFileDialog::new()
                            .set_title("Сохранить очищенный журнал в новый файл")
                            .add_filter("Текст", &["txt"])
                            .set_file_name(name)
                            .save_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    move |path| Msg::Diagnostics(Action::Picked(request, path)),
                );
            }
            _ if self.review.is_some() => {}
            Action::Review if !self.matches.is_empty() => {
                self.message.clear();
                self.review = self
                    .document()
                    .map(|doc| Arc::new(doc.journal.export(&self.matches)));
                self.start = 0;
            }
            Action::Show(source) => {
                self.source = Some(source);
                self.message.clear();
                self.filter();
            }
            Action::Search(query) => {
                self.query = query;
                self.filter();
            }
            Action::Level(level) => {
                self.level = level;
                self.filter();
            }
            _ => {}
        }
        Task::none()
    }
}

impl App {
    fn log_target(&self) -> Option<(String, String)> {
        let entry = self.current()?;
        Some((entry.settings(&self.data.defaults()).root, entry.id.clone()))
    }
    pub fn open_diagnostics(&mut self) -> Task<Msg> {
        if self.demo || self.store.is_none() || self.current().is_none() {
            return Task::none();
        }
        self.go(Page::Diagnostics);
        self.diagnostics = State {
            target: self.log_target(),
            sequence: self.diagnostics.sequence.wrapping_add(1),
            ..Default::default()
        };
        self.diagnostics_action(Action::Refresh)
    }
    pub fn diagnostics_action(&mut self, action: Action) -> Task<Msg> {
        if self.page != Page::Diagnostics
            || self.demo
            || self.store.is_none()
            || self.log_target() != self.diagnostics.target
        {
            return Task::none();
        }
        if !matches!(action, Action::Refresh) {
            return self.diagnostics.update(action);
        }
        if self.diagnostics.loading || self.diagnostics.saving || self.diagnostics.review.is_some()
        {
            return Task::none();
        }
        let Some(entry) = self.current().cloned() else {
            return Task::none();
        };
        let settings = entry.settings(&self.data.defaults());
        let mut console = Vec::new();
        // Another instance's launch may still be running in Activity. Include
        // preflight failures too, even if a JVM never wrote a single log line.
        if self.same_target()
            && (!self.logs.is_empty()
                || self.status.starts_with("Ошибка запуска")
                || self.status.starts_with("Не удалось "))
        {
            console.extend(self.logs.iter().cloned());
            if !self.status.is_empty() {
                console.push(self.status.clone());
            }
        }
        let state = &mut self.diagnostics;
        state.loading = true;
        state.message.clear();
        state.sequence = state.sequence.wrapping_add(1);
        let seq = state.sequence;
        background(move || {
            Action::Loaded(
                seq,
                Arc::new(Snapshot::load(settings.root.as_ref(), &entry, &console)),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lolymc_core::diagnostics::Journal;

    fn snapshot() -> Arc<Snapshot> {
        Arc::new(Snapshot {
            documents: vec![Document {
                source: Source::Console,
                journal: Journal::parse([
                    "[WARN] Message",
                    "[ERROR] OutOfMemoryError: Private",
                    "[INFO] private",
                ]),
                path: None,
                modified: None,
                truncated: false,
            }],
            ..Default::default()
        })
    }

    #[test]
    fn reviews_only_matching_events_and_never_uses_an_old_dialog() {
        let mut state = State {
            loading: true,
            sequence: 2,
            ..Default::default()
        };
        let _ = state.update(Action::Loaded(1, snapshot()));
        assert!(state.loading && state.document().is_none());
        let _ = state.update(Action::Loaded(2, snapshot()));
        let _ = state.update(Action::Search("pRiVaTe".into()));
        assert_eq!(state.matches, [1, 2]);
        let _ = state.update(Action::Level(Some(Level::Error)));
        let _ = state.update(Action::Review);
        let _ = state.update(Action::Level(None));
        assert_eq!(state.matches, [1]);
        assert_eq!(
            state.review.as_ref().unwrap().text(),
            "    2  ERROR  OutOfMemoryError\n"
        );
        let _ = state.update(Action::Save);
        let _ = state.update(Action::Picked(2, None));
        assert!(state.saving);
        let _ = state.update(Action::Picked(3, None));
        assert!(!state.saving && state.review.is_some());
        let _ = state.update(Action::Dismiss);
        assert!(state.review.is_none());
    }

    #[test]
    fn viewer_renders_empty_failed_and_review_states() {
        let mut app = App::demo();
        let _ = app.open_diagnostics();
        assert_ne!(app.page, Page::Diagnostics);
        let _ = app.diagnostics_view();
        app.diagnostics.loading = true;
        let _ = app.diagnostics.update(Action::Loaded(0, snapshot()));
        let _ = app.diagnostics_view();
        let _ = app.diagnostics.update(Action::Review);
        let _ = app.diagnostics_view();
    }
}
