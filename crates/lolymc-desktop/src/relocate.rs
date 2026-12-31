//! Native storage and trash views. Only explicit confirmation starts a job.
mod view;
use crate::{App, Msg, Page};
use iced::{
    Task,
    futures::channel::mpsc::{self, UnboundedSender},
};
use lolymc_runtime::{
    launch::Cancel,
    relocate::{Catalog, Operation, Prepared, Preview},
    storage::Library,
    worlds::Progress,
};
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
pub struct State {
    generation: u64,
    trash: bool,
    catalog: Arc<Catalog>,
    preview: Option<Arc<Preview>>,
    page: usize,
    scan: Option<Cancel>,
    pending: Option<Operation>,
    active: Option<Operation>,
    publishing: bool,
    finalizing: bool,
    error: String,
    success: String,
    completed_id: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Action {
    Listed(u64, Result<Arc<Catalog>, String>),
    Inspected(u64, Result<Arc<Preview>, String>),
    Inspect(usize),
    Page(usize),
    Choose,
    Picked(u64, Option<PathBuf>),
    AskTrash,
    Dismiss,
    Confirm,
    Progress(Progress),
    Prepared(Result<Arc<Prepared>, String>),
    Published(Result<Arc<Library>, String>),
    Finished(Result<(), String>),
}

fn task(run: impl FnOnce(UnboundedSender<Action>) + Send + 'static) -> Task<Msg> {
    let (sender, events) = mpsc::unbounded();
    std::thread::spawn(move || run(sender));
    Task::run(events, Msg::Relocate)
}

impl State {
    pub fn committing(&self) -> bool {
        self.publishing || self.finalizing
    }
    pub fn publishing(&self) -> bool {
        self.publishing
    }
    fn reset(&mut self, trash: bool) -> (u64, Cancel) {
        if let Some(scan) = self.scan.take() {
            scan.request();
        }
        let cancel = Cancel::default();
        *self = Self {
            generation: self.generation.wrapping_add(1),
            trash,
            scan: Some(cancel.clone()),
            ..Self::default()
        };
        (self.generation, cancel)
    }
}

impl App {
    pub fn open_relocate(&mut self, trash: bool) -> Task<Msg> {
        if self.demo {
            return Task::none();
        }
        self.go(Page::Relocate);
        if self.relocate.active.is_some() {
            return Task::none();
        }
        let Some(store) = &self.store else {
            return Task::none();
        };
        let (generation, cancel) = self.relocate.reset(trash);
        if trash {
            let config = store.config_dir().to_owned();
            let default = store.initial().map(|lib| PathBuf::from(lib.root));
            task(move |send| {
                let items = default
                    .and_then(|root| Catalog::read(&config, &root, &cancel))
                    .map(Arc::new)
                    .map_err(|e| e.to_string());
                let _ = send.unbounded_send(Action::Listed(generation, items));
            })
        } else {
            let data = self.data.clone();
            let selected = self.selected();
            task(move |send| {
                let result = data
                    .instances
                    .get(selected)
                    .ok_or_else(|| "Выберите сборку в библиотеке.".to_owned())
                    .and_then(|entry| {
                        Preview::active(&data, entry, &cancel)
                            .map(Arc::new)
                            .map_err(|e| e.to_string())
                    });
                let _ = send.unbounded_send(Action::Inspected(generation, result));
            })
        }
    }

    fn relocate_start(&mut self) -> Task<Msg> {
        if self.job.is_some() || self.page != Page::Relocate {
            return Task::none();
        }
        let Some(preview) = self.relocate.preview.clone() else {
            return Task::none();
        };
        let Some(op) = self.relocate.pending.take() else {
            return Task::none();
        };
        if op != Operation::Restore && self.current() != Some(preview.entry()) {
            self.relocate.error = "Выбрана другая сборка. Сначала обновите страницу.".into();
            return Task::none();
        }
        let cancel = self.begin_task(format!("Проверяем файлы «{}»…", preview.entry().name));
        self.relocate.active = Some(op.clone());
        self.relocate.error.clear();
        task(move |send| {
            let mut throttle = crate::installer::Throttle::default();
            let result = preview
                .prepare(op, &cancel, |progress| {
                    if throttle.ready() && send.unbounded_send(Action::Progress(progress)).is_err()
                    {
                        cancel.request();
                    }
                })
                .map(Arc::new)
                .map_err(|e| e.to_string());
            let _ = send.unbounded_send(Action::Prepared(result));
        })
    }

    fn relocate_failed(&mut self, error: String) {
        self.finish_job(Err(error), "", "Не удалось изменить расположение");
        self.relocate.active = None;
        self.relocate.pending = self.relocate.trash.then_some(Operation::Restore);
        self.relocate.error.clone_from(&self.status);
    }

