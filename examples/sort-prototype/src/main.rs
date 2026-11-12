//! M4 step 3, research prototype 11 (`DECISIONS.md`, "Node's exit crash, and M4's sorting
//! prototype"; `docs/design/g-depth-animation.md`, M4-Q5): a throwaway measurement, not shipped.
//!
//! `cargo run -p sort-prototype --release` draws two scenes three ways on this machine's GPU and
//! compares each, pixel by pixel, with a CPU reference that sorts every fragment by its exact depth:
//!
//! - **A, painter's sort:** every object drawn back to front by one key, the depth at its foot (the
//!   nearest point of its base), all blended (the engine's policy today).
//! - **A-split:** the same, with long objects cut into 32-pixel strips in the art, each keyed by its
//!   own foot (the owner's Nov 9 rule: "long objects are split in the art").
//! - **B, depth buffer plus sorted translucency:** opaque cores (alpha at least 0.98) write depth
//!   front to back, then everything else is drawn back to front by the same key with the depth test
//!   on and depth writes off.
//!
//! Sprites are made in code with soft 1.5-pixel edges, packed in one atlas, drawn texel for texel
//! (no filtering), each piece a flat card whose depth is planar across it: upright figures have one
//! depth, a counter's top surface recedes, a bench running into the room changes depth along its
//! length. The kitchen is a three-quarter room (counters, cooks, pots with steam, a diagonal
//! bench); the hunt is a depth field (trees, bushes, deer, grass tufts, hunters, a fog band).
//!
//! It reports wrong pixels against the reference, a draw-call model (one draw per run of pieces on
//! the same atlas page), GPU time at 1080p (the scene tiled 3 by 3) and depth-target memory, writes
//! every image and difference map to `target/sort-prototype/`, and prints the report.

use engine_render::gpu::{Gpu, Target, format_bytes, read_pixels};
use engine_render::image::Image;
use engine_render::wgpu;
use std::future::Future;

const W: u32 = 640;
const H: u32 = 360;
/// Alpha at or above this is an opaque core: B writes its depth.
const CORE: f32 = 0.98;
/// A pixel is wrong when a channel is this many levels off the reference.
const WRONG: u8 = 24;
const ATLAS: u32 = 1024;
const STRIP: f32 = 32.0;
const CLEAR: [u8; 4] = [38, 34, 30, 255];

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

fn device() -> Result<Gpu, String> {
    let mut last = String::from("no backends to try");
    for backends in engine_host::hdr_output::native_backends(cfg!(windows)) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }));
        match adapter {
            Ok(adapter) => return block_on(Gpu::new(adapter)),
            Err(e) => last = format!("no GPU adapter on {backends:?}: {e}"),
        }
    }
    Err(last)
}

// ---------------------------------------------------------------------------------------------
// Art.

/// One atlas, filled shelf by shelf; texels premultiplied 8-bit.
struct Atlas {
    rgba: Vec<u8>,
    /// Each image's top-left texel and size.
    rects: Vec<(u32, u32, u32, u32)>,
    x: u32,
    y: u32,
    row: u32,
}

impl Atlas {
    fn new() -> Atlas {
        Atlas {
            rgba: vec![0; (ATLAS * ATLAS * 4) as usize],
            rects: Vec::new(),
            x: 0,
            y: 0,
            row: 0,
        }
    }

    /// Adds a `w`×`h` image whose texel centre (x, y) has straight colour and alpha `f(x, y)`.
    fn add(&mut self, w: u32, h: u32, f: impl Fn(f32, f32) -> [f32; 4]) -> usize {
        if self.x + w > ATLAS {
            self.y += self.row + 2;
            self.x = 0;
            self.row = 0;
        }
        assert!(self.y + h <= ATLAS, "the atlas is full");
        for ty in 0..h {
            for tx in 0..w {
                let [r, g, b, a] = f(tx as f32 + 0.5, ty as f32 + 0.5);
                let a = a.clamp(0.0, 1.0);
                let i = (((self.y + ty) * ATLAS + self.x + tx) * 4) as usize;
                let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                self.rgba[i..i + 4].copy_from_slice(&[q(r * a), q(g * a), q(b * a), q(a)]);
            }
        }
        self.rects.push((self.x, self.y, w, h));
        self.x += w + 2;
        self.row = self.row.max(h);
        self.rects.len() - 1
    }

