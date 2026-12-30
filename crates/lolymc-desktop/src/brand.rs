//! Single source for the in-app and packaged LolyMC mark.
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

pub fn rgba(pixmap: &Pixmap) -> Vec<u8> {
    pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

pub fn logo(edge: u32) -> Vec<u8> {
    let mut surface = Pixmap::new(edge, edge).expect("positive icon size");
    let scale = edge as f32 / 56.;
    let mut face = |color: u32, points: &[(i32, i32)]| {
        let mut path = PathBuilder::new();
        path.move_to(points[0].0 as f32, points[0].1 as f32);
        for &(x, y) in &points[1..] {
            path.line_to(x as f32, y as f32)
        }
        path.close();
        let mut paint = Paint::default();
        paint.set_color_rgba8((color >> 16) as u8, (color >> 8) as u8, color as u8, 255);
        surface.fill_path(
            &path.finish().unwrap(),
            &paint,
            FillRule::Winding,
            Transform::from_scale(scale, scale),
            None,
        );
    };
    face(
        0x8256de,
        &[
            (4, 9),
            (16, 3),
            (28, 9),
            (28, 27),
            (44, 35),
            (44, 47),
            (32, 53),
            (4, 39),
        ],
    );
    face(0xe4d6ff, &[(4, 9), (16, 3), (28, 9), (16, 15)]);
    face(0x7444cc, &[(16, 15), (28, 9), (28, 27), (16, 33)]);
    face(0xd8bcff, &[(16, 33), (28, 27), (44, 35), (32, 41)]);
    face(
        0xb590ff,
        &[(4, 9), (16, 15), (16, 33), (32, 41), (32, 53), (4, 39)],
    );
    face(
        0xdd98ff,
        &[(34, 14), (43, 9), (52, 14), (52, 23), (43, 28), (34, 23)],
    );
    face(0xffe6ff, &[(34, 14), (43, 9), (52, 14), (43, 19)]);
    face(0xb16bf4, &[(43, 19), (52, 14), (52, 23), (43, 28)]);
    rgba(&surface)
}
