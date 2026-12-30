//! A single preview covers local writes, catalog updates and the offline undo.
use super::{Action, Msg, button, size};
use crate::ui::{LILAC, MUTED, bold, note};
use iced::{
    Element, color,
    widget::{checkbox, column, row, text},
};
use lolymc_runtime::content::{Change, Origin, Plan, Severity};
use std::sync::Arc;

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

fn file(change: Change, old: bool, hashes: bool) -> Element<'static, Msg> {
    let verb = if old {
        "Убрать"
    } else if change.replaces.is_some() {
        "Заменить"
    } else {
        "Добавить"
    };
    let mut card = column![
        text(format!("{verb}   ·   {}", change.path)).color(if old {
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
    if change.modified {
        card = card.push(
            text("Файл изменён вручную")
                .size(14)
                .color(color!(0xff9999)),
        );
    }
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
            modified: plan.originals().filter(|i| i.modified).count(),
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
            Control::Files(at)
                if at < self.plan.originals().len() + self.plan.additions().len() =>
            {
                self.files = at
            }
            Control::Issues(at) if at < self.plan.issues.len() => self.issues = at,
            Control::Hashes(show) => self.hashes = show,
            Control::Acknowledge(yes) => self.acknowledged = yes,
            _ => {}
        }
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let plan = &self.plan;
        let removed = plan.originals().len();
        let added = plan.additions().len();
        let mut page = column![
            bold("Проверьте изменения", 21),
            text(format!("Убрать файлов — {removed}    ·    Записать — {added}")),
            note("При запуске игры моды выполняют сторонний код. Устанавливайте файлы только из доверенных источников."),
            checkbox(self.hashes).label("Показать контрольные суммы SHA-256")
                .on_toggle(|v| message(Control::Hashes(v))),
        ].spacing(12);

        if removed + added > PAGE {
            page = page.push(pages(self.files, removed + added, Control::Files));
        }
        let changes = plan
            .originals()
            .map(|f| (f, true))
            .chain(plan.additions().map(|f| (f, false)));
        for (change, old) in changes.skip(self.files).take(PAGE) {
            page = page.push(file(change, old, self.hashes));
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
                page = page.push(text(&issue.message).size(14).color(color));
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
        if self.confirmed() {
            actions = actions.push(button("Применить", Action::Confirm, true));
        }
        page.push(actions.push(button("Отмена", Action::Cancel, false)))
            .into()
    }
}