    fn texel(&self, x: u32, y: u32) -> [u8; 4] {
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

struct Kinds {
    figures: [usize; 3],
    counter: usize,
    bench: usize,
    pot: usize,
    steam: usize,
    shelf: usize,
    tree: usize,
    tuft: usize,
    deer: usize,
    bush: usize,
    fog: usize,
}

fn art(atlas: &mut Atlas) -> Kinds {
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
    let pot = atlas.add(20, 16, |x, y| {
        let c = rgb(70, 70, 78);
        [
            c[0],
            c[1],
            c[2],
            cover(rounded_box((x, y), (10.0, 9.0), (9.0, 6.5), 3.0)),
        ]
    });
    let steam = atlas.add(28, 40, |x, y| {
        let (u, v) = ((x - 14.0) / 14.0, (y - 20.0) / 20.0);
        let r = (u * u + v * v).sqrt();
        let fall = (1.0 - r).max(0.0);
        let a = 0.55 * fall * fall;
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

// ---------------------------------------------------------------------------------------------
// Scenes.

/// Depth (0 near, 1 far) of the floor at screen row `y` in the three-quarter view.
fn depth_at(y: f32) -> f32 {
    0.1 + 0.8 * (1.0 - y / 400.0)
}

/// A flat piece: a screen rectangle, its atlas texels, its depth plane (at its top-left, then the
/// change across its width and down its height), its painter's key and its atlas page.
#[derive(Clone, Copy, Debug)]
struct Piece {
    rect: [f32; 4],
    uv: [f32; 2],
    plane: [f32; 3],
    key: f32,
    page: u32,
}

impl Piece {
    fn depth(&self, u: f32, v: f32) -> f32 {
        self.plane[0] + self.plane[1] * u + self.plane[2] * v
    }
}

/// An object: its pieces, and whether it is long (split into strips by A-split).
struct Object {
    parts: Vec<Piece>,
    long: bool,
}

struct Builder<'a> {
    atlas: &'a Atlas,
    objects: Vec<Object>,
}

impl Builder<'_> {
    fn part(
        &self,
        kind: usize,
        at: (f32, f32),
        rows: (u32, u32),
        plane: [f32; 3],
        page: u32,
    ) -> Piece {
        let (ax, ay, w, _) = self.atlas.rects[kind];
        Piece {
            rect: [
                at.0,
                at.1 + rows.0 as f32,
                w as f32,
                (rows.1 - rows.0) as f32,
            ],
            uv: [ax as f32, (ay + rows.0) as f32],
            plane,
            key: 0.0,
            page,
        }
    }

    /// An upright card standing with its foot on screen row `foot` (or at `depth`).
    fn upright(&mut self, kind: usize, at: (f32, f32), depth: f32, page: u32) {
        self.upright_keyed(kind, at, depth, depth, page);
    }

    /// An upright card at `depth` whose painter's key is `key`.
    fn upright_keyed(&mut self, kind: usize, at: (f32, f32), depth: f32, key: f32, page: u32) {
        let h = self.atlas.rects[kind].3;
        let mut p = self.part(kind, at, (0, h), [depth, 0.0, 0.0], page);
        p.key = key;
        self.objects.push(Object {
            parts: vec![p],
            long: false,
        });
    }

    fn standing(&mut self, kind: usize, x: f32, foot: f32, page: u32) {
        let h = self.atlas.rects[kind].3 as f32;
        self.upright(kind, (x, foot - h), depth_at(foot), page);
    }

    /// A counter at `at`: its top surface (20 rows) recedes from its front edge back, its front
    /// face (20 rows) stands at its base.
    fn counter(&mut self, kind: usize, at: (f32, f32)) {
        let base = at.1 + 40.0;
        let near = depth_at(base);
        let top = self.part(
            kind,
            at,
            (0, 20),
            [depth_at(at.1 + 20.0), 0.0, near - depth_at(at.1 + 20.0)],
            1,
        );
        let face = self.part(kind, at, (20, 40), [near, 0.0, 0.0], 1);
        let parts = vec![Piece { key: near, ..top }, Piece { key: near, ..face }];
        self.objects.push(Object { parts, long: true });
    }

    /// The bench at `at`: its base runs from row at.1 + 69 at its left to 40 rows higher at its
    /// right, so its depth changes along its length; keyed by its nearest point, its left foot.
    fn bench(&mut self, kind: usize, at: (f32, f32)) {
        let left = depth_at(at.1 + 69.0);
        let right = depth_at(at.1 + 29.0);
        let mut p = self.part(kind, at, (0, 70), [left, right - left, 0.0], 1);
        p.key = left;
        self.objects.push(Object {
            parts: vec![p],
            long: true,
        });
    }

    /// The pieces each method draws: whole objects, or long ones cut into strips, each keyed by
    /// the nearest point of its own base.
    fn pieces(&self, split: bool) -> Vec<Piece> {
        let mut out = Vec::new();
        for o in &self.objects {
            if !(split && o.long) {
                out.extend(o.parts.iter().copied());
                continue;
            }
            let w = o.parts[0].rect[2];
            let strips = (w / STRIP).ceil() as u32;
            for s in 0..strips {
                let (u0, u1) = (s as f32 * STRIP / w, ((s + 1) as f32 * STRIP / w).min(1.0));
                let bottom = o.parts.last().unwrap();
                let key = bottom.depth(u0, 1.0).min(bottom.depth(u1, 1.0));
                for p in &o.parts {
                    out.push(Piece {
                        rect: [p.rect[0] + u0 * w, p.rect[1], (u1 - u0) * w, p.rect[3]],
                        uv: [p.uv[0] + u0 * w, p.uv[1]],
                        plane: [p.depth(u0, 0.0), p.plane[1] * (u1 - u0), p.plane[2]],
                        key,
                        page: p.page,
                    });
                }
            }
        }
        out
    }
}

/// A deterministic stream of numbers in [0, 1).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32) / (1u64 << 24) as f32
    }
}

/// The kitchen. `rooted`: each pot and its steam drawn just after their counter, as a sort root
/// (`Scene::set_sort_root` and draw orders) would; otherwise keyed by their own feet.
fn kitchen<'a>(atlas: &'a Atlas, k: &Kinds, rooted: bool) -> Builder<'a> {
    let mut b = Builder {
        atlas,
        objects: Vec::new(),
    };
    b.upright(k.shelf, (0.0, 0.0), depth_at(60.0), 1);
    // A cook behind the back counter (its footprint runs from floor row 80 to 100), feet hidden.
    b.standing(k.figures[0], 100.0, 76.0, 0);
    b.counter(k.counter, (40.0, 60.0));
    b.counter(k.counter, (300.0, 60.0));
    // Three cooks behind the island, the island, pots with steam on it.
    for (i, x) in [220.0, 300.0, 430.0].into_iter().enumerate() {
        b.standing(k.figures[i % 3], x, 200.0, 0);
    }
    b.counter(k.counter, (200.0, 190.0));
    b.counter(k.counter, (392.0, 190.0));
    for x in [240.0, 330.0, 470.0] {
        // A pot's bottom on screen row 206 of the top surface stands on the floor at row 226.
        let d = depth_at(226.0);
        let after = depth_at(230.0);
        let (pot_key, steam_key) = if rooted {
            (after - 0.0005, after - 0.0006)
        } else {
            (d, d - 0.001)
        };
        b.upright_keyed(k.pot, (x, 190.0), d, pot_key, 1);
        b.upright_keyed(k.steam, (x - 4.0, 154.0), d - 0.001, steam_key, 2);
    }
    // A cook at the island's end, just in front of it.
    b.standing(k.figures[1], 572.0, 235.0, 0);
    // Cooks in front.
    b.standing(k.figures[2], 260.0, 290.0, 0);
    b.standing(k.figures[0], 400.0, 290.0, 0);
    b.standing(k.figures[1], 470.0, 300.0, 0);
    // The bench running into the room, a cook behind its near end and one beside its far end,
    // in front of it there.
    b.standing(k.figures[0], 60.0, 310.0, 0);
    b.bench(k.bench, (40.0, 270.0));
    b.standing(k.figures[2], 140.0, 322.0, 0);
    b.standing(k.figures[1], 172.0, 318.0, 0);
    b
}

