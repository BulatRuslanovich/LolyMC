use iced::{Color, color};
use lolymc_runtime::storage::Appearance;
use std::cell::Cell;

#[derive(Clone, Copy)]
pub struct Colors {
    pub base: Color,
    pub rail: Color,
    pub panel: Color,
    pub surface: Color,
    pub active: Color,
    pub accent: Color,
    pub muted: Color,
    pub outline: Color,
    pub selection: Color,
}

pub const ALL: [Colors; 3] = [
    Colors {
        base: color!(0x0f0f15),
        rail: color!(0x15151d),
        panel: color!(0x20202b),
        surface: color!(0x191921),
        active: color!(0x2a233c),
        accent: color!(0xc6aaff),
        muted: color!(0xb7b6c8),
        outline: color!(0x747288),
        selection: color!(0x58427c),
    },
    Colors {
        base: color!(0x0c1719),
        rail: color!(0x112023),
        panel: color!(0x1a292c),
        surface: color!(0x122123),
        active: color!(0x143933),
        accent: color!(0x80e6ce),
        muted: color!(0xb2c9c8),
        outline: color!(0x729592),
        selection: color!(0x246256),
    },
    Colors {
        base: Color::BLACK,
        rail: Color::BLACK,
        panel: color!(0x111111),
        surface: color!(0x090909),
        active: color!(0x312a12),
        accent: color!(0xffde74),
        muted: color!(0xe0e0e0),
        outline: color!(0xbfbfbf),
        selection: color!(0x67532a),
    },
];

// Iced builds and draws controls on the window thread. Changing the draft
// also updates custom widgets without rebuilding the logo or cover cache.
thread_local! { static CURRENT: Cell<usize> = const { Cell::new(0) }; }
pub fn activate(theme: Appearance) {
    CURRENT.set(match theme {
        Appearance::Lavender => 0,
        Appearance::Mint => 1,
        Appearance::Contrast => 2,
    });
}
pub fn index() -> usize {
    CURRENT.get()
}
pub fn colors() -> Colors {
    ALL[index()]
}
