//! The hunt scene's placeholder art, drawn in code (original: plain shapes, nothing traced from
//! any game). Images are straight-alpha sRGB, as the engine's atlases take them.

use engine_render::image::Image;

/// A canvas painted shape over shape, straight colour in 0 to 1 sRGB.
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    px: Vec<[f32; 4]>,
}

/// A small deterministic hash noise in 0 to 1.
pub fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let xi = x.floor() as i32 as u32;
    let yi = y.floor() as i32 as u32;
    let mut h = xi
        .wrapping_mul(374_761_393)
        .wrapping_add(yi.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

/// Smooth value noise at a scale of `cell` texels.
pub fn smooth_noise(x: f32, y: f32, cell: f32, seed: u32) -> f32 {
    let (fx, fy) = (x / cell, y / cell);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(tx), s(ty));
    let a = noise(x0, y0, seed);
    let b = noise(x0 + 1.0, y0, seed);
    let c = noise(x0, y0 + 1.0, seed);
    let d = noise(x0 + 1.0, y0 + 1.0, seed);
    let top = a + (b - a) * sx;
    let bottom = c + (d - c) * sx;
    top + (bottom - top) * sy
}

fn smooth(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Coverage of a signed distance (negative inside), with a 1-texel soft edge.
fn cover(d: f32) -> f32 {
    1.0 - smooth(-0.75, 0.75, d)
}

fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Canvas {
        Canvas {
            w,
            h,
            px: vec![[0.0; 4]; (w * h) as usize],
        }
    }

    /// Paints colour `f(x, y)` over the canvas with coverage `a(x, y)` at texel centres.
    pub fn paint(&mut self, a: impl Fn(f32, f32) -> f32, f: impl Fn(f32, f32) -> [f32; 3]) {
        for y in 0..self.h {
            for x in 0..self.w {
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                let k = a(cx, cy).clamp(0.0, 1.0);
                if k <= 0.0 {
                    continue;
                }
                let c = f(cx, cy);
                let p = &mut self.px[(y * self.w + x) as usize];
                let out = k + p[3] * (1.0 - k);
                for i in 0..3 {
                    let v = c[i] * k + p[i] * p[3] * (1.0 - k);
                    p[i] = if out > 0.0 { v / out } else { 0.0 };
                }
                p[3] = out;
            }
        }
    }

    pub fn ellipse(&mut self, c: (f32, f32), r: (f32, f32), col: [f32; 3], grain: f32, seed: u32) {
        self.paint(
            |x, y| {
                let (dx, dy) = ((x - c.0) / r.0, (y - c.1) / r.1);
                let d = ((dx * dx + dy * dy).sqrt() - 1.0) * r.0.min(r.1);
                cover(d)
            },
            |x, y| shade(col, grain, noise(x, y, seed)),
        );
    }

    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, col: [f32; 3], grain: f32) {
        self.paint(
            |x, y| {
                let d = (x0 - x).max(x - x1).max(y0 - y).max(y - y1);
                cover(d)
            },
            |x, y| shade(col, grain, noise(x, y, 7)),
        );
    }

    /// A filled triangle with a soft edge.
    pub fn triangle(&mut self, p: [(f32, f32); 3], col: [f32; 3], grain: f32, seed: u32) {
        self.paint(
            |x, y| {
                let mut d = f32::MIN;
                for i in 0..3 {
                    let (a, b) = (p[i], p[(i + 1) % 3]);
                    let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                    let len = (ex * ex + ey * ey).sqrt();
                    // Signed distance to the edge's line, outside positive for a clockwise list.
                    let s = ((x - a.0) * ey - (y - a.1) * ex) / len;
                    d = d.max(s);
                }
                cover(d)
            },
            |x, y| shade(col, grain, noise(x, y, seed)),
        );
    }

    /// A thick line from `a` to `b`, `w` texels wide.
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), w: f32, col: [f32; 3]) {
        self.paint(
            |x, y| {
                let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                let t = (((x - a.0) * ex + (y - a.1) * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
                let (px, py) = (a.0 + ex * t - x, a.1 + ey * t - y);
                cover((px * px + py * py).sqrt() - w / 2.0)
            },
            |_, _| col,
        );
    }

    pub fn image(&self) -> Image {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let mut rgba = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            rgba.extend([q(p[0]), q(p[1]), q(p[2]), q(p[3])]);
        }
        Image::new((self.w, self.h), rgba).expect("canvas sizes are valid")
    }
}

fn shade(c: [f32; 3], grain: f32, n: f32) -> [f32; 3] {
    let k = 1.0 + grain * (n - 0.5);
    [c[0] * k, c[1] * k, c[2] * k]
}