fn hunt<'a>(atlas: &'a Atlas, k: &Kinds) -> Builder<'a> {
    let mut b = Builder {
        atlas,
        objects: Vec::new(),
    };
    let mut items: Vec<(usize, f32, f32, u32)> = Vec::new();
    for (x, foot) in [
        (40.0, 150.0),
        (300.0, 165.0),
        (520.0, 180.0),
        (150.0, 220.0),
        (430.0, 260.0),
        (590.0, 330.0),
    ] {
        items.push((k.tree, x, foot, 1));
    }
    for (x, foot) in [
        (90.0, 190.0),
        (380.0, 240.0),
        (220.0, 300.0),
        (500.0, 350.0),
    ] {
        items.push((k.bush, x, foot, 1));
    }
    for (x, foot) in [(200.0, 210.0), (340.0, 250.0), (470.0, 285.0)] {
        items.push((k.deer, x, foot, 0));
    }
    items.push((k.figures[1], 120.0, 330.0, 0));
    items.push((k.figures[0], 300.0, 352.0, 0));
    let mut r = Lcg(7);
    for _ in 0..60 {
        let foot = 140.0 + r.next() * 220.0;
        items.push((k.tuft, r.next() * 620.0, foot, 1));
    }
    // Far to near, as a level would list them; ties keep this order.
    items.sort_by(|a, b| a.2.total_cmp(&b.2));
    let fog_foot = 200.0;
    let mut fog_done = false;
    for (kind, x, foot, page) in items {
        if !fog_done && foot > fog_foot {
            b.upright(k.fog, (0.0, 140.0), depth_at(fog_foot), 2);
            fog_done = true;
        }
        b.standing(kind, x, foot, page);
    }
    b
}

