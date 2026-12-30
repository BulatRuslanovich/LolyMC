//! Original low-resolution landscapes. The same scene is composed for both
//! aspect ratios rather than stretching a thumbnail across the whole window.
use iced::widget::image::Handle;
use std::sync::OnceLock;

const H: i32 = 112;
const LAKE: i32 = 78;
static SCENES: [OnceLock<Handle>; 8] = [const { OnceLock::new() }; 8];

pub fn scene(index: usize, banner: bool) -> Handle {
    let n = index % 4;
    SCENES[n + if banner { 4 } else { 0 }]
        .get_or_init(|| render(n, banner))
        .clone()
}

type Color = u32;

fn mix(a: Color, b: Color, amount: i32) -> Color {
    let t = amount.clamp(0, 256) as u32;
    let channel = |mask: u32| ((a & mask) * (256 - t) + (b & mask) * t) >> 8 & mask;
    channel(0xff00ff) | channel(0x00ff00)
}

fn noise(seed: i32) -> i32 {
    let n = (seed as u32).wrapping_mul(0x9e3779b9);
    (((n ^ (n >> 16)).wrapping_mul(0x85ebca6b) >> 11) % 16127) as i32
}

struct Canvas {
    w: i32,
    data: Vec<Color>,
}
impl Canvas {
    fn new(w: i32) -> Self {
        Self {
            w,
            data: vec![0; (w * H) as usize],
        }
    }
    fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        let start = x.max(0);
        let end = (x + width).min(self.w);
        if start >= end {
            return;
        }
        for row in y.max(0)..(y + height).min(H) {
            let at = row * self.w;
            self.data[(at + start) as usize..(at + end) as usize].fill(color);
        }
    }
    fn point(&mut self, x: i32, y: i32, color: Color, amount: i32) {
        if (0..self.w).contains(&x) && (0..H).contains(&y) {
            let pixel = &mut self.data[(y * self.w + x) as usize];
            *pixel = mix(*pixel, color, amount)
        }
    }
    fn glow(&mut self, x: i32, y: i32, r: i32, color: Color, strength: i32) {
        for dy in -r..=r {
            for dx in -r..=r {
                let d = dx * dx + dy * dy;
                if d < r * r {
                    let light = strength * (r * r - d) / (r * r);
                    self.point(x + dx, y + dy, color, light * (r * r - d) / (r * r));
                }
            }
        }
    }
    fn disc(&mut self, x: i32, y: i32, r: i32, color: Color) {
        for dy in -r..=r {
            let half = ((r * r + r / 2 - dy * dy) as f32).sqrt() as i32;
            self.rect(x - half, y + dy, half * 2 + 1, 1, color);
        }
    }
    fn sky(&mut self, n: usize, x: i32, y: i32, p: &[Color; 9]) {
        for row in 0..LAKE {
            let color = if row < 40 {
                mix(p[0], p[1], row * 256 / 40)
            } else {
                mix(p[1], p[2], (row - 40) * 256 / 28)
            };
            self.rect(0, row, self.w, 1, color);
        }
        // Northern lights over the firs.
        if n == 1 {
            for i in 0..self.w {
                let u = i as f32;
                let start = (12. + (u / 35.).sin() * 9. + (u / 13.).sin() * 3.) as i32;
                for h in 0i32..30 {
                    let f = (h - 13).abs();
                    let light = (120 + noise(i / 3) % 60 - h * 4 - f * 4).max(0);
                    self.point(i, start + 13 - h, 0x68ffcc, light);
                }
            }
        }
        for i in 0..self.w / 2 {
            let px = noise(i + 116) % self.w;
            let py = noise(i + 891) % 36;
            self.point(px, py, 0xfffaff, 60 + noise(i) % 147);
            if i % 31 == 1 {
                for (dx, dy) in [(0, -1), (0, 1), (1, 0), (-1, 0)] {
                    self.point(px + dx, py + dy, 0xffffff, 78);
                }
            }
        }
        self.glow(x, y, 52, p[3], 64);
        self.glow(x, y, 24, p[3], 92);
        self.disc(x, y, [12, 8, 15, 12][n], p[3]);
        if n == 3 {
            self.disc(x + 5, y - 3, 10, mix(p[1], p[0], 96));
            for i in 0..28 {
                self.point(x - 40 + i, y + 8 - i / 3, 0xe8edff, 235 - i * 8);
            }
        }
        // Broken strata of clouds, almost horizontal, lit from below.
        for i in 0..self.w / 9 {
            let px = noise(471 + i * 13) % self.w;
            let py = 12 + noise(834 + i) % 41;
            let length = 8 + noise(i * 293) % 42;
            let h = noise(i) % 4 + 1;
            let cloud = mix(p[1], p[2], 110);
            for j in 0..h {
                let lead = noise(i + j) % 10;
                for k in lead..length - j * 3 {
                    self.point(
                        px + k,
                        py - j,
                        if j == 0 { p[3] } else { cloud },
                        if j == 0 { 65 } else { 95 },
                    );
                }
            }
        }
    }

    fn pine(&mut self, x: i32, y: i32, h: i32, c: Color, snow: bool) {
        self.rect(x - h / 38, y - h, 1 + 2 * (h / 38), h + 1, c);
        let mut branch = 3;
        let mut layer = 0;
        while branch < h - h / 8 {
            let half = (branch * 2 / 9).max(1);
            let branch_h = 2 + half / 2;
            for dy in 0..branch_h {
                let width = half * dy / branch_h;
                let yy = y - h + branch + dy;
                self.rect(x - width, yy, 2 * width + 1, 1, c);
                if snow && dy == branch_h - 2 {
                    self.rect(x - width, yy, width + 1, 1, mix(c, 0xc0ebe2, 95));
                }
            }
            if half > 2 {
                let k = noise(x + layer) % 3;
                self.rect(x - half - k + 1, y - h + branch + branch_h, half + 1, 1, c);
            }
            layer += 1;
            branch += 2 + half / 3;
        }
    }

    fn ridge(&mut self, n: usize, layer: i32, p: &[Color; 9]) {
        let c = p[layer as usize + 4];
        let seed = layer * 345 + n as i32 * 83;
        for x in 0..self.w {
            let u = (seed + x) as f32;
            let peak = (u / 33.).sin() * 0.5 + (u / 17.).cos() * 0.3 + (u / 7.8).sin() * 0.12;
            let jag = (noise(seed + x / 3) % 3) - 1;
            let amplitude = match n {
                1 => 26,
                2 => 6,
                _ => 15,
            } - layer * 3;
            let height = 50 + layer * 11 + (peak * amplitude as f32) as i32 + jag;
            let y = height.min(LAKE);
            self.rect(x, y, 1, LAKE - y, c);
            if n == 1 && layer < 2 {
                let snow = (47 + layer * 10 - y + jag * 2).max(0);
                if snow > 0 {
                    self.rect(x, y, 1, (snow * 2 / 3).max(1), mix(c, p[3], 130 + 35 * jag));
                }
            }
            if layer == 2 && n != 2 && x % 3 == 0 {
                self.pine(x, y + 3, 4 + noise(seed + x) % 8, c, false);
            }
        }
    }

    fn water(&mut self, x: i32, p: &[Color; 9]) {
        for y in LAKE..H {
            let depth = y - LAKE;
            let offset = (noise(depth + 20) % 9 - 4) * (depth / 8 + 1);
            for i in 0..self.w {
                let from = (i + offset / 3 + noise(y + i / 13) % 3).clamp(0, self.w - 1);
                let reflection = self.data[(from + (LAKE - 2 - depth) * self.w) as usize];
                let base = mix(p[4], p[7], depth * 6);
                let value = mix(base, reflection, 90);
                self.data[(i + y * self.w) as usize] = value;
            }
            for i in 0..self.w / 8 {
                let at = noise(i + 396 * y) % self.w;
                let len = 1 + noise(y * 47 + i) % 9;
                for j in 0..len {
                    self.point(at + j, y, p[2], (65 - depth * 2).max(22));
                }
            }
            let highlight = (x + offset / 2) + (noise(33 + y) % 15) - 9;
            for j in 0..1 + noise(y + 77) % 14 {
                self.point(highlight + j, y, p[3], 220 - 5 * depth);
            }
        }
    }

    fn lookout(&mut self, x: i32) {
        let c = 0x291e46;
        for i in 0..27 {
            let beam = 6 + i / 5;
            self.rect(x - beam, 48 + i, 2, 1, c);
            self.rect(x + beam - 1, 48 + i, 2, 1, c);
            self.rect(x - 6 + (i % 13), 48 + i, 2, 1, c);
            self.rect(x + 5 - (i % 13), 48 + i, 2, 1, c);
        }
        self.rect(x - 8, 34, 17, 14, c);
        self.rect(x - 12, 47, 25, 3, c);
        self.rect(x - 8, 38, 16, 6, 0xdc765e);
        self.rect(x - 8, 38, 10, 5, 0xffcb78);
        self.rect(x - 7, 39, 7, 3, 0xffebad);
        for i in [-8, -4, 1, 6] {
            self.rect(x + i, 37, 1, 8, c)
        }
        for i in 0..9 {
            self.rect(x - i - 2, 28 + i, 2 * i + 5, 1, c);
            self.rect(x - i - 2, 28 + i, i + 3, 1, 0x563657);
        }
        self.rect(x - 11, 36, 23, 1, c);
        self.rect(x, 15, 1, 15, c);
        self.rect(x + 1, 16, 5, 2, 0xf88086);
        self.rect(x + 5, 17, 3, 2, 0xdc5465);
        self.rect(x - 3, 24, 7, 1, c);
        self.glow(x - 4, 40, 9, 0xffcb77, 75);
        self.rect(x - 11, 43, 23, 1, c);
        for i in -3..=3 {
            self.rect(x + 3 * i, 43, 1, 6, c);
        }
        for i in 0..48 {
            self.rect(x + 8 + i, 46 + i / 3, 1, 1, 0x774565);
        }
        for i in 0..3 {
            self.rect(x + 18 + i * 11, 49 + i * 4, 2, 2, 0xffdca0);
            self.glow(x + 18 + i * 11, 49 + i * 4, 4, 0xffb54a, 90);
        }
    }

    fn mesa(&mut self, x: i32, y: i32, w: i32, c: Color) {
        for h in y..LAKE + 1 {
            let i = h - y;
            let half = w / 2
                + if i < 8 {
                    0
                } else if i < 20 {
                    2
                } else {
                    2 + (i - 20) * 2 / 3
                };
            let shade = if i % 14 < 3 { 0x8c3c4b } else { 0xbf5445 };
            self.rect(
                x - half,
                h,
                half * 2,
                1,
                mix(c, shade, if i % 9 == 2 { 145 } else { 76 }),
            );
            self.rect(
                x - half,
                h,
                half / 2 + 1,
                1,
                mix(c, 0xffbc69, if i % 9 == 1 { 134 } else { 85 }),
            );
            if i < 18 {
                self.rect(x + 1, h, 2, 1, mix(c, 0x511f3c, 69));
                self.rect(x - 3, h, 1, 1, mix(c, 0x511f3c, 69));
            }
        }
        self.rect(x - w / 2 - 1, y, w + 2, 2, 0x9a4849);
        self.rect(x - w / 2, y - 1, w, 1, 0xffaf73);
    }

    fn arch(&mut self, x: i32) {
        let c = 0x252156;
        self.rect(x - 35, 65, 84, 5, c);
        for i in 0..4 {
            let at = x - 33 + i * 23;
            self.rect(at, 68, 4, 25, c);
            for j in 0..6 {
                self.rect(at + 4, 70 + j, 6 - j, 1, c);
                self.rect(at + 17 + j, 70 + j, 6 - j, 1, c);
            }
        }
        for (dx, y, w) in [(-8, 47, 6), (9, 37, 8), (20, 46, 5), (18, 58, 9)] {
            self.rect(x + dx - w, y, 2 * w, 65 - y, c);
            for i in 0..w + 2 {
                self.rect(x + dx - i, y - 2 * w + 2 * i, 2 * i + 1, 2, 0x393273);
            }
            self.rect(x + dx, y - 2 * w - 5, 1, 7, c);
            self.rect(x + dx + 1, y - 2 * w - 5, 5, 2, 0xc283ed);
            for floor in 0..(65 - y) / 6 {
                for col in [-2, 2] {
                    self.rect(x + dx + col, y + floor * 6 + 3, 1, 3, 0xffd39e);
                }
            }
        }
        for i in 0..11 {
            self.rect(x - 34 + i * 8, 61, 1, 5, c);
        }
        self.rect(x - 35, 62, 81, 1, c);
    }

    fn foreground(&mut self, n: usize, focus: i32, p: &[Color; 9]) {
        for x in 0..self.w {
            let dist = x.min(self.w - x);
            let slope = match n {
                0 => (69 + (x - focus).abs() / 3).min(97),
                3 => (76 + (x - focus).abs() / 2).min(110),
                _ => H,
            };
            let y = (68 + dist / 2).min(slope).min(112) + (noise(x / 5) % 3) - 1;
            self.rect(x, y, 1, H - y, p[7]);
            let near = (86 + dist * 2 / 5).min(113) + (noise(x / 6) % 3) - 1;
            self.rect(x, near, 1, H - near, p[8]);
            if n == 2 {
                let dune = 94 + ((x as f32 / 28.).sin() * 6.) as i32;
                self.rect(x, dune, 1, 20, p[7]);
                self.rect(x, dune, 1, 1, p[6]);
                if x % 34 == 5 {
                    let h = noise(x) % 14 + 8;
                    self.rect(x, dune - h, 3, h, p[8]);
                    self.rect(x - 4, dune - h / 2, 11, 2, p[8]);
                    self.rect(x - 5, dune - h / 2 - 4, 2, 6, p[8]);
                    self.rect(x + 6, dune - h / 2 - 7, 2, 8, p[8]);
                }
            } else {
                if x % 5 == 1 && y < 99 && (x - focus).abs() > 12 {
                    self.pine(x, y + 3, 9 + noise(x) % 17, p[7], n == 1);
                }
                if x % 13 == 3 && dist < 76 {
                    self.pine(
                        x,
                        near + 3,
                        (23 + noise(x + 176) % 38 - dist / 3).max(10),
                        p[8],
                        n == 1,
                    );
                }
            }
        }
    }

    fn finish(self, banner: bool) -> Handle {
        let mut pixels = Vec::with_capacity(self.data.len() * 4);
        let radius = if banner { 9 } else { 10 };
        for (index, c) in self.data.into_iter().enumerate() {
            let x = index as i32 % self.w;
            let y = index as i32 / self.w;
            let dx = (radius - x.min(self.w - 1 - x)).max(0);
            let dy = (radius - y.min(H - 1 - y)).max(0);
            let alpha = if dx * dx + dy * dy > radius * radius + radius / 2 {
                0
            } else {
                255
            };
            pixels.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8, alpha]);
        }
        Handle::from_rgba(self.w as u32, H as u32, pixels)
    }
}

