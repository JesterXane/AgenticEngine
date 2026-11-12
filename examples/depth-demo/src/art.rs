//! The depth demo's code-made art (copied from `examples/sort-prototype`, which is throwaway):
//! soft-edged sprites, each kept as a straight-alpha image for the engine's atlases.

// Not every image is drawn by every shot.
#![allow(dead_code)]
pub const ATLAS: u32 = 1024;

/// One atlas, filled shelf by shelf; texels premultiplied 8-bit.
impl Default for Atlas {
    fn default() -> Self {
        Atlas::new()
    }
}

pub struct Atlas {
    pub rgba: Vec<u8>,
    /// Each image's top-left texel and size.
    pub rects: Vec<(u32, u32, u32, u32)>,
    /// Each image again, straight alpha, for the engine's atlases.
    pub straight: Vec<Vec<u8>>,
    x: u32,
    y: u32,
    row: u32,
}

impl Atlas {
    pub fn new() -> Atlas {
        Atlas {
            rgba: vec![0; (ATLAS * ATLAS * 4) as usize],
            rects: Vec::new(),
            straight: Vec::new(),
            x: 0,
            y: 0,
            row: 0,
        }
    }

    /// Adds a `w`×`h` image whose texel centre (x, y) has straight colour and alpha `f(x, y)`.
    pub fn add(&mut self, w: u32, h: u32, f: impl Fn(f32, f32) -> [f32; 4]) -> usize {
        if self.x + w > ATLAS {
            self.y += self.row + 2;
            self.x = 0;
            self.row = 0;
        }
        assert!(self.y + h <= ATLAS, "the atlas is full");
        let mut straight = Vec::with_capacity((w * h * 4) as usize);
        for ty in 0..h {
            for tx in 0..w {
                let [r, g, b, a] = f(tx as f32 + 0.5, ty as f32 + 0.5);
                let a = a.clamp(0.0, 1.0);
                let i = (((self.y + ty) * ATLAS + self.x + tx) * 4) as usize;
                let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                self.rgba[i..i + 4].copy_from_slice(&[q(r * a), q(g * a), q(b * a), q(a)]);
                straight.extend([q(r), q(g), q(b), q(a)]);
            }
        }
        self.rects.push((self.x, self.y, w, h));
        self.straight.push(straight);
        self.x += w + 2;
        self.row = self.row.max(h);
        self.rects.len() - 1
    }

