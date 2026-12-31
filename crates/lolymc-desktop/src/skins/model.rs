//! Orthographic, pixel-aligned preview. Rebuild only on a turn or a model change.
use iced::widget::image::Handle;
use lolymc_runtime::{
    skins::{Model, Skin},
    visuals::Pixels,
};

const W: usize = 120;
const H: usize = 176;
type Point = [f32; 3];

struct View<'a> {
    texture: &'a Pixels,
    sin: f32,
    cos: f32,
    depth: Vec<f32>,
    pixels: Vec<u8>,
}

impl View<'_> {
    fn project(&self, [x, y, z]: Point) -> Point {
        let d = self.cos * z - self.sin * x;
        [
            60. + 5. * (self.cos * x + self.sin * z),
            88. + 5. * (0.98 * y + 0.199 * d),
            0.98 * d - 0.199 * y,
        ]
    }

    fn face(&mut self, corners: [Point; 3], uv: [u32; 4], mirror: bool, shade: f32) {
        let [a, b, c] = corners.map(|p| self.project(p));
        let [x, y, w, h] = uv;
        let delta = |p: Point| [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
        let (du, dv) = (delta(b), delta(c));
        let area = du[0] * dv[1] - du[1] * dv[0];
        if area <= 0.001 {
            return;
        }
        let span = |axis: usize, end: usize| {
            let min = a[axis] + du[axis].min(0.) + dv[axis].min(0.);
            let max = a[axis] + du[axis].max(0.) + dv[axis].max(0.);
            (min.floor() as usize)..(max.ceil() as usize).min(end)
        };
        for j in span(1, H) {
            for i in span(0, W) {
                let (dx, dy) = (i as f32 + 0.5 - a[0], j as f32 + 0.5 - a[1]);
                let u = (dx * dv[1] - dy * dv[0]) / area;
                let v = (dy * du[0] - dx * du[1]) / area;
                if !(0.0..1.).contains(&u) || !(0.0..1.).contains(&v) {
                    continue;
                }
                let at = j * W + i;
                let z = a[2] + du[2] * u + dv[2] * v;
                if z < self.depth[at] {
                    continue;
                }
                let col = (u * w as f32) as u32;
                let px = self.texture[(
                    x + if mirror { w - 1 - col } else { col },
                    y + (v * h as f32) as u32,
                )];
                if px[3] == 0 {
                    continue;
                }
                self.depth[at] = z;
                let alpha = px[3] as f32 / 255.;
                let dst = &mut self.pixels[at * 4..at * 4 + 4];
                let opacity = alpha + (1. - alpha) * dst[3] as f32 / 255.;
                for k in 0..3 {
                    dst[k] = ((px[k] as f32 * shade * alpha + dst[k] as f32 * (opacity - alpha))
                        / opacity) as u8;
                }
                dst[3] = (opacity * 255.) as u8;
            }
        }
    }

    fn part(
        &mut self,
        cx: f32,
        cy: f32,
        size: [u32; 3],
        origin: [u32; 2],
        grow: f32,
        mirror: bool,
    ) {
        let [w, h, d] = size;
        let [u, v] = origin;
        let half = |n: u32| n as f32 / 2. + grow;
        let (l, r, t, b, z) = (
            cx - half(w),
            cx + half(w),
            cy - half(h),
            cy + half(h),
            half(d),
        );
        let side = if mirror { u + d + w } else { u };
        let other = if mirror { u } else { u + d + w };
        self.face(
            [[l, t, z], [r, t, z], [l, b, z]],
            [u + d, v + d, w, h],
            mirror,
            1.,
        );
        self.face(
            [[r, t, -z], [l, t, -z], [r, b, -z]],
            [u + 2 * d + w, v + d, w, h],
            mirror,
            0.94,
        );
        self.face(
            [[l, t, -z], [l, t, z], [l, b, -z]],
            [side, v + d, d, h],
            mirror,
            0.78,
        );
        self.face(
            [[r, t, z], [r, t, -z], [r, b, z]],
            [other, v + d, d, h],
            mirror,
            0.83,
        );
        self.face(
            [[l, t, -z], [r, t, -z], [l, t, z]],
            [u + d, v, w, d],
            mirror,
            1.08,
        );
    }
}

pub fn render(skin: &Skin, turn: u8) -> Handle {
    let (sin, cos) = (turn as f32 * std::f32::consts::FRAC_PI_6).sin_cos();
    let mut scene = View {
        texture: skin.texture(),
        sin,
        cos,
        depth: vec![f32::NEG_INFINITY; W * H],
        pixels: vec![0; W * H * 4],
    };
    let legacy = skin.texture().height() == 32;
    let arm = if skin.model() == Model::Slim { 3 } else { 4 };
    let dx = 4. + arm as f32 / 2.;
    scene.part(0., -12., [8, 8, 8], [0, 0], 0., false);
    scene.part(0., -2., [8, 12, 4], [16, 16], 0., false);
    scene.part(-dx, -2., [arm, 12, 4], [40, 16], 0., false);
    scene.part(
        dx,
        -2.,
        [arm, 12, 4],
        if legacy { [40, 16] } else { [32, 48] },
        0.,
        legacy,
    );
    scene.part(-2., 10., [4, 12, 4], [0, 16], 0., false);
    scene.part(
        2.,
        10.,
        [4, 12, 4],
        if legacy { [0, 16] } else { [16, 48] },
        0.,
        legacy,
    );
    scene.part(0., -12., [8, 8, 8], [32, 0], 0.5, false);
    if !legacy {
        scene.part(0., -2., [8, 12, 4], [16, 32], 0.25, false);
        scene.part(-dx, -2., [arm, 12, 4], [40, 32], 0.25, false);
        scene.part(dx, -2., [arm, 12, 4], [48, 48], 0.25, false);
        scene.part(-2., 10., [4, 12, 4], [0, 32], 0.25, false);
        scene.part(2., 10., [4, 12, 4], [0, 48], 0.25, false);
    }
    Handle::from_rgba(W as u32, H as u32, scene.pixels)
}
