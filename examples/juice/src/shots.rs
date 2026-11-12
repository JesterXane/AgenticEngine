//! Real renders of the juice scene on this machine's GPU: `cargo run -p juice --bin juice-shots
//! --release [<folder>]` renders the firework and the rain (`DECISIONS.md`, "3c step 3,
//! sub-emitters" and "3c step 4, collision and splats") at 2x
//! with 4x MSAA at several times, writes each into `target/juice` by default, and prints, for
//! each emitter, how many of the particles the CPU reference
//! ([`engine_render::particles::particle_in`]) puts in view the GPU drew there: a lit pixel at
//! each one's centre.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::particles::{fire_lights, particle_in, plan, ribbon_in};
use engine_render::renderer::Renderer;
use engine_render::wgpu;
use juice::{NAMES, ORIGINS, VIEW, chains, scene};
use std::future::Future;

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

#[cfg(not(target_arch = "wasm32"))]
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

/// A native tool: the web build compiles it (the check lints every target for wasm) but it has
/// no browser GPU to run on.
#[cfg(target_arch = "wasm32")]
fn device() -> Result<Gpu, String> {
    Err("a native tool; run it natively".into())
}

/// A drawn particle (`a` = `b`) or ribbon segment from `a` to `b`, in device pixels, `r` from
/// its line, and its brightest channel (0 to 1, the dimmer end's for a segment).
struct Shape {
    a: (f64, f64),
    b: (f64, f64),
    r: f64,
    bright: f32,
}

impl Shape {
    fn middle(&self) -> (f64, f64) {
        ((self.a.0 + self.b.0) / 2.0, (self.a.1 + self.b.1) / 2.0)
    }