// ---------------------------------------------------------------------------------------------
// The CPU reference: every fragment of every piece, sorted far to near by its own depth.

fn reference(atlas: &Atlas, pieces: &[Piece]) -> Vec<u8> {
    let mut frags: Vec<Vec<(f32, usize, [u8; 4])>> = vec![Vec::new(); (W * H) as usize];
    for (n, p) in pieces.iter().enumerate() {
        for_each_texel(atlas, p, |x, y, d, t| {
            frags[(y * W + x) as usize].push((d, n, t))
        });
    }
    let mut out = vec![0u8; (W * H * 4) as usize];
    for (i, list) in frags.iter_mut().enumerate() {
        list.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut dst = CLEAR.map(|c| c as f32 / 255.0);
        for (_, _, t) in list.iter() {
            let s = t.map(|c| c as f32 / 255.0);
            for c in 0..4 {
                dst[c] = ((s[c] + dst[c] * (1.0 - s[3])) * 255.0).round() / 255.0;
            }
        }
        for c in 0..4 {
            out[i * 4 + c] = (dst[c] * 255.0).round() as u8;
        }
    }
    out
}

/// Calls `f(x, y, depth, texel)` for each covered pixel of `p` inside the view, at pixel centres,
/// with the same depth the GPU interpolates.
fn for_each_texel(atlas: &Atlas, p: &Piece, mut f: impl FnMut(u32, u32, f32, [u8; 4])) {
    let [x0, y0, w, h] = p.rect;
    // A pixel is covered when its centre lies in [start, end), as the GPU rasterizes.
    let span = |a: f32, len: f32, max: u32| {
        ((a - 0.5).ceil().max(0.0) as i32)..((a + len - 0.5).ceil().min(max as f32) as i32)
    };
    for py in span(y0, h, H) {
        for px in span(x0, w, W) {
            let (cx, cy) = (px as f32 + 0.5 - x0, py as f32 + 0.5 - y0);
            let t = atlas.texel((p.uv[0] + cx).floor() as u32, (p.uv[1] + cy).floor() as u32);
            if t[3] > 0 {
                f(px as u32, py as u32, p.depth(cx / w, cy / h), t);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The GPU.

const SHADER: &str = r#"
struct View { size: vec2f, pad: vec2f };
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct In {
    @location(0) rect: vec4f,
    @location(1) uv_plane: vec4f,   // uv origin, then d0
    @location(2) slopes: vec4f,     // du, dv
};
struct Out {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex fn vs(@builtin(vertex_index) i: u32, p: In) -> Out {
    var corners = array<vec2f, 6>(vec2f(0, 0), vec2f(1, 0), vec2f(0, 1), vec2f(1, 0), vec2f(1, 1), vec2f(0, 1));
    let c = corners[i];
    let px = p.rect.xy + p.rect.zw * c;
    let depth = p.uv_plane.z + p.slopes.x * c.x + p.slopes.y * c.y;
    var o: Out;
    o.pos = vec4f(px.x / view.size.x * 2.0 - 1.0, 1.0 - px.y / view.size.y * 2.0, depth, 1.0);
    o.uv = p.uv_plane.xy + p.rect.zw * c;
    return o;
}

fn texel(uv: vec2f) -> vec4f {
    return textureLoad(atlas, vec2i(floor(uv)), 0);
}

@fragment fn fs_all(o: Out) -> @location(0) vec4f {
    let c = texel(o.uv);
    if (c.a <= 0.0) { discard; }
    return c;
}

@fragment fn fs_core(o: Out) -> @location(0) vec4f {
    let c = texel(o.uv);
    if (c.a < CORE) { discard; }
    return c;
}

@fragment fn fs_rim(o: Out) -> @location(0) vec4f {
    let c = texel(o.uv);
    if (c.a >= CORE || c.a <= 0.0) { discard; }
    return c;
}
"#;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Method {
    A,
    ASplit,
    B,
}

struct Gpus {
    painter: wgpu::RenderPipeline,
    core: wgpu::RenderPipeline,
    rim: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    atlas: wgpu::TextureView,
}

fn pipelines(gpu: &Gpu, atlas: &Atlas) -> Gpus {
    let device = &gpu.device;
    let source = SHADER.replace("CORE", &format!("{CORE:?}"));
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("sort prototype"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
    let buffers = [Some(wgpu::VertexBufferLayout {
        array_stride: 48,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &attributes,
    })];
    let blend = wgpu::ColorTargetState {
        format: FORMAT,
        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    };
    let make = |entry: &str, depth: Option<wgpu::DepthStencilState>| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entry),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(blend.clone())],
            }),
            primitive: Default::default(),
            depth_stencil: depth,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    };
    let depth = |write: bool, compare: wgpu::CompareFunction| wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(write),
        depth_compare: Some(compare),
        stencil: Default::default(),
        bias: Default::default(),
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("atlas"),
        size: wgpu::Extent3d {
            width: ATLAS,
            height: ATLAS,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue.write_texture(
        texture.as_image_copy(),
        &atlas.rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(ATLAS * 4),
            rows_per_image: None,
        },
        texture.size(),
    );
    Gpus {
        painter: make("fs_all", None),
        core: make("fs_core", Some(depth(true, wgpu::CompareFunction::Less))),
        rim: make(
            "fs_rim",
            Some(depth(false, wgpu::CompareFunction::LessEqual)),
        ),
        layout,
        atlas: texture.create_view(&Default::default()),
    }
}

