//! A single preview covers local writes, catalog updates and the offline undo.
use super::{Action, Msg, button, size};
use crate::{
    Page,
    ui::{LILAC, MUTED, PANEL, action, bold, note},
};
use iced::{
    Element, Fill, border, color,
    widget::{checkbox, column, container, row, text},
};
use lolymc_runtime::content::{Change, Origin, Plan, Severity};
use std::{collections::BTreeMap, sync::Arc};

const PAGE: usize = 12;

#[derive(Clone, Debug)]
pub enum Control {
    Files(usize),
    Issues(usize),
    Hashes(bool),
    Acknowledge(bool),
}

pub(super) struct Review {
    pub plan: Arc<Plan>,
    edits: Vec<Edit>,
    files: usize,
    issues: usize,
    hashes: bool,
    acknowledged: bool,
    errors: usize,
    modified: usize,
}

pub(super) fn provider(source: &Origin) -> String {
    match source {
        Origin::Modrinth {
            project, version, ..
        } => format!("Modrinth   ·   {project} / {version}"),
        Origin::CurseForge { project, file } => format!("CurseForge   ·   {project} / {file}"),
        _ => source.label().to_owned(),
    }
}

fn message(control: Control) -> Msg {
    Msg::Content(Action::Preview(control))
}

fn pages(offset: usize, total: usize, control: fn(usize) -> Control) -> Element<'static, Msg> {
    let mut bar = row![
        text(format!(
            "{}–{} из {total}",
            offset + 1,
            (offset + PAGE).min(total)
        ))
        .size(14)
        .color(MUTED)
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    if offset > 0 {
        bar = bar.push(button(
            "Назад",
            Action::Preview(control(offset.saturating_sub(PAGE))),
            false,
        ));
    }
    if offset + PAGE < total {
        bar = bar.push(button(
            "Далее",
            Action::Preview(control(offset + PAGE)),
            false,
        ));
    }
    bar.into()
}

/// Keep both sides of one edit on the same page, including renamed updates.
struct Edit {
    before: Option<Change>,
    after: Option<Change>,
}

impl Edit {
    fn collect(plan: &Plan) -> Vec<Self> {
        let mut originals: BTreeMap<_, _> = plan
            .originals()
            .map(|file| (file.path.clone(), file))
            .collect();
        let mut edits = Vec::new();
        for file in plan.additions() {
            let before = file
                .replaces
                .as_ref()
                .and_then(|path| originals.remove(path));
            edits.push(Self {
                before,
                after: Some(file),
            });
        }
        edits.extend(originals.into_values().map(|file| Self {
            before: Some(file),
            after: None,
        }));
        edits
    }

    fn modified(&self) -> bool {
        self.before
            .iter()
            .chain(&self.after)
            .any(|file| file.modified)
    }

    fn label(&self) -> &'static str {
        match (&self.before, &self.after) {
            (Some(old), Some(new)) if old.sha256 == new.sha256 => {
                if new.path.strip_suffix(".disabled") == Some(&old.path) {
                    "Отключить"
                } else if old.path.strip_suffix(".disabled") == Some(&new.path) {
                    "Включить"
                } else {
                    "Заменить"
                }
            }
            (Some(_), Some(_)) => "Заменить",
            (Some(_), None) => "Убрать",
            _ => "Добавить",
        }
    }

    fn view(&self, hashes: bool) -> Element<'_, Msg> {
        let mut card = column![bold(self.label(), 17)].spacing(7);
        if let Some(old) = &self.before {
            card = card.push(file(old, true, hashes));
        }
        if let Some(new) = &self.after {
            card = card.push(file(new, false, hashes));
        }
        if self.modified() {
            card = card.push(
                text("Файл изменён вручную")
                    .size(14)
                    .color(color!(0xff9999)),
            );
        }
        container(card)
            .width(Fill)
            .padding(14)
            .style(|_| container::background(PANEL).border(border::rounded(12)))
            .into()
    }
}

fn file(change: &Change, old: bool, hashes: bool) -> Element<'_, Msg> {
    let label = if old { "Было" } else { "Станет" };
    let mut card = column![
        text(format!("{label}   ·   {}", change.path)).color(if old {
            color!(0xffce98)
        } else {
            LILAC
        }),
        text(format!(
            "{}   ·   {}   ·   {}",
            provider(&change.origin),
            change.version.as_deref().unwrap_or("Без версии"),
            size(change.size)
        ))
        .size(14)
        .color(MUTED),
    ]
    .spacing(3);
    if hashes {
        card = card.push(
            text(format!("SHA-256   {}", change.sha256))
                .size(13)
                .color(MUTED),
        );
    }
    card.into()
}

