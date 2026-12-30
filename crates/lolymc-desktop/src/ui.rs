use crate::{App, Msg, Page, art};
use iced::{
    Alignment, Color, Element, Fill, Font, Theme, border, color, font,
    widget::{button, column, container, image, row, scrollable, space, stack, text, text_input},
};
const INK: Color = color!(0xf5f3fc);
const MUTED: Color = color!(0xb2afc5);
const LILAC: Color = color!(0xc2a5ff);
const PANEL: Color = color!(0x22212e);
const BASE: Color = color!(0x111117);

fn bold<'a>(s: &'a str, n: u32) -> iced::widget::Text<'a> {
    text(s)
        .size(n)
        .font(Font {
            weight: font::Weight::Bold,
            ..Font::DEFAULT
        })
        .color(INK)
}
fn note(s: &str) -> iced::widget::Text<'_> {
    text(s).size(14).color(MUTED)
}
fn action(label: &str, msg: Msg, active: bool) -> button::Button<'_, Msg> {
    button(text(label).size(15))
        .padding([11, 16])
        .on_press(msg)
        .style(move |_, status| {
            let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let bg = match (active, hover) {
                (true, true) => color!(0xdac6ff),
                (true, false) => LILAC,
                (false, true) => color!(0x39364a),
                _ => PANEL,
            };
            button::Style {
                background: Some(bg.into()),
                text_color: if active { BASE } else { INK },
                border: border::rounded(9),
                ..Default::default()
            }
        })
}
fn scene<'a>(i: usize, h: u32) -> Element<'a, Msg> {
    image(art::scene(i, h > 120))
        .filter_method(image::FilterMethod::Nearest)
        .content_fit(iced::ContentFit::Fill)
        .width(Fill)
        .height(h)
        .into()
}
impl App {
    pub fn shell(&self) -> Element<'_, Msg> {
        let mut side = column![
            row![text("◆").color(LILAC).size(24), bold("LolyMC", 23)].spacing(10),
            space::vertical().height(22),
            note("МЕНЮ")
        ]
        .spacing(9);
        for (label, page) in [
            ("Библиотека", Page::Library),
            ("Активность", Page::Activity),
            ("Настройки", Page::Settings),
        ] {
            side = side.push(action(label, Msg::Go(page), self.page == page).width(Fill))
        }
        let sidebar = container(
            side.push(space::vertical())
                .push(note("Локальный профиль"))
                .push(bold(&self.nick, 17))
                .push(note("Прототип   /   0.0.2")),
        )
        .padding([30, 18])
        .width(200)
        .height(Fill)
        .style(|_| container::background(color!(0x191922)));
        let content = match self.page {
            Page::Library => self.library(),
            Page::Create => self.create(),
            Page::Details => self.details(),
            Page::Settings => column![
                bold("Настройки запуска", 29),
                note("Настройки сохраняются при выходе из раздела. В режиме демо сохранение отключено."),
                text("Абсолютный путь к подготовленной установке"),
                text_input("Папка с assets, libraries и versions", &self.root)
                    .on_input(Msg::Root)
                    .padding(12),
                text("Java x64"),
                text_input("java или путь к исполняемому файлу", &self.java)
                    .on_input(Msg::Java)
                    .padding(12),
                text("Игровой ник"),
                text_input("Steve", &self.nick)
                    .on_input(Msg::Nick)
                    .padding(12),
                action("К библиотеке", Msg::Go(Page::Library), true)
            ]
            .spacing(18)
            .max_width(620)
            .into(),
            Page::Activity => column![
                bold("Активность", 29),
                self.progress
                    .map(|v| iced::widget::progress_bar(0.0..=1., v)),
                text(if self.status.is_empty() {
                    "Запусков пока нет"
                } else {
                    &self.status
                }),
                action("К библиотеке", Msg::Go(Page::Library), false)
            ]
            .spacing(20)
            .into(),
        };
        container(row![
            sidebar,
            scrollable(
                container(
                    column![
                        (!self.storage_error.is_empty())
                            .then(|| text(&self.storage_error).color(color!(0xffb388))),
                        content
                    ]
                    .spacing(12)
                )
                .padding(30)
                .width(Fill)
            )
            .height(Fill)
            .width(Fill)
        ])
        .height(Fill)
        .width(Fill)
        .style(|_| container::background(BASE))
        .into()
    }
    fn create(&self) -> Element<'_, Msg> {
        let mut form = column![
            bold("Добавить Vanilla", 29),
            note("Подключите уже установленную версию."),
            text("Название"),
            text_input("Например, Мой мир", &self.name)
                .on_input(Msg::Name)
                .padding(12),
            text("Версия из манифеста Mojang"),
            text_input("Например, 26.3", &self.version)
                .on_input(Msg::Version)
                .padding(12),
            note("Одна локальная запись на версию. Название до 28 символов.")
        ]
        .spacing(16)
        .max_width(620);
        if self.can_create() {
            form = form.push(action("Добавить в библиотеку", Msg::Create, true));
        }
        form.push(action("Отмена", Msg::Go(Page::Library), false))
            .into()
    }
    fn library(&self) -> Element<'_, Msg> {
        if self.items.is_empty() {
            return column![
 bold("Библиотека",28),
 scene(0,208),
 bold("Добавьте первую сборку",24),
 note("Подключите установленную Minecraft Java Edition. Моды и загрузки появятся позже."),
 row![action("Добавить Vanilla",Msg::Go(Page::Create),true),action("Настройки запуска",Msg::Go(Page::Settings),false)].spacing(10)
 ].spacing(20).into();
        }
        let item = &self.items[self.selected];
        let cta = if item.demo {
            action("Открыть сборку", Msg::Select(self.selected), true)
        } else if self.busy {
            action("Активность", Msg::Go(Page::Activity), true)
        } else {
            action("Играть", Msg::Play, true)
        };
        let hero = stack![
            scene(self.selected, 208),
            container(
                column![
                    text(if item.demo {
                        "ДЕМО-СБОРКА"
                    } else {
                        "VANILLA"
                    })
                    .size(13)
                    .color(LILAC),
                    bold(&item.name, 31),
                    text(format!(
                        "Minecraft  {}    /    {} модов",
                        item.version,
                        item.mods.len()
                    ))
                    .size(15),
                    space::vertical().height(4),
                    cta
                ]
                .spacing(9)
            )
            .padding(24)
        ]
        .width(Fill);
        let mut page = column![
            row![
                bold("Библиотека", 28),
                space::horizontal(),
                action("+   Добавить сборку", Msg::Go(Page::Create), true)
            ]
            .align_y(Alignment::Center),
            hero,
            row![
                text_input("Поиск по названию или версии", &self.query)
                    .on_input(Msg::Search)
                    .padding(11)
                    .width(Fill),
                action("Сетка", Msg::Layout(false), !self.compact),
                action("Список", Msg::Layout(true), self.compact)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ]
        .spacing(20);
        let search = self.query.to_lowercase();
        let found: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.name.to_lowercase().contains(&search) || i.version.contains(&search))
            .collect();
        if found.is_empty() {
            page = page.push(note(
                "Таких сборок нет. Попробуйте другую версию или название.",
            ))
        }
        for group in found.chunks(if self.compact { 1 } else { 4 }) {
            let mut line = row![].spacing(16);
            for &(idx, it) in group {
                let meta = text(format!(
                    "{}    /    {}",
                    it.version,
                    if it.demo { "Демо" } else { "Vanilla" }
                ))
                .size(14)
                .color(MUTED);
                let face: Element<'_, Msg> = if self.compact {
                    row![
                        container(scene(idx, 48)).width(92),
                        bold(&it.name, 17),
                        space::horizontal(),
                        meta
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center)
                    .padding(10)
                    .into()
                } else {
                    column![
                        scene(idx, 104),
                        container(column![bold(&it.name, 18), meta].spacing(6)).padding(14)
                    ]
                    .into()
                };
                line = line.push(
                    button(face)
                        .width(Fill)
                        .on_press(Msg::Select(idx))
                        .padding(0)
                        .style(move |_: &Theme, status| {
                            let bg = if status == button::Status::Hovered {
                                color!(0x343244)
                            } else {
                                PANEL
                            };
                            button::Style {
                                background: Some(bg.into()),
                                border: border::rounded(8),
                                ..Default::default()
                            }
                        }),
                );
            }
            if !self.compact {
                for _ in group.len()..4 {
                    line = line.push(space::horizontal())
                }
            }
            page = page.push(line)
        }
        page.into()
    }
    fn details(&self) -> Element<'_, Msg> {
        let it = &self.items[self.selected];
        let mut col = column![
            action("Назад", Msg::Go(Page::Library), false),
            scene(self.selected, 168),
            bold(&it.name, 30),
            text(format!("Minecraft  {}", it.version))
        ]
        .spacing(16);
        if it.demo {
            col = col
                .push(note(
                    "Демонстрационные данные. Для игры добавьте локальную Vanilla.",
                ))
                .push(
                    text_input("Найти мод", &self.query)
                        .on_input(Msg::Search)
                        .padding(12),
                );
            let mut count = 0;
            for name in &it.mods {
                if name.to_lowercase().contains(&self.query.to_lowercase()) {
                    col = col.push(text(*name));
                    count += 1
                }
            }
            if count == 0 {
                col = col.push(note("Моды не найдены"))
            }
        } else if self.busy {
            col = col.push(action("Активность", Msg::Go(Page::Activity), true))
        } else {
            col = col.push(action("Играть", Msg::Play, true))
        }
        col.into()
    }
}
