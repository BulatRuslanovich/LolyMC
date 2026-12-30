//! Native pack review. Only Apply and the explicit export dialog may publish files.
mod files;
mod view;
use crate::{App, Msg, Page};
use files::Filter;
use iced::{
    Task,
    futures::channel::{mpsc, oneshot},
};
use lolymc_core::packs::distinct_name;
use lolymc_runtime::{
    Result as RuntimeResult, external,
    launch::{Cancel, Progress},
    packs::{Export, Inclusion, Plan},
    storage::Entry,
};
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
pub struct State {
    review: Option<Review>,
    name: String,
    choice: Inclusion,
    offset: usize,
    filter: Filter,
    query: String,
    expanded: Option<usize>,
    busy: bool,
    sequence: u64,
    message: String,
}

#[derive(Clone, Debug)]
pub enum Review {
    Import(Arc<Plan>),
    Export(Arc<Export>),
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Preview(Review),
    Selected(Arc<Plan>, usize),
    Installed(Box<Entry>, String),
    Saved(PathBuf),
    Checklist(PathBuf),
}

#[derive(Clone, Debug)]
pub enum Action {
    Browse(Picker),
    Picked(u64, Picker, Option<PathBuf>),
    Toggle(usize, bool),
    ClearManual(usize),
    Author(usize),
    FilePage(usize),
    ChangeName(String),
    Query(String),
    Filter(Filter),
    ClearSearch,
    Missing,
    Expand(usize),
    Checklist,
    Apply,
    Export,
    Local(bool),
    Settings(bool),
    Offset(usize),
    Reset,
    Done(u64, Result<Outcome, String>),
}

#[derive(Clone, Copy, Debug)]
pub enum Picker {
    File,
    Folder,
    Manual(usize),
    Files,
    Save,
}

fn pick(kind: Picker, sequence: u64) -> Task<Msg> {
    Task::perform(
        async move {
            let dialog = rfd::AsyncFileDialog::new();
            let file = match kind {
                Picker::File => {
                    dialog
                        .set_title("Открыть модпак")
                        .add_filter("Модпаки", &["zip", "mrpack", "json"])
                        .pick_file()
                        .await
                }
                Picker::Folder => {
                    dialog
                        .set_title("Папка с описанием модпака")
                        .pick_folder()
                        .await
                }
                Picker::Manual(_) => {
                    dialog
                        .set_title("Выберите файл с указанной страницы автора")
                        .pick_file()
                        .await
                }
                Picker::Files => {
                    dialog
                        .set_title("Папка с файлами модпака")
                        .pick_folder()
                        .await
                }
                Picker::Save => {
                    dialog
                        .set_title("Сохранить новый файл")
                        .add_filter("Modrinth", &["mrpack"])
                        .set_file_name("LolyMC.mrpack")
                        .save_file()
                        .await
                }
            };
            file.map(|f| f.path().to_path_buf())
        },
        move |path| Msg::Packs(Action::Picked(sequence, kind, path)),
    )
}

fn single_missing(plan: &Plan) -> Option<usize> {
    let mut missing = plan.files().enumerate().filter(|(_, file)| file.missing());
    let (i, _) = missing.next()?;
    missing.next().is_none().then_some(i)
}

impl App {
    pub fn open_packs(&mut self) -> Task<Msg> {
        if self.demo || self.store.is_none() {
            return Task::none();
        }
        self.go(Page::Packs);
        if !self.packs.busy
            && let Some(Review::Export(plan)) = &self.packs.review
            && self.current() != Some(plan.entry())
        {
            self.clear_pack();
        }
        Task::none()
    }
    fn clear_pack(&mut self) {
        self.packs = State {
            sequence: self.packs.sequence.wrapping_add(1),
            ..Default::default()
        };
    }

