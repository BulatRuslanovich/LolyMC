use crate::brand;
use iced::widget::{image, image::Handle};
use std::sync::LazyLock;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

pub fn window_icon() -> Option<iced::window::Icon> {
    iced::window::icon::from_rgba(brand::logo(128), 128, 128).ok()
}

pub fn mark(edge: u32) -> iced::widget::Image {
    static MARK: LazyLock<Handle> = LazyLock::new(|| Handle::from_rgba(144, 144, brand::logo(144)));
    image(MARK.clone()).width(edge).height(edge)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Library,
    Catalog,
    Activity,
    Import,
    Packs,
    Trash,
    Settings,
    Plus,
    Search,
    Star,
    Grid,
    List,
    Play,
    Refresh,
    Arrow,
    Down,
    Check,
    World,
    Log,
    Close,
}

#[derive(Clone, Copy)]
pub enum Tint {
    Muted,
    Accent,
    Ink,
}

impl Glyph {
    pub fn draw(self, tint: Tint, edge: u32) -> iced::widget::Image {
        use Glyph::*;
        static SYMBOLS: LazyLock<Vec<[Handle; 5]>> = LazyLock::new(|| {
            [
                Library, Catalog, Activity, Import, Packs, Trash, Settings, Plus, Search, Star,
                Grid, List, Play, Refresh, Arrow, Down, Check, World, Log, Close,
            ]
            .map(|symbol| {
                [0xb2afc5, 0xd3beff, 0x211532, 0x80e6ce, 0xffde74].map(|color| symbol.render(color))
            })
            .into()
        });
        let index = match (tint, crate::ui::palette::index()) {
            (Tint::Accent, 1) => 3,
            (Tint::Accent, 2) => 4,
            _ => tint as usize,
        };
        image(SYMBOLS[self as usize][index].clone())
            .width(edge)
            .height(edge)
    }

    fn render(self, color: u32) -> Handle {
        use Glyph::*;
        let mut builder = PathBuilder::new();
        let mut line = |points: &[(i32, i32)]| {
            builder.move_to(points[0].0 as f32, points[0].1 as f32);
            for &(x, y) in &points[1..] {
                builder.line_to(x as f32, y as f32)
            }
            if points.first() == points.last() {
                builder.close()
            }
        };
        match self {
            Library => {
                line(&[(4, 5), (4, 20)]);
                line(&[(8, 4), (8, 20)]);
                line(&[(12, 5), (16, 4), (20, 19), (16, 20), (12, 5)]);
            }
            Catalog => {
                line(&[(16, 8), (13, 14), (8, 16), (10, 10), (16, 8)]);
                builder.push_circle(12., 12., 9.);
            }
            Activity => {
                line(&[(12, 3), (12, 15)]);
                line(&[(7, 10), (12, 15), (17, 10)]);
                line(&[(3, 14), (3, 19), (4, 20), (20, 20), (21, 19), (21, 14)]);
            }
            Import => {
                line(&[
                    (10, 14),
                    (3, 14),
                    (3, 6),
                    (4, 5),
                    (9, 5),
                    (11, 7),
                    (20, 7),
                    (21, 8),
                    (21, 14),
                ]);
                line(&[(6, 18), (18, 18)]);
                line(&[(14, 14), (18, 18), (14, 22)]);
            }
            Packs => {
                line(&[
                    (3, 7),
                    (12, 2),
                    (21, 7),
                    (21, 17),
                    (12, 22),
                    (3, 17),
                    (3, 7),
                    (12, 12),
                    (21, 7),
                ]);
                line(&[(12, 12), (12, 22)]);
                line(&[(8, 5), (16, 10)]);
            }
            Trash => {
                line(&[(3, 6), (21, 6)]);
                line(&[(6, 6), (7, 20), (8, 21), (16, 21), (17, 20), (18, 6)]);
                line(&[(9, 6), (9, 3), (15, 3), (15, 6)]);
                line(&[(10, 10), (10, 17)]);
                line(&[(14, 10), (14, 17)]);
            }
            Settings => {
                line(&[(3, 7), (7, 7)]);
                line(&[(13, 7), (21, 7)]);
                line(&[(3, 17), (11, 17)]);
                line(&[(17, 17), (21, 17)]);
                builder.push_circle(10., 7., 3.);
                builder.push_circle(14., 17., 3.);
            }
            Plus => {
                line(&[(5, 12), (19, 12)]);
                line(&[(12, 5), (12, 19)]);
            }
            Search => {
                line(&[(15, 15), (21, 21)]);
                builder.push_circle(10., 10., 7.);
            }
            Star => line(&[
                (12, 2),
                (15, 8),
                (22, 9),
                (17, 14),
                (18, 21),
                (12, 18),
                (6, 21),
                (7, 14),
                (2, 9),
                (9, 8),
                (12, 2),
            ]),
            Grid => {
                for (x, y) in [(3, 3), (14, 3), (3, 14), (14, 14)] {
                    line(&[(x, y), (x + 7, y), (x + 7, y + 7), (x, y + 7), (x, y)]);
                }
            }
            List => {
                for y in [5, 12, 19] {
                    line(&[(3, y), (5, y)]);
                    line(&[(9, y), (21, y)]);
                }
            }
            Play => line(&[(6, 3), (21, 12), (6, 21), (6, 3)]),
            Refresh => {
                line(&[(4, 4), (4, 10), (10, 10)]);
                line(&[(20, 20), (20, 14), (14, 14)]);
                builder.move_to(4., 10.);
                builder.cubic_to(6., 1., 17., 1., 20., 9.);
                builder.move_to(20., 14.);
                builder.cubic_to(18., 23., 7., 23., 4., 15.);
            }
            Check => line(&[(4, 12), (10, 18), (20, 6)]),
            World => {
                line(&[(3, 12), (21, 12)]);
                builder.push_circle(12., 12., 9.);
                builder.move_to(12., 3.);
                builder.cubic_to(6., 6., 6., 18., 12., 21.);
                builder.cubic_to(18., 18., 18., 6., 12., 3.);
            }
            Log => {
                line(&[(3, 5), (21, 5), (21, 19), (3, 19), (3, 5)]);
                line(&[(7, 9), (10, 12), (7, 15)]);
                line(&[(13, 15), (17, 15)]);
            }
            Close => {
                line(&[(6, 6), (18, 18)]);
                line(&[(18, 6), (6, 18)]);
            }
            Down => line(&[(5, 9), (12, 16), (19, 9)]),
            Arrow => line(&[(9, 5), (16, 12), (9, 19)]),
        }
        let mut surface = Pixmap::new(72, 72).unwrap();
        let path = builder.finish().unwrap();
        let mut paint = Paint::default();
        paint.set_color_rgba8((color >> 16) as u8, (color >> 8) as u8, color as u8, 255);
        let transform = Transform::from_scale(3., 3.);
        if self == Play {
            surface.fill_path(&path, &paint, FillRule::Winding, transform, None);
        } else {
            let stroke = Stroke {
                width: 1.85,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            surface.stroke_path(&path, &paint, &stroke, transform, None);
        }
        Handle::from_rgba(72, 72, brand::rgba(&surface))
    }
}