    pub fn texel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * ATLAS + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

/// Coverage of a signed distance (negative inside) with a 1.5-pixel soft edge.
fn cover(sdf: f32) -> f32 {
    (0.5 - sdf / 1.5).clamp(0.0, 1.0)
}

fn rounded_box(p: (f32, f32), c: (f32, f32), half: (f32, f32), r: f32) -> f32 {
    let q = (
        (p.0 - c.0).abs() - half.0 + r,
        (p.1 - c.1).abs() - half.1 + r,
    );
    let outside = (q.0.max(0.0) * q.0.max(0.0) + q.1.max(0.0) * q.1.max(0.0)).sqrt();
    outside + q.0.max(q.1).min(0.0) - r
}

fn circle(p: (f32, f32), c: (f32, f32), r: f32) -> f32 {
    ((p.0 - c.0) * (p.0 - c.0) + (p.1 - c.1) * (p.1 - c.1)).sqrt() - r
}

fn ellipse(p: (f32, f32), c: (f32, f32), r: (f32, f32)) -> f32 {
    let (u, v) = ((p.0 - c.0) / r.0, (p.1 - c.1) / r.1);
    ((u * u + v * v).sqrt() - 1.0) * r.0.min(r.1)
}

fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

/// Layers shapes front last: the topmost covering shape's colour, with the union's alpha.
fn layered(shapes: &[([f32; 3], f32)]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for &(c, a) in shapes {
        if a > 0.0 {
            let k = out[3] * (1.0 - a);
            for i in 0..3 {
                out[i] = (c[i] * a + out[i] * k) / (a + k).max(1e-6);
            }
            out[3] = a + k;
        }
    }
    out
}

pub struct Kinds {
    pub figures: [usize; 3],
    pub counter: usize,
    pub bench: usize,
    pub pot: usize,
    pub steam: usize,
    pub shelf: usize,
    pub tree: usize,
    pub tuft: usize,
    pub deer: usize,
    pub bush: usize,
    pub fog: usize,
}

pub fn art(atlas: &mut Atlas) -> Kinds {
    let figure = |coat: [f32; 3]| {
        move |x: f32, y: f32| {
            layered(&[
                (
                    coat,
                    cover(rounded_box((x, y), (10.0, 28.0), (8.0, 16.0), 5.0)),
                ),
                (rgb(226, 184, 150), cover(circle((x, y), (10.0, 7.5), 6.0))),
            ])
        }
    };
    let figures = [
        atlas.add(20, 44, figure(rgb(180, 60, 50))),
        atlas.add(20, 44, figure(rgb(60, 110, 170))),
        atlas.add(20, 44, figure(rgb(220, 220, 210))),
    ];
    let counter = atlas.add(192, 40, |x, y| {
        let a = cover(rounded_box((x, y), (96.0, 20.0), (96.0, 20.0), 3.0));
        let c = if y < 20.0 {
            rgb(196, 160, 112)
        } else {
            rgb(120, 84, 52)
        };
        [c[0], c[1], c[2], a]
    });
    // A bench running into the room: its base falls 40 pixels over its 160, front face 15 high, top
    // 15 deep above it.
    let bench = atlas.add(160, 70, |x, y| {
        let base = 69.0 - 40.0 * x / 160.0;
        let top = base - 30.0;
        let sdf = (top - y).max(y - base).max(-x).max(x - 160.0);
        let c = if y < base - 15.0 {
            rgb(170, 130, 86)
        } else {
            rgb(104, 72, 44)
        };
        [c[0], c[1], c[2], cover(sdf)]
    });
    // A copper pot with a lighter rim.
    let pot = atlas.add(20, 16, |x, y| {
        let body = cover(rounded_box((x, y), (10.0, 10.0), (9.0, 6.0), 3.0));
        let rim = cover(rounded_box((x, y), (10.0, 4.0), (10.0, 1.6), 1.0));
        layered(&[(rgb(168, 92, 52), body), (rgb(222, 150, 96), rim)])
    });
    let steam = atlas.add(28, 40, |x, y| {
        let (u, v) = ((x - 14.0) / 14.0, (y - 20.0) / 20.0);
        let r = (u * u + v * v).sqrt();
        let fall = (1.0 - r).max(0.0);
        let a = 0.8 * fall * fall;
        [0.92, 0.92, 0.95, a]
    });
    let shelf = atlas.add(640, 60, |_, y| {
        let c = if (y as u32 / 20).is_multiple_of(2) {
            rgb(92, 66, 44)
        } else {
            rgb(82, 58, 38)
        };
        [c[0], c[1], c[2], 1.0]
    });
    let tree = atlas.add(40, 120, |x, y| {
        layered(&[
            (
                rgb(86, 62, 40),
                cover(rounded_box((x, y), (20.0, 90.0), (4.5, 30.0), 2.0)),
            ),
            (rgb(52, 92, 50), cover(circle((x, y), (20.0, 34.0), 19.0))),
        ])
    });
    let tuft = atlas.add(18, 14, |x, y| {
        let blade = |cx: f32, lean: f32| {
            let t = (14.0 - y) / 14.0;
            ((x - (cx + lean * t)).abs() - 1.3 * (1.0 - t * 0.6))
                .max(y - 14.0)
                .max(-y)
        };
        let sdf = blade(5.0, -2.0).min(blade(9.0, 0.5)).min(blade(13.0, 2.5));
        let c = rgb(96, 140, 60);
        [c[0], c[1], c[2], cover(sdf)]
    });
    let deer = atlas.add(48, 36, |x, y| {
        let leg = |cx: f32| rounded_box((x, y), (cx, 29.0), (1.6, 7.0), 1.0);
        let legs = leg(12.0).min(leg(18.0)).min(leg(31.0)).min(leg(36.0));
        layered(&[
            (rgb(150, 104, 66), cover(legs)),
            (
                rgb(166, 118, 76),
                cover(ellipse((x, y), (24.0, 18.0), (15.0, 7.5))),
            ),
            (
                rgb(166, 118, 76),
                cover(rounded_box((x, y), (39.0, 11.0), (3.0, 7.0), 2.0)),
            ),
            (
                rgb(176, 128, 84),
                cover(ellipse((x, y), (42.0, 5.0), (5.0, 3.5))),
            ),
        ])
    });
    let bush = atlas.add(50, 30, |x, y| {
        let c = rgb(64, 110, 58);
        [
            c[0],
            c[1],
            c[2],
            cover(ellipse((x, y), (25.0, 16.0), (24.0, 14.0))),
        ]
    });
    let fog = atlas.add(640, 40, |_, y| {
        // A soft band, densest in its middle.
        let t = y / 40.0;
        let a = 0.35 * 4.0 * t * (1.0 - t);
        [0.78, 0.8, 0.84, a]
    });
    Kinds {
        figures,
        counter,
        bench,
        pot,
        steam,
        shelf,
        tree,
        tuft,
        deer,
        bush,
        fog,
    }
}
