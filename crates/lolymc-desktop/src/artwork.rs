//! Draw proportional covers with an explicit clip. tiny-skia 0.14 ignores
//! raster border_radius, so mask the four outside corners in a second layer.
use crate::{Msg, art, control, ui::colors};
use iced::{
    Color, Element, Event, Fill, Length, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget,
        image::{self, Handle, Renderer as _},
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
    border,
    time::{Duration, Instant},
};
use std::cell::RefCell;

struct Picture {
    index: usize,
    image: Option<Handle>,
    height: u32,
}
struct Fade {
    id: Option<image::Id>,
    start: Option<Instant>,
}

pub fn cover<'a>(index: usize, image: Option<Handle>, height: u32) -> Element<'a, Msg> {
    Element::new(Picture {
        index,
        image,
        height,
    })
}

fn crop(bounds: Rectangle, size: Size, builtin: bool) -> Rectangle {
    let factor = ((bounds.width + 3.) / size.width).max((bounds.height + 3.) / size.height);
    let width = size.width * factor;
    let height = size.height * factor;
    Rectangle {
        x: bounds.x + (bounds.width - width) * if builtin { 0.78 } else { 0.5 },
        y: bounds.y + (bounds.height - height) * 0.5,
        width,
        height,
    }
}

// A layer in tiny-skia resets a full-window clip mask. Bake the rounded
// corners of the four static landscapes once per tile size instead of
// rebuilding two masks for every card on every scroll event.
thread_local! {
    static TILES: RefCell<[Option<Handle>; 4]> = const { RefCell::new([const { None }; 4]) };
}

fn tile(index: usize, width: u32, height: u32) -> Handle {
    TILES.with_borrow_mut(|tiles| {
        let slot = &mut tiles[index % tiles.len()];
        if let Some(Handle::Rgba {
            width: w,
            height: h,
            ..
        }) = slot
            && (*w, *h) == (width, height)
        {
            return slot.as_ref().unwrap().clone();
        }
        let source = art::scene(index, width as f32 / height as f32);
        let Handle::Rgba {
            width: w,
            height: h,
            pixels,
            ..
        } = source
        else {
            unreachable!("landscapes are generated in memory")
        };
        let b = Rectangle::with_size(Size::new(width as f32, height as f32));
        let rect = crop(b, Size::new(w as f32, h as f32), true);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            let sy = ((y as f32 + 0.5 - rect.y) * h as f32 / rect.height) as u32;
            let dy = 7.5 - y.min(height - 1 - y) as f32;
            for x in 0..width {
                let sx = ((x as f32 + 0.5 - rect.x) * w as f32 / rect.width) as u32;
                let start = (4 * (sy * w + sx)) as usize;
                rgba.extend_from_slice(&pixels[start..start + 3]);
                let dx = 7.5 - x.min(width - 1 - x) as f32;
                let alpha = if dx > 0. && dy > 0. {
                    (8.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.)
                } else {
                    1.
                };
                rgba.push((255. * alpha) as u8);
            }
        }
        slot.insert(Handle::from_rgba(width, height, rgba)).clone()
    })
}

const DURATION: Duration = Duration::from_millis(150);

impl Widget<Msg, Theme, Renderer> for Picture {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Fade>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Fade {
            id: self.image.as_ref().map(Handle::id),
            start: None,
        })
    }
    fn diff(&self, tree: &mut Tree) {
        let s = tree.state.downcast_mut::<Fade>();
        let id = self.image.as_ref().map(Handle::id);
        if s.id != id {
            s.id = id;
            s.start = control::motion().then(Instant::now);
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(
            Fill,
            if self.height == 0 {
                Fill
            } else {
                self.height.into()
            },
        )
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Fill, self.size().height, Size::ZERO))
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        _: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _: &Rectangle,
    ) {
        let fade = tree.state.downcast_mut::<Fade>();
        if control::motion() && fade.start.is_some_and(|at| at.elapsed() < DURATION) {
            shell.request_redraw()
        } else {
            fade.start = None;
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        l: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let b = l.bounds();
        let Some(clip) = b.intersection(viewport) else {
            return;
        };
        let builtin = self.image.is_none();
        let opacity = tree.state.downcast_ref::<Fade>().start.map_or(1., |t| {
            control::ease_out(t.elapsed().as_secs_f32() / DURATION.as_secs_f32())
        });
        if builtin && matches!(self.height, 44 | 104) && (1.0..=512.0).contains(&b.width) {
            let handle = tile(self.index, b.width.round() as u32, self.height);
            r.draw_image(
                image::Image::new(handle)
                    .filter_method(image::FilterMethod::Nearest)
                    .opacity(opacity),
                b,
                b,
            );
            return;
        }
        let handle = self
            .image
            .clone()
            .unwrap_or_else(|| art::scene(self.index, b.width / b.height));
        let Handle::Rgba { width, height, .. } = handle else {
            return;
        };
        let rect = crop(b, Size::new(width as f32, height as f32), builtin);
        let filter = if builtin {
            image::FilterMethod::Nearest
        } else {
            image::FilterMethod::Linear
        };
        r.with_layer(clip, |r| {
            r.draw_image(
                image::Image::new(handle)
                    .filter_method(filter)
                    .opacity(opacity),
                rect,
                b,
            )
        });
        let tile = matches!(self.height, 1..=120);
        let (radius, matte) = if tile {
            (8., colors().panel)
        } else {
            (16., colors().base)
        };
        // The inner edge of this border is exactly the rounded artwork rect.
        r.with_layer(clip, |r| {
            r.fill_quad(
                renderer::Quad {
                    bounds: b.expand(radius),
                    border: border::rounded(radius * 2.).color(matte).width(radius),
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tile_cache_reuses_handles_and_preserves_rounded_alpha() {
        let handle = tile(1, 268, 104);
        assert_eq!(handle.id(), tile(5, 268, 104).id());
        assert_ne!(handle.id(), tile(1, 88, 44).id());
        let Handle::Rgba { pixels, .. } = handle else {
            panic!()
        };
        for corner in [0, 267, 103 * 268, 104 * 268 - 1] {
            assert_eq!(pixels[corner * 4 + 3], 0);
        }
        assert_eq!(pixels[4 * 134 + 3], 255);
    }
    #[test]
    fn proportional_crops_keep_the_focal_point() {
        for width in [220., 824., 900., 1440.] {
            let b = Rectangle::with_size(Size::new(width, 184.));
            let original = Size::new(486., 112.);
            let rect = crop(b, original, true);
            assert!((rect.width / rect.height - original.width / original.height).abs() < 0.001);
            assert!(b.contains(iced::Point::new(
                rect.x + rect.width * 0.78,
                rect.y + rect.height * 0.5
            )));
        }
    }
}