fn instances(pieces: &[&Piece]) -> Vec<f32> {
    pieces
        .iter()
        .flat_map(|p| {
            [
                p.rect[0], p.rect[1], p.rect[2], p.rect[3], p.uv[0], p.uv[1], p.plane[0], 0.0,
                p.plane[1], p.plane[2], 0.0, 0.0,
            ]
        })
        .collect()
}

/// The pieces in painter's order (far first; ties in list order), and in front-to-back order.
fn back_to_front(pieces: &[Piece]) -> Vec<&Piece> {
    let mut v: Vec<&Piece> = pieces.iter().collect();
    v.sort_by(|a, b| b.key.total_cmp(&a.key));
    v
}

/// The draws in a pass drawing `order`: one per run of pieces on the same atlas page.
fn runs(order: &[&Piece]) -> usize {
    order.windows(2).filter(|w| w[0].page != w[1].page).count() + usize::from(!order.is_empty())
}

/// One method's frame: the encoder's work into `color` (and `depth` for B).
struct Frame {
    buffers: Vec<(wgpu::Buffer, u32)>,
    bind: wgpu::BindGroup,
}

fn frame(
    gpu: &Gpu,
    g: &Gpus,
    size: (u32, u32),
    method: Method,
    pieces: &[Piece],
) -> (Frame, usize) {
    use wgpu::util::DeviceExt;
    let device = &gpu.device;
    let view = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: &[size.0 as f32, size.1 as f32, 0.0, 0.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<u8>>(),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &g.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: view.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&g.atlas),
            },
        ],
    });
    let buffer = |order: &[&Piece]| {
        let data = instances(order);
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        (
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: &bytes,
                usage: wgpu::BufferUsages::VERTEX,
            }),
            order.len() as u32,
        )
    };
    let back = back_to_front(pieces);
    let (buffers, draws) = match method {
        Method::A | Method::ASplit => (vec![buffer(&back)], runs(&back)),
        Method::B => {
            let mut front: Vec<&Piece> = back.clone();
            front.reverse();
            let mut binned = front.clone();
            binned.sort_by_key(|p| p.page);
            let pages = runs(&binned);
            (vec![buffer(&front), buffer(&back)], pages + runs(&back))
        }
    };
    (Frame { buffers, bind }, draws)
}

