//! Small pixel illustrations for the empty states. One native image per motif.
use iced::widget::image::{FilterMethod, Handle};
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub enum Motif {
    Island,
    Book,
    Parcel,
    Compass,
    Moon,
}

impl Motif {
    fn pixels(self) -> &'static [&'static str] {
        match self {
            Self::Island => &[
                "        *       ",
                "       *gg      ",
                "      *gggt     ",
                "       *gt      ",
                "     **gggtt    ",
                "      *gggt     ",
                "    **gggtttt   ",
                "     ggttttt    ",
                "   **ggBBggg*   ",
                " **ggggBBggggtt ",
                "gggggggggggttttt",
                "tggttggttgtBttBt",
                " BBbbttBBbBBbBB ",
                "   bBBbbBBbBb   ",
                "     dBdbdd     ",
                "       dd       ",
            ],
            Self::Book => &[
                "     llllllll   ",
                "    lwwwwwwwwp  ",
                "   lwwlllllllp  ",
                "  llllllllllllP ",
                "  lpppppppppppP ",
                "  lPpppppwppppP ",
                "  lPppppwywpppP ",
                "  lPpppwyoywppP ",
                "  lPppppwywpppP ",
                "  lPpppppwppppP ",
                "  lPppppppppppP ",
                "  lPPPPPPPPPPPP ",
                "  PwwwwwwwwwwwP ",
                "  PlllllrrrlllP ",
                "   PPPPPrrrPPPP ",
                "        r r     ",
            ],
            Self::Parcel => &[
                "       yy       ",
                "     yyyooo     ",
                "   yyoowwwwoo   ",
                " yyoowwwwwooooo ",
                "yyowwwwwooooobbb",
                "oyyyyyooooobbbbb",
                "ooowwyyyybbbbbbb",
                "ooowwwoobbbbbbbb",
                "ooowwwoobbBBbbbb",
                "ooowowoobbBBbbbb",
                "oooooooobbbbbbbb",
                "booooooobbbyybbb",
                " bbooooobbbbyyb ",
                "   bbooobbbbb   ",
                "     bbobbb     ",
                "       bb       ",
            ],
            Self::Compass => &[
                "      yyyy      ",
                "     yo  oy     ",
                "     yyyyyy     ",
                "   lllwwwwlll   ",
                "  llPPPPPPPPlp  ",
                " lpPPPPwPPPPPpp ",
                " lpPPPPPPPrPPpp ",
                "lpPPPPPPrrrPPPpP",
                "lpPPPPPrrrPPPPpP",
                "lpPwPPlwwPPPwPpP",
                "lpPPPlllPPPPPPpP",
                " lpPlllPPPPPPpp ",
                " lpPlPPwPPPPPpp ",
                "  ppPPPPPPPPpp  ",
                "   pppppppppP   ",
                "      PPPP      ",
            ],
            Self::Moon => &[
                "      wwww      ",
                "    wwyyw       ",
                "   wyyyw        ",
                "  wyoyyw    *   ",
                " wyyyyyw   ***  ",
                " wyyyyyw    *   ",
                "wyyyyyyow       ",
                "wyyyyoyyow      ",
                "wyyyyyoyyww   ww",
                "oyyyyyyyyywwwwyw",
                " oyyyoyyyyyyyyw ",
                " oyyoooyyyyyyyw ",
                "  oyyyyyyyyyyw  ",
                "   ooyyyyyyww   ",
                "     oooyww     ",
                "       oo       ",
            ],
        }
    }

    fn render(self) -> Handle {
        const W: usize = 40;
        const H: usize = 24;
        let mut pixels = vec![0u8; W * H * 4];
        let mut point = |x: usize, y: usize, rgb: u32| {
            let at = (y * W + x) * 4;
            pixels[at..at + 4].copy_from_slice(&(rgb << 8 | 255).to_be_bytes());
        };
        for x in 10..30 {
            point(x, 22, 0x292538);
            if (13..27).contains(&x) {
                point(x, 21, 0x292538);
            }
        }
        for (x, y, color) in [(6, 8, 0xccafff), (32, 13, 0x9074cb)] {
            for i in 0..3 {
                point(x + i - 1, y, color);
                point(x, y + i - 1, color);
            }
        }
        for (x, y) in [(2, 14), (10, 4), (30, 5), (36, 9), (28, 19), (8, 17)] {
            point(x, y, 0x7763a5);
        }
        for (y, row) in self.pixels().iter().enumerate() {
            for (x, tile) in row.bytes().enumerate() {
                let rgb = match tile {
                    b'w' => 0xfff8de,
                    b'y' => 0xffda88,
                    b'o' => 0xf59955,
                    b'b' => 0xb56246,
                    b'B' => 0x804864,
                    b'd' => 0x553950,
                    b'r' => 0xff737b,
                    b'l' => 0xd7bcff,
                    b'p' => 0xa57cef,
                    b'P' => 0x624b9c,
                    b'*' => 0xbcf6c1,
                    b'g' => 0x55d6a0,
                    b't' => 0x288e85,
                    _ => continue,
                };
                point(x + 12, y + 3, rgb);
            }
        }
        Handle::from_rgba(W as u32, H as u32, pixels)
    }

    pub fn draw(self, scale: u32) -> iced::widget::Image {
        static CACHE: [OnceLock<Handle>; 5] = [const { OnceLock::new() }; 5];
        let handle = CACHE[self as usize].get_or_init(|| self.render());
        iced::widget::image(handle.clone())
            .width(40 * scale)
            .height(24 * scale)
            .filter_method(FilterMethod::Nearest)
    }
}