/// The dusk sky above the horizon: deep blue at the top to a warm haze at the bottom row.
pub fn sky() -> Image {
    let mut c = Canvas::new(8, 256);
    let (top, mid, low) = (rgb(28, 36, 70), rgb(92, 84, 118), rgb(206, 146, 116));
    c.paint(
        |_, _| 1.0,
        |_, y| {
            let t = y / 256.0;
            let (a, b, k) = if t < 0.7 {
                (top, mid, t / 0.7)
            } else {
                (mid, low, (t - 0.7) / 0.3)
            };
            [
                a[0] + (b[0] - a[0]) * k,
                a[1] + (b[1] - a[1]) * k,
                a[2] + (b[2] - a[2]) * k,
            ]
        },
    );
    c.image()
}

/// Ground option C's painted band: hazy at the horizon (the top row), darker earth toward the
/// viewer, with soft horizontal streaks.
pub fn band() -> Image {
    let mut c = Canvas::new(64, 256);
    let (haze, mid, near) = (rgb(118, 106, 96), rgb(92, 80, 52), rgb(58, 50, 30));
    c.paint(
        |_, _| 1.0,
        |x, y| {
            let t = pw(y / 256.0, 0.6);
            let (a, b, k) = if t < 0.25 {
                (haze, mid, t / 0.25)
            } else {
                (mid, near, (t - 0.25) / 0.75)
            };
            let streak = 1.0 + 0.08 * (smooth_noise(x * 0.2, y, 3.0, 11) - 0.5);
            [
                (a[0] + (b[0] - a[0]) * k) * streak,
                (a[1] + (b[1] - a[1]) * k) * streak,
                (a[2] + (b[2] - a[2]) * k) * streak,
            ]
        },
    );
    c.image()
}

/// A far treeline's silhouette: an uneven crown edge, solid below.
pub fn treeline() -> Image {
    let (w, h) = (1024, 96);
    let mut c = Canvas::new(w, h);
    let col = rgb(46, 52, 66);
    c.paint(
        |x, y| {
            let crowns =
                20.0 + 30.0 * smooth_noise(x, 0.0, 9.0, 3) + 14.0 * smooth_noise(x, 0.0, 37.0, 4);
            cover(crowns - y)
        },
        |x, y| shade(col, 0.15, smooth_noise(x, y, 4.0, 5)),
    );
    c.image()
}

/// An eastern white pine: a straight trunk and layered tiers.
pub fn pine() -> Image {
    let mut c = Canvas::new(96, 192);
    c.rect(44.0, 60.0, 52.0, 192.0, rgb(84, 60, 44), 0.4);
    let green = rgb(38, 66, 46);
    for (i, top) in [8.0f32, 34.0, 62.0, 92.0, 120.0].iter().enumerate() {
        let half = 14.0 + 7.0 * i as f32;
        let bottom = top + 40.0;
        c.triangle(
            [(48.0, *top), (48.0 + half, bottom), (48.0 - half, bottom)],
            green,
            0.5,
            20 + i as u32,
        );
        // A lighter edge where the dusk catches the tier.
        c.triangle(
            [
                (48.0, top + 3.0),
                (48.0 + half * 0.9, bottom - 2.0),
                (48.0 + half * 0.6, bottom - 1.0),
            ],
            rgb(58, 88, 60),
            0.4,
            30 + i as u32,
        );
    }
    c.image()
}

/// An oak in November: a forked trunk and a ragged crown of brown and rust leaves.
pub fn oak() -> Image {
    let mut c = Canvas::new(128, 160);
    let bark = rgb(74, 58, 46);
    c.rect(58.0, 70.0, 70.0, 160.0, bark, 0.4);
    c.line((64.0, 90.0), (36.0, 52.0), 6.0, bark);
    c.line((64.0, 96.0), (96.0, 50.0), 6.0, bark);
    let leaves = [
        rgb(150, 82, 34),
        rgb(170, 112, 44),
        rgb(122, 64, 32),
        rgb(140, 96, 52),
    ];
    let blobs = [
        (40.0, 50.0, 26.0, 22.0),
        (88.0, 46.0, 28.0, 24.0),
        (64.0, 30.0, 30.0, 22.0),
        (24.0, 70.0, 16.0, 14.0),
        (104.0, 72.0, 18.0, 14.0),
        (64.0, 62.0, 24.0, 16.0),
    ];
    for (i, (x, y, rx, ry)) in blobs.iter().enumerate() {
        let col = leaves[i % leaves.len()];
        c.paint(
            |px, py| {
                let ragged = 1.0 + 0.25 * (smooth_noise(px, py, 4.0, 40 + i as u32) - 0.5);
                let (dx, dy) = ((px - x) / rx, (py - y) / ry);
                cover(((dx * dx + dy * dy).sqrt() - ragged) * rx.min(*ry))
            },
            |px, py| shade(col, 0.6, noise(px, py, 50 + i as u32)),
        );
    }
    c.image()
}