    fn pack_job(
        &mut self,
        status: &str,
        work: impl FnOnce(&Cancel, &mut dyn FnMut(Progress)) -> RuntimeResult<Outcome> + Send + 'static,
    ) -> Task<Msg> {
        if self.packs.busy || self.job.is_some() {
            return Task::none();
        }
        self.packs.busy = true;
        self.packs.sequence = self.packs.sequence.wrapping_add(1);
        self.packs.message.clear();
        let cancel = Cancel::default();
        self.job = Some(cancel.clone());
        self.status = status.to_string();
        self.progress = None;
        self.installer.target = None;
        self.installer.preview = None;
        self.installer.transfer.clear();
        self.logs.clear();
        let sequence = self.packs.sequence;
        let (tx, rx) = mpsc::unbounded();
        let (finish, outcome) = oneshot::channel();
        std::thread::spawn(move || {
            let result = work(&cancel, &mut |event| {
                let _ = tx.unbounded_send(Msg::Progress(event));
            })
            .map_err(|e| e.to_string());
            let _ = finish.send(result);
        });
        Task::run(rx, std::convert::identity).chain(Task::perform(outcome, move |result| {
            Msg::Packs(Action::Done(
                sequence,
                result.unwrap_or_else(|_| Err("Проверка модпака прервана.".into())),
            ))
        }))
    }

