use super::{Action, Picker, Review};
use crate::{
    App, Msg,
    installer::size,
    ui::{LILAC, MUTED, PANEL, action, bold, note},
};
use iced::{
    Alignment, Element, Fill, border, color,
    widget::{Column, checkbox, column, container, progress_bar, row, space, text, text_input},
};
use lolymc_core::packs::{Source, legacy};
use lolymc_runtime::packs::{Export, Plan};

const PAGE: usize = 16;
fn control(label: &str, cmd: Action, active: bool) -> Element<'_, Msg> {
    action(label, Msg::Packs(cmd), active).into()
}
fn pages(start: usize, total: usize) -> Element<'static, Msg> {
    let mut row = row![
        text(format!(
            "Файлы   {}–{} / {}",
            start + 1,
            (start + PAGE).min(total),
            total
        ))
        .width(Fill)
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if start > 0 {
        row = row.push(control(
            "Назад",
            Action::Offset(start.saturating_sub(PAGE)),
            false,
        ));
    }
    if start + PAGE < total {
        row = row.push(control("Далее", Action::Offset(start + PAGE), false));
    }
    row.into()
}

impl App {
    pub fn packs_view(&self) -> Element<'_, Msg> {
        let mut col = column![bold("Импорт и экспорт", 28)].spacing(16);
        if self.packs.busy {
            col = col.push(text(&self.status).color(LILAC));
            if let Some(value) = self.progress {
                col = col.push(progress_bar(0.0..=1., value));
            }
            return col.push(action("Отменить", Msg::Cancel, false)).into();
        }
        if self.job.is_some() {
            return col
                .push(note("Завершите текущую операцию перед работой с пакетами."))
                .into();
        }
        if !self.packs.message.is_empty() && self.packs.message != "Проверьте состав модпака"
        {
            col = col.push(text(&self.packs.message).size(15).color(LILAC));
        }
        match &self.packs.review {
            Some(Review::Import(plan)) => self.import_view(col, plan),
            Some(Review::Export(plan)) => self.export_view(col, plan),
            None => {
                col=col.push(bold("Добавить сборку",20))
                    .push(note("Перетащите .mrpack, ZIP CurseForge или папку с manifest.json. LolyMC проверит содержимое до установки."))
                    .push(row![
                        control("Открыть файл",Action::Browse(Picker::File),true),
                        control("Выбрать папку",Action::Browse(Picker::Folder),false)
                    ].spacing(10))
                    .push(note("Для локального импорта CurseForge ключ не нужен. Откройте страницу автора и выберите файлы по номерам из manifest.json."))
                    .push(note("Чтобы продолжить прерванный импорт, откройте тот же пакет и укажите папку с ранее выбранными файлами."));
                if let Some(entry) = self.current() {
                    col=col.push(space::vertical().height(8))
                        .push(bold("Экспорт в .mrpack",20))
                        .push(text(format!("{}   ·   Minecraft {}",entry.name,entry.version)).color(LILAC))
                        .push(note("Проверьте список модов и ресурсов. Выберите, какие локальные файлы добавить в архив."))
                        .push(control("Подготовить экспорт",Action::Export,false));
                }
                col.into()
            }
        }
    }

    fn import_view<'a>(&'a self, mut col: Column<'a, Msg>, plan: &'a Plan) -> Element<'a, Msg> {
        let doc = plan.description();
        let loader = doc
            .loader
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_else(|| "Vanilla".into());
        let release = doc
            .release
            .as_ref()
            .map(|r| format!("   ·   {r}"))
            .unwrap_or_default();
        let missing = plan.files().filter(|f| f.missing()).count();
        let online = plan
            .files()
            .filter(|f| f.selected && f.download.is_some())
            .count();
        let prefix = if plan.files().any(|f| f.selected && f.size.is_none()) {
            "Не менее"
        } else {
            "Размер файлов"
        };
        col=col.push(text(format!("{}{}   ·   Minecraft {}   ·   {loader}",doc.format.label(),release,doc.game)).color(LILAC))
            .push(text(plan.source().display().to_string()).size(14).color(MUTED))
            .push(text_input("Название новой сборки",&self.packs.name)
                .on_input(|s|Msg::Packs(Action::ChangeName(s))).padding(11))
            .push(text(format!("{prefix}   {}   ·   из сети или кэша   {online}   ·   нужно выбрать   {missing}",size(plan.bytes()))))
            .push(text(format!("Новая папка в {}",std::path::Path::new(&self.data.root).join("instances").display())).size(14).color(MUTED))
            .push(text("Код модов и скриптов может выполняться при запуске игры. Используйте пакеты из надёжных источников.").size(14).color(color!(0xffce98)));
        for msg in &doc.notes {
            col = col.push(note(msg));
        }
        let mut buttons = row![].spacing(10);
        if !legacy(&doc.game) {
            if plan.files().len() > 0 {
                col = col.push(row![
                    control("Найти в папке", Action::Browse(Picker::Files), false),
                    control("Сохранить список", Action::Checklist, false),
                ].spacing(10))
                .push(note("Поиск сверяет имена и контрольные суммы. Сохранённый список позволяет восстановить выбор файлов в этой папке при повторном импорте."));
            }
            if missing == 0 {
                buttons = buttons.push(control("Создать сборку", Action::Apply, true));
            } else if let Some(i) = plan.files().position(|f| f.missing())
                && i / PAGE != self.packs.offset / PAGE
            {
                buttons = buttons.push(control(
                    "К недостающим файлам",
                    Action::Offset(i / PAGE * PAGE),
                    true,
                ));
            }
        }
        col = col.push(buttons.push(control("Закрыть", Action::Reset, false)));
        let total = plan.files().len() + plan.overrides().len();
        let start = self.packs.offset;
        if total > 0 {
            col = col.push(pages(start, total));
        }
        for (i, file) in plan.files().enumerate().skip(start).take(PAGE) {
            let mut item = column![text(file.remote.label()).size(16)].spacing(8);
            let mode = if !file.selected {
                "Не будет установлен".to_owned()
            } else if let Some(path) = file.manual {
                format!("С диска   ·   {path}")
            } else if let Some(url) = file.download {
                format!("Загрузка   ·   {url}")
            } else {
                "Выберите файл вручную".into()
            };
            let bytes = file
                .size
                .map(|v| format!("   ·   {}", size(v)))
                .unwrap_or_default();
            item = item.push(
                text(format!("{mode}{bytes}"))
                    .color(if file.missing() {
                        color!(0xffce98)
                    } else {
                        MUTED
                    })
                    .size(14),
            );
            let mut controls = row![].spacing(8).align_y(Alignment::Center);
            if file.remote.required {
                controls = controls.push(note("Обязательный"));
            } else {
                controls = controls.push(
                    checkbox(file.selected)
                        .label("Добавить")
                        .on_toggle(move |v| Msg::Packs(Action::Toggle(i, v))),
                );
            }
            controls = controls.push(space::horizontal());
            if file.manual.is_some() {
                controls = controls.push(control("Сбросить", Action::ClearManual(i), false));
            }
            if file.remote.project_page().is_some() {
                controls = controls.push(control("У автора", Action::Author(i), false));
            }
            if file.manual.is_none() && matches!(file.remote.source, Source::CurseForge(_)) {
                controls = controls.push(control("К файлу", Action::FilePage(i), false));
            }
            controls = controls.push(control(
                "Выбрать файл",
                Action::Browse(Picker::Manual(i)),
                file.missing(),
            ));
            col = col.push(
                container(item.push(controls))
                    .width(Fill)
                    .padding(14)
                    .style(|_| iced::widget::container::Style {
                        background: Some(PANEL.into()),
                        border: border::rounded(12),
                        ..Default::default()
                    }),
            );
        }
        let offset = start.saturating_sub(plan.files().len());
        let count = (start + PAGE).saturating_sub(plan.files().len()).min(PAGE);
        for (target, bytes) in plan.overrides().skip(offset).take(count) {
            col = col.push(
                row![
                    note(target).width(Fill),
                    text(format!("Из пакета   ·   {}", size(bytes))).size(14)
                ]
                .spacing(10),
            );
        }
        col.into()
    }

    fn export_view<'a>(&'a self, mut col: Column<'a, Msg>, plan: &'a Export) -> Element<'a, Msg> {
        let choice = self.packs.choice;
        let included = plan.files().iter().filter(|item| item.included(choice));
        let local_size: u64 = included
            .clone()
            .filter(|item| item.url.is_none())
            .map(|item| item.size)
            .sum();
        col=col.push(bold(&plan.entry().name,21))
            .push(note("Версия модпака"))
            .push(text_input("Например, 1.0",&self.packs.name).on_input(|s|Msg::Packs(Action::ChangeName(s))).padding(10))
            .push(note("Для неизменённых загрузок сохраняются ссылки и контрольные суммы. Миры, скриншоты, отключённые файлы и профили не входят в пакет."))
            .push(checkbox(choice.local).label("Добавить локальные и изменённые моды, ресурспаки и шейдеры")
                .on_toggle(|v|Msg::Packs(Action::Local(v))))
            .push(checkbox(choice.settings).label("Добавить настройки модов, наборы данных и скрипты")
                .on_toggle(|v|Msg::Packs(Action::Settings(v))));
        if choice.settings || choice.local {
            col=col.push(text("Перед передачей архива проверьте настройки на наличие личных данных и разрешения авторов на распространение файлов.").size(14).color(color!(0xffce98)));
        }
        col = col
            .push(
                text(format!(
                    "Выбрано файлов   {}   ·   вложения до сжатия   {}",
                    included.count(),
                    size(local_size)
                ))
                .color(LILAC),
            )
            .push(
                row![
                    control("Сохранить .mrpack", Action::Browse(Picker::Save), true),
                    control("Отмена", Action::Reset, false)
                ]
                .spacing(10),
            );
        let total = plan.files().len();
        if total != 0 {
            col = col.push(pages(self.packs.offset, total));
        }
        for item in plan.files().iter().skip(self.packs.offset).take(PAGE) {
            let label = if !item.included(choice) {
                "Пропуск"
            } else if item.url.is_some() {
                "Ссылка"
            } else {
                "Вложение"
            };
            col = col.push(
                row![
                    note(&item.path).width(Fill),
                    text(format!("{label}   ·   {}", size(item.size))).size(14)
                ]
                .spacing(10),
            );
        }
        col.into()
    }
}
