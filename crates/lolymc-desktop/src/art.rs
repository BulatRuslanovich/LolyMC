use iced::{Color, widget::image::Handle};
use std::sync::LazyLock;
static SCENES: LazyLock<[Handle; 8]> =
    LazyLock::new(|| std::array::from_fn(|i| render(i % 4, i >= 4)));
pub fn scene(index: usize, banner: bool) -> Handle {
    SCENES[index % 4 + if banner { 4 } else { 0 }].clone()
}
fn rgb(c: u32) -> Color {
    Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
fn render(index: usize, banner: bool) -> Handle {
    let palette = [
        [
            0x423473, 0xf5a1ae, 0xffefb7, 0xa46ca8, 0x714e94, 0x392d62, 0x1e1a3a,
        ],
        [
            0x154067, 0x9de7d7, 0xfff2d4, 0x529eaa, 0x347989, 0x175060, 0x103044,
        ],
        [
            0x994756, 0xffc486, 0xfff7ce, 0xcd7962, 0xa45050, 0x693849, 0x332139,
        ],
        [
            0x1c346e, 0x9295f8, 0xd1f4ff, 0x6968bc, 0x444c97, 0x292c69, 0x141b43,
        ],
    ][index % 4];
    let w: i32 = if banner { 220 } else { 144 };
    let h: i32 = 52;
    let mut pixels = vec![255u8; (w * h * 4) as usize];
    let mut rect = |x: i32, y: i32, dx: i32, dy: i32, c: Color| {
        for row in y.max(0)..(y + dy).min(h) {
            for col in x.max(0)..(x + dx).min(w) {
                let offset = ((row * w + col) * 4) as usize;
                for (channel, v) in [c.r, c.g, c.b].iter().enumerate() {
                    let dst = &mut pixels[offset + channel];
                    *dst = (v * 255. * c.a + f32::from(*dst) * (1. - c.a)).round() as u8;
                }
            }
        }
    };
    let seed = index as i32 * 83;
    let noise = |i: i32| {
        let n = (i as u32 + seed as u32 + 1).wrapping_mul(0x9e3779b9);
        (((n ^ (n >> 16)).wrapping_mul(0x85ebca6b) >> 12) % 997) as i32
    };
    for y in 0..h {
        let a = rgb(palette[0]);
        let z = rgb(palette[1]);
        let t = (y as f32 / h as f32 * 1.6).min(1.);
        rect(
            0,
            y,
            w,
            1,
            Color::from_rgb(
                a.r + (z.r - a.r) * t,
                a.g + (z.g - a.g) * t,
                a.b + (z.b - a.b) * t,
            ),
        );
    }
    for i in 0..w / 3 {
        rect(
            noise(i) % w,
            noise(i + 57) % (h / 3).max(1),
            1,
            1,
            rgb(palette[2]).scale_alpha(0.55),
        );
    }
    let sun = w * 7 / 10;
    for y in -6..=6 {
        let dx = ((43 - y * y) as f32).sqrt() as i32;
        rect(sun - dx, h * 4 / 10 + y, 2 * dx + 1, 1, rgb(palette[2]));
    }
    for i in 0..w / 10 {
        let x = noise(i + 65) % w;
        let y = h / 4 + noise(i + 80) % 11;
        rect(
            x,
            y,
            noise(i + 4) % 18 + 3,
            1,
            rgb(palette[2]).scale_alpha(0.28),
        );
    }
    for layer in 0..4 {
        let color = rgb(palette[3 + layer as usize]);
        for x in 0..w {
            let u = (x + seed + layer * 40) as f32;
            let ridge = (u * 0.09).sin() * 3. + (u * 0.19).cos() * 1.7 + (u * 0.039).sin() * 4.;
            let y = h * (53 + layer * 13) / 100 + ridge as i32 + noise(x / 3) % 2;
            rect(x, y, 1, h, color);
            if layer >= 2 && noise(x + layer) % 9 == 0 {
                let height = 4 + noise(x + 8) % (layer * 3);
                rect(x, y - height, 1, height + 2, color);
                for n in 1..height - 1 {
                    let d = (n + 1) / 3;
                    rect(x - d, y - height + n, 2 * d + 1, 1, color);
                }
            }
        }
    }
    if banner {
        for x in 0..w {
            let opacity = (1. - x as f32 / (w as f32 * 0.69)).clamp(0., 1.);
            rect(x, 0, 1, h, rgb(0x151323).scale_alpha(opacity.sqrt()));
        }
    }
    Handle::from_rgba(w as u32, h as u32, pixels)
}