impl Review {
    pub fn new(plan: Arc<Plan>) -> Self {
        let edits = Edit::collect(&plan);
        Self {
            files: 0,
            issues: 0,
            hashes: false,
            acknowledged: false,
            errors: plan
                .issues
                .iter()
                .filter(|i| i.severity == Severity::Error)
                .count(),
            modified: edits.iter().filter(|edit| edit.modified()).count(),
            edits,
            plan,
        }
    }

    fn risk(&self) -> bool {
        self.errors != 0 || self.modified != 0
    }

    pub fn confirmed(&self) -> bool {
        !self.risk() || self.acknowledged
    }

    pub fn adjust(&mut self, control: Control) {
        match control {
            Control::Files(at) if at < self.edits.len() => self.files = at,
            Control::Issues(at) if at < self.plan.issues.len() => self.issues = at,
            Control::Hashes(show) => self.hashes = show,
            Control::Acknowledge(yes) => self.acknowledged = yes,
            _ => {}
        }
    }

    pub fn view(&self, busy: bool) -> Element<'_, Msg> {
        let plan = &self.plan;
        let total = self.edits.len();
        let bytes: u64 = self
            .edits
            .iter()
            .filter_map(|edit| edit.after.as_ref())
            .map(|file| file.size)
            .sum();
        let mut page = column![
            bold("Проверьте изменения", 21),
            text(format!("Изменений — {total}    ·    Для записи — {}", size(bytes))),
            note("При запуске игры моды выполняют сторонний код. Устанавливайте файлы только из доверенных источников."),
            checkbox(self.hashes).label("Показать контрольные суммы SHA-256")
                .on_toggle(|v| message(Control::Hashes(v))),
        ].spacing(12);

        if total > PAGE {
            page = page.push(pages(self.files, total, Control::Files));
        }
        for edit in self.edits.iter().skip(self.files).take(PAGE) {
            page = page.push(edit.view(self.hashes));
        }

        if !plan.issues.is_empty() {
            page = page.push(bold("Проверка совместимости", 18));
            if plan.issues.len() > PAGE {
                page = page.push(pages(self.issues, plan.issues.len(), Control::Issues));
            }
            for issue in plan.issues.iter().skip(self.issues).take(PAGE) {
                let color = match issue.severity {
                    Severity::Error => color!(0xff9999),
                    Severity::Warning => color!(0xffcc88),
                    Severity::Info => MUTED,
                };
                page = page.push(
                    column![
                        note(&issue.path),
                        text(&issue.message).size(14).color(color)
                    ]
                    .spacing(3),
                );
            }
        }
        if self.errors > 0 {
            page = page.push(
                text(format!(
                    "Ошибок совместимости — {}. Игра может не запуститься.",
                    self.errors
                ))
                .color(color!(0xff9999)),
            );
        }
        if self.modified > 0 {
            page = page.push(text(format!(
                "Изменённых вручную файлов — {}. Для восстановления сохранится только последняя операция.", self.modified
            )).color(color!(0xffce98)));
        }
        if self.risk() {
            page = page.push(
                checkbox(self.acknowledged)
                    .label("Применить изменения с учётом предупреждений")
                    .on_toggle(|v| message(Control::Acknowledge(v))),
            );
        }
        let mut actions = row![].spacing(10);
        if busy {
            page = page.push(note(
                "Завершите текущую операцию перед применением изменений.",
            ));
            actions = actions.push(action("Активность", Msg::Go(Page::Activity), false));
        } else if self.confirmed() {
            actions = actions.push(button("Применить", Action::Confirm, true));
        }
        page.push(actions.push(button("Отмена", Action::Cancel, false)))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::tests::with_preview;
    use lolymc_runtime::{
        content::{self, Operation},
        launch::Cancel,
    };

    #[test]
    fn toggles_render_as_one_change_with_both_paths_and_hashes() {
        with_preview(|_, plan| {
            let (root, entry) = plan.target();
            let toggle = content::prepare(
                root,
                entry,
                Operation::Toggle("mods/sample.jar".into()),
                &Cancel::default(),
            )
            .unwrap();
            let mut review = Review::new(Arc::new(toggle));
            assert_eq!(review.edits.len(), 1);
            let edit = &review.edits[0];
            assert_eq!(edit.label(), "Отключить");
            assert_eq!(edit.before.as_ref().unwrap().path, "mods/sample.jar");
            assert_eq!(
                edit.after.as_ref().unwrap().path,
                "mods/sample.jar.disabled"
            );
            review.adjust(Control::Files(1));
            assert_eq!(review.files, 0);
            review.adjust(Control::Hashes(true));
            let _ = review.view(false);
        });
    }
}