fn render(n: usize, banner: bool) -> Handle {
    let p = [
        [
            0x423782, 0xd474a9, 0xffbf89, 0xfff3bb, 0xb169a0, 0x794e90, 0x503b74, 0x302455,
            0x191732,
        ],
        [
            0x103052, 0x357990, 0xd3eed4, 0xe6fcff, 0x609bae, 0x326e86, 0x19485e, 0x113344,
            0x0b2433,
        ],
        [
            0x874369, 0xf3815a, 0xffd785, 0xfff5bc, 0xe38b59, 0xbd5a49, 0x8d4246, 0x693347,
            0x382340,
        ],
        [
            0x201c58, 0x524fa4, 0xd697db, 0xd3fbff, 0x8069b8, 0x554797, 0x3d367a, 0x272051,
            0x141535,
        ],
    ][n];
    let w = if banner { 486 } else { 224 };
    let mut surface = Canvas::new(w);
    let focus = w * 4 / 5 - 7;
    let x = focus - 53;
    surface.sky(n, x, [38, 26, 38, 24][n], &p);
    for layer in 0..3 {
        surface.ridge(n, layer, &p);
    }
    if n == 2 {
        surface.mesa(focus - 7, 34, 17, p[5]);
        surface.mesa(focus + 7, 49, 9, p[5]);
        surface.mesa(w / 3, 42, 32, p[6]);
    }
    surface.water(x, &p);
    match n {
        0 => surface.lookout(focus),
        1 => {
            for i in 0..8 {
                let px = focus - 12 + i * 7;
                surface.pine(px, 78, 27 + noise(px) % 42, p[7], true);
            }
        }
        3 => surface.arch(focus - 18),
        _ => {}
    }
    surface.foreground(n, focus, &p);
    surface.finish(banner)
}