/// A tuft of dry November grass.
pub fn tuft() -> Image {
    let mut c = Canvas::new(32, 24);
    for i in 0..9 {
        let x = 6.0 + i as f32 * 2.5;
        let lean = (noise(i as f32, 0.0, 60) - 0.5) * 10.0;
        let top = 2.0 + noise(i as f32, 1.0, 61) * 8.0;
        let col = if i % 3 == 0 {
            rgb(132, 120, 70)
        } else {
            rgb(164, 148, 92)
        };
        c.line((x, 24.0), (x + lean, top), 1.6, col);
    }
    c.image()
}

/// A field stone.
pub fn stone() -> Image {
    let mut c = Canvas::new(32, 20);
    c.ellipse((16.0, 12.0), (14.0, 8.0), rgb(112, 108, 102), 0.3, 70);
    c.ellipse((13.0, 9.0), (8.0, 4.0), rgb(140, 136, 128), 0.2, 71);
    c.image()
}

/// A white-tailed deer from the side, facing left.
pub fn deer() -> Image {
    let mut c = Canvas::new(96, 80);
    let coat = rgb(128, 88, 56);
    let dark = rgb(92, 62, 40);
    for (x0, x1) in [(30.0, 33.0), (37.0, 40.0), (64.0, 67.0), (71.0, 74.0)] {
        c.rect(x0, 40.0, x1, 80.0, dark, 0.2);
    }
    c.ellipse((52.0, 38.0), (26.0, 12.0), coat, 0.3, 80);
    c.line((32.0, 34.0), (22.0, 16.0), 9.0, coat);
    c.ellipse((18.0, 14.0), (8.0, 5.0), coat, 0.2, 81);
    c.ellipse((10.0, 15.0), (3.0, 2.5), rgb(40, 30, 24), 0.0, 82);
    c.ellipse((22.0, 8.0), (2.5, 4.0), coat, 0.2, 83);
    c.ellipse((78.0, 32.0), (3.0, 5.0), rgb(236, 230, 220), 0.1, 84);
    c.ellipse((52.0, 44.0), (16.0, 4.0), rgb(196, 170, 140), 0.2, 85);
    c.image()
}

/// A wild turkey from the side, facing right.
pub fn turkey() -> Image {
    let mut c = Canvas::new(48, 48);
    let bronze = rgb(78, 60, 40);
    c.rect(22.0, 34.0, 23.5, 48.0, rgb(150, 110, 90), 0.0);
    c.rect(27.0, 34.0, 28.5, 48.0, rgb(150, 110, 90), 0.0);
    c.ellipse((12.0, 24.0), (10.0, 14.0), rgb(62, 48, 34), 0.5, 90);
    c.ellipse((24.0, 28.0), (13.0, 10.0), bronze, 0.6, 91);
    c.line((32.0, 24.0), (38.0, 10.0), 4.0, bronze);
    c.ellipse((39.0, 9.0), (3.0, 3.0), rgb(170, 186, 210), 0.0, 92);
    c.ellipse((40.0, 14.0), (1.6, 3.0), rgb(190, 40, 36), 0.0, 93);
    c.image()
}

/// A small campfire: logs and a flame (painted bright; it glows and lights the scene).
pub fn fire() -> Image {
    let mut c = Canvas::new(32, 40);
    c.line((4.0, 36.0), (28.0, 32.0), 4.0, rgb(70, 46, 30));
    c.line((4.0, 32.0), (28.0, 37.0), 4.0, rgb(84, 56, 36));
    c.paint(
        |x, y| {
            let t = ((y - 4.0) / 30.0).clamp(0.0, 1.0);
            let half = 11.0 * pw(t, 0.8) * (1.0 - 0.4 * t * t);
            cover((x - 16.0).abs() - half + 0.3 * (smooth_noise(x, y, 3.0, 95) - 0.5) * 4.0)
                * (if y > 34.0 { 0.0 } else { 1.0 })
        },
        |x, y| {
            let t = ((y - 4.0) / 30.0).clamp(0.0, 1.0);
            let core = 1.0 - ((x - 16.0).abs() / 8.0).min(1.0);
            let r = 1.0;
            let g = 0.45 + 0.5 * core * t;
            let b = 0.12 + 0.5 * core * t * t;
            [r, g, b]
        },
    );
    c.image()
}

/// A white disc with a soft edge: the floor plan's footprints.
pub fn disc() -> Image {
    let mut c = Canvas::new(64, 64);
    c.ellipse((32.0, 32.0), (30.0, 30.0), [1.0, 1.0, 1.0], 0.0, 0);
    c.image()
}

/// A plain white texel block.
pub fn white() -> Image {
    Image::new((4, 4), vec![255; 64]).expect("4 by 4")
}

/// `x` to the power `y` through the engine's pinned maths (std's `powf` is banned).
pub fn pw(x: f32, y: f32) -> f32 {
    engine_core::math::pow(x as f64, y as f64) as f32
}