    pub fn relocate_action(&mut self, action: Action) -> Task<Msg> {
        if self.demo {
            return Task::none();
        }
        let state = &mut self.relocate;
        match action {
            Action::Progress(p) if state.active.is_some() => {
                if self.job.as_ref().is_some_and(|job| job.check().is_ok()) {
                    self.progress = Some(p.done as f32 / p.total.max(1) as f32);
                    self.status = format!(
                        "Копируем и проверяем файлы    {} из {}",
                        crate::installer::size(p.done),
                        crate::installer::size(p.total)
                    );
                }
            }
            Action::Prepared(result)
                if state.active.is_some() && !state.publishing && !state.finalizing =>
            {
                let ready = result.and_then(|value| {
                    Arc::try_unwrap(value).map_err(|_| "Операция уже обрабатывается.".to_owned())
                });
                match ready {
                    Err(error) => self.relocate_failed(error),
                    Ok(job) => {
                        let Some(store) = self.store.clone() else {
                            self.relocate_failed("Недоступны настройки библиотеки.".into());
                            return Task::none();
                        };
                        let mut data = self.data.clone();
                        state.publishing = true;
                        self.progress = None;
                        self.status = "Проверяем расположение файлов и сохраняем настройки…".into();
                        return task(move |send| match job.commit(&store, &mut data) {
                            Ok(completion) => {
                                let _ = send.unbounded_send(Action::Published(Ok(Arc::new(data))));
                                let _ = send.unbounded_send(Action::Finished(
                                    completion.finish().map_err(|e| e.to_string()),
                                ));
                            }
                            Err(e) => {
                                let _ = send.unbounded_send(Action::Published(Err(e.to_string())));
                            }
                        });
                    }
                }
            }
            Action::Published(result) if state.publishing => {
                state.publishing = false;
                match result {
                    Ok(data) => {
                        self.data = Arc::unwrap_or_clone(data);
                        state.finalizing = true;
                        self.status = "Завершаем перенос данных…".into();
                        self.reindex();
                        self.scan_pins();
                        self.visuals.invalidate();
                        return self.refresh_visuals();
                    }
                    Err(error) => self.relocate_failed(error),
                }
            }
            Action::Finished(result) if state.finalizing => {
                let Some(op) = state.active.take() else {
                    return Task::none();
                };
                state.finalizing = false;
                let name = state
                    .preview
                    .as_ref()
                    .map_or("", |preview| &preview.entry().name);
                if op != Operation::Trash {
                    state.completed_id = state.preview.as_ref().map(|plan| plan.entry().id.clone());
                }
                let message = match op {
                    Operation::Move(root) => format!(
                        "Сборка «{name}» перенесена в папку данных {}.",
                        root.display()
                    ),
                    Operation::Trash => format!(
                        "Сборка «{name}» в корзине. Её можно восстановить вместе с мирами и настройками."
                    ),
                    Operation::Restore => format!("Сборка «{name}» вернулась в библиотеку."),
                };
                state.success.clone_from(&message);
                state.preview = None;
                state.error = result.err().unwrap_or_default();
                if self.page != Page::Relocate && !state.error.is_empty() {
                    self.storage_error.clone_from(&state.error);
                }
                self.finish_job(Ok(()), &message, "");
            }
            _ if state.active.is_some() => {}
            Action::Listed(generation, result) if state.generation == generation => {
                state.scan = None;
                match result {
                    Ok(items) => state.catalog = items,
                    Err(error) => state.error = error,
                }
            }
            Action::Inspected(generation, result) if state.generation == generation => {
                state.scan = None;
                match result {
                    Ok(preview) => {
                        if state.trash {
                            state.pending = Some(Operation::Restore);
                        }
                        state.preview = Some(preview);
                    }
                    Err(error) => state.error = error,
                }
            }
            Action::Inspect(index) if state.trash => {
                let Some(item) = state.catalog.items.get(index).cloned() else {
                    return Task::none();
                };
                let (generation, cancel) = state.reset(true);
                return task(move |send| {
                    let result = Preview::discarded(&item, &cancel)
                        .map(Arc::new)
                        .map_err(|e| e.to_string());
                    let _ = send.unbounded_send(Action::Inspected(generation, result));
                });
            }
            Action::Choose if !state.trash && state.preview.is_some() => {
                let generation = state.generation;
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Выберите новую папку данных LolyMC")
                            .pick_folder()
                            .await
                            .map(|p| p.path().to_owned())
                    },
                    move |path| Msg::Relocate(Action::Picked(generation, path)),
                );
            }
            Action::Picked(generation, Some(path))
                if state.generation == generation && !state.trash =>
            {
                state.pending = Some(Operation::Move(path));
                state.error.clear();
            }
            Action::AskTrash if !state.trash && state.preview.is_some() => {
                state.pending = Some(Operation::Trash);
                state.error.clear();
            }
            Action::Dismiss if state.trash => return self.open_relocate(true),
            Action::Dismiss => state.pending = None,
            Action::Page(page) => state.page = page,
            Action::Confirm => return self.relocate_start(),
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests;