    pub fn drop_pack(&mut self, path: PathBuf) -> Task<Msg> {
        if self.demo || self.store.is_none() || self.page == Page::Welcome {
            return Task::none();
        }
        if self.job.is_some() {
            self.storage_error = "Дождитесь завершения текущей операции.".into();
            return Task::none();
        }
        if self.page == Page::Packs
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("jar"))
            && let Some(Review::Import(plan)) = &self.packs.review
        {
            if let Some(i) = single_missing(plan) {
                return self.packs_action(Action::Picked(
                    self.packs.sequence,
                    Picker::Manual(i),
                    Some(path),
                ));
            }
            self.storage_error = "Нажмите «Выбрать файл» рядом с нужной записью модпака.".into();
            return Task::none();
        }
        self.go(Page::Packs);
        // Keep the previous review and manual choices if the new file is invalid.
        self.pack_job(
            "Проверка содержимого модпака…",
            move |cancel, _| {
                Ok(Outcome::Preview(Review::Import(Arc::new(Plan::inspect(
                    &path, cancel,
                )?))))
            },
        )
    }

    fn end_pack_job(&mut self, result: Result<Outcome, String>) {
        if !self.packs.busy {
            return;
        }
        // A cancelled read must not replace the previous review, even if its
        // reply was already queued. Published imports and exports remain valid.
        let result = if self.job.as_ref().is_some_and(|job| job.check().is_err())
            && matches!(result, Ok(Outcome::Preview(_) | Outcome::Selected(..)))
        {
            Err("operation cancelled".into())
        } else {
            result
        };
        self.packs.busy = false;
        self.job = None;
        self.progress = None;
        self.installer.transfer.clear();
        self.status = match result {
            Err(e) if e == "operation cancelled" => "Операция отменена".into(),
            Err(e) => format!("Не удалось завершить операцию. {e}"),
            Ok(Outcome::Preview(review)) => {
                self.clear_pack();
                self.packs.name = match &review {
                    Review::Import(p) => distinct_name(
                        &p.description().name,
                        self.data.instances.iter().map(|e| e.name.as_str()),
                    ),
                    Review::Export(_) => "1.0".into(),
                };
                self.packs.review = Some(review);
                "Проверьте состав модпака".into()
            }
            Ok(Outcome::Selected(plan, count)) => {
                let missing = plan.files().filter(|f| f.missing()).count();
                self.packs.review = Some(Review::Import(plan));
                format!("Подготовлено файлов — {count}. Осталось выбрать — {missing}.")
            }
            Ok(Outcome::Checklist(path)) => {
                format!("Список недостающих файлов сохранён в {}", path.display())
            }
            Ok(Outcome::Saved(path)) => {
                self.clear_pack();
                format!("Модпак сохранён в {}", path.display())
            }
            Ok(Outcome::Installed(entry, root)) => {
                self.clear_pack();
                let mut item = *entry;
                if root != self.data.root {
                    item.root = root.clone();
                }
                let mut next = self.data.clone();
                let name = item.name.clone();
                if self.page == Page::Packs {
                    next.selected = Some(item.id.clone());
                }
                if let Some(old) = next.instances.iter_mut().find(|e| e.id == item.id) {
                    *old = item;
                } else {
                    next.instances.push(item);
                }
                match self.persist(next) {
                    Ok(()) => {
                        self.scan_pins();
                        if self.page == Page::Packs {
                            self.go(Page::Details);
                        }
                        format!("Сборка «{name}» добавлена. Проверьте установку перед запуском.")
                    }
                    Err(e) => format!(
                        "Сборка сохранена в {root}. Чтобы добавить её в библиотеку, нажмите «Найти на диске». {e}"
                    ),
                }
            }
        };
        self.packs.message = self.status.clone();
    }

    pub fn packs_action(&mut self, action: Action) -> Task<Msg> {
        if self.store.is_none() || self.demo {
            return Task::none();
        }
        if let Action::Done(sequence, result) = action {
            if sequence == self.packs.sequence {
                self.end_pack_job(result);
            }
            return Task::none();
        }
        if self.page != Page::Packs || self.job.is_some() || self.packs.busy {
            return Task::none();
        }
        match action {
            Action::Browse(kind) => {
                self.packs.sequence = self.packs.sequence.wrapping_add(1);
                return pick(kind, self.packs.sequence);
            }
            Action::Picked(seq, kind, Some(mut path)) if seq == self.packs.sequence => match kind {
                Picker::File | Picker::Folder => return self.drop_pack(path),
                Picker::Manual(i) => {
                    if let Some(Review::Import(plan)) = &self.packs.review {
                        let mut plan = plan.clone();
                        return self.pack_job(
                            "Проверка выбранного файла…",
                            move |cancel, _| {
                                Arc::make_mut(&mut plan).choose(i, &path, cancel)?;
                                Ok(Outcome::Selected(plan, 1))
                            },
                        );
                    }
                }
                Picker::Files => {
                    if let Some(Review::Import(plan)) = &self.packs.review {
                        let mut plan = plan.clone();
                        let root = PathBuf::from(&self.data.root);
                        return self.pack_job(
                            "Поиск и проверка файлов модпака…",
                            move |cancel, _| {
                                let found =
                                    Arc::make_mut(&mut plan).find_files(&root, &path, cancel)?;
                                Ok(Outcome::Selected(plan, found))
                            },
                        );
                    }
                }
                Picker::Save => {
                    if let Some(Review::Export(export)) = &self.packs.review {
                        if self.current() != Some(export.entry()) {
                            self.storage_error =
                                "Выбранная сборка изменилась. Подготовьте экспорт заново.".into();
                            return Task::none();
                        }
                        if path.extension().is_none() {
                            path.set_extension("mrpack");
                        }
                        let export = export.clone();
                        let release = self.packs.name.clone();
                        let choice = self.packs.choice;
                        return self.pack_job(
                            "Экспорт модпака…",
                            move |cancel, report| {
                                export.save(&path, &release, choice, cancel, report)?;
                                Ok(Outcome::Saved(path))
                            },
                        );
                    }
                }
            },
            Action::Toggle(i, value) => {
                if let Some(Review::Import(plan)) = &mut self.packs.review
                    && let Err(error) = Arc::make_mut(plan).select(i, value)
                {
                    self.storage_error = error.to_string();
                }
            }
            Action::ClearManual(i) => {
                if let Some(Review::Import(plan)) = &mut self.packs.review {
                    Arc::make_mut(plan).clear_manual(i);
                }
            }
            Action::Author(i) | Action::FilePage(i) => {
                if let Some(Review::Import(plan)) = &self.packs.review
                    && let Some(url) = plan.files().nth(i).and_then(|f| {
                        if matches!(action, Action::FilePage(_)) {
                            f.remote.author_page()
                        } else {
                            f.remote.project_page()
                        }
                    })
                    && let Err(error) = external::open_url(&url)
                {
                    self.storage_error = error.to_string();
                }
            }
            Action::Query(query) => {
                self.packs.query = query;
                self.packs.offset = 0;
            }
            Action::Filter(filter) => {
                self.packs.filter = filter;
                self.packs.offset = 0;
            }
            Action::Missing => {
                self.packs.query.clear();
                self.packs.filter = Filter::Missing;
                self.packs.offset = 0;
            }
            Action::ClearSearch => {
                self.packs.query.clear();
                self.packs.filter = Filter::All;
                self.packs.offset = 0;
            }
            Action::Expand(index) => {
                self.packs.expanded = (self.packs.expanded != Some(index)).then_some(index);
            }
            Action::ChangeName(name) => self.packs.name = name,
            Action::Checklist => {
                if let Some(Review::Import(plan)) = &self.packs.review {
                    let plan = plan.clone();
                    let root = PathBuf::from(&self.data.root);
                    return self.pack_job(
                        "Сохранение списка…",
                        move |cancel, _| {
                            cancel.check()?;
                            Ok(Outcome::Checklist(plan.save_missing(&root)?))
                        },
                    );
                }
            }
            Action::Apply => {
                if let Some(Review::Import(plan)) = &self.packs.review {
                    let name = self.packs.name.trim().to_owned();
                    let suggested =
                        distinct_name(&name, self.data.instances.iter().map(|e| e.name.as_str()));
                    if suggested != name {
                        self.storage_error =
                            format!("Укажите свободное название сборки, например «{suggested}».");
                        return Task::none();
                    }
                    let (plan, root, limit) =
                        (plan.clone(), self.data.root.clone(), self.data.limit_kib);
                    return self.pack_job(
                        "Импорт модпака…",
                        move |cancel, report| {
                            let item = plan.apply(root.as_ref(), &name, limit, cancel, report)?;
                            Ok(Outcome::Installed(Box::new(item), root))
                        },
                    );
                }
            }
            Action::Export => {
                if let Some(item) = self.current().cloned() {
                    let root = item.settings(&self.data.defaults()).root;
                    self.clear_pack();
                    return self.pack_job(
                        "Проверка файлов для экспорта…",
                        move |cancel, _| {
                            let export = Export::inspect(root.as_ref(), &item, cancel)?;
                            Ok(Outcome::Preview(Review::Export(Arc::new(export))))
                        },
                    );
                }
            }
            Action::Local(include) => self.packs.choice.local = include,
            Action::Settings(include) => self.packs.choice.settings = include,
            Action::Offset(offset) => self.packs.offset = offset,
            Action::Reset => self.clear_pack(),
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_operation_keeps_choices_and_never_ends_another_job() {
        let mut app = App::demo();
        let _ = app.open_packs();
        assert_ne!(app.page, Page::Packs);
        let _ = app.packs_view();
        app.packs.busy = true;
        app.job = Some(Cancel::default());
        app.packs.name = "Личный пакет".into();
        app.packs.choice.settings = true;
        app.progress = Some(0.7);
        let _ = app.packs_view();
        app.end_pack_job(Err("operation cancelled".into()));
        assert!(app.job.is_none() && app.progress.is_none() && !app.packs.busy);
        assert!(app.packs.choice.settings);
        assert_eq!(app.packs.name, "Личный пакет");
        let _ = app.packs_view();
        app.job = Some(Cancel::default());
        app.end_pack_job(Err("stale".into()));
        assert!(app.job.is_some());
        assert_eq!(app.status, "Операция отменена");
    }

    #[test]
    fn finishing_in_background_does_not_redirect_or_relocate_imported_instance() {
        let mut app = App::demo();
        app.data.root = "new-root".into();
        app.data.selected = Some(app.data.instances[1].id.clone());
        let current = app.current().unwrap().clone();
        app.packs.busy = true;
        let item = Entry::new("new".into(), "Импорт".into(), "1.21.1".into());
        app.end_pack_job(Ok(Outcome::Installed(
            Box::new(item),
            "original-root".into(),
        )));
        assert_eq!(app.current(), Some(&current));
        assert_eq!(app.page, Page::Library);
        assert_eq!(app.data.instances.last().unwrap().root, "original-root");

        app.page = Page::Packs;
        app.packs.busy = true;
        let item = Entry::new("chosen".into(), "Импорт 2".into(), "1.21.1".into());
        app.end_pack_job(Ok(Outcome::Installed(Box::new(item), "new-root".into())));
        assert_eq!(app.current().unwrap().id, "chosen");
        assert_eq!(app.current().unwrap().root, "");
        assert_eq!(app.page, Page::Details);
    }
}