fn encode(
    gpu: &Gpu,
    g: &Gpus,
    f: &Frame,
    method: Method,
    color: &wgpu::TextureView,
    depth: &wgpu::TextureView,
) -> wgpu::CommandBuffer {
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    let clear = CLEAR.map(|c| c as f64 / 255.0);
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sort prototype"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: clear[0],
                        g: clear[1],
                        b: clear[2],
                        a: clear[3],
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: (method == Method::B).then_some(
                wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                },
            ),
            ..Default::default()
        });
        pass.set_bind_group(0, &f.bind, &[]);
        match method {
            Method::A | Method::ASplit => {
                pass.set_pipeline(&g.painter);
                pass.set_vertex_buffer(0, f.buffers[0].0.slice(..));
                pass.draw(0..6, 0..f.buffers[0].1);
            }
            Method::B => {
                pass.set_pipeline(&g.core);
                pass.set_vertex_buffer(0, f.buffers[0].0.slice(..));
                pass.draw(0..6, 0..f.buffers[0].1);
                pass.set_pipeline(&g.rim);
                pass.set_vertex_buffer(0, f.buffers[1].0.slice(..));
                pass.draw(0..6, 0..f.buffers[1].1);
            }
        }
    }
    encoder.finish()
}

fn targets(gpu: &Gpu, size: (u32, u32)) -> (Target, wgpu::TextureView) {
    let make = |format, usage| {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let color = make(
        FORMAT,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let depth = make(DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT);
    let view = color.create_view(&Default::default());
    (
        Target {
            texture: color,
            view,
            size,
        },
        depth.create_view(&Default::default()),
    )
}

// ---------------------------------------------------------------------------------------------
// Measuring.

struct Row {
    scene: &'static str,
    method: Method,
    wrong: usize,
    draws: usize,
    pieces: usize,
}

fn wrong_pixels(a: &[u8], b: &[u8]) -> (usize, Vec<u8>) {
    let mut map = vec![0u8; a.len()];
    let mut n = 0;
    for i in (0..a.len()).step_by(4) {
        let off = (0..3).any(|c| a[i + c].abs_diff(b[i + c]) > WRONG);
        let grey = ((b[i] as u32 + b[i + 1] as u32 + b[i + 2] as u32) / 6) as u8;
        let px = if off {
            n += 1;
            [255, 40, 40, 255]
        } else {
            [grey, grey, grey, 255]
        };
        map[i..i + 4].copy_from_slice(&px);
    }
    (n, map)
}

fn save(dir: &std::path::Path, name: &str, size: (u32, u32), rgba: Vec<u8>) -> Result<(), String> {
    let png = Image::new(size, rgba)?.encode_png()?;
    std::fs::write(dir.join(name), png).map_err(|e| e.to_string())
}

/// Median milliseconds a frame over `rounds` rounds of `frames` frames, each round timed between
/// two waits for the GPU.
fn time(
    gpu: &Gpu,
    g: &Gpus,
    f: &Frame,
    method: Method,
    target: &Target,
    depth: &wgpu::TextureView,
) -> f64 {
    let (frames, rounds) = (200, 5);
    for _ in 0..20 {
        gpu.queue
            .submit([encode(gpu, g, f, method, &target.view, depth)]);
    }
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let mut times: Vec<f64> = (0..rounds)
        .map(|_| {
            let start = std::time::Instant::now();
            for _ in 0..frames {
                gpu.queue
                    .submit([encode(gpu, g, f, method, &target.view, depth)]);
            }
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            start.elapsed().as_secs_f64() * 1000.0 / frames as f64
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[rounds / 2]
}

/// The scene tiled 3 by 3 into 1920×1080, each tile `layers` deep (each copy 3 pixels right, 2
/// down and nearer, for overdraw).
fn tiled(pieces: &[Piece], layers: u32) -> Vec<Piece> {
    let mut out = Vec::new();
    for layer in 0..layers {
        let (lx, ly, ld) = (
            layer as f32 * 3.0,
            layer as f32 * 2.0,
            layer as f32 * 0.00001,
        );
        for ty in 0..3 {
            for tx in 0..3 {
                out.extend(pieces.iter().map(|p| Piece {
                    rect: [
                        p.rect[0] + (tx * W) as f32 + lx,
                        p.rect[1] + (ty * H) as f32 + ly,
                        p.rect[2],
                        p.rect[3],
                    ],
                    // Lower tiles stand nearer, so the keys stay consistent with the depths.
                    plane: [p.plane[0] - ty as f32 * 0.0001 - ld, p.plane[1], p.plane[2]],
                    key: p.key - ty as f32 * 0.0001 - ld,
                    ..*p
                }));
            }
        }
    }
    out
}

fn run() -> Result<String, String> {
    let gpu = device()?;
    let mut atlas = Atlas::new();
    let kinds = art(&mut atlas);
    let g = pipelines(&gpu, &atlas);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sort-prototype");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (target, depth) = targets(&gpu, (W, H));
    let (big, big_depth) = targets(&gpu, (3 * W, 3 * H));
    let mut rows = Vec::new();
    let mut timing = Vec::new();
    for (name, builder) in [
        ("kitchen", kitchen(&atlas, &kinds, false)),
        ("kitchen-rooted", kitchen(&atlas, &kinds, true)),
        ("hunt", hunt(&atlas, &kinds)),
    ] {
        let whole = builder.pieces(false);
        let truth = reference(&atlas, &whole);
        save(
            &dir,
            &format!("{name}-reference.png"),
            (W, H),
            truth.clone(),
        )?;
        for method in [Method::A, Method::ASplit, Method::B] {
            let pieces = builder.pieces(method == Method::ASplit);
            let (f, draws) = frame(&gpu, &g, (W, H), method, &pieces);
            gpu.queue
                .submit([encode(&gpu, &g, &f, method, &target.view, &depth)]);
            let rgba = block_on(read_pixels(&gpu, &target))?;
            let (wrong, map) = wrong_pixels(&rgba, &truth);
            let tag = format!("{method:?}").to_lowercase();
            save(&dir, &format!("{name}-{tag}.png"), (W, H), rgba)?;
            save(&dir, &format!("{name}-{tag}-wrong.png"), (W, H), map)?;
            rows.push(Row {
                scene: name,
                method,
                wrong,
                draws,
                pieces: pieces.len(),
            });
            for layers in [1, 8] {
                let big_pieces = tiled(&pieces, layers);
                let (bf, big_draws) = frame(&gpu, &g, (3 * W, 3 * H), method, &big_pieces);
                let ms = time(&gpu, &g, &bf, method, &big, &big_depth);
                timing.push((name, method, layers, big_pieces.len(), big_draws, ms));
            }
        }
    }
    let mut report = String::from("# M4 sorting prototype (research prototype 11)\n\n");
    report += &format!(
        "Wrong pixels: a channel more than {WRONG} levels off the CPU reference, which sorts every fragment by its exact depth, of {} pixels at {W}x{H}.\n\n",
        W * H
    );
    report +=
        "| Scene | Method | Pieces | Draws | Wrong pixels |\n| --- | --- | --- | --- | --- |\n";
    for r in &rows {
        report += &format!(
            "| {} | {:?} | {} | {} | {} ({:.2}%) |\n",
            r.scene,
            r.method,
            r.pieces,
            r.draws,
            r.wrong,
            r.wrong as f64 * 100.0 / (W * H) as f64
        );
    }
    report += &format!(
        "\nGPU time at {}x{} (each scene tiled 3 by 3, and 8 copies deep for overdraw), median of 5 rounds of 200 frames timed between waits, on {}:\n\n| Scene | Method | Layers | Pieces | Draws | ms a frame |\n| --- | --- | --- | --- | --- | --- |\n",
        3 * W,
        3 * H,
        gpu.adapter.get_info().name
    );
    for (name, method, layers, pieces, draws, ms) in &timing {
        report += &format!("| {name} | {method:?} | {layers} | {pieces} | {draws} | {ms:.3} |\n");
    }
    report += "\nDepth-target memory at 1920x1080 (one shared target, `gpu::format_bytes`):\n\n| Format | 1 sample | 4 samples |\n| --- | --- | --- |\n";
    for (label, format) in [
        ("Depth16Unorm", wgpu::TextureFormat::Depth16Unorm),
        ("Depth24Plus", wgpu::TextureFormat::Depth24Plus),
        ("Depth32Float", wgpu::TextureFormat::Depth32Float),
    ] {
        // format_bytes gives Depth24Plus no size (it has no fixed one): counted at 4 bytes.
        let bytes = match format {
            wgpu::TextureFormat::Depth24Plus => 1920 * 1080 * 4,
            _ => format_bytes(format, (1920, 1080), 1, 1),
        };
        let one = bytes as f64 / 1e6;
        report += &format!("| {label} | {one:.1} MB | {:.1} MB |\n", one * 4.0);
    }
    report += "\nDepth24Plus has no fixed size in WebGPU; counted at 4 bytes a texel, as most drivers store it. `gpu::format_bytes` (and so `texture_bytes`) counts it as 0 bytes.\n";
    std::fs::write(dir.join("report.md"), &report).map_err(|e| e.to_string())?;
    Ok(report)
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(report) => {
            println!("{report}");
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("FAILED: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