    /// How far `p` is from its line.
    fn distance(&self, p: (f64, f64)) -> f64 {
        let (dx, dy) = (self.b.0 - self.a.0, self.b.1 - self.a.1);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((p.0 - self.a.0) * dx + (p.1 - self.a.1) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (x, y) = (self.a.0 + dx * t - p.0, self.a.1 + dy * t - p.1);
        (x * x + y * y).sqrt()
    }
}

/// Device pixels per world unit.
const SCALE: f64 = 2.0;
/// The moments shown: a shell rising, sparks out, embers falling.
const TIMES: [f64; 4] = [3.3, 3.75, 4.2, 4.6];
/// A centre counts as drawn when its brightest channel is at least this (of 255).
const LIT: u8 = 4;

fn run() -> Result<(), String> {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/juice".into());
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let gpu = device()?;
    println!("rendering on {}", gpu.adapter.get_info().name);
    let mut renderer = Renderer::with_samples(&gpu, 4)?;
    renderer.add_shape(&gpu, juice::GROUND, juice::ground())?;
    let size = ((VIEW.0 * SCALE) as u32, (VIEW.1 * SCALE) as u32);
    let target = Target::new(&gpu, size);
    let chains = chains();
    let levels: Vec<_> = chains.iter().map(|c| plan(c)).collect::<Result<_, _>>()?;
    let lit = |rgba: &[u8], x: usize, y: usize| {
        let i = 4 * (y * size.0 as usize + x);
        rgba[i..i + 3].iter().any(|&c| c >= LIT)
    };
    for time in TIMES {
        let (scene, nodes, blade) = scene(time);
        let frame = scene.frame(1.0, VIEW);
        renderer.render(&gpu, &frame, VIEW, &target, Color::BLACK);
        let rgba = block_on(read_rgba(&gpu, &target))?;
        let mut report = Vec::new();
        for ((((name, chain), levels), node), origin) in NAMES
            .iter()
            .zip(&chains)
            .zip(&levels)
            .zip(nodes)
            .zip(ORIGINS)
        {
            // What the CPU draws, in device pixels: each particle a dot (a segment from a point
            // to itself) and each ribbon piece its segments, with its drawn radius and
            // brightness.
            let device = |p: (f64, f64)| ((origin.0 + p.0) * SCALE, (origin.1 + p.1) * SCALE);
            let mut shapes: Vec<Shape> = Vec::new();
            for slot in 0..levels[0].slots {
                if chain[0].ribbon.is_some() {
                    let Some(points) = ribbon_in(chain, levels, slot, time) else {
                        continue;
                    };
                    for pair in points.windows(2) {
                        let (a, b) = (device(pair[0].position), device(pair[1].position));
                        // A segment of no length (a young trail's points at its birth) has no
                        // area and draws nothing.
                        if a == b {
                            continue;
                        }
                        let r = pair[0].width.max(pair[1].width) * SCALE / 2.0;
                        let c = [pair[0].color, pair[1].color];
                        let bright = c.iter().map(|c| c.r.max(c.g).max(c.b)).fold(1.0, f32::min);
                        shapes.push(Shape { a, b, r, bright });
                    }
                    continue;
                }
                let Some(p) = particle_in(chain, levels, slot, time) else {
                    continue;
                };
                // A splat or a streak reaches half its length from its middle.
                let speed = (p.velocity.0 * p.velocity.0 + p.velocity.1 * p.velocity.1).sqrt();
                let reach = p
                    .splat
                    .map_or(p.size + speed * chain[0].streak, |s| s.extent(p.size).0);
                let at = device(p.position);
                let bright = p.color.r.max(p.color.g).max(p.color.b);
                shapes.push(Shape {
                    a: at,
                    b: at,
                    r: reach * SCALE / 2.0,
                    bright,
                });
            }
            // A shape is checked for drawing at its middle when that's in view and it's bright
            // enough to read at 8 bits.
            let inside =
                |(x, y): (f64, f64)| x >= 0.0 && y >= 0.0 && x < size.0 as f64 && y < size.1 as f64;
            let checked: Vec<&Shape> = shapes
                .iter()
                .filter(|s| inside(s.middle()) && s.bright * 255.0 >= 3.0 * LIT as f32)
                .collect();
            let drawn = checked
                .iter()
                .filter(|s| {
                    let (x, y) = s.middle();
                    lit(&rgba, x as usize, y as usize)
                })
                .count();
            // This emitter on its own: any lit pixel not on one of its particles is a stray.
            let mut alone = frame.clone();
            alone.world.items.retain(|i| i.node == node);
            renderer.render(&gpu, &alone, VIEW, &target, Color::BLACK);
            let own = block_on(read_rgba(&gpu, &target))?;
            let mut stray = 0;
            for y in 0..size.1 as usize {
                for x in 0..size.0 as usize {
                    let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                    // One pixel of slack for the dot's edge and MSAA.
                    let near = shapes.iter().any(|s| s.distance((px, py)) <= s.r + 1.5);
                    if lit(&own, x, y) && !near {
                        stray += 1;
                    }
                }
            }
            report.push(format!(
                "{name} {drawn} of {} drawn, {stray} stray pixels",
                checked.len()
            ));
        }
        // The blade's trail: each segment between the points the frame carries (world units are
        // logical pixels here) drawn at its middle, and nothing lit off it.
        let item = frame.world.items.iter().find(|i| i.node == blade);
        let points = item
            .and_then(|i| i.trail.as_ref())
            .map_or(&[][..], |t| &t.points[..]);
        let mut segments = Vec::new();
        for pair in points.windows(2) {
            let (a, b) = (pair[0].position, pair[1].position);
            let device = |p: (f64, f64)| (p.0 * SCALE, p.1 * SCALE);
            if a != b {
                let bright = pair[0].color.r.max(pair[0].color.g).max(pair[0].color.b);
                segments.push(Shape {
                    a: device(a),
                    b: device(b),
                    r: pair[0].width.max(pair[1].width) * SCALE / 2.0,
                    bright: bright.min(pair[1].color.r.max(pair[1].color.g).max(pair[1].color.b)),
                });
            }
        }
        let checked: Vec<&Shape> = segments
            .iter()
            .filter(|s| s.bright * 255.0 >= 3.0 * LIT as f32)
            .collect();
        let drawn = checked
            .iter()
            .filter(|s| {
                let (x, y) = s.middle();
                lit(&rgba, x as usize, y as usize)
            })
            .count();
        let mut alone = frame.clone();
        alone.world.items.retain(|i| i.node == blade);
        renderer.render(&gpu, &alone, VIEW, &target, Color::BLACK);
        let own = block_on(read_rgba(&gpu, &target))?;
        let mut stray = 0;
        for y in 0..size.1 as usize {
            for x in 0..size.0 as usize {
                let p = (x as f64 + 0.5, y as f64 + 0.5);
                let near = segments.iter().any(|s| s.distance(p) <= s.r + 1.5);
                if lit(&own, x, y) && !near {
                    stray += 1;
                }
            }
        }
        report.push(format!(
            "blade trail {drawn} of {} drawn, {stray} stray pixels",
            checked.len()
        ));
        let path = format!("{folder}/juice-{time}s.png");
        std::fs::write(&path, Image::new(size, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
        println!("{path}: {}", report.join(", "));
    }
    // Fire lights (`DECISIONS.md`, "3c step 6, fire lights"): the campfire over the lit wall with
    // its lights and without. The particles are the same in both, so the difference is the
    // lights' alone: it should centre where the CPU puts them (weighted by their brightness),
    // leave a far corner untouched, and brighten the wall.
    renderer.add_shape(&gpu, juice::WALL, juice::wall())?;
    let fire = [juice::campfire(true)];
    let fire_levels = plan(&fire)?;
    for time in TIMES {
        let mut drawn = Vec::new();
        for lights in [false, true] {
            let (scene, _) = juice::fire_scene(time, lights);
            renderer.render(&gpu, &scene.frame(1.0, VIEW), VIEW, &target, Color::BLACK);
            drawn.push(block_on(read_rgba(&gpu, &target))?);
        }
        let (w, h) = (size.0 as usize, size.1 as usize);
        let lights = fire_lights(&fire, &fire_levels, time);
        let weight = |c: Color| (c.r + c.g + c.b) as f64;
        let sum: f64 = lights.iter().map(|l| weight(l.color)).sum();
        let cpu = lights.iter().fold((0.0, 0.0), |(x, y), l| {
            let k = weight(l.color) / sum;
            (
                x + (juice::CAMPFIRE.0 + l.position.0) * SCALE * k,
                y + (juice::CAMPFIRE.1 + l.position.1) * SCALE * k,
            )
        });
        // Measured in a square about the CPU's centre that fits on the wall, so its edges cut the
        // light evenly (off the wall there is nothing for the light to show on).
        let (wx, wy, ww, wh) = juice::WALL_RECT;
        let (left, top) = (wx as f64 * SCALE, wy as f64 * SCALE);
        let (right, bottom) = (left + ww as f64 * SCALE, top + wh as f64 * SCALE);
        let reach = (cpu.0 - left)
            .min(cpu.1 - top)
            .min(right - cpu.0)
            .min(bottom - cpu.1)
            .min(cpu.0)
            .min(w as f64 - cpu.0)
            .min(h as f64 - cpu.1)
            .floor();
        let mut total = 0.0;
        let mut centre = (0.0, 0.0);
        for y in (cpu.1 - reach) as usize..(cpu.1 + reach) as usize {
            for x in (cpu.0 - reach) as usize..(cpu.0 + reach) as usize {
                let i = 4 * (y * w + x);
                let d: f64 = (0..3)
                    .map(|c| drawn[1][i + c] as f64 - drawn[0][i + c] as f64)
                    .sum::<f64>()
                    .max(0.0);
                total += d;
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                centre = (centre.0 + d * px, centre.1 + d * py);
            }
        }
        let off = (centre.0 / total - cpu.0, centre.1 / total - cpu.1);
        let corner = |rgba: &[u8]| rgba[4 * (4 * w + 4)..4 * (4 * w + 4) + 3].to_vec();
        println!(
            "fire lights at {time}s: {} lights, the light's centre off the CPU's by ({:.1}, {:.1}) \
             px within {reach} px of it, the corner {}, the wall brightened by {total:.0} there",
            lights.len(),
            off.0,
            off.1,
            if corner(&drawn[0]) == corner(&drawn[1]) {
                "untouched"
            } else {
                "CHANGED"
            },
        );
        if time == TIMES[1] {
            let path = format!("{folder}/fire-{time}s.png");
            std::fs::write(&path, Image::new(size, drawn[1].clone())?.encode_png()?)
                .map_err(|e| e.to_string())?;
            println!("{path}");
        }
    }
    // The spectacle presets (`DECISIONS.md`, "3c step 7, spectacle presets"): every particle
    // item, ribbon and trail the frame holds, checked against the CPU as the others are.
    // Off the fire's 1/120 s births: on them a flame born exactly at the frame is a knife edge
    // between the CPU's f64 and the GPU's f32 (seen at 3.25, 3.6, 4.05 and 4.4 s).
    for time in [3.2513, 3.6013, 4.0513, 4.4013] {
        let scene = juice::spectacle_scene(time);
        let frame = scene.frame(1.0, VIEW);
        renderer.render(&gpu, &frame, VIEW, &target, Color::BLACK);
        let rgba = block_on(read_rgba(&gpu, &target))?;
        let (mut drawn, mut checked, mut stray, mut items) = (0, 0, 0, 0);
        for item in &frame.world.items {
            let shapes = item_shapes(item, item.time);
            if shapes.is_empty() {
                continue;
            }
            items += 1;
            let inside =
                |(x, y): (f64, f64)| x >= 0.0 && y >= 0.0 && x < size.0 as f64 && y < size.1 as f64;
            for s in &shapes {
                // Shapes under 2 pixels across may miss their middle pixel's samples: they are
                // checked for strays only.
                if inside(s.middle()) && s.bright * 255.0 >= 3.0 * LIT as f32 && s.r >= 1.0 {
                    checked += 1;
                    let (x, y) = s.middle();
                    drawn += usize::from(lit(&rgba, x as usize, y as usize));
                }
            }
            let mut alone = frame.clone();
            alone.world.items.retain(|i| i.node == item.node);
            renderer.render(&gpu, &alone, VIEW, &target, Color::BLACK);
            let own = block_on(read_rgba(&gpu, &target))?;
            for y in 0..size.1 as usize {
                for x in 0..size.0 as usize {
                    let p = (x as f64 + 0.5, y as f64 + 0.5);
                    if lit(&own, x, y) && !shapes.iter().any(|s| s.distance(p) <= s.r + 1.5) {
                        stray += 1;
                    }
                }
            }
        }
        let path = format!("{folder}/spectacle-{time}s.png");
        std::fs::write(&path, Image::new(size, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
        println!("{path}: {items} items, {drawn} of {checked} drawn, {stray} stray pixels");
    }
    // The moments (`DECISIONS.md`, "3c step 1" and "3c step 2"): the campfire scene plain, with
    // its wall node flashed white at half, with a screen flash at half, and through a full-trauma
    // shake's view.
    {
        use engine_core::shake::{Shake, ShakeSettings};
        use engine_render::scene::{Flash, ScreenFlash};
        let time = 3.75;
        let shake = {
            let mut s = Shake::new(ShakeSettings::default(), 7);
            s.add_trauma(1.0);
            s.advance(0.05);
            s.sample()
        };
        for (name, change) in [
            ("plain", 0),
            ("node-flash", 1),
            ("screen-flash", 2),
            ("shake", 3),
        ] {
            let (mut scene, [wall, _]) = juice::fire_scene(time, true);
            // The fire on the ground (its base at y 200).
            let ground = engine_render::scene::Visual::Mesh {
                mesh: juice::GROUND,
                tint: Color::WHITE,
            };
            let below = engine_render::transform::Transform::at(0.0, 202.0);
            scene.add(engine_render::scene::Pass::World, None, -1, ground, below);
            match change {
                1 => {
                    scene.set_flash(wall, Some(Flash::white(0.5)))?;
                }
                2 => scene.teleport_screen_flash(ScreenFlash {
                    color: Color::linear(1.0, 0.9, 0.7, 1.0),
                    amount: 0.5,
                })?,
                3 => {
                    let view = engine_render::scene::View::new((VIEW.0 / 2.0, VIEW.1 / 2.0), 1.0);
                    scene.teleport_view(view.shaken(shake));
                }
                _ => {}
            }
            renderer.render(&gpu, &scene.frame(1.0, VIEW), VIEW, &target, Color::BLACK);
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let path = format!("{folder}/moment-{name}.png");
            std::fs::write(&path, Image::new(size, rgba)?.encode_png()?)
                .map_err(|e| e.to_string())?;
            println!("{path}");
        }
        println!(
            "the shake's sample: offset {:?}, roll {:.3}",
            shake.offset, shake.roll
        );
    }
    // The particle cap (`DECISIONS.md`, "M7's per-tier particle cap"): each emitter drawn alone
    // under a cap of half its slots keeps half its particles, those `kept` keeps; it must draw
    // every kept one and nothing near a dropped one that no kept one covers.
    {
        use engine_render::particles::{keep_share, kept};
        let time = 3.75;
        let (scene, nodes, _) = scene(time);
        let frame = scene.frame(1.0, VIEW);
        let (mut drawn, mut checked, mut leaked) = (0, 0, 0);
        for ((chain, levels), (node, origin)) in
            chains.iter().zip(&levels).zip(nodes.iter().zip(ORIGINS))
        {
            if chain[0].ribbon.is_some() {
                continue;
            }
            let mut alone = frame.clone();
            alone.world.items.retain(|i| i.node == *node);
            // Alone, the frame holds only this emitter: its own cap at half its slots.
            let cap = levels[0].slots / 2;
            let keep = keep_share(levels[0].slots as u64, cap);
            renderer.set_particle_cap(Some(cap));
            renderer.render(&gpu, &alone, VIEW, &target, Color::BLACK);
            let own = block_on(read_rgba(&gpu, &target))?;
            let place = |p: (f64, f64)| ((origin.0 + p.0) * SCALE, (origin.1 + p.1) * SCALE);
            let (mut keeps, mut drops) = (Vec::new(), Vec::new());
            for slot in 0..levels[0].slots {
                if let Some(p) = particle_in(chain, levels, slot, time) {
                    let speed = (p.velocity.0 * p.velocity.0 + p.velocity.1 * p.velocity.1).sqrt();
                    let reach = p
                        .splat
                        .map_or(p.size + speed * chain[0].streak, |s| s.extent(p.size).0);
                    let at = (place(p.position), reach * SCALE / 2.0);
                    if kept(chain[0].seed, slot, keep) {
                        keeps.push(at);
                    } else {
                        drops.push(at);
                    }
                }
            }
            let inside =
                |(x, y): (f64, f64)| x >= 0.0 && y >= 0.0 && x < size.0 as f64 && y < size.1 as f64;
            for &((x, y), r) in &keeps {
                if inside((x, y)) && r >= 1.0 {
                    checked += 1;
                    drawn += usize::from(lit(&own, x as usize, y as usize));
                }
            }
            let near = |list: &Vec<((f64, f64), f64)>, (px, py): (f64, f64)| {
                list.iter().any(|&((x, y), r)| {
                    let (dx, dy) = (px - x, py - y);
                    dx * dx + dy * dy <= (r + 1.5) * (r + 1.5)
                })
            };
            for &((x, y), _) in &drops {
                if inside((x, y)) && !near(&keeps, (x, y)) && lit(&own, x as usize, y as usize) {
                    leaked += 1;
                }
            }
        }
        renderer.set_particle_cap(None);
        println!(
            "particle cap at half each emitter's slots: {drawn} of {checked} kept particles \
             drawn, {leaked} dropped ones drawn"
        );
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("juice-shots: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// What the CPU says `item` draws at `time`, in device pixels (world units are logical pixels in
/// these scenes): each particle a dot or splat, each ribbon piece and node trail its segments.
fn item_shapes(item: &engine_render::scene::DrawItem, time: f64) -> Vec<Shape> {
    use engine_render::scene::Visual;
    let device = |p: (f64, f64)| {
        let (x, y) = item.transform.apply(p);
        (x * SCALE, y * SCALE)
    };
    let segment = |pair: &[engine_render::particles::RibbonPoint], place: &dyn Fn(_) -> _| {
        let (a, b) = (place(pair[0].position), place(pair[1].position));
        let bright = |c: Color| c.r.max(c.g).max(c.b);
        (a != b).then(|| Shape {
            a,
            b,
            r: pair[0].width.max(pair[1].width) * SCALE / 2.0,
            bright: bright(pair[0].color).min(bright(pair[1].color)),
        })
    };
    let mut shapes = Vec::new();
    if let Some(t) = &item.trail {
        // A trail's points are in the pass's space already.
        let pass = |p: (f64, f64)| (p.0 * SCALE, p.1 * SCALE);
        shapes.extend(t.points.windows(2).filter_map(|w| segment(w, &pass)));
    }
    let Visual::Particles(e) = item.visual else {
        return shapes;
    };
    let chain: Vec<_> = std::iter::once(e)
        .chain(item.ancestors.iter().copied())
        .collect();
    let Ok(levels) = plan(&chain) else {
        return shapes;
    };
    for slot in 0..levels[0].slots {
        if e.ribbon.is_some() {
            if let Some(points) = ribbon_in(&chain, &levels, slot, time) {
                shapes.extend(points.windows(2).filter_map(|w| segment(w, &device)));
            }
            continue;
        }
        let Some(p) = particle_in(&chain, &levels, slot, time) else {
            continue;
        };
        // A splat or streak reaches half its length from its middle.
        let speed = (p.velocity.0 * p.velocity.0 + p.velocity.1 * p.velocity.1).sqrt();
        let reach = p
            .splat
            .map_or(p.size + speed * e.streak, |s| s.extent(p.size).0);
        let at = device(p.position);
        shapes.push(Shape {
            a: at,
            b: at,
            r: reach * SCALE / 2.0,
            bright: p.color.r.max(p.color.g).max(p.color.b),
        });
    }
    shapes
}
