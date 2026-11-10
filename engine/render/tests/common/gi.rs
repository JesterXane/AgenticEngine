//! The GI inject scene (`DECISIONS.md`, "3b-GI M2" rows): the CPU reference's occluder set
//! (design 2.2) drawn as sprites from art painted at 16 texels per GI texel, and what the GI
//! inputs must hold at each GI texel, computed on the CPU from the same art.

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gi::{Gi, GiDebug, GiDomain, GiLayers, GiNode, GiPreset, GiSky, Occlusion};
use engine_render::gpu::{Gpu, Target};
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::renderer::{GiInputData, Renderer};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
use engine_testkit::gi_scenes::Shape;

/// The viewport, in logical pixels, and the target, one pixel each: full scale's GI texel is then one
/// world unit, and the domain the view plus 25% each side, from (-72, -48), 144 × 96.
pub const GI_SIZE: (u32, u32) = (96, 64);

/// Art texels per GI texel: mip level 4 covers one GI texel.
const PER: u32 = 16;

/// How a shape takes part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// Its layer's rule: binary at 0.5.
    Binary,
    /// Transmittance, by override.
    Fractional,
    /// A glow (alpha-0 tint): emits what it draws.
    Glow,
    /// An emitter node of this color, binary by its layer.
    Emitter([f32; 3]),
}

/// One shape: its art's id, its top-left in world units (GI texels), its size in GI texels, its
/// alpha shape in its own GI texels, the art's alpha scale, its tint, and its part.
pub struct GiShape {
    pub id: TextureId,
    pub at: (i32, i32),
    pub size: (u32, u32),
    pub shape: Shape,
    pub alpha: f32,
    pub tint: Color,
    pub part: Part,
}

fn rect(w: f64, h: f64) -> Shape {
    Shape::Rect {
        center: (w / 2.0, h / 2.0),
        size: (w, h),
        angle: 0.0,
    }
}

/// Design 2.2's occluder set, small: a soft-edged rock binary and fractional, tinted glass at
/// alpha 0.5, the threshold at alpha 0.5 and 0.49, a glow, and an emitter.
pub fn gi_shapes() -> Vec<GiShape> {
    let grey = Color::linear(0.6, 0.6, 0.6, 1.0);
    let rock = Shape::SoftDisc {
        center: (8.0, 8.0),
        radius: 8.0,
        ramp: 5.0,
    };
    let shape = |id, at, size, shape, alpha, tint, part| GiShape {
        id: TextureId(id),
        at,
        size,
        shape,
        alpha,
        tint,
        part,
    };
    vec![
        shape(900, (-40, -20), (16, 16), rock, 1.0, grey, Part::Binary),
        shape(901, (-40, 2), (16, 16), rock, 1.0, grey, Part::Fractional),
        shape(
            902,
            (-16, -8),
            (2, 12),
            rect(2.0, 12.0),
            0.5,
            Color::linear(0.6, 0.8, 0.9, 1.0),
            Part::Fractional,
        ),
        shape(
            903,
            (0, -14),
            (2, 6),
            rect(2.0, 6.0),
            0.5,
            grey,
            Part::Binary,
        ),
        shape(
            904,
            (0, 4),
            (2, 6),
            rect(2.0, 6.0),
            0.49,
            grey,
            Part::Binary,
        ),
        shape(
            905,
            (12, -14),
            (8, 8),
            Shape::Disc {
                center: (4.0, 4.0),
                radius: 4.0,
            },
            1.0,
            Color::glow(1.0, 0.6, 0.2),
            Part::Glow,
        ),
        shape(
            906,
            (12, 4),
            (4, 4),
            rect(4.0, 4.0),
            1.0,
            grey,
            Part::Emitter([4.0, 1.2, 0.2]),
        ),
    ]
}

/// A shape's art: white, its alpha the shape's at each art texel's center times the scale.
pub fn gi_art(s: &GiShape) -> Image {
    let (w, h) = (s.size.0 * PER, s.size.1 * PER);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let p = ((x as f64 + 0.5) / PER as f64, (y as f64 + 0.5) / PER as f64);
            let a = (255.0 * s.alpha as f64 * s.shape.alpha_at(p)).round() as u8;
            rgba.extend([255, 255, 255, a]);
        }
    }
    Image::new((w, h), rgba).unwrap()
}

/// Draws the GI scene: one layer group with GI at full scale, the shapes on layer 0.
pub fn draw_gi_inputs_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    draw_gi_inputs_scene_at(gpu, renderer, target, GI_FULL);
}

/// [`draw_gi_inputs_scene`] at `preset`.
pub fn draw_gi_inputs_scene_at(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    preset: GiPreset,
) {
    let shapes = gi_shapes();
    let mut atlas = AtlasBuilder::new(4);
    for s in &shapes {
        atlas.add(s.id, gi_art(s));
    }
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    add_gi_shapes(&mut scene, &shapes);
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// Adds the scene's shapes to `scene` on layer 0, giving each one's node.
fn add_gi_shapes(scene: &mut Scene, shapes: &[GiShape]) -> Vec<engine_render::scene::NodeId> {
    shapes
        .iter()
        .map(|s| {
            let (w, h) = (s.size.0 as f64, s.size.1 as f64);
            let visual = Visual::Sprite(Sprite {
                texture: s.id,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: w * PER as f64,
                    height: h * PER as f64,
                },
                size: (w, h),
                anchor: (0.0, 0.0),
                tint: s.tint,
            });
            let at = Transform {
                translation: (s.at.0 as f64, s.at.1 as f64),
                ..Transform::IDENTITY
            };
            let node = scene.add(Pass::World, None, 0, visual, at);
            let gi = match s.part {
                Part::Fractional => Some(GiNode::occluder(Occlusion::Transmittance)),
                Part::Emitter([r, g, b]) => Some(GiNode::emitter(Color::linear(r, g, b, 1.0))),
                Part::Binary | Part::Glow => None,
            };
            scene.set_gi(node, gi).unwrap();
            node
        })
        .collect()
}

/// What one GI texel must hold: emission, the straight albedo where something occludes, and
/// transmittance; `band` if a binary shape's coverage × alpha is within 0.1 of its threshold
/// over non-uniform art, where box filters may differ (`DECISIONS.md`, "3b-GI M2").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Expected {
    pub emission: [f32; 3],
    pub albedo: Option<[f32; 3]>,
    pub transmittance: [f32; 3],
    pub band: bool,
}

/// The expected GI inputs over a domain at `origin`, `size` texels of one world unit, from the
/// shapes' art: coverage × alpha is the mean of a GI texel's 16 × 16 art alphas.
pub fn gi_expected(origin: (f64, f64), size: (u32, u32)) -> Vec<Expected> {
    let clear = Expected {
        emission: [0.0; 3],
        albedo: None,
        transmittance: [1.0; 3],
        band: false,
    };
    let mut out = vec![clear; (size.0 * size.1) as usize];
    for s in gi_shapes() {
        let art = gi_art(&s);
        let aw = (s.size.0 * PER) as usize;
        for ty in 0..s.size.1 {
            for tx in 0..s.size.0 {
                let block: Vec<u8> = (0..PER * PER)
                    .map(|k| {
                        let (x, y) = (tx * PER + k % PER, ty * PER + k / PER);
                        art.rgba()[(y as usize * aw + x as usize) * 4 + 3]
                    })
                    .collect();
                let uniform = block.iter().all(|&b| b == block[0]);
                let mean = block.iter().map(|&b| b as f64).sum::<f64>() / (PER * PER) as f64;
                let a = (mean / 255.0) as f32 * s.tint.a;
                let gx = (s.at.0 as f64 - origin.0) as i64 + tx as i64;
                let gy = (s.at.1 as f64 - origin.1) as i64 + ty as i64;
                let e = &mut out[(gy * size.0 as i64 + gx) as usize];
                let straight = [s.tint.r, s.tint.g, s.tint.b].map(|c| c / s.tint.a.max(1e-6));
                let binary = |e: &mut Expected| {
                    e.band = !uniform && (a - 0.5).abs() <= 0.1;
                    if a >= 0.5 {
                        e.transmittance = [0.0; 3];
                        e.albedo = Some(straight);
                    }
                };
                match s.part {
                    Part::Binary => binary(e),
                    Part::Fractional => {
                        if a > 0.0 {
                            // (1 − a) × mix(1, color, a) (`DECISIONS.md`, "3b-GI M2, the
                            // continuous tint rule").
                            e.transmittance = straight.map(|c| (1.0 - a) * (1.0 - a + a * c));
                            e.albedo = Some(straight);
                        }
                    }
                    Part::Glow => {
                        let glow = [s.tint.r, s.tint.g, s.tint.b];
                        e.emission = glow.map(|c| c * (mean / 255.0) as f32);
                    }
                    Part::Emitter(color) => {
                        binary(e);
                        e.emission = color.map(|c| c * a);
                    }
                }
            }
        }
    }
    out
}

/// Checks GI inputs read back from the scene against [`gi_expected`]: the domain; transmittance
/// within 4/255 (8-bit targets and mips); emission within 1% (half floats); the albedo target's
/// albedo × weight and weight (the opacity) within 4/255. Binary texels within 0.1 of the
/// threshold over non-uniform art are counted, not compared, and must stay under 200.
pub fn check_gi_inputs(inputs: &GiInputData) -> Result<(), String> {
    if inputs.domain.origin != (-72.0, -48.0) || inputs.domain.size != (145, 97) {
        return Err(format!("the domain is {:?}", inputs.domain));
    }
    let expected = gi_expected(inputs.domain.origin, inputs.domain.size);
    let (mut band, mut failures) = (0, Vec::new());
    for (i, e) in expected.iter().enumerate() {
        let (x, y) = (i % 144, i / 144);
        if e.band {
            band += 1;
            continue;
        }
        let (t, em, al) = (
            inputs.transmittance[i],
            inputs.emission[i],
            inputs.albedo[i],
        );
        let opacity = 1.0 - e.transmittance.iter().sum::<f32>() / 3.0;
        let want = e.albedo.unwrap_or([0.0; 3]).map(|c| c * opacity);
        let mut bad = Vec::new();
        for c in 0..3 {
            if (t[c] - e.transmittance[c]).abs() > 4.0 / 255.0 {
                bad.push(format!("T {:?} for {:?}", &t[..3], e.transmittance));
            }
            if (em[c] - e.emission[c]).abs() > 0.01 * e.emission[c] + 2e-3 {
                bad.push(format!("E {:?} for {:?}", &em[..3], e.emission));
            }
            if (al[c] - want[c]).abs() > 4.0 / 255.0 {
                bad.push(format!("albedo {al:?} for {want:?}"));
            }
        }
        if (al[3] - opacity).abs() > 4.0 / 255.0 {
            bad.push(format!("albedo weight {} for {opacity}", al[3]));
        }
        if !bad.is_empty() {
            failures.push(format!("({x}, {y}): {}", bad.join("; ")));
        }
    }
    if !failures.is_empty() {
        return Err(format!(
            "{} texels differ ({band} in the threshold band), first: {:?}",
            failures.len(),
            &failures[..failures.len().min(8)]
        ));
    }
    if band >= 200 {
        return Err(format!("{band} texels in the threshold band"));
    }
    Ok(())
}

/// Checks a debug view of the GI scene (`DECISIONS.md`, "3b-GI M2"), drawn in place of the
/// group's items, one pixel per GI texel (the pixel at (x, y) sees world (x − 48, y − 32)):
/// Occlusion shows albedo × (1 − transmittance), the rocks and the emitter's grey (linear 0.6,
/// sRGB 203), black where clear; Emission shows the glow's orange and the emitter's light,
/// clamped by the 8-bit target, black elsewhere; DistanceField shows red inside occluders and
/// grey rising with distance outside.
pub fn check_gi_view(view: GiDebug, rgba: &[u8]) -> Result<(), String> {
    let pixel = |x: u32, y: u32| {
        let i = ((y * GI_SIZE.0 + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    if view == GiDebug::DistanceField {
        let grey = |p: [u8; 3]| p[0] == p[1] && p[1] == p[2];
        let inside = pixel(16, 20);
        if !(inside[0] > 76 && inside[0] > 2 * inside[1] && inside[1] == inside[2]) {
            return Err(format!("inside the binary rock: {inside:?}, expected red"));
        }
        // The open floor, about 31 texels from the nearest occluder, and a free texel just
        // right of the binary rock's edge.
        let (far, near) = (pixel(78, 4), pixel(25, 20));
        if !(grey(far) && far[0] > 150) {
            return Err(format!("the far floor: {far:?}, expected light grey"));
        }
        if !(grey(near) && near[0] < 100) {
            return Err(format!("beside the rock: {near:?}, expected dark grey"));
        }
        return Ok(());
    }
    let near = |got: [u8; 3], want: [u8; 3]| got.iter().zip(want).all(|(&g, w)| g.abs_diff(w) <= 4);
    let checks: Vec<(&str, (u32, u32), [u8; 3])> = match view {
        GiDebug::Occlusion => vec![
            ("the binary rock", (16, 20), [203; 3]),
            ("the emitter, occluding", (62, 38), [203; 3]),
            ("clear floor", (78, 4), [0; 3]),
            ("the glow, which never occludes", (64, 22), [0; 3]),
        ],
        GiDebug::Emission => vec![
            ("the glow's middle", (64, 22), [255, 203, 124]),
            ("the emitter, clamped", (62, 38), [255, 255, 124]),
            ("the binary rock, dark", (16, 20), [0; 3]),
            ("clear floor", (78, 4), [0; 3]),
        ],
        GiDebug::DistanceField => unreachable!("checked above"),
        // M12's views have their own scene (`draw_gi_views`).
        other => return Err(format!("{other:?} isn't checked on the inputs scene")),
    };
    for (what, (x, y), want) in checks {
        let got = pixel(x, y);
        if !near(got, want) {
            return Err(format!(
                "{view:?}, {what} at ({x}, {y}): {got:?}, expected about {want:?}"
            ));
        }
    }
    Ok(())
}

/// Checks a group's distance field (`DECISIONS.md`, "3b-GI M2, part (c)" and "3b-GI M3, the
/// march") against the CPU's exact transform of the same frame's occupancy (inside where
/// 1 − mean transmittance ≥ 0.5 or anything is emitted),
/// negated so free space is positive: within 1 texel everywhere. The scene's far floor must lie
/// far: some texel at least 30 texels from every occluder.
pub fn check_gi_distance(inputs: &GiInputData, distance: &[f32]) -> Result<(), String> {
    let (w, h) = inputs.domain.size;
    if distance.len() != (w * h) as usize {
        return Err(format!("{} distances for {w} × {h} texels", distance.len()));
    }
    // Inside: anything that dims light in any channel, or emits (`DECISIONS.md`, "3b-GI M3, the
    // march", whose 0.5 rule held until M9; "3b-GI M9, participating media").
    let coverage: Vec<u8> = inputs
        .transmittance
        .iter()
        .zip(&inputs.emission)
        .map(|(t, e)| {
            let dims = t[..3].iter().any(|&t| t < 1.0 - 1.0 / 512.0);
            let emits = e[0] > 0.0 || e[1] > 0.0 || e[2] > 0.0;
            if dims || emits { 255 } else { 0 }
        })
        .collect();
    let exact = engine_render::glyphs::distance_field(&coverage, (w, h));
    let mut worst = (0.0f32, 0usize);
    for (i, (&got, &e)) in distance.iter().zip(&exact).enumerate() {
        // The JFA reaches GI_FIELD_REACH; beyond, the field reads that far.
        let reach = engine_render::gi::internal::GI_FIELD_REACH as f32;
        let e = e.max(-reach);
        let error = (got + e).abs();
        if error > worst.0 {
            worst = (error, i);
        }
    }
    if worst.0 > 1.0 {
        let i = worst.1;
        return Err(format!(
            "at ({}, {}) the distance is {}, the exact transform {}",
            i as u32 % w,
            i as u32 / w,
            distance[i],
            -exact[i]
        ));
    }
    let far = distance.iter().cloned().fold(f32::MIN, f32::max);
    if far < 30.0 {
        return Err(format!("the farthest free texel is only {far} away"));
    }
    Ok(())
}

/// How a group's irradiance compares with the CPU reference, for [`check_gi_irradiance`]:
/// sampled texels over the per-texel bar, those exempted near surfaces, the mean absolute light
/// error over the mean, how many lit channels that covers, and sky visibility's misses and mean.
#[derive(Clone, Debug)]
pub struct GiIrradianceReport {
    pub samples: usize,
    pub missed: usize,
    pub exempt: usize,
    pub mean_error: f64,
    pub lit: usize,
    pub sky_misses: Vec<String>,
    pub sky_mean: f64,
}

/// Compares a group's irradiance (`DECISIONS.md`, "3b-GI M3" rows: rgb the mean emitted radiance,
/// alpha the sky's visibility) with the CPU reference run on the same frame's inputs, direct
/// light only (bounce is M4), fractional texels passing light per channel as the march does (M9;
/// until then, by M3's 0.5 rule). Every 6th texel in free space is sampled;
/// where the reference is at least 1% of the brightest sample, the bar is 15% of it or 3% of the
/// brightest, whichever is larger. Samples within 2 texels of an occluder or emitter are counted,
/// not held to it, as Q1 exempts texels near a source. Every miss is printed. A glow's emission
/// counts per world unit, an opaque emitter's once.
pub fn gi_irradiance_report(inputs: &GiInputData, irradiance: &[[f32; 4]]) -> GiIrradianceReport {
    use engine_testkit::gi_reference::{GiScene, fluence_at};
    let (w, h) = inputs.domain.size;
    let mut scene = GiScene::new((w, h));
    let mut free = vec![true; (w * h) as usize];
    for (i, free) in free.iter_mut().enumerate() {
        let t = inputs.transmittance[i];
        let e = inputs.emission[i];
        // As the march (M9): opaque where every channel is under 1/512, clear where none dims,
        // and between, each channel passes t per world unit, so 1 - t^texel per grid texel.
        let opaque = t[..3].iter().all(|&t| t < 1.0 / 512.0);
        let dims = t[..3].iter().any(|&t| t < 1.0 - 1.0 / 512.0);
        let texel = inputs.domain.texel as f32;
        scene.opacity[i] = if opaque {
            [1.0; 3]
        } else if dims {
            [0, 1, 2].map(|c| 1.0 - engine_core::math::pow(t[c] as f64, texel as f64) as f32)
        } else {
            [0.0; 3]
        };
        let u = if opaque { 1.0 } else { texel };
        scene.emission[i] = [e[0] * u, e[1] * u, e[2] * u];
        *free = !dims && e[0] <= 0.0 && e[1] <= 0.0 && e[2] <= 0.0;
    }
    let mut sky = scene.clone();
    sky.emission = vec![[0.0; 3]; (w * h) as usize];
    sky.sky = [1.0; 3];
    let tau = std::f64::consts::TAU;
    let mut samples = Vec::new();
    for y in (3..h).step_by(6) {
        for x in (3..w).step_by(6) {
            let i = (y * w + x) as usize;
            if !free[i] {
                continue;
            }
            // Within 2 texels of an occluder or emitter: counted, not held to the per-texel bar
            // (`DECISIONS.md`, "3b-GI M3, the accuracy bar").
            let near = (-2i32..=2).any(|dy| {
                (-2i32..=2).any(|dx| {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    dx * dx + dy * dy <= 4
                        && nx >= 0
                        && ny >= 0
                        && (nx as u32) < w
                        && (ny as u32) < h
                        && !free[(ny as u32 * w + nx as u32) as usize]
                })
            });
            let p = (x as f64 + 0.5, y as f64 + 0.5);
            let light = fluence_at(&scene, None, p, 2048).map(|v| v / tau);
            let seen = fluence_at(&sky, None, p, 2048)[0] / tau;
            samples.push(((x, y), light, seen, irradiance[i], near));
        }
    }
    let brightest = samples
        .iter()
        .map(|s| s.1[0].max(s.1[1]).max(s.1[2]))
        .fold(0.0, f64::max);
    let (mut error, mut total, mut lit) = (0.0, 0.0, 0);
    let (mut sky_error, mut failures) = (0.0, Vec::new());
    let mut exempt = 0;
    let mut missed = Vec::new();
    for &((x, y), light, seen, got, near) in &samples {
        for c in 0..3 {
            if light[c] >= 0.01 * brightest {
                let e = (got[c] as f64 - light[c]).abs();
                if e > (0.15 * light[c]).max(0.03 * brightest) && near {
                    exempt += 1;
                } else if e > (0.15 * light[c]).max(0.03 * brightest) {
                    if !missed.contains(&(x, y)) {
                        missed.push((x, y));
                    }
                    eprintln!(
                        "GI irradiance miss: ({x}, {y}) channel {c}: {} against {}",
                        got[c], light[c]
                    );
                }
                error += e;
                total += light[c];
                lit += 1;
            }
        }
        let e = (got[3] as f64 - seen).abs();
        if e > 0.15 {
            failures.push(format!("({x}, {y}) sky: {} against {seen}", got[3]));
        }
        sky_error += e;
    }
    GiIrradianceReport {
        samples: samples.len(),
        missed: missed.len(),
        exempt,
        mean_error: error / total.max(f64::MIN_POSITIVE),
        lit,
        sky_misses: failures,
        sky_mean: sky_error / samples.len().max(1) as f64,
    }
}

/// Holds full scale's irradiance to M3's bar (`DECISIONS.md`, "3b-GI M3, the intervals"): at most 2% of
/// samples over [`gi_irradiance_report`]'s per-texel bar, the mean within 5%, sky visibility within
/// 0.15 each and 0.05 on average.
pub fn check_gi_irradiance(inputs: &GiInputData, irradiance: &[[f32; 4]]) -> Result<(), String> {
    let r = gi_irradiance_report(inputs, irradiance);
    eprintln!(
        "GI irradiance: {} of {} over the bar ({} more near surfaces), mean {:.1}%",
        r.missed,
        r.samples,
        r.exempt,
        100.0 * r.mean_error
    );
    if !r.sky_misses.is_empty() || r.missed as f64 > 0.02 * r.samples as f64 {
        return Err(format!("over the bar: {r:?}"));
    }
    if r.lit == 0 || r.mean_error > 0.05 {
        return Err(format!("mean error: {r:?}"));
    }
    if r.sky_mean > 0.05 {
        return Err(format!("mean sky error: {r:?}"));
    }
    Ok(())
}

/// Draws the scene's glow alone at `preset` and `zoom` for [`check_gi_glow_unit`].
pub fn draw_gi_glow(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    preset: GiPreset,
    zoom: f64,
) {
    let shape = gi_shapes()
        .into_iter()
        .find(|s| s.part == Part::Glow)
        .expect("the scene's glow");
    let mut atlas = AtlasBuilder::new(4);
    atlas.add(shape.id, gi_art(&shape));
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), zoom));
    let (w, h) = (shape.size.0 as f64, shape.size.1 as f64);
    let visual = Visual::Sprite(Sprite {
        texture: shape.id,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: w * PER as f64,
            height: h * PER as f64,
        },
        size: (w, h),
        anchor: (0.0, 0.0),
        tint: shape.tint,
    });
    let at = Transform {
        translation: (shape.at.0 as f64, shape.at.1 as f64),
        ..Transform::IDENTITY
    };
    scene.add(Pass::World, None, 0, visual, at);
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// World points around the glow where [`check_gi_glow_unit`] compares irradiance.
const GLOW_SAMPLES: [(f64, f64); 6] = [
    (6.0, -10.0),
    (26.0, -10.0),
    (16.0, 0.0),
    (16.0, -18.5),
    (8.0, -2.0),
    (24.0, -2.0),
];

/// The red irradiance at [`GLOW_SAMPLES`], through the domain `inputs` was drawn in.
pub fn gi_glow_samples(inputs: &GiInputData, irradiance: &[[f32; 4]]) -> Vec<f64> {
    let d = inputs.domain;
    GLOW_SAMPLES
        .iter()
        .map(|&(x, y)| {
            // Bilinear between texel centres, so each domain is read at the same world point.
            let gx = (x - d.origin.0) / d.texel - 0.5;
            let gy = (y - d.origin.1) / d.texel - 0.5;
            let (tx, ty) = (gx.floor() as u32, gy.floor() as u32);
            let (fx, fy) = (gx - gx.floor(), gy - gy.floor());
            let at =
                |dx: u32, dy: u32| irradiance[((ty + dy) * d.size.0 + tx + dx) as usize][0] as f64;
            (at(0, 0) * (1.0 - fx) + at(1, 0) * fx) * (1.0 - fy)
                + (at(0, 1) * (1.0 - fx) + at(1, 1) * fx) * fy
        })
        .collect()
}

/// A glow's light is the same at any GI scale and zoom (`DECISIONS.md`, "3b-GI M3, part (b)"):
/// its emission counts per world unit crossed, so `samples` must be within `tolerance` of
/// `high`'s, each. Dropping the unit makes Medium's 38% low and doubles zoom 2's.
pub fn check_gi_glow_unit(
    name: &str,
    tolerance: f64,
    high: &[f64],
    samples: &[f64],
) -> Result<(), String> {
    for (i, (&h, &s)) in high.iter().zip(samples).enumerate() {
        if h <= 0.0 || (s - h).abs() > tolerance * h {
            return Err(format!("{name}, sample {i}: {s} against full scale's {h}"));
        }
    }
    Ok(())
}

/// Draws a soft shape light, a gradient mesh light and a dusty light ray. With `gi`, GI's inject
/// pass reads them on a `none` layer; without, they go through 3b's light buffer onto a white
/// backdrop under black ambient, so the frame shows the buffer's input.
pub fn draw_gi_lights(gpu: &Gpu, renderer: &mut Renderer, target: &Target, gi: bool) {
    use engine_render::light::{Light, LightRange, Ray};
    use engine_render::scene::MeshId;
    use engine_render::shapes;
    let cookie = TextureId(910);
    let white = TextureId(911);
    let mut atlas = AtlasBuilder::new(4);
    let soft = GiShape {
        id: cookie,
        at: (0, 0),
        size: (24, 24),
        shape: Shape::SoftDisc {
            center: (12.0, 12.0),
            radius: 12.0,
            ramp: 8.0,
        },
        alpha: 1.0,
        tint: Color::WHITE,
        part: Part::Binary,
    };
    atlas.add(cookie, gi_art(&soft));
    atlas.add(white, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(gpu, &atlas).unwrap();
    let mesh = MeshId(910);
    let stop = |offset, v| shapes::Stop {
        offset,
        color: Color::linear(v, v, v, 1.0),
    };
    let gradient = shapes::Shape {
        parts: vec![shapes::Part::fill(
            shapes::Path::rect(0.0, 0.0, 20.0, 20.0),
            shapes::Paint::Linear {
                start: (0.0, 0.0),
                end: (20.0, 0.0),
                stops: vec![stop(0.0, 0.1), stop(1.0, 0.8)],
                spread: shapes::Spread::Pad,
            },
        )],
        pen: None,
    };
    renderer.add_shape(gpu, mesh, gradient).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    let settings = gi.then_some(Gi {
        preset: GI_FULL,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: engine_render::gi::GI_RIM,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    });
    renderer.set_gi(settings).unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let sprite = |texture, size: f64, art: f64, tint| Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: art,
            height: art,
        },
        size: (size, size),
        anchor: (0.0, 0.0),
        tint,
    };
    if gi {
        scene.set_gi_layers(vec![GiLayers::none(-10..=10)]).unwrap();
    } else {
        scene
            .set_lighting(vec![LightRange::new(-10..=10, Color::BLACK)])
            .unwrap();
        let backdrop = Visual::Sprite(sprite(white, 200.0, 4.0, Color::WHITE));
        scene.add(
            Pass::World,
            None,
            -1,
            backdrop,
            Transform::at(-100.0, -100.0),
        );
    }
    let tint = Color::linear(0.6, 0.4, 0.2, 1.0);
    let art = (24 * PER) as f64;
    let shape_light = Visual::Light(Light::Sprite(sprite(cookie, 24.0, art, tint)));
    scene.add(
        Pass::World,
        None,
        0,
        shape_light,
        Transform::at(-44.0, -28.0),
    );
    let mesh_light = Visual::Light(Light::Mesh {
        mesh,
        tint: Color::WHITE,
    });
    scene.add(
        Pass::World,
        None,
        0,
        mesh_light,
        Transform::at(-10.0, -28.0),
    );
    let ray = Ray {
        length: 60.0,
        widths: (6.0, 14.0),
        softness: 0.5,
        color: Color::linear(0.7, 0.5, 0.3, 1.0),
        dust: 0.6,
        dust_scale: 5.0,
        speed: 0.0,
        density: 0.0,
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Ray(ray)),
        Transform::at(-30.0, 16.0),
    );
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// Shape lights emit exactly what they add to 3b's light buffer (design 4.6): each pixel of
/// `frame` (the [`draw_gi_lights`] scene without GI, sRGB bytes) against the same point of
/// `inputs`' emission (with GI), in linear light within 3/255, which 8-bit light / 2 allows. The
/// light ray, below the middle, does too on the web; natively it emits nothing, being dust lit by
/// GI (M9; `DECISIONS.md`, "3b-GI M9, participating media", rays), though 3b draws it.
pub fn check_gi_lights(inputs: &GiInputData, frame: &[u8]) -> Result<(), String> {
    let d = inputs.domain;
    let (w, h) = GI_SIZE;
    let (left, top) = (-(w as f64) / 2.0, -(h as f64) / 2.0);
    let rays_emit = cfg!(target_arch = "wasm32");
    let (mut lit, mut ray) = (0, 0);
    for y in 0..h {
        for x in 0..w {
            let i = 4 * (y * w + x) as usize;
            let c = Color::srgb8(frame[i], frame[i + 1], frame[i + 2], 255);
            let tx = ((x as f64 + left - d.origin.0) / d.texel) as u32;
            let ty = ((y as f64 + top - d.origin.1) / d.texel) as u32;
            let e = inputs.emission[(ty * d.size.0 + tx) as usize];
            let in_ray = y as f64 + top >= 0.0;
            let want = if in_ray && !rays_emit {
                [0.0; 3]
            } else {
                [c.r, c.g, c.b]
            };
            for (got, want) in [(e[0], want[0]), (e[1], want[1]), (e[2], want[2])] {
                if (got - want).abs() > 3.0 / 255.0 {
                    return Err(format!("({x}, {y}): emission {e:?} against {want:?}"));
                }
            }
            if c.r > 0.05 {
                if in_ray {
                    ray += 1;
                } else {
                    lit += 1;
                }
            }
        }
    }
    if lit < 500 || ray < 200 {
        return Err(format!(
            "only {lit} pixels lit by shape lights, {ray} by the ray"
        ));
    }
    Ok(())
}

/// M9's dusty ray (`DECISIONS.md`, "3b-GI M9, participating media", rays): over a white backdrop,
/// under [`GI_LIT_AMBIENT`] if `ambient`, a lamp left of a wall, and a light ray of `density`
/// crossing from the lamp's side into the wall's shadow, or none.
pub fn draw_gi_dust_ray(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    ray: Option<engine_render::light::Ray>,
    ambient: bool,
) {
    use engine_render::light::{Light, LightRange};
    // Once per renderer, so one renderer can draw this frame after frame.
    if renderer.region(GI_WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(4);
        atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let [r, g, b] = if ambient { GI_LIT_AMBIENT } else { [0.0; 3] };
    scene
        .set_lighting(vec![LightRange::new(-10..=10, Color::linear(r, g, b, 1.0))])
        .unwrap();
    add_backdrop(&mut scene);
    let lamp = Visual::Sprite(white_sprite(4.0, Color::WHITE));
    let lamp = scene.add(Pass::World, None, 0, lamp, Transform::at(-40.0, -2.0));
    scene
        .set_gi(
            lamp,
            Some(GiNode::emitter(Color::linear(6.0, 6.0, 6.0, 1.0))),
        )
        .unwrap();
    scene.set_lit(lamp, 0.0);
    let wall = Visual::Sprite(Sprite {
        size: (4.0, 64.0),
        ..white_sprite(4.0, Color::linear(0.3, 0.3, 0.3, 1.0))
    });
    scene.add(Pass::World, None, 0, wall, Transform::at(-4.0, -32.0));
    if let Some(ray) = ray {
        scene.add(
            Pass::World,
            None,
            0,
            Visual::Light(Light::Ray(ray)),
            Transform::at(-30.0, 10.0),
        );
    }
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// The ray [`draw_gi_dust_ray`] draws: 60 long from (-30, 10), 12 wide, half soft, without
/// dust, of `color` and `density`.
pub fn gi_dust_ray(color: Color, density: f64) -> engine_render::light::Ray {
    engine_render::light::Ray {
        density,
        ..engine_render::light::Ray::new(60.0, 12.0, color)
    }
}

/// The shaft over the backdrop, `with` the ray against `without` (frames, sRGB bytes), in
/// linear light, never brighter than its color's brightest channel × the light at the pixel
/// (`surface`'s light plus `ambient` × its sky visibility, the brightest of the nearest 3×3
/// texels) plus 3/255: lit by GI and only by it. Left of the wall it shows (at least 100 pixels
/// add over 0.02). Right of it, in the wall's shadow, without ambient it adds less than a fifth
/// of its most on the left; with ambient the sky lights it (at least 50 pixels add over 0.005).
pub fn check_gi_dust_ray(
    inputs: &GiInputData,
    surface: &[[f32; 4]],
    with: &[u8],
    without: &[u8],
    color: Color,
    ambient: f32,
) -> Result<(), String> {
    let d = inputs.domain;
    let (w, h) = GI_SIZE;
    let (left, top) = (-(w as f64) / 2.0, -(h as f64) / 2.0);
    let most = color.r.max(color.g).max(color.b);
    let (mut shown, mut lit_most, mut shadow_most, mut sky_lit) = (0, 0.0f32, 0.0f32, 0);
    for y in 0..h {
        for x in 0..w {
            let (wx, wy) = (x as f64 + left, y as f64 + top);
            if !(-30.0..30.0).contains(&wx)
                || !(4.0..16.0).contains(&wy)
                || (-6.0..2.0).contains(&wx)
            {
                continue;
            }
            let i = 4 * (y * w + x) as usize;
            let a = Color::srgb8(with[i], with[i + 1], with[i + 2], 255);
            let b = Color::srgb8(without[i], without[i + 1], without[i + 2], 255);
            let added = a.r - b.r;
            let tx = ((wx - d.origin.0) / d.texel).floor() as i32;
            let ty = ((wy - d.origin.1) / d.texel).floor() as i32;
            let mut light = 0.0f32;
            for (dx, dy) in [
                (-1, -1),
                (0, -1),
                (-1, 0),
                (0, 0),
                (1, 0),
                (0, 1),
                (1, 1),
                (-1, 1),
                (1, -1),
            ] {
                let (sx, sy) = (tx + dx, ty + dy);
                if sx >= 0 && sy >= 0 && (sx as u32) < d.size.0 && (sy as u32) < d.size.1 {
                    let s = surface[(sy as u32 * d.size.0 + sx as u32) as usize];
                    light = light.max(s[0] + ambient * s[3]);
                }
            }
            if b.r > 0.97 {
                continue; // clamped
            }
            if added > most * light + 3.0 / 255.0 {
                return Err(format!("({x}, {y}): adds {added} under GI light {light}"));
            }
            if wx < -6.0 {
                lit_most = lit_most.max(added);
                if added > 0.02 {
                    shown += 1;
                }
            } else {
                shadow_most = shadow_most.max(added);
                if added > 0.005 {
                    sky_lit += 1;
                }
            }
        }
    }
    let shadow_ok = if ambient > 0.0 {
        sky_lit >= 50
    } else {
        shadow_most < 0.2 * lit_most
    };
    if shown < 100 || !shadow_ok {
        return Err(format!(
            "{shown} pixels show it on the lamp's side, most {lit_most}; in shadow most {shadow_most}, \
             {sky_lit} lit by the sky"
        ));
    }
    Ok(())
}

/// Checks the surface pass (`DECISIONS.md`, "3b-GI M3, part (b)" and "wall speckle", and "3b-GI M4"):
/// free texels keep their irradiance; some occluder texels are lit, where a probe inside sees nothing;
/// and at most 100 zigzags (a texel brighter or darker than both its neighbours along a row or column
/// by over 0.01, in red and sky visibility), which a single landing texel exceeded. What they hold is
/// checked against the reference by Q9.
pub fn check_gi_surface(
    inputs: &GiInputData,
    irradiance: &[[f32; 4]],
    surface: &[[f32; 4]],
) -> Result<(), String> {
    let (w, h) = (inputs.domain.size.0 as usize, inputs.domain.size.1 as usize);
    let opaque = |i: usize| {
        let t = inputs.transmittance[i];
        1.0 - (t[0] + t[1] + t[2]) / 3.0 >= 0.5
    };
    let mut lit = 0;
    let mut zigzags = 0;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !opaque(i) {
                if surface[i] != irradiance[i] {
                    return Err(format!(
                        "free ({x}, {y}): {:?} against {:?}",
                        surface[i], irradiance[i]
                    ));
                }
                continue;
            }
            if surface[i][0] > 0.01 {
                lit += 1;
            }
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                continue;
            }
            for (a, b) in [(i - 1, i + 1), (i - w, i + w)] {
                if !opaque(a) || !opaque(b) {
                    continue;
                }
                for c in [0, 3] {
                    let (l, m, r) = (surface[a][c], surface[i][c], surface[b][c]);
                    if (m - l) * (m - r) > 0.0 && (m - l).abs().min((m - r).abs()) > 0.01 {
                        zigzags += 1;
                    }
                }
            }
        }
    }
    if lit < 100 {
        return Err(format!("only {lit} occluder texels lit"));
    }
    if zigzags > 100 {
        return Err(format!("{zigzags} zigzags on occluders, at most 100"));
    }
    Ok(())
}

/// The ambient over [`draw_gi_lit_scene`].
pub const GI_LIT_AMBIENT: [f32; 3] = [0.10, 0.12, 0.18];
const GI_WHITE: TextureId = TextureId(912);

fn white_sprite(size: f64, tint: Color) -> Sprite {
    Sprite {
        texture: GI_WHITE,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size: (size, size),
        anchor: (0.0, 0.0),
        tint,
    }
}

/// A backdrop that takes light and takes no part in GI.
fn add_backdrop(scene: &mut Scene) {
    let backdrop = Visual::Sprite(white_sprite(400.0, Color::WHITE));
    let at = Transform::at(-200.0, -200.0);
    let node = scene.add(Pass::World, None, -1, backdrop, at);
    scene.set_gi(node, Some(GiNode::none())).unwrap();
}

/// GI's input scene over a white backdrop, under [`GI_LIT_AMBIENT`] (P8): the glow and the
/// emitter unlit, so they read as themselves.
pub fn draw_gi_lit_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    draw_gi_lit_scene_fogged(gpu, renderer, target, None);
}

/// [`draw_gi_lit_scene`] with `fog` on the backdrop's layer, which neither occludes nor emits,
/// so the fog is no GI medium there and GI's light is as without it (M9).
pub fn draw_gi_lit_scene_fogged(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    fog: Option<engine_render::fog::Fog>,
) {
    use engine_render::light::LightRange;
    let shapes = gi_shapes();
    let mut atlas = AtlasBuilder::new(4);
    for s in &shapes {
        atlas.add(s.id, gi_art(s));
    }
    atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let [r, g, b] = GI_LIT_AMBIENT;
    scene
        .set_lighting(vec![LightRange::new(-10..=10, Color::linear(r, g, b, 1.0))])
        .unwrap();
    if let Some(fog) = fog {
        use engine_render::fog::FogRange;
        scene
            .teleport_fog(vec![FogRange::new(-1..=-1, fog)])
            .unwrap();
        scene.set_gi_layers(vec![GiLayers::none(-1..=-1)]).unwrap();
    }
    add_backdrop(&mut scene);
    for (shape, node) in shapes.iter().zip(add_gi_shapes(&mut scene, &shapes)) {
        if matches!(shape.part, Part::Glow | Part::Emitter(_)) {
            scene.set_lit(node, 0.0);
        }
    }
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// Items shade by the surface light (`DECISIONS.md`, "3b-GI M3, part (b)"): rgb × (gi.rgb +
/// ambient × gi.a), through the frame's sRGB bytes. White backdrop pixels clear of anything by 2
/// texels, and the grey binary rock's solid middle, within 5/255 in linear light, which 8-bit
/// light / 2 allows; light above 2 clamps in 8-bit and is skipped. Full scale, so a pixel is a texel.
pub fn check_gi_lit(
    inputs: &GiInputData,
    surface: &[[f32; 4]],
    frame: &[u8],
) -> Result<(), String> {
    let d = inputs.domain;
    let (w, h) = GI_SIZE;
    let (left, top) = (-(w as f64) / 2.0, -(h as f64) / 2.0);
    // Nothing draws within 2 texels, even what doesn't occlude.
    let shapes = gi_shapes();
    let open_at = |x: i32, y: i32| {
        let (wx, wy) = (x + left as i32, y + top as i32);
        !shapes.iter().any(|s| {
            let (sw, sh) = (s.size.0 as i32, s.size.1 as i32);
            wx >= s.at.0 - 2 && wx < s.at.0 + sw + 2 && wy >= s.at.1 - 2 && wy < s.at.1 + sh + 2
        })
    };
    let [ar, ag, ab] = GI_LIT_AMBIENT;
    let ambient = [ar, ag, ab];
    let (mut free, mut rock, mut brighter) = (0, 0, 0);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let i = 4 * (y as usize * w as usize + x as usize);
            let c = Color::srgb8(frame[i], frame[i + 1], frame[i + 2], 255);
            let got = [c.r, c.g, c.b];
            let tx = ((x as f64 + left - d.origin.0) / d.texel) as i32;
            let ty = ((y as f64 + top - d.origin.1) / d.texel) as i32;
            let g = surface[(ty * d.size.0 as i32 + tx) as usize];
            let light = [0, 1, 2].map(|k| g[k] + ambient[k] * g[3]);
            let in_rock = (x - 16).pow(2) + (y - 20).pow(2) <= 4;
            let open = open_at(x, y);
            let albedo = if in_rock {
                rock += 1;
                0.6
            } else if open {
                free += 1;
                1.0
            } else {
                continue;
            };
            for k in 0..3 {
                if light[k] > 1.95 {
                    continue;
                }
                let want = (albedo * light[k]).min(1.0);
                if (got[k] - want).abs() > 5.0 / 255.0 {
                    return Err(format!(
                        "({x}, {y}) channel {k}: {} against {want} (light {g:?})",
                        got[k]
                    ));
                }
            }
            if light[0] > 1.5 * ambient[0] {
                brighter += 1;
            }
        }
    }
    if rock == 0 || free < 500 || brighter < 100 {
        return Err(format!(
            "{rock} rock, {free} free, {brighter} brighter than ambient"
        ));
    }
    Ok(())
}

/// M9 (`DECISIONS.md`, "fog as a medium"): [`draw_gi_lit_scene_fogged`] under fog of `color` that
/// hides the backdrop wholly. Where the fog is also a medium (`lit`), each open backdrop pixel is
/// the fog's color times the light GI gives it plus ambient, as [`check_gi_lit`] holds art, so
/// it's brighter by the lamps; where it isn't, every one is the fog's color. Within 5/255 in linear
/// light; light above 1.95 clamps and is skipped.
pub fn check_gi_lit_fog(
    inputs: &GiInputData,
    surface: &[[f32; 4]],
    frame: &[u8],
    color: [f32; 3],
    lit: bool,
) -> Result<(), String> {
    let d = inputs.domain;
    let (w, h) = GI_SIZE;
    let (left, top) = (-(w as f64) / 2.0, -(h as f64) / 2.0);
    let shapes = gi_shapes();
    let open_at = |x: i32, y: i32| {
        let (wx, wy) = (x + left as i32, y + top as i32);
        !shapes.iter().any(|s| {
            let (sw, sh) = (s.size.0 as i32, s.size.1 as i32);
            wx >= s.at.0 - 2 && wx < s.at.0 + sw + 2 && wy >= s.at.1 - 2 && wy < s.at.1 + sh + 2
        })
    };
    let [ar, ag, ab] = GI_LIT_AMBIENT;
    let ambient = [ar, ag, ab];
    let (mut free, mut brighter) = (0, 0);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if !open_at(x, y) {
                continue;
            }
            free += 1;
            let i = 4 * (y as usize * w as usize + x as usize);
            let c = Color::srgb8(frame[i], frame[i + 1], frame[i + 2], 255);
            let got = [c.r, c.g, c.b];
            let tx = ((x as f64 + left - d.origin.0) / d.texel) as i32;
            let ty = ((y as f64 + top - d.origin.1) / d.texel) as i32;
            let g = surface[(ty * d.size.0 as i32 + tx) as usize];
            let light = [0, 1, 2].map(|k| if lit { g[k] + ambient[k] * g[3] } else { 1.0 });
            for k in 0..3 {
                if light[k] > 1.95 {
                    continue;
                }
                let want = (color[k] * light[k]).min(1.0);
                if (got[k] - want).abs() > 5.0 / 255.0 {
                    return Err(format!(
                        "({x}, {y}) channel {k}: {} against {want} (light {g:?})",
                        got[k]
                    ));
                }
            }
            if got[0] > 1.5 * color[0] * ambient[0] {
                brighter += 1;
            }
        }
    }
    let want_brighter = !lit || brighter >= 100;
    if free < 500 || !want_brighter {
        return Err(format!(
            "{free} free, {brighter} brighter than the fog by ambient"
        ));
    }
    Ok(())
}

/// A sealed room under strong ambient, with a red point light inside, a sprite on a layer outside
/// the ambient's range and a node set unlit, for [`check_gi_room`].
pub fn draw_gi_room(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    use engine_render::light::{Light, LightRange, PointLight};
    let mut atlas = AtlasBuilder::new(4);
    atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let half = Color::linear(0.5, 0.5, 0.5, 1.0);
    scene
        .set_lighting(vec![LightRange::new(-10..=4, half)])
        .unwrap();
    add_backdrop(&mut scene);
    // The room's walls, 4 thick: its inside runs from -16 to 16 across and -12 to 12 down.
    for (x, y, across, down) in [
        (-20.0, -16.0, 40.0, 4.0),
        (-20.0, 12.0, 40.0, 4.0),
        (-20.0, -16.0, 4.0, 32.0),
        (16.0, -16.0, 4.0, 32.0),
    ] {
        let wall = Visual::Sprite(Sprite {
            size: (across, down),
            ..white_sprite(1.0, Color::WHITE)
        });
        scene.add(Pass::World, None, 0, wall, Transform::at(x, y));
    }
    let red = Color::linear(1.0, 0.0, 0.0, 1.0);
    let lamp = Visual::Light(Light::Point(PointLight::new(red, 30.0, 10.0)));
    scene.add(Pass::World, None, 0, lamp, Transform::at(0.0, 0.0));
    // Top-left of the view, out of the room: beyond the ambient's range, and set unlit.
    let tint = Color::linear(0.25, 0.25, 0.25, 1.0);
    let beyond = Visual::Sprite(white_sprite(6.0, tint));
    let node = scene.add(Pass::World, None, 8, beyond, Transform::at(-46.0, -30.0));
    scene.set_gi(node, Some(GiNode::none())).unwrap();
    let unlit = Visual::Sprite(white_sprite(6.0, tint));
    let node = scene.add(Pass::World, None, 0, unlit, Transform::at(-36.0, -30.0));
    scene.set_gi(node, Some(GiNode::none())).unwrap();
    scene.set_lit(node, 0.0);
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// The sky reaches what it can see (`DECISIONS.md`, "3b-GI M3, base cascades"): none inside the
/// sealed room (green stays 0 where the lamp is red); what the room leaves outside; all of it on a
/// wall's outer face, by the Lambertian gather (`DECISIONS.md`, "3b-GI M4"). The lamp lights the room on 3b's curve
/// and doesn't get out, reaching the walls' inner corners too. What ambient doesn't cover, or a node
/// set unlit, keeps its color.
pub fn check_gi_room(frame: &[u8]) -> Result<(), String> {
    let (w, _) = GI_SIZE;
    let at = |wx: i32, wy: i32| {
        let (x, y) = ((wx + 48) as usize, (wy + 32) as usize);
        let i = 4 * (y * w as usize + x);
        Color::srgb8(frame[i], frame[i + 1], frame[i + 2], 255)
    };
    let near = |name: &str, got: f32, want: f32, within: f32| {
        if (got - want).abs() > within {
            return Err(format!("{name}: {got}, expected {want} within {within}"));
        }
        Ok(())
    };
    near("the sky inside the room", at(8, 0).g, 0.0, 0.01)?;
    // Its pixel's centre is 8.5 from the lamp.
    let lamp = engine_render::light::falloff(8.5, 30.0, 10.0) as f32;
    near("the lamp inside the room", at(8, 0).r, lamp, 0.05)?;
    // The room's corners span 55 of 360 degrees from here, so it sees 0.847 of the sky.
    near("in the open", at(40, 26).r, 0.4236, 0.01)?;
    near("beyond the ambient's range", at(-43, -27).r, 0.25, 0.02)?;
    near("set unlit", at(-33, -27).r, 0.25, 0.02)?;
    near("the outer face", at(0, -15).r, 0.5, 0.1)?;
    // The walls' first two texels inside, all round, corners too. A wide span there once reached
    // through the wall to the open air outside, turning the light away from the room: black.
    let sides = (-18..18).flat_map(|x| [(x, -14), (x, -13), (x, 12), (x, 13)]);
    let ends = (-14..14).flat_map(|y| [(-18, y), (-17, y), (16, y), (17, y)]);
    for (x, y) in sides.chain(ends) {
        let red = at(x, y).r;
        if red < 0.03 {
            return Err(format!("the wall's inside at ({x}, {y}): red {red}"));
        }
    }
    Ok(())
}

/// An L of rock (a wall from x 0 to 8, y -24 to 24, and a floor from x 0 to 40, y 16 to 24) over a
/// white backdrop under grey ambient, in a GI group with `ao`: the corner between them faces up and
/// right, at (8, 16).
pub fn draw_gi_ao(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    ao: engine_render::groups::AmbientOcclusion,
) {
    use engine_render::light::LightRange;
    let mut atlas = AtlasBuilder::new(4);
    atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(gpu, &atlas).unwrap();
    let mut group = LayerGroup::new(-10..=10);
    group.ambient_occlusion = ao;
    renderer.set_groups(vec![group]).unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let grey = Color::linear(0.5, 0.5, 0.5, 1.0);
    scene
        .set_lighting(vec![LightRange::new(-10..=10, grey)])
        .unwrap();
    add_backdrop(&mut scene);
    for (x, y, across, down) in [(0.0, -24.0, 8.0, 48.0), (0.0, 16.0, 40.0, 8.0)] {
        let rock = Visual::Sprite(Sprite {
            size: (across, down),
            ..white_sprite(1.0, Color::WHITE)
        });
        scene.add(Pass::World, None, 0, rock, Transform::at(x, y));
    }
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// [`draw_gi_ao`]'s checks, `off` without AO and `on` with full strength: far from the rock the light
/// is unchanged; beside the wall it is darker; darker still in the corner; and the floor's flat
/// face, inside the rock, is unchanged.
pub fn check_gi_ao(off: &[u8], on: &[u8]) -> Result<(), String> {
    let (w, _) = GI_SIZE;
    let red = |frame: &[u8], wx: i32, wy: i32| {
        let (x, y) = ((wx + 48) as usize, (wy + 32) as usize);
        Color::srgb8(frame[4 * (y * w as usize + x)], 0, 0, 255).r
    };
    let ratio = |wx, wy| red(on, wx, wy) / red(off, wx, wy).max(1e-6);
    let far = ratio(-40, -28);
    if (far - 1.0).abs() > 0.01 {
        return Err(format!("far from the rock: {far} of the light without AO"));
    }
    let beside = ratio(10, -12);
    if beside > 0.9 {
        return Err(format!("beside the wall: {beside} of the light without AO"));
    }
    let corner = ratio(10, 14);
    if corner >= beside {
        return Err(format!(
            "the corner {corner} isn't darker than beside the wall {beside}"
        ));
    }
    let face = ratio(30, 18);
    if (face - 1.0).abs() > 0.02 {
        return Err(format!(
            "the floor's flat face: {face} of the light without AO"
        ));
    }
    Ok(())
}

/// [`draw_gi_ao`]'s smoothness at a large radius, `off` without AO and `on` with it: along a row
/// above the floor, moving away from the wall, the light lost to AO changes by at most 0.05 of the
/// light between neighbouring pixels (it stepped where each sample crossed a rock edge).
pub fn check_gi_ao_smooth(off: &[u8], on: &[u8]) -> Result<(), String> {
    let (w, _) = GI_SIZE;
    let red = |frame: &[u8], wx: i32, wy: i32| {
        let (x, y) = ((wx + 48) as usize, (wy + 32) as usize);
        Color::srgb8(frame[4 * (y * w as usize + x)], 0, 0, 255).r
    };
    let ratio = |wx| red(on, wx, -8) / red(off, wx, -8).max(1e-6);
    for wx in 10..46 {
        let (a, b) = (ratio(wx), ratio(wx + 1));
        if (a - b).abs() > 0.05 {
            return Err(format!("a step at x {wx}: {a} to {b}"));
        }
    }
    Ok(())
}

/// Halos (M8) on a grey backdrop, all unlit: a blue square (x -30 to -20, y -10 to 0) drawn first;
/// a white square (x -20 to 0, y -10 to 10) with a red outline 2 pixels wide; a green square (x -2
/// to 6, y -4 to 4) drawn after, over its edge; a white square (x 20 to 30, y -10 to 0) with a
/// gold glow of radius 8; and a white mesh square (x 20 to 30, y 6 to 16) with a cyan outline 2
/// pixels wide. In one layer group, without GI.
pub fn draw_halos(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    use engine_render::halo::{Glow, Outline};
    use engine_render::scene::MeshId;
    use engine_render::shapes;
    let mut atlas = AtlasBuilder::new(4);
    atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(gpu, &atlas).unwrap();
    let square = shapes::Shape {
        parts: vec![shapes::Part::fill(
            shapes::Path::rect(0.0, 0.0, 10.0, 10.0),
            shapes::Paint::Solid(Color::WHITE),
        )],
        pen: None,
    };
    renderer.add_shape(gpu, MeshId(920), square).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let grey = Color::linear(0.25, 0.25, 0.25, 1.0);
    let squares = [
        (-1, (-48.0, -32.0, 96.0, 64.0), grey),
        (
            0,
            (-30.0, -10.0, 10.0, 10.0),
            Color::linear(0.0, 0.0, 1.0, 1.0),
        ),
        (1, (-20.0, -10.0, 20.0, 20.0), Color::WHITE),
        (2, (-2.0, -4.0, 8.0, 8.0), Color::linear(0.0, 1.0, 0.0, 1.0)),
        (1, (20.0, -10.0, 10.0, 10.0), Color::WHITE),
    ];
    let mut nodes = Vec::new();
    for (layer, (x, y, across, down), tint) in squares {
        let art = Visual::Sprite(Sprite {
            size: (across, down),
            ..white_sprite(1.0, tint)
        });
        let node = scene.add(Pass::World, None, layer, art, Transform::at(x, y));
        scene.set_lit(node, 0.0);
        nodes.push(node);
    }
    let red = Color::linear(1.0, 0.0, 0.0, 1.0);
    scene
        .set_outline(nodes[2], Some(Outline::new(red, 2.0)))
        .unwrap();
    let gold = Color::linear(1.0, 0.7, 0.1, 1.0);
    scene
        .set_glow(nodes[4], Some(Glow::new(gold, 8.0)))
        .unwrap();
    let mesh = Visual::Mesh {
        mesh: MeshId(920),
        tint: Color::WHITE,
    };
    let node = scene.add(Pass::World, None, 1, mesh, Transform::at(20.0, 6.0));
    scene.set_lit(node, 0.0);
    let cyan = Color::linear(0.0, 1.0, 1.0, 1.0);
    scene
        .set_outline(node, Some(Outline::new(cyan, 2.0)))
        .unwrap();
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// [`draw_halos`]' checks, by each pixel covering world x to x + 1 and y to y + 1.
pub fn check_halos(frame: &[u8]) -> Result<(), String> {
    let (w, _) = GI_SIZE;
    let at = |wx: i32, wy: i32| {
        let (x, y) = ((wx + 48) as usize, (wy + 32) as usize);
        let i = 4 * (y * w as usize + x);
        Color::srgb8(frame[i], frame[i + 1], frame[i + 2], 255)
    };
    let near = |name: &str, c: Color, want: [f32; 3]| {
        let got = [c.r, c.g, c.b];
        if got.iter().zip(want).any(|(g, w)| (g - w).abs() > 0.03) {
            return Err(format!("{name}: {got:?}, expected {want:?}"));
        }
        Ok(())
    };
    near(
        "the outline left of its square",
        at(-21, 5),
        [1.0, 0.0, 0.0],
    )?;
    near(
        "the outline over the square behind",
        at(-21, -5),
        [1.0, 0.0, 0.0],
    )?;
    near("3 pixels out, past the outline", at(-23, 5), [0.25; 3])?;
    near("inside the outlined square", at(-10, 0), [1.0; 3])?;
    near(
        "the square in front, over the outline",
        at(1, 0),
        [0.0, 1.0, 0.0],
    )?;
    near("past the glow", at(40, -5), [0.25; 3])?;
    near("the mesh's outline", at(19, 10), [0.0, 1.0, 1.0])?;
    near("past the mesh's outline", at(17, 10), [0.25; 3])?;
    near("inside the mesh", at(25, 10), [1.0; 3])?;
    let glow = at(30, -5);
    if glow.r < 0.5 || glow.r <= glow.b + 0.2 {
        return Err(format!("just past the glowing square: {glow:?}"));
    }
    let further = at(34, -5);
    if !(further.r < glow.r && further.r > 0.26) {
        return Err(format!(
            "4 pixels past it {further:?}, against {glow:?} at 0"
        ));
    }
    Ok(())
}

/// A wall one GI texel thick at Medium with a bright glow to its right, so the wall's texels take
/// bright light from the right, and a mapped sprite beside a plain one on the left's shadow-free
/// side, for [`check_gi_guard`].
pub fn draw_gi_guard(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    let glow = TextureId(913);
    let mut atlas = AtlasBuilder::new(4);
    let disc = GiShape {
        id: glow,
        at: (0, 0),
        size: (16, 16),
        shape: Shape::Disc {
            center: (8.0, 8.0),
            radius: 8.0,
        },
        alpha: 1.0,
        tint: Color::WHITE,
        part: Part::Glow,
    };
    atlas.add(glow, gi_art(&disc));
    atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GiPreset::Medium,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    scene
        .set_lighting(vec![engine_render::light::LightRange::new(
            -10..=10,
            Color::BLACK,
        )])
        .unwrap();
    add_backdrop(&mut scene);
    let wall = Visual::Sprite(Sprite {
        size: (2.0, 400.0),
        ..white_sprite(1.0, Color::WHITE)
    });
    scene.add(Pass::World, None, 0, wall, Transform::at(-6.0, -200.0));
    let lamp = Visual::Sprite(Sprite {
        texture: glow,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: (16 * PER) as f64,
            height: (16 * PER) as f64,
        },
        size: (16.0, 16.0),
        anchor: (0.0, 0.0),
        tint: Color::glow(4.0, 4.0, 4.0),
    });
    let node = scene.add(Pass::World, None, 0, lamp, Transform::at(8.0, -8.0));
    scene.set_lit(node, 0.0);
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// Design 3.2's guard: the wall's texels hold bright light from its far side, which must not reach
/// the pixels on its dark side. Each pixel in the row just left of the wall is no brighter than
/// the row 4 further left, by 2/255; and light does arrive on the wall's right.
pub fn check_gi_guard(frame: &[u8]) -> Result<(), String> {
    let (w, h) = GI_SIZE;
    let at = |wx: i32, wy: i32| {
        let (x, y) = ((wx + w as i32 / 2) as usize, (wy + h as i32 / 2) as usize);
        let i = 4 * (y * w as usize + x);
        Color::srgb8(frame[i], frame[i + 1], frame[i + 2], 255).r
    };
    for y in [-20, -10, 0, 10, 20] {
        let (beside, further) = (at(-7, y), at(-11, y));
        if beside > further + 2.0 / 255.0 {
            return Err(format!(
                "row {y}: beside the wall {beside}, further off {further}"
            ));
        }
    }
    if at(-2, 0) < 0.1 {
        return Err(format!("the lit side reads {}", at(-2, 0)));
    }
    Ok(())
}

/// Two sprites side by side under a glow, one with maps whose front map is half (so it would read
/// half as bright if its maps were used), and a group with GI (`DECISIONS.md`, "3b-GI M3, part
/// (b)": mapped art lights flat until M7).
pub fn draw_gi_mapped(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    let (mapped, plain) = (TextureId(914), TextureId(915));
    let solid = || Image::new((4, 4), vec![255; 64]).unwrap();
    let flat_a = Image::new((4, 4), [128, 128, 128, 255].repeat(16)).unwrap();
    let flat_b = Image::new((4, 4), [128, 128, 128, 0].repeat(16)).unwrap();
    let mut atlas = AtlasBuilder::new(0);
    atlas.add_lit(mapped, solid(), [flat_a, flat_b]);
    atlas.add(plain, solid());
    atlas.add(GI_WHITE, solid());
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: 30.0,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let half = Color::linear(0.5, 0.5, 0.5, 1.0);
    scene
        .set_lighting(vec![engine_render::light::LightRange::new(-10..=10, half)])
        .unwrap();
    for (texture, x) in [(mapped, -12.0), (plain, 4.0)] {
        let art = Visual::Sprite(Sprite {
            texture,
            ..white_sprite(8.0, Color::WHITE)
        });
        let node = scene.add(Pass::World, None, 0, art, Transform::at(x, -4.0));
        scene.set_gi(node, Some(GiNode::none())).unwrap();
    }
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// What art [`draw_gi_direction`] draws its sphere as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiSphereArt {
    Plain,
    Normal,
    SixWay,
}

/// A lamp at world (x, y), and its colour.
pub type GiLamp = ((f64, f64), [f32; 3]);

/// [`GI_DIRECTION_SIZE`]'s middle holds a 32-texel sphere, top-left at world (-16, -16), under point
/// lamps at `lamps`, and walls at world (left, top, width, height) if any. It doesn't block light.
pub const GI_DIRECTION_SIZE: (u32, u32) = (160, 160);

pub fn draw_gi_direction(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    art: GiSphereArt,
    elevation: f32,
    lamps: &[GiLamp],
) {
    draw_gi_sphere(gpu, renderer, target, art, elevation, lamps, false);
}

/// [`draw_gi_direction`] with a sphere that blocks light.
pub fn draw_gi_direction_blocking(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    art: GiSphereArt,
    elevation: f32,
    lamps: &[GiLamp],
) {
    draw_gi_sphere(gpu, renderer, target, art, elevation, lamps, true);
}

fn draw_gi_sphere(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    art: GiSphereArt,
    elevation: f32,
    lamps: &[GiLamp],
    blocks: bool,
) {
    use engine_render::light::{Light, LightRange, PointLight};
    let sphere = TextureId(930);
    let (disc, mut atlas) = (super::sphere_disc(), AtlasBuilder::new(0));
    match art {
        GiSphereArt::Plain => atlas.add(sphere, disc),
        GiSphereArt::SixWay => atlas.add_lit(sphere, disc, super::sphere_light_maps()),
        GiSphereArt::Normal => atlas
            .add_normal(sphere, disc, super::sphere_normal_map(), None)
            .unwrap(),
    }
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 0.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let black = Color::linear(0.0, 0.0, 0.0, 1.0);
    scene
        .set_lighting(vec![LightRange::new(-10..=10, black)])
        .unwrap();
    let image = Visual::Sprite(Sprite {
        texture: sphere,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 32.0,
            height: 32.0,
        },
        ..white_sprite(32.0, Color::WHITE)
    });
    let node = scene.add(Pass::World, None, 0, image, Transform::at(-16.0, -16.0));
    if !blocks {
        scene.set_gi(node, Some(GiNode::none())).unwrap();
    }
    for &((x, y), c) in lamps {
        let color = Color::linear(c[0], c[1], c[2], 1.0);
        let lamp = Visual::Light(Light::Point(PointLight::new(color, 400.0, 40.0)));
        scene.add(Pass::World, None, 0, lamp, Transform::at(x, y));
    }
    let viewport = (target.size.0 as f64, target.size.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// [`GI_HEIGHT_ART`]-wide flat normal art at world (0, 0) to its size, with a height map whose column
/// [`GI_HEIGHT_BAR`] is 1 high if `tall`, under `lamps`, at `zoom`. It doesn't block light.
pub const GI_HEIGHT_ART: u32 = 96;
pub const GI_HEIGHT_BAR: u32 = 48;
pub const GI_HEIGHT_SIZE: (u32, u32) = (320, 320);

#[allow(clippy::too_many_arguments)]
pub fn draw_gi_height(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    tall: bool,
    elevation: f32,
    zoom: f64,
    lamps: &[GiLamp],
) {
    use engine_render::light::{Light, LightRange, PointLight};
    let art = TextureId(931);
    let n = GI_HEIGHT_ART;
    let solid = Image::new((n, n), vec![255; (n * n * 4) as usize]).unwrap();
    let normal = Image::new((n, n), [128, 128, 255, 255].repeat((n * n) as usize)).unwrap();
    let mut height = vec![0; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..2 {
            let at = (4 * (y * n + GI_HEIGHT_BAR + x)) as usize;
            height[at] = 255;
        }
    }
    let height = Image::new((n, n), height).unwrap();
    let mut atlas = AtlasBuilder::new(0);
    atlas
        .add_normal(art, solid, normal, tall.then_some(height))
        .unwrap();
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 0.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation,
            height_scale: 16.0,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((n as f64 / 2.0, n as f64 / 2.0), zoom));
    let black = Color::linear(0.0, 0.0, 0.0, 1.0);
    scene
        .set_lighting(vec![LightRange::new(-10..=10, black)])
        .unwrap();
    let image = Visual::Sprite(Sprite {
        texture: art,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: n as f64,
            height: n as f64,
        },
        ..white_sprite(n as f64, Color::WHITE)
    });
    let node = scene.add(Pass::World, None, 0, image, Transform::at(0.0, 0.0));
    scene.set_gi(node, Some(GiNode::none())).unwrap();
    for &((x, y), c) in lamps {
        let color = Color::linear(c[0], c[1], c[2], 1.0);
        let lamp = Visual::Light(Light::Point(PointLight::new(color, 800.0, 40.0)));
        scene.add(Pass::World, None, 0, lamp, Transform::at(x, y));
    }
    let viewport = (target.size.0 as f64, target.size.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// The red channel in linear of [`draw_gi_height`]'s row through the art's middle, at art column `x`.
pub fn gi_height_at(frame: &[u8], x: f64, zoom: f64) -> f64 {
    let (w, h) = GI_HEIGHT_SIZE;
    let middle = GI_HEIGHT_ART as f64 / 2.0;
    let px = (w as f64 / 2.0 + (x + 0.5 - middle) * zoom) as u32;
    let at = (4 * ((h / 2) * w + px)) as usize;
    let c = frame[at] as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        engine_core::math::pow((c + 0.055) / 1.055, 2.4)
    }
}

/// How far each texel of the sphere is from what `response` to each lamp's true direction expects,
/// as a ratio to the plain sprite's light in each colour: its mean and worst over the texels with
/// enough light to read. `mapped` and `plain` are [`draw_gi_direction`]'s frames.
pub fn gi_direction_error(
    mapped: &[u8],
    plain: &[u8],
    lamps: &[GiLamp],
    elevation: f32,
    response: impl Fn([f64; 3], [f64; 3]) -> f64,
) -> (f64, f64, usize) {
    let linear = |v: u8| {
        let c = v as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            engine_core::math::pow((c + 0.055) / 1.055, 2.4)
        }
    };
    let (w, h) = GI_DIRECTION_SIZE;
    let e = (elevation as f64).to_radians();
    let (mut sum, mut worst, mut n) = (0.0f64, 0.0f64, 0usize);
    for ty in 0..32u32 {
        for tx in 0..32u32 {
            let Some(normal) = super::sphere_normal(tx, ty) else {
                continue;
            };
            let (px, py) = (w / 2 - 16 + tx, h / 2 - 16 + ty);
            let at = (4 * (py * w + px)) as usize;
            let world = (
                px as f64 + 0.5 - w as f64 / 2.0,
                py as f64 + 0.5 - h as f64 / 2.0,
            );
            for c in 0..3 {
                let flat = linear(plain[at + c]);
                if flat < 0.05 {
                    continue;
                }
                // Each lamp's share of this colour, by its falloff against distance from here.
                let (mut total, mut shaded) = (0.0, 0.0);
                for &((lx, ly), color) in lamps {
                    let (dx, dy) = (lx - world.0, ly - world.1);
                    let length = (dx * dx + dy * dy).sqrt();
                    let flat = engine_core::math::cos(e);
                    let d = [
                        flat * dx / length,
                        -flat * dy / length,
                        engine_core::math::sin(e),
                    ];
                    let weight = color[c] as f64 / length;
                    total += weight;
                    shaded += weight * response(normal, d);
                }
                if total <= 0.0 {
                    continue;
                }
                let error = (linear(mapped[at + c]) / flat - shaded / total).abs();
                sum += error;
                worst = worst.max(error);
                n += 1;
            }
        }
    }
    (sum / n.max(1) as f64, worst, n)
}

/// The mapped sprite of [`draw_gi_mapped`] takes half the plain sprite's light, in linear.
pub fn check_gi_mapped_native(frame: &[u8]) -> Result<(), String> {
    let (w, h) = GI_SIZE;
    let at = |wx: i32, wy: i32| {
        let (x, y) = ((wx + w as i32 / 2) as usize, (wy + h as i32 / 2) as usize);
        frame[4 * (y * w as usize + x)]
    };
    let linear = |v: u8| {
        let c = v as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            engine_core::math::pow((c + 0.055) / 1.055, 2.4)
        }
    };
    let (mapped, plain) = (at(-8, 0), at(8, 0));
    let ratio = linear(mapped) / linear(plain);
    if !(0.42..=0.58).contains(&ratio) || plain < 100 {
        return Err(format!("mapped {mapped}, plain {plain}, ratio {ratio:.3}"));
    }
    Ok(())
}

/// One GI texel a pixel: what these checks compare with their CPU references at, and where M3's
/// accuracy bar was set (`DECISIONS.md`, "3b-GI, the cost spike").
pub const GI_FULL: GiPreset = GiPreset::Custom(engine_render::gi::GiQuality {
    scale: 1.0,
    spacing: 1,
    margin: 0.25,
    rays: 1,
    fix_under: engine_render::gi::GI_FIX_UNDER,
});

/// A plain scene with point lights at world `lights` for the K2 checks: nothing else occludes or
/// emits, at `preset` and `zoom`, in a `viewport`-sized target.
/// GI's memory budgets in MiB, of its own targets: who, the preset and size they run at, and the
/// budget (`DECISIONS.md`, "3b-GI M6, memory budgets and comparisons"). Desktop has none.
pub const GI_MEMORY_BUDGETS: [(&str, GiPreset, (u32, u32), f64); 3] = [
    ("WebGL2", GiPreset::Low, (1920, 1080), 48.0),
    ("phone", GiPreset::Medium, (1920, 1080), 72.0),
    ("Deck", GiPreset::Medium, (1280, 800), 96.0),
];

pub fn draw_gi_points(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    preset: GiPreset,
    zoom: f64,
    lights: &[engine_render::light::PointLight],
    at: &[Transform],
) {
    draw_gi_points_walled(gpu, renderer, target, preset, zoom, lights, at, &[]);
}

/// [`draw_gi_points`] with opaque walls at world `walls` (left, top, width, height).
#[allow(clippy::too_many_arguments)]
pub fn draw_gi_points_walled(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    preset: GiPreset,
    zoom: f64,
    lights: &[engine_render::light::PointLight],
    at: &[Transform],
    walls: &[(f64, f64, f64, f64)],
) {
    let center = (0.0, 0.0);
    draw_gi_points_seen(
        gpu, renderer, target, preset, center, zoom, lights, at, walls,
    );
}

/// As [`draw_gi_points_walled`], with the view at `center`.
#[allow(clippy::too_many_arguments)]
pub fn draw_gi_points_seen(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    preset: GiPreset,
    center: (f64, f64),
    zoom: f64,
    lights: &[engine_render::light::PointLight],
    at: &[Transform],
    walls: &[(f64, f64, f64, f64)],
) {
    use engine_render::light::Light;
    // Once per renderer, so one renderer can draw this frame after frame.
    if renderer.region(GI_WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(4);
        atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new(center, zoom));
    for (light, place) in lights.iter().zip(at) {
        let visual = Visual::Light(Light::Point(*light));
        scene.add(Pass::World, None, 0, visual, *place);
    }
    for &(x, y, across, down) in walls {
        let wall = Visual::Sprite(Sprite {
            size: (across, down),
            ..white_sprite(1.0, Color::WHITE)
        });
        scene.add(Pass::World, None, 0, wall, Transform::at(x, y));
    }
    let viewport = (target.size.0 as f64, target.size.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// Each light's mark is in emission's alpha as its cluster's first row + 1, and its colour stays out
/// of emission's rgb, and the field stays out of it (`DECISIONS.md`, "3b-GI M3, part (e)"). The
/// scene: two touching lights at world (-10, 0) and (-7, 0), one alone at (30, 10), at full scale.
pub fn check_gi_marks(inputs: &GiInputData, distance: &[f32]) -> Result<(), String> {
    let d = inputs.domain;
    let at = |x: f64, y: f64| {
        let tx = ((x - d.origin.0) / d.texel) as u32;
        let ty = ((y - d.origin.1) / d.texel) as u32;
        (ty * d.size.0 + tx) as usize
    };
    for (x, y, index) in [
        (-10.0, 0.0, 1.0),
        (-7.0, 0.0, 1.0),
        (-12.5, 2.5, 1.0),
        (30.0, 10.0, 3.0),
        (35.5, 15.5, 3.0),
    ] {
        let i = at(x, y);
        if inputs.emission[i][3] != index {
            return Err(format!(
                "({x}, {y}): alpha {}, not {index}",
                inputs.emission[i][3]
            ));
        }
        if inputs.emission[i][0] != 0.0 {
            return Err(format!("({x}, {y}): rgb {:?}", inputs.emission[i]));
        }
        if distance[i] < 0.0 {
            return Err(format!("({x}, {y}): in the field, {}", distance[i]));
        }
    }
    for (x, y) in [(-18.0, 0.0), (10.0, 0.0), (30.0, 18.0)] {
        let i = at(x, y);
        if inputs.emission[i][3] != 0.0 {
            return Err(format!(
                "({x}, {y}) is marked: alpha {}",
                inputs.emission[i][3]
            ));
        }
    }
    Ok(())
}

/// One light's K2 calibration: where it was drawn, how, and how far out to judge it.
#[derive(Clone, Copy, Debug)]
pub struct GiCalibration {
    pub core: f64,
    pub zoom: f64,
    pub size: (u32, u32),
    /// The smallest d / core judged.
    pub nearest: f64,
}

/// The light every calibration uses: 2 white, its radius 8 × core, at a point off the GI grid.
pub const GI_CALIBRATION_AT: (f64, f64) = (3.3, -2.6);

/// How one calibration went (design 4.6.1): the samples at d / core of 0.25, 0.5, 1, 2, 4 and 8
/// along 8 directions against 3b's falloff.
#[derive(Clone, Debug)]
pub struct GiCalibrationReport {
    pub samples: usize,
    pub misses: Vec<String>,
    /// The largest relative error at each d / core.
    pub worst: Vec<(f64, f64)>,
}

/// Irradiance at a world point, bilinear between texel centres.
fn irradiance_at(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
    x: f64,
    y: f64,
) -> f64 {
    let gx = (x - d.origin.0) / d.texel - 0.5;
    let gy = (y - d.origin.1) / d.texel - 0.5;
    let (tx, ty) = (gx.floor() as u32, gy.floor() as u32);
    let (fx, fy) = (gx - gx.floor(), gy - gy.floor());
    let at = |dx: u32, dy: u32| irradiance[((ty + dy) * d.size.0 + tx + dx) as usize][0] as f64;
    (at(0, 0) * (1.0 - fx) + at(1, 0) * fx) * (1.0 - fy)
        + (at(0, 1) * (1.0 - fx) + at(1, 1) * fx) * fy
}

/// Design 4.6.1's bar: within 5%, or 1/255 in linear light after tone mapping, whichever is larger
/// (`DECISIONS.md`, "3b-GI M3, K2's rays and bars").
fn within_calibration(got: f64, want: f64) -> bool {
    let shown = |v: f64| engine_render::finish::tone_map([v as f32; 3])[0] as f64;
    (got - want).abs() <= 0.05 * want || (shown(got) - shown(want)).abs() <= 1.0 / 255.0
}

/// Holds a calibration report to the bar.
pub fn check_gi_calibration(name: &str, report: &GiCalibrationReport) -> Result<(), String> {
    eprintln!("GI calibration, {name}: {report:?}");
    if report.misses.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{name}: {} of {}: {:?}",
            report.misses.len(),
            report.samples,
            report.misses
        ))
    }
}

/// Draws one calibration's light at `preset`.
pub fn draw_gi_calibration(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    c: GiCalibration,
    preset: GiPreset,
) {
    let color = Color::linear(2.0, 2.0, 2.0, 1.0);
    let light = engine_render::light::PointLight::new(color, 8.0 * c.core, c.core);
    let at = Transform::at(GI_CALIBRATION_AT.0, GI_CALIBRATION_AT.1);
    draw_gi_points(gpu, renderer, target, preset, c.zoom, &[light], &[at]);
}

/// The calibrations every rasterizer runs: the design's three cores, each about 16 GI texels by
/// zoom, and core 8 texels from 0.5 × core out, where 0.25 × core lands inside the disc.
pub const GI_CALIBRATIONS: [GiCalibration; 4] = [
    GiCalibration {
        core: 16.0,
        zoom: 1.0,
        size: (320, 320),
        nearest: 0.25,
    },
    GiCalibration {
        core: 64.0,
        zoom: 0.25,
        size: (320, 320),
        nearest: 0.25,
    },
    GiCalibration {
        core: 256.0,
        zoom: 0.0625,
        size: (320, 320),
        nearest: 0.25,
    },
    GiCalibration {
        core: 8.0,
        zoom: 1.0,
        size: (160, 160),
        nearest: 0.5,
    },
];

/// Core 64 GI texels at zoom 1, native only: its domain is about 1,500 wide.
pub const GI_LARGE_CALIBRATION: GiCalibration = GiCalibration {
    core: 64.0,
    zoom: 1.0,
    size: (1024, 1024),
    nearest: 0.25,
};

/// The nearest-texel read of [`irradiance_at`]'s domain, for samples beside walls.
fn nearest_at(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
    x: f64,
    y: f64,
) -> f64 {
    let tx = ((x - d.origin.0) / d.texel) as u32;
    let ty = ((y - d.origin.1) / d.texel) as u32;
    irradiance[(ty * d.size.0 + tx) as usize][0] as f64
}

const GI_WALL_LIGHT_AT: (f64, f64) = (-10.0, 0.0);

/// A light left of a tall wall, for [`check_gi_wall`]: core 16, radius 128, High.
pub fn draw_gi_wall(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    let color = Color::linear(2.0, 2.0, 2.0, 1.0);
    let light = engine_render::light::PointLight::new(color, 128.0, 16.0);
    let at = Transform::at(GI_WALL_LIGHT_AT.0, GI_WALL_LIGHT_AT.1);
    let walls = [(10.0, -300.0, 6.0, 600.0)];
    draw_gi_points_walled(gpu, renderer, target, GI_FULL, 1.0, &[light], &[at], &walls);
}

/// Design 4.6.1's occluder check: behind the wall at most 1% of the open value; and in front of it,
/// well off the wall, on the curve.
pub fn check_gi_wall(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
) -> Result<(), String> {
    use engine_render::light::falloff;
    let (lx, ly) = GI_WALL_LIGHT_AT;
    let open = |x: f64, y: f64| {
        let distance = ((x - lx) * (x - lx) + (y - ly) * (y - ly)).sqrt();
        2.0 * falloff(distance, 128.0, 16.0)
    };
    let behind = [
        (20.0, 0.0),
        (24.0, 0.0),
        (32.0, 0.0),
        (32.0, 30.0),
        (50.0, -40.0),
        (80.0, 0.0),
        (60.0, 60.0),
    ];
    for (x, y) in behind {
        let got = nearest_at(d, irradiance, x, y);
        if got > 0.01 * open(x, y) {
            return Err(format!("behind, ({x}, {y}): {got} of {}", open(x, y)));
        }
    }
    let got = irradiance_at(d, irradiance, -40.0, 0.0);
    if !within_calibration(got, open(-40.0, 0.0)) {
        return Err(format!("in front: {got} against {}", open(-40.0, 0.0)));
    }
    Ok(())
}

const GI_SPOT_AT: (f64, f64) = (-50.0, 0.0);
const GI_SPOT_INNER: f64 = 20.0;
const GI_SPOT_OUTER: f64 = 40.0;

/// A spot along +x with a 20 to 40 degree cone, core 16, radius 128, full scale, for [`check_gi_spot`].
pub fn draw_gi_spot(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    use engine_render::light::{Cone, PointLight};
    let color = Color::linear(2.0, 2.0, 2.0, 1.0);
    let spot = PointLight {
        cone: Some(Cone {
            inner: GI_SPOT_INNER.to_radians(),
            outer: GI_SPOT_OUTER.to_radians(),
        }),
        ..PointLight::new(color, 128.0, 16.0)
    };
    let at = Transform::at(GI_SPOT_AT.0, GI_SPOT_AT.1);
    draw_gi_points(gpu, renderer, target, GI_FULL, 1.0, &[spot], &[at]);
}

/// A spot's cone, away from its edge (`DECISIONS.md`, "3b-GI M3, K2's rays and bars"): within the
/// bar where the cone is more than a probe spacing from the inner edge, and at most 0.5% of the
/// on-axis value (or 1/255) more than one past the outer. Edge values are printed for M5. The
/// spacing is that of the level holding the sample's distance.
pub fn check_gi_spot(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
) -> Result<(), String> {
    use engine_render::gi::internal::cascades;
    use engine_render::light::{Cone, cone_factor, falloff};
    let levels = cascades(d.size, 1);
    let cone = Cone {
        inner: GI_SPOT_INNER.to_radians(),
        outer: GI_SPOT_OUTER.to_radians(),
    };
    let (mut inside, mut outside) = (0, 0);
    let mut edge = Vec::new();
    for distance in [16.0, 32.0, 64.0] {
        let level = levels
            .iter()
            .find(|c| distance < c.start + c.length)
            .expect("a level holds it");
        let margin = engine_core::math::atan(level.spacing as f64 / distance).to_degrees();
        let on_axis = 2.0 * falloff(distance, 128.0, 16.0);
        for degrees in [0, 5, 10, 15, 20, 30, 35, 40, 50, 60, 70, 90, 135, 180] {
            let degrees = degrees as f64;
            let a = degrees.to_radians();
            let x = GI_SPOT_AT.0 + distance * engine_core::math::cos(a);
            let y = GI_SPOT_AT.1 + distance * engine_core::math::sin(a);
            let got = irradiance_at(d, irradiance, x, y);
            let want = on_axis * cone_factor(Some(cone), a);
            if degrees < GI_SPOT_INNER - margin {
                inside += 1;
                if !within_calibration(got, want) {
                    return Err(format!(
                        "inside, {degrees} at {distance}: {got} against {want}"
                    ));
                }
            } else if degrees > GI_SPOT_OUTER + margin {
                outside += 1;
                let shown = engine_render::finish::tone_map([got as f32; 3])[0] as f64;
                if got > 0.005 * on_axis && shown > 1.0 / 255.0 {
                    return Err(format!(
                        "outside, {degrees} at {distance}: {got} of {on_axis}"
                    ));
                }
            } else {
                edge.push(format!("{degrees} at {distance}: {got:.3} / {want:.3}"));
            }
        }
    }
    eprintln!("GI spot's edge, got / 3b: {}", edge.join(", "));
    if inside < 6 || outside < 6 {
        return Err(format!("{inside} samples inside, {outside} outside"));
    }
    Ok(())
}

/// Two lights close enough to share a cluster, and one alone for [`check_gi_cluster`]: core 16,
/// radius 128, full scale, at (-1, 0) and (2, 0), both or the first only.
pub fn draw_gi_cluster(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    let color = Color::linear(1.0, 1.0, 1.0, 1.0);
    let light = engine_render::light::PointLight::new(color, 128.0, 16.0);
    let at = [Transform::at(-1.0, 0.0), Transform::at(2.0, 0.0)];
    draw_gi_points(gpu, renderer, target, GI_FULL, 1.0, &[light; 2], &at);
}

/// Overlapping lights both arrive (`DECISIONS.md`, "3b-GI M3, part (c), K2"): the sum of their
/// curves on the bar, at points around them.
pub fn check_gi_cluster(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
) -> Result<(), String> {
    use engine_render::light::falloff;
    let curve =
        |x: f64, y: f64, lx: f64| falloff(((x - lx) * (x - lx) + y * y).sqrt(), 128.0, 16.0);
    for (x, y) in [
        (30.0, 0.0),
        (-30.0, 0.0),
        (0.0, 30.0),
        (20.0, -20.0),
        (-50.0, 40.0),
    ] {
        let want = curve(x, y, -1.0) + curve(x, y, 2.0);
        let got = irradiance_at(d, irradiance, x, y);
        if !within_calibration(got, want) {
            return Err(format!("({x}, {y}): {got} against {want}"));
        }
    }
    Ok(())
}

/// Judges a calibration's irradiance against 3b's curve; `factor` is what a spot's cone leaves.
pub fn gi_calibration_report(
    c: GiCalibration,
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
    factor: impl Fn(f64) -> f64,
) -> GiCalibrationReport {
    use engine_render::light::falloff;
    let radius = 8.0 * c.core;
    let mut report = GiCalibrationReport {
        samples: 0,
        misses: Vec::new(),
        worst: Vec::new(),
    };
    for ratio in [0.25, 0.5, 1.0, 2.0, 4.0, 8.0] {
        if ratio < c.nearest {
            continue;
        }
        let mut worst: f64 = 0.0;
        for k in 0..8 {
            let angle = k as f64 * std::f64::consts::FRAC_PI_4;
            let (dx, dy) = (engine_core::math::cos(angle), engine_core::math::sin(angle));
            let at = ratio * c.core;
            let (x, y) = (GI_CALIBRATION_AT.0 + dx * at, GI_CALIBRATION_AT.1 + dy * at);
            let want = 2.0 * falloff(at, radius, c.core) * factor(angle);
            let got = irradiance_at(d, irradiance, x, y);
            report.samples += 1;
            if want > 0.0 {
                worst = worst.max((got - want).abs() / want);
            }
            if !within_calibration(got, want) {
                report
                    .misses
                    .push(format!("d/core {ratio}, angle {k}: {got} against {want}"));
            }
        }
        report.worst.push((ratio, worst));
    }
    report
}

/// The ambient over [`draw_gi_pan`].
const GI_PAN_AMBIENT: [f32; 3] = [0.2, 0.2, 0.25];

/// Q3's pan scene: a static lit scene that stays inside the domain however [`gi_pan_center`] moves
/// the view, so no light or occluder enters or leaves it. `untidy` places its objects at positions
/// that aren't whole or dyadic numbers.
pub fn draw_gi_pan(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    center: (f64, f64),
    load: bool,
    untidy: bool,
) {
    use engine_render::light::{LightRange, PointLight};
    let glow = TextureId(916);
    if load {
        let disc = GiShape {
            id: glow,
            at: (0, 0),
            size: (6, 6),
            shape: Shape::Disc {
                center: (3.0, 3.0),
                radius: 3.0,
            },
            alpha: 1.0,
            tint: Color::WHITE,
            part: Part::Glow,
        };
        let mut atlas = AtlasBuilder::new(4);
        atlas.add(glow, gi_art(&disc));
        atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
        renderer
            .set_groups(vec![LayerGroup::new(-10..=10)])
            .unwrap();
        renderer
            .set_gi(Some(Gi {
                preset: GI_FULL,
                domains: vec![GiDomain::group(0..=0)],
                bounce: 1.0,
                rim: engine_render::gi::GI_RIM,
                disc_budget: 0,
                elevation: engine_render::gi::GI_ELEVATION,
                height_scale: engine_render::gi::GI_HEIGHT_SCALE,
                sky: GiSky::Ambient,
            }))
            .unwrap();
    }
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new(center, 1.0));
    let [r, g, b] = GI_PAN_AMBIENT;
    let dim = Color::linear(r, g, b, 1.0);
    let place = |tidy: (f64, f64), other: (f64, f64)| {
        let (x, y) = if untidy { other } else { tidy };
        Transform::at(x, y)
    };
    scene
        .set_lighting(vec![LightRange::new(-10..=10, dim)])
        .unwrap();
    add_backdrop(&mut scene);
    let rock = Visual::Sprite(white_sprite(8.0, Color::linear(0.5, 0.5, 0.5, 1.0)));
    let at = place((-10.0, -14.0), (-10.3, -14.7));
    scene.add(Pass::World, None, 0, rock, at);
    let lamp = Visual::Sprite(Sprite {
        texture: glow,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: (6 * PER) as f64,
            height: (6 * PER) as f64,
        },
        size: (6.0, 6.0),
        anchor: (0.0, 0.0),
        tint: Color::glow(2.0, 1.0, 0.5),
    });
    let at = place((8.0, -12.0), (8.13, -12.37));
    let node = scene.add(Pass::World, None, 0, lamp, at);
    scene.set_lit(node, 0.0);
    let red = Color::linear(1.5, 0.5, 0.25, 1.0);
    let point = engine_render::light::Light::Point(PointLight::new(red, 40.0, 8.0));
    let at = place((-4.5, 9.25), (-4.3, 9.1));
    scene.add(Pass::World, None, 0, Visual::Light(point), at);
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// The view's centre on frame `frame` of a pan at `speed` logical pixels a frame: back and forth
/// along a 48-long diagonal, so the scene stays in the domain (`DECISIONS.md`, "3b-GI M3, part
/// (d)").
pub fn gi_pan_center(speed: f64, frame: u32) -> (f64, f64) {
    let travel = speed * frame as f64;
    let along = (travel + 24.0).rem_euclid(96.0);
    let x = if along < 48.0 { along } else { 96.0 - along } - 24.0;
    (x, x * 0.25)
}

/// One pan's running comparison (Q3): each frame's irradiance against the last's at the world-fixed
/// texels both hold, past one coarsest-probe spacing from either domain's edge.
#[derive(Clone, Debug, Default)]
pub struct GiPanReport {
    pub frames: u32,
    pub texels: u64,
    pub changed: u64,
    pub largest: f32,
    /// The largest change over the larger value, where that value is at least 0.01.
    pub largest_share: f32,
    pub first: Option<String>,
    /// The largest difference between a backdrop pixel and the fixed surface light at its exact
    /// world position, after tone mapping.
    pub largest_shown: f32,
    last: Option<(engine_render::gi::internal::Domain, Vec<[f32; 4]>)>,
}

impl GiPanReport {
    pub fn add(&mut self, d: engine_render::gi::internal::Domain, irradiance: Vec<[f32; 4]>) {
        use engine_render::gi::internal::cascades;
        self.frames += 1;
        if let Some((old, before)) = &self.last {
            let coarsest = |d: &engine_render::gi::internal::Domain| {
                cascades(d.size, 1).last().unwrap().spacing as i64
            };
            let edge = coarsest(&d).max(coarsest(old));
            let at = |d: &engine_render::gi::internal::Domain| {
                (
                    (d.origin.0 / d.texel).round() as i64,
                    (d.origin.1 / d.texel).round() as i64,
                    d.size.0 as i64,
                    d.size.1 as i64,
                )
            };
            let (ax, ay, aw, ah) = at(old);
            let (bx, by, bw, bh) = at(&d);
            for y in (ay + edge).max(by + edge)..(ay + ah - edge).min(by + bh - edge) {
                for x in (ax + edge).max(bx + edge)..(ax + aw - edge).min(bx + bw - edge) {
                    let was = before[((y - ay) * aw + x - ax) as usize];
                    let now = irradiance[((y - by) * bw + x - bx) as usize];
                    self.texels += 1;
                    if was != now {
                        self.changed += 1;
                        for k in 0..4 {
                            let change = (was[k] - now[k]).abs();
                            self.largest = self.largest.max(change);
                            let top = was[k].abs().max(now[k].abs());
                            if top >= 0.01 {
                                self.largest_share = self.largest_share.max(change / top);
                            }
                        }
                        if self.first.is_none() {
                            self.first = Some(format!(
                                "frame {}, world texel ({x}, {y}): {was:?} then {now:?}",
                                self.frames
                            ));
                        }
                    }
                }
            }
        }
        self.last = Some((d, irradiance));
    }

    /// Q3's image clause (`DECISIONS.md`, "3b-GI M3, part (d)"): each backdrop pixel of a frame
    /// against the surface light at its exact world position, through ambient and tone mapping.
    pub fn add_frame(
        &mut self,
        center: (f64, f64),
        frame: &[u8],
        d: engine_render::gi::internal::Domain,
        surface: &[[f32; 4]],
    ) {
        let (w, h) = (GI_SIZE.0 as i32, GI_SIZE.1 as i32);
        let shown = |c: [f32; 3]| engine_render::finish::tone_map(c);
        for y in 0..h {
            for x in 0..w {
                let wx = x as f64 + 0.5 - w as f64 / 2.0 + center.0;
                let wy = y as f64 + 0.5 - h as f64 / 2.0 + center.1;
                // Clear of what the scene draws, and of its positions' two variants.
                let on = |x0: f64, y0: f64, x1: f64, y1: f64| {
                    wx > x0 - 3.0 && wx < x1 + 3.0 && wy > y0 - 3.0 && wy < y1 + 3.0
                };
                if on(-10.3, -14.7, -2.0, -6.0) || on(8.0, -12.37, 14.13, -6.0) {
                    continue;
                }
                let gx = (wx - d.origin.0) / d.texel - 0.5;
                let gy = (wy - d.origin.1) / d.texel - 0.5;
                let (ix, iy) = (gx.floor() as usize, gy.floor() as usize);
                let (fx, fy) = ((gx - gx.floor()) as f32, (gy - gy.floor()) as f32);
                let at = |dx: usize, dy: usize| surface[(iy + dy) * d.size.0 as usize + ix + dx];
                let mut g = [0.0; 4];
                let (a, b, c, e) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
                for k in 0..4 {
                    g[k] = (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy)
                        + (c[k] * (1.0 - fx) + e[k] * fx) * fy;
                }
                // The sRGB frame clamps at 1.
                let want = shown([0, 1, 2].map(|k| (g[k] + GI_PAN_AMBIENT[k] * g[3]).min(1.0)));
                // The range the frame's byte could have rounded from, so the readout's own
                // rounding isn't counted.
                let i = 4 * (y * w + x) as usize;
                let byte = [frame[i], frame[i + 1], frame[i + 2]];
                let linear = |v: f32| {
                    let v = (v / 255.0).clamp(0.0, 1.0);
                    if v <= 0.04045 {
                        v / 12.92
                    } else {
                        engine_core::math::pow(((v + 0.055) / 1.055) as f64, 2.4) as f32
                    }
                };
                let low = shown(byte.map(|b| linear(b as f32 - 0.5)));
                let high = shown(byte.map(|b| linear(b as f32 + 0.5)));
                for k in 0..3 {
                    let off = (want[k] - high[k]).max(low[k] - want[k]).max(0.0);
                    self.largest_shown = self.largest_shown.max(off);
                }
            }
        }
    }

    /// Q3's bar: no texel changed by more than `share` of its value (0 is bit-identical), and no
    /// pixel off the fixed light by more than 2/255.
    pub fn check(&self, name: &str, share: f32) -> Result<(), String> {
        eprintln!(
            "GI pan, {name}: {} of {} changed, largest {} ({} of its value), image {}",
            self.changed, self.texels, self.largest, self.largest_share, self.largest_shown
        );
        if self.texels == 0 {
            return Err(format!("{name}: nothing compared"));
        }
        if (share == 0.0 && self.changed > 0) || self.largest_share > share {
            return Err(format!("{name}: {self:?}"));
        }
        if self.largest_shown > 2.0 / 255.0 {
            return Err(format!(
                "{name}: the image is off by {}",
                self.largest_shown
            ));
        }
        Ok(())
    }
}

/// Frames a pan's scene settles before it starts, since its bounce would otherwise still be rising.
pub const GI_PAN_SETTLE: u32 = 40;

/// The speeds and frame counts Q3 pans at.
pub const GI_PAN_SPEEDS: [(f64, u32); 5] =
    [(0.1, 240), (0.25, 240), (0.5, 240), (1.0, 240), (32.0, 32)];

/// The domain a pan's view has at `center`, as the renderer works it out.
pub fn gi_pan_domain(center: (f64, f64)) -> engine_render::gi::internal::Domain {
    let view = View::new(center, 1.0);
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    engine_render::gi::internal::domain(view, viewport, 1.0, GI_FULL.quality())
}

/// Whether a pan needs drawing on `frame`: when the domain moves, since between moves the frame's
/// inputs are the same, and every 16th frame all the same.
pub fn gi_pan_draws(speed: f64, frame: u32) -> bool {
    let domain = |frame: u32| gi_pan_domain(gi_pan_center(speed, frame)).origin;
    frame == 0 || frame.is_multiple_of(16) || domain(frame) != domain(frame - 1)
}

/// A light 3 texels from a tall wall 2 thick, all inside the reach of its own mark, for
/// [`check_gi_close_wall`].
pub fn draw_gi_close_wall(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    let color = Color::linear(2.0, 2.0, 2.0, 1.0);
    let light = engine_render::light::PointLight::new(color, 128.0, 16.0);
    let at = Transform::at(7.0, 0.0);
    let walls = [(10.0, -300.0, 2.0, 600.0)];
    draw_gi_points_walled(gpu, renderer, target, GI_FULL, 1.0, &[light], &[at], &walls);
}

/// A wall inside a light's mark still blocks it: behind the wall at most 1% of the open value.
pub fn check_gi_close_wall(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
) -> Result<(), String> {
    use engine_render::light::falloff;
    for (x, y) in [
        (13.5, 0.0),
        (15.5, 0.0),
        (13.5, 4.0),
        (24.0, 0.0),
        (50.0, -30.0),
    ] {
        let distance = ((x - 7.0f64) * (x - 7.0) + y * y).sqrt();
        let open = 2.0 * falloff(distance, 128.0, 16.0);
        let got = nearest_at(d, irradiance, x, y);
        if got > 0.01 * open {
            return Err(format!("behind, ({x}, {y}): {got} of {open}"));
        }
    }
    Ok(())
}

/// The field reads no further than its reach (`DECISIONS.md`, "3b-GI, the cost spike"): the wall
/// scene's domain is far wider than it, so some texels read exactly the reach, and none more.
pub fn check_gi_field_reach(distance: &[f32]) -> Result<(), String> {
    // Outside, the field measures from a seed texel's edge, half a texel in.
    let reach = engine_render::gi::internal::GI_FIELD_REACH as f32 - 0.5;
    let furthest = distance.iter().cloned().fold(f32::MIN, f32::max);
    if furthest != reach {
        return Err(format!("the furthest texel reads {furthest}, not {reach}"));
    }
    Ok(())
}

/// A [`GiGrid`] class of texel: albedo, emission, opacity per channel, and its art.
type GiClass = ([f32; 3], [f32; 3], [f32; 3], TextureId);

/// A CPU-reference scene's texels grouped by what they are: one class per distinct albedo,
/// emission and opacity among occluding texels, and a mask of each, drawn 1:1 at full scale, so
/// the GPU sees exactly the reference's grid (fractional texels as transmittance nodes, M9).
pub struct GiGrid {
    pub size: (u32, u32),
    /// Each class of texel: albedo, emission, opacity per channel, and its art.
    classes: Vec<GiClass>,
    quality: engine_render::gi::GiQuality,
    /// Fog over the grid's layer (M9: as a GI medium where it has density).
    pub fog: Vec<engine_render::fog::FogRange>,
}

impl GiGrid {
    pub fn load(
        gpu: &Gpu,
        renderer: &mut Renderer,
        scene: &engine_testkit::gi_reference::GiScene,
        bounce: f32,
    ) -> GiGrid {
        let gi = Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        };
        GiGrid::load_gi(gpu, renderer, scene, gi)
    }

    /// As [`GiGrid::load`], with these GI settings.
    pub fn load_gi(
        gpu: &Gpu,
        renderer: &mut Renderer,
        scene: &engine_testkit::gi_reference::GiScene,
        gi: Gi,
    ) -> GiGrid {
        let (w, h) = scene.size;
        let mut classes: Vec<GiClass> = Vec::new();
        let mut masks: Vec<Vec<u8>> = Vec::new();
        for i in 0..(w * h) as usize {
            let opacity = scene.opacity[i];
            // Opaque texels are binary occluders. Partly opaque ones (M9) are transmittance
            // nodes whose art reproduces each channel's transmittance t under the tinted rule
            // t = (1 - a) × mix(1, color, a): a = 1 - max t, the color making the rest.
            let solid = opacity.iter().all(|&o| o >= 1.0);
            let partial = !solid && opacity.iter().any(|&o| o > 0.0);
            if !solid && !partial {
                continue;
            }
            let key = if solid { [1.0; 3] } else { opacity };
            let (albedo, emission) = (scene.albedo[i], scene.emission[i]);
            let k = match classes
                .iter()
                .position(|c| c.0 == albedo && c.1 == emission && c.2 == key)
            {
                Some(k) => k,
                None => {
                    let texture = TextureId(920 + classes.len() as u32);
                    classes.push((albedo, emission, key, texture));
                    masks.push(vec![0; (w * h * 4) as usize]);
                    classes.len() - 1
                }
            };
            let texel = if solid {
                [255; 4]
            } else {
                let t = key.map(|o| 1.0 - o);
                let most = t.iter().fold(0.0f32, |m, &v| m.max(v));
                let a = 1.0 - most;
                let color = t.map(|v| ((v / most.max(1e-6) - most) / a.max(1e-6)).clamp(0.0, 1.0));
                let byte = |v: f32| (v * 255.0).round() as u8;
                // Art is sRGB-encoded; alpha is linear.
                let srgb = |v: f32| {
                    if v <= 0.0031308 {
                        12.92 * v
                    } else {
                        1.055 * engine_core::math::pow(v as f64, 1.0 / 2.4) as f32 - 0.055
                    }
                };
                let color = color.map(srgb);
                [byte(color[0]), byte(color[1]), byte(color[2]), byte(a)]
            };
            masks[k][4 * i..4 * i + 4].copy_from_slice(&texel);
        }
        let mut atlas = AtlasBuilder::new(0);
        for (class, mask) in classes.iter().zip(masks) {
            atlas.add(class.3, Image::new((w, h), mask).unwrap());
        }
        renderer.load_atlas(gpu, &atlas).unwrap();
        renderer
            .set_groups(vec![LayerGroup::new(-10..=10)])
            .unwrap();
        let quality = gi.preset.quality();
        renderer.set_gi(Some(gi)).unwrap();
        GiGrid {
            size: scene.size,
            classes,
            quality,
            fog: Vec::new(),
        }
    }

    /// The domain a frame of this scene has.
    pub fn domain(&self) -> engine_render::gi::internal::Domain {
        let (w, h) = (self.size.0 as f64, self.size.1 as f64);
        let view = View::new((w / 2.0, h / 2.0), 1.0);
        engine_render::gi::internal::domain(view, (w, h), 1.0, self.quality)
    }

    /// The domain a frame of this scene has through `view`.
    pub fn domain_of(&self, view: View) -> engine_render::gi::internal::Domain {
        let (w, h) = (self.size.0 as f64, self.size.1 as f64);
        engine_render::gi::internal::domain(view, (w, h), 1.0, self.quality)
    }

    /// Draws one frame.
    pub fn draw(&self, gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
        self.draw_lit(gpu, renderer, target, true);
    }

    /// Draws one frame, `lit` false leaving the emitters dark, as a lamp switched off.
    pub fn draw_lit(&self, gpu: &Gpu, renderer: &mut Renderer, target: &Target, lit: bool) {
        let (w, h) = (self.size.0 as f64, self.size.1 as f64);
        let view = View::new((w / 2.0, h / 2.0), 1.0);
        self.draw_view(gpu, renderer, target, lit, view);
    }

    /// Draws one lit frame through `view`.
    pub fn draw_zoomed(&self, gpu: &Gpu, renderer: &mut Renderer, target: &Target, view: View) {
        self.draw_view(gpu, renderer, target, true, view);
    }

    fn draw_view(
        &self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        target: &Target,
        lit: bool,
        view: View,
    ) {
        let (w, h) = (self.size.0 as f64, self.size.1 as f64);
        let mut scene = Scene::default();
        super::untoned(&mut scene);
        scene.teleport_view(view);
        scene.teleport_fog(self.fog.clone()).unwrap();
        for &(albedo, emission, opacity, texture) in &self.classes {
            let visual = Visual::Sprite(Sprite {
                texture,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: w,
                    height: h,
                },
                size: (w, h),
                anchor: (0.0, 0.0),
                tint: Color::WHITE,
            });
            let node = scene.add(Pass::World, None, 0, visual, Transform::IDENTITY);
            let [ar, ag, ab] = albedo;
            let reflects = Color::linear(ar, ag, ab, 1.0);
            let [er, eg, eb] = emission;
            let gi = if er > 0.0 || eg > 0.0 || eb > 0.0 {
                let shines = if lit { 1.0 } else { 0.0 };
                GiNode::emitter(Color::linear(er * shines, eg * shines, eb * shines, 1.0))
            } else if opacity == [1.0; 3] {
                GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
            } else {
                GiNode::occluder(Occlusion::Transmittance)
            };
            scene.set_gi(node, Some(gi.albedo(reflects))).unwrap();
        }
        let viewport = (w, h);
        let frame = scene.frame(1.0, viewport);
        renderer.render(gpu, &frame, viewport, target, Color::BLACK);
    }
}

/// M9's fog room (`DECISIONS.md`, "3b-GI M9, participating media", fog as a medium): a closed room
/// of black walls, 128 texels a side, with a lamp (radius 3, radiance 8) low in it, at (64, 100).
pub fn gi_fog_room() -> engine_testkit::gi_reference::GiScene {
    use engine_testkit::gi_scenes::{Paint, draw, room};
    let mut scene = room(128, 0.0);
    let lamp = Shape::Disc {
        center: (64.0, 100.0),
        radius: 3.0,
    };
    draw(&mut scene, &lamp, &Paint::light([8.0; 3]));
    scene
}

/// The fog for [`gi_fog_room`]: clear above y = 40, thickening to `density` per world unit at
/// y = 80 and below, of `color`, with no look of its own (amount 0).
pub fn gi_fog(color: Color, density: f64) -> engine_render::fog::FogRange {
    use engine_render::fog::{Fog, FogRange};
    FogRange::new(
        0..=0,
        Fog {
            heights: (40.0, 80.0),
            densities: (0.0, density),
            ..Fog::flat(color, 0.0)
        },
    )
}

/// The bands [`check_gi_fog`] compares, by name: rows from, to (exclusive).
pub const GI_FOG_BANDS: [(&str, u32, u32); 3] =
    [("clear", 12, 40), ("ramp", 44, 80), ("dense", 84, 100)];

/// Each band's mean light in `irradiance`, per channel, over the samples [`check_gi_fog`] takes:
/// every 8th texel across from 16 and every 4th down, away from the lamp.
pub fn gi_fog_bands(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
) -> Vec<[f64; 3]> {
    GI_FOG_BANDS
        .iter()
        .map(|&(_, from, to)| {
            let (mut sum, mut n) = ([0.0f64; 3], 0.0);
            for (x, y) in gi_fog_samples(from, to) {
                let g = irradiance[gi_grid_index(d, x, y)];
                for c in 0..3 {
                    sum[c] += g[c] as f64;
                }
                n += 1.0;
            }
            sum.map(|v| v / n)
        })
        .collect()
}

fn gi_fog_samples(from: u32, to: u32) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for y in (from..to).step_by(4) {
        for x in (16..=112u32).step_by(8) {
            let (dx, dy) = (x as f64 - 64.0, y as f64 - 100.0);
            if dx * dx + dy * dy >= 12.0 * 12.0 {
                out.push((x, y));
            }
        }
    }
    out
}

/// M9: black fog in [`gi_fog_room`] (no light of its own) against the CPU reference with each
/// free texel absorbing 1 - e^(-density) at its middle's height: each band's mean per channel
/// within 10% (Q9's bar). The reference's fog must matter, the clear band under 0.6 of its light
/// without fog, so the check can't pass with the fog ignored.
pub fn check_gi_fog(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
    density: f64,
) -> Result<(), String> {
    use engine_testkit::gi_reference::fluence_at;
    let clear = gi_fog_room();
    let mut fogged = clear.clone();
    let fog = gi_fog(Color::BLACK, density).near;
    let (w, _) = fogged.size;
    for (i, o) in fogged.opacity.iter_mut().enumerate() {
        if *o == [0.0; 3] {
            let y = (i as u32 / w) as f64 + 0.5;
            let a = 1.0 - engine_core::math::exp(-fog.density_at(y)) as f32;
            *o = [a; 3];
        }
    }
    let got = gi_fog_bands(d, irradiance);
    let reference = |scene: &engine_testkit::gi_reference::GiScene, from, to| {
        let (mut sum, mut n) = ([0.0f64; 3], 0.0);
        for (x, y) in gi_fog_samples(from, to) {
            let f = fluence_at(scene, None, (x as f64 + 0.5, y as f64 + 0.5), 1024);
            for c in 0..3 {
                sum[c] += f[c] / std::f64::consts::TAU;
            }
            n += 1.0;
        }
        sum.map(|v| v / n)
    };
    for (k, &(name, from, to)) in GI_FOG_BANDS.iter().enumerate() {
        let want = reference(&fogged, from, to);
        eprintln!("GI fog, {name}: {:?} against {want:?}", got[k]);
        for c in 0..3 {
            if (got[k][c] - want[c]).abs() > 0.1 * want[c] {
                return Err(format!(
                    "{name}, channel {c}: {:?} against {want:?}",
                    got[k]
                ));
            }
        }
        if name == "clear" {
            let open = reference(&clear, from, to);
            if want[0] >= 0.6 * open[0] {
                return Err(format!("the fog barely matters: {want:?} of {open:?}"));
            }
        }
    }
    Ok(())
}

/// A reference's field, by name.
macro_rules! gi_field {
    ($name:literal, $kind:literal) => {
        engine_testkit::gi_files::decode(include_bytes!(concat!(
            "../../../testkit/references/gi/",
            $name,
            ".",
            $kind,
            ".bin"
        )))
        .unwrap()
    };
}

/// The mean irradiance over `scene`'s free texels, in red: the GPU's, read through `d`.
pub fn gi_free_mean(
    scene: &engine_testkit::gi_reference::GiScene,
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
) -> f64 {
    let (w, h) = scene.size;
    let (mut sum, mut n) = (0.0, 0);
    for y in 0..h {
        for x in 0..w {
            if scene.opacity[(y * w + x) as usize][0] < 0.5 {
                sum += irradiance[gi_grid_index(d, x, y)][0] as f64;
                n += 1;
            }
        }
    }
    sum / n as f64
}

/// A reference scene's texel in a domain's arrays.
fn gi_grid_index(d: engine_render::gi::internal::Domain, x: u32, y: u32) -> usize {
    let tx = (x as f64 - d.origin.0) as u32;
    let ty = (y as f64 - d.origin.1) as u32;
    (ty * d.size.0 + tx) as usize
}

/// The same mean from a reference's fluence.
fn gi_reference_mean(scene: &engine_testkit::gi_reference::GiScene, fluence: &[f32]) -> f64 {
    let (mut sum, mut n) = (0.0, 0);
    for i in 0..scene.opacity.len() {
        if scene.opacity[i][0] < 0.5 {
            sum += (fluence[3 * i] / std::f32::consts::TAU) as f64;
            n += 1;
        }
    }
    sum / n as f64
}

/// The closed box at `albedo`, 0.9 or 0.99 (Q5).
pub fn gi_box(albedo: f32) -> (engine_testkit::gi_reference::GiScene, f64) {
    let scene = engine_testkit::gi_scenes::closed_box(albedo);
    let fluence = if albedo == 0.9 {
        gi_field!("closed_box_0.9", "fluence")
    } else {
        gi_field!("closed_box_0.99", "fluence")
    };
    let want = gi_reference_mean(&scene, &fluence);
    (scene, want)
}

/// Q5 as `DECISIONS.md`, "3b-GI M4, the bars" and "3b-GI M5" have it: the free mean rises from black
/// and stays finite. Given `within`, it settles that near the reference on either side (box 0.9);
/// without, it never goes over it (the stress case). The read is `last`.
pub fn check_gi_box(
    name: &str,
    totals: &[f64],
    want: f64,
    within: Option<f64>,
    last: &[[f32; 4]],
) -> Result<(), String> {
    let end = totals[totals.len() - 1];
    eprintln!(
        "GI box {name}: {end} against {want}, {:+.1}%",
        100.0 * (end / want - 1.0)
    );
    if !last.iter().flatten().all(|v| v.is_finite()) {
        return Err(format!("{name}: not finite"));
    }
    for pair in totals.windows(2) {
        if pair[1] < pair[0] - 1e-3 {
            return Err(format!("{name}: fell from {} to {}", pair[0], pair[1]));
        }
    }
    match within {
        Some(within) => {
            if (end - want).abs() > within * want {
                return Err(format!("{name}: {end} against {want}"));
            }
        }
        None => {
            if totals.iter().any(|t| *t > want * 1.001) {
                return Err(format!("{name}: over the reference's {want}: {totals:?}"));
            }
        }
    }
    Ok(())
}

/// The mean over a wall face's texels of what they reflect, per channel, the GPU's then the
/// reference's: reflecting texels in column `x`, rows `ys`.
fn gi_face(
    scene: &engine_testkit::gi_reference::GiScene,
    d: engine_render::gi::internal::Domain,
    surface: &[[f32; 4]],
    reflected: &[f32],
    x: u32,
    ys: std::ops::Range<u32>,
) -> ([f64; 2], [f64; 2]) {
    let w = scene.size.0;
    let (mut got, mut want, mut n) = ([0.0; 2], [0.0; 2], 0.0);
    for (k, &i) in engine_testkit::gi_reference::reflecting(scene)
        .iter()
        .enumerate()
    {
        let (tx, ty) = (i as u32 % w, i as u32 / w);
        if tx == x && ys.contains(&ty) {
            let s = surface[gi_grid_index(d, tx, ty)];
            for c in 0..2 {
                got[c] += s[c] as f64 * scene.albedo[i][c] as f64;
                want[c] += reflected[3 * k + c] as f64;
            }
            n += 1.0;
        }
    }
    (got.map(|v| v / n), want.map(|v| v / n))
}

/// M9: behind the fractional glass pane, the light's mean per channel within 10% of the reference
/// (Q9's bar), and its tint (blue over red) within 3% (my judgment): tinted light gets through,
/// and keeps its tint across cascade levels (`DECISIONS.md`, "colour through media").
pub fn check_gi_glass(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
) -> Result<(), String> {
    let scene = engine_testkit::gi_scenes::glass(engine_testkit::gi_scenes::Mode::Fractional);
    let fluence = gi_field!("glass_fractional", "fluence");
    let (w, _) = scene.size;
    let (mut got, mut want, mut n) = ([0.0f64; 3], [0.0f64; 3], 0.0);
    for y in 44..84u32 {
        for x in 72..100u32 {
            let i = (y * w + x) as usize;
            if scene.opacity[i] != [0.0; 3] {
                continue;
            }
            let g = irradiance[gi_grid_index(d, x, y)];
            for c in 0..3 {
                got[c] += g[c] as f64;
                want[c] += (fluence[3 * i + c] / std::f32::consts::TAU) as f64;
            }
            n += 1.0;
        }
    }
    let (got, want) = (got.map(|v| v / n), want.map(|v| v / n));
    eprintln!("GI glass: behind the pane {got:?} against {want:?}");
    for c in 0..3 {
        if (got[c] - want[c]).abs() > 0.1 * want[c] {
            return Err(format!("channel {c}: {got:?} against {want:?}"));
        }
    }
    let (tint, wanted) = (got[2] / got[0], want[2] / want[0]);
    if (tint - wanted).abs() > 0.03 * wanted {
        return Err(format!("blue over red {tint} against {wanted}"));
    }
    Ok(())
}

/// Q9: `lit_wall`'s lit and unlit faces, each within 10% of the reference on average (design 4.5).
pub fn check_gi_lit_wall(
    d: engine_render::gi::internal::Domain,
    surface: &[[f32; 4]],
) -> Result<(), String> {
    let scene = engine_testkit::gi_scenes::lit_wall();
    let reflected = gi_field!("lit_wall", "reflected");
    for (name, x) in [("lit", 56), ("unlit", 71)] {
        let (got, want) = gi_face(&scene, d, surface, &reflected, x, 36..92);
        eprintln!("GI Q9 {name} face: {} against {}", got[0], want[0]);
        if (got[0] - want[0]).abs() > 0.1 * want[0] {
            return Err(format!("{name} face: {} against {}", got[0], want[0]));
        }
    }
    Ok(())
}

/// Q6: the white wall's bounce through a red wall has the reference's red over green within 10%, and
/// through a grey one none at all, within 1/255.
pub fn check_gi_bleed(
    d: engine_render::gi::internal::Domain,
    red: &[[f32; 4]],
    grey: &[[f32; 4]],
) -> Result<(), String> {
    use engine_testkit::gi_scenes::bleed_box;
    let (got, want) = gi_face(
        &bleed_box(true),
        d,
        red,
        &gi_field!("bleed_box_red", "reflected"),
        23,
        32..96,
    );
    let (ratio, wanted) = (got[0] / got[1], want[0] / want[1]);
    eprintln!("GI Q6: red over green {ratio} against {wanted}");
    if ratio <= 1.0 || (ratio - wanted).abs() > 0.1 * wanted {
        return Err(format!("red over green {ratio} against {wanted}"));
    }
    let (got, want) = gi_face(
        &bleed_box(false),
        d,
        grey,
        &gi_field!("bleed_box_grey", "reflected"),
        23,
        32..96,
    );
    if want[0] != want[1] || (got[0] - got[1]).abs() > 1.0 / 255.0 {
        return Err(format!("grey: {got:?}, reference {want:?}"));
    }
    Ok(())
}

/// Q8: light comes on and goes off with its lamp in the same frame, and the rest of it is within 5%
/// of steady by frame 15 (answer 7). `on`'s totals from black, `off`'s after it.
pub fn check_gi_switch(on: &[f64], off: &[f64]) -> Result<(), String> {
    let steady = on[on.len() - 1];
    eprintln!("GI Q8: on {on:?}, off {off:?}");
    if on[0] <= 0.1 * steady {
        return Err(format!("on: frame 0 reads {}, of {steady}", on[0]));
    }
    if (on[15] - steady).abs() > 0.05 * steady {
        return Err(format!("on: frame 15 reads {}, of {steady}", on[15]));
    }
    if off[0] > steady - 0.9 * on[0] {
        return Err(format!(
            "off: frame 0 reads {}, of {steady} with {} direct",
            off[0], on[0]
        ));
    }
    if off[15] > 0.05 * steady {
        return Err(format!("off: frame 15 reads {}, of {steady}", off[15]));
    }
    Ok(())
}

/// A room whose walls all glow 1, reflecting nothing: even light L must gather L on the walls and read
/// L in the room, within 2% (the Lambertian gather's normalization).
pub fn gi_furnace() -> engine_testkit::gi_reference::GiScene {
    let mut scene = engine_testkit::gi_scenes::room(128, 0.0);
    for i in 0..scene.opacity.len() {
        if scene.opacity[i][0] >= 0.5 {
            scene.emission[i] = [1.0; 3];
        }
    }
    scene
}

/// [`gi_furnace`]'s check.
pub fn check_gi_furnace(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
    surface: &[[f32; 4]],
) -> Result<(), String> {
    let scene = gi_furnace();
    let mean = gi_free_mean(&scene, d, irradiance);
    let face = surface[gi_grid_index(d, 3, 64)][0] as f64;
    if (mean - 1.0).abs() > 0.02 || (face - 1.0).abs() > 0.02 {
        return Err(format!("room {mean}, wall {face}"));
    }
    Ok(())
}

/// One GI texel of `field` (as `Renderer::read_gi_surface` returns it) at a world point.
pub fn gi_texel_at(
    d: engine_render::gi::internal::Domain,
    field: &[[f32; 4]],
    world: (f64, f64),
) -> [f32; 4] {
    let x = ((world.0 - d.origin.0) / d.texel).floor() as usize;
    let y = ((world.1 - d.origin.1) / d.texel).floor() as usize;
    field[y * d.size.0 as usize + x]
}

fn gi_fill(
    scene: &mut engine_testkit::gi_reference::GiScene,
    x: std::ops::Range<u32>,
    y: std::ops::Range<u32>,
    albedo: f32,
    emission: f32,
) {
    let w = scene.size.0;
    for py in y {
        for px in x.clone() {
            let i = (py * w + px) as usize;
            scene.opacity[i] = [1.0; 3];
            scene.albedo[i] = [albedo; 3];
            scene.emission[i] = [emission; 3];
        }
    }
}

/// A block of rock (x and y 40 to 88, albedo 0.5) in the open, lit by a small lamp on its left.
pub fn gi_rock() -> engine_testkit::gi_reference::GiScene {
    let mut scene = engine_testkit::gi_reference::GiScene::new((128, 128));
    gi_fill(&mut scene, 40..88, 40..88, 0.5, 0.0);
    gi_fill(&mut scene, 12..16, 62..66, 0.0, 6.0);
    scene
}

/// A block 16 wide that glows.
pub fn gi_glowing_rock() -> engine_testkit::gi_reference::GiScene {
    let mut scene = engine_testkit::gi_reference::GiScene::new((128, 128));
    gi_fill(&mut scene, 40..88, 40..88, 0.5, 2.0);
    scene
}

/// Rock 224 wide, so its middle lies past the distance field's reach, with a lamp on its left.
pub fn gi_deep_rock() -> engine_testkit::gi_reference::GiScene {
    let mut scene = engine_testkit::gi_reference::GiScene::new((256, 256));
    gi_fill(&mut scene, 16..240, 0..256, 0.5, 0.0);
    gi_fill(&mut scene, 4..8, 124..128, 0.0, 6.0);
    scene
}

/// An open grid, but for a speck in its bottom corner, since a group with nothing in it has no GI.
pub fn gi_open() -> engine_testkit::gi_reference::GiScene {
    let mut scene = engine_testkit::gi_reference::GiScene::new((128, 128));
    gi_fill(&mut scene, 1..2, 126..127, 0.5, 0.0);
    scene
}

/// A roof and a floor across the grid, open at both ends: a tunnel.
pub fn gi_tunnel() -> engine_testkit::gi_reference::GiScene {
    let mut scene = engine_testkit::gi_reference::GiScene::new((128, 128));
    gi_fill(&mut scene, 0..128, 40..48, 0.5, 0.0);
    gi_fill(&mut scene, 0..128, 80..88, 0.5, 0.0);
    scene
}

/// The tunnel with a gap in its roof, above the grid's middle.
pub fn gi_tunnel_with_gap() -> engine_testkit::gi_reference::GiScene {
    let mut scene = engine_testkit::gi_reference::GiScene::new((128, 128));
    gi_fill(&mut scene, 0..52, 40..48, 0.5, 0.0);
    gi_fill(&mut scene, 76..128, 40..48, 0.5, 0.0);
    gi_fill(&mut scene, 0..128, 80..88, 0.5, 0.0);
    scene
}

/// The top row of [`gi_slope`]'s rock in column `x`.
pub fn gi_slope_top(x: u32) -> u32 {
    60 + x * 3 / 16
}

/// A long slope of rock under a red lamp on its left and a green one on its right, so its rim's mix
/// of the two changes slowly along it.
pub fn gi_slope() -> engine_testkit::gi_reference::GiScene {
    let mut scene = engine_testkit::gi_reference::GiScene::new((256, 128));
    for x in 0..256 {
        gi_fill(&mut scene, x..x + 1, gi_slope_top(x)..128, 0.5, 0.0);
    }
    gi_fill(&mut scene, 16..22, 12..18, 0.0, 12.0);
    gi_fill(&mut scene, 234..240, 12..18, 0.0, 12.0);
    let w = scene.size.0 as usize;
    for y in 12..18usize {
        for x in 16..22usize {
            scene.emission[y * w + x] = [12.0, 0.0, 0.0];
        }
        for x in 234..240usize {
            scene.emission[y * w + x] = [0.0, 12.0, 0.0];
        }
    }
    scene
}

/// How far the rim's red share strays from its neighbours' `spread` columns to each side, at worst,
/// `depth` texels into [`gi_slope`]'s rock. A smooth mix has almost none; a stripe stands out.
pub fn gi_slope_stripes(
    d: engine_render::gi::internal::Domain,
    surface: &[[f32; 4]],
    depth: u32,
    spread: u32,
) -> f64 {
    let share = |x: u32| gi_slope_share(d, surface, x, depth);
    (48 + spread..208 - spread)
        .map(|x| (share(x) - (share(x - spread) + share(x + spread)) / 2.0).abs())
        .fold(0.0, f64::max)
}

/// The red share of [`gi_slope`]'s rim in column `x`, `depth` texels into the rock.
pub fn gi_slope_share(
    d: engine_render::gi::internal::Domain,
    surface: &[[f32; 4]],
    x: u32,
    depth: u32,
) -> f64 {
    let s = surface[gi_grid_index(d, x, gi_slope_top(x) + depth)];
    s[0] as f64 / (s[0] as f64 + s[1] as f64).max(1e-6)
}

/// A roof's lowest row in column `x`, rising to the right by `rise` over `run`.
fn gi_roof_edge(x: u32, rise: u32, run: u32) -> u32 {
    90 - (x * rise / run).min(60)
}

/// A roof rising to the right at `rise` over `run`, with a lamp below it on the left.
pub fn gi_rising_roof(rise: u32, run: u32) -> engine_testkit::gi_reference::GiScene {
    let mut scene = engine_testkit::gi_reference::GiScene::new((256, 128));
    for x in 0..256 {
        gi_fill(
            &mut scene,
            x..x + 1,
            0..gi_roof_edge(x, rise, run),
            0.5,
            0.0,
        );
    }
    gi_fill(&mut scene, 40..46, 118..124, 0.0, 12.0);
    scene
}

/// The darkest [`gi_rising_roof`]'s rim gets against its neighbours two columns to each side, the
/// first three texels into the rock: near 1 if smooth, low for a dark tick.
pub fn gi_roof_darkest(
    d: engine_render::gi::internal::Domain,
    surface: &[[f32; 4]],
    rise: u32,
    run: u32,
) -> f64 {
    let mut darkest = f64::MAX;
    for depth in 0..3 {
        let bright = |x: u32| {
            let y = gi_roof_edge(x, rise, run) - 1 - depth;
            surface[gi_grid_index(d, x, y)][0] as f64
        };
        for x in 80..200 {
            if gi_roof_edge(x + 2, rise, run) <= 30 {
                break;
            }
            let near = (bright(x - 2) + bright(x + 2)) / 2.0;
            if near > 1e-4 {
                darkest = darkest.min(bright(x) / near);
            }
        }
    }
    darkest
}

/// Rock's lit edge: at `rim` world units across zooms, a lit face, partly lit just inside, and past
/// the rim no light and no sky. `d` the frame's domain, `surface` its surface light.
pub fn check_gi_rim(
    d: engine_render::gi::internal::Domain,
    surface: &[[f32; 4]],
    rim: f64,
) -> Result<(), String> {
    let at = |depth: f64| gi_texel_at(d, surface, (40.0 + depth, 64.0));
    let face = at(0.25);
    if face[0] < 0.01 || face[3] < 0.01 {
        return Err(format!("the face should be lit and see sky: {face:?}"));
    }
    let inside = at(rim * 0.75);
    if inside[0] <= 0.0 || inside[0] >= face[0] {
        return Err(format!("within the rim: {inside:?}, the face {face:?}"));
    }
    for depth in [rim + d.texel, rim + 8.0, 24.0] {
        let past = at(depth);
        if past != [0.0; 4] {
            return Err(format!("{depth} into the rock: {past:?}"));
        }
    }
    Ok(())
}

/// The whole surface light of a glowing block's middle is its own emission, with no sky.
pub fn check_gi_glowing_rock(
    d: engine_render::gi::internal::Domain,
    surface: &[[f32; 4]],
) -> Result<(), String> {
    let middle = gi_texel_at(d, surface, (64.0, 64.0));
    if (middle[0] - 2.0).abs() > 0.02 || middle[3] != 0.0 {
        return Err(format!(
            "the glow's middle: {middle:?}, expected 2 and no sky"
        ));
    }
    Ok(())
}

/// Past the field's reach rock reads nothing, however wide the rim.
pub fn check_gi_deep_rock(
    d: engine_render::gi::internal::Domain,
    surface: &[[f32; 4]],
) -> Result<(), String> {
    for x in [90.0, 128.0, 166.0] {
        let got = gi_texel_at(d, surface, (x, 128.0));
        if got != [0.0; 4] {
            return Err(format!("deep rock at {x}: {got:?}"));
        }
    }
    Ok(())
}

/// With `GiSky::Above`, an open square domain's middle sees the quarter of directions that leave
/// through its top, and with `GiSky::Ambient` all of them.
pub fn check_gi_open_sky(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
    want: f32,
) -> Result<(), String> {
    let got = gi_texel_at(d, irradiance, (64.0, 64.0))[3];
    eprintln!("GI sky in the open: {got}, expected {want}");
    if (got - want).abs() > 0.04 {
        return Err(format!("the sky in the open: {got}, expected {want}"));
    }
    Ok(())
}

/// A tunnel's middle sees sky through its open ends with `GiSky::Ambient`, and none with
/// `GiSky::Above`; a gap in its roof lets sky in with either.
pub fn check_gi_tunnel_sky(
    d: engine_render::gi::internal::Domain,
    ambient: &[[f32; 4]],
    above: &[[f32; 4]],
    gap: &[[f32; 4]],
) -> Result<(), String> {
    let middle = (20.0, 64.0);
    let ends = gi_texel_at(d, ambient, middle)[3];
    if ends < 0.08 {
        return Err(format!(
            "with Ambient, the tunnel's ends should show sky: {ends}"
        ));
    }
    let closed = gi_texel_at(d, above, middle)[3];
    if closed > 0.002 {
        return Err(format!(
            "with Above, the tunnel's ends showed sky: {closed}"
        ));
    }
    let under = gi_texel_at(d, gap, (64.0, 64.0))[3];
    if under < 0.1 {
        return Err(format!("with Above, the gap should show sky: {under}"));
    }
    Ok(())
}

/// A linear value as it shows after tone mapping and sRGB encoding, in 1/255, unrounded.
fn gi_shown(v: f64) -> f64 {
    let c = engine_render::finish::tone_map([v as f32; 3])[0].clamp(0.0, 1.0) as f64;
    let encoded = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * engine_core::math::pow(c, 1.0 / 2.4) - 0.055
    };
    encoded * 255.0
}

/// Q1's numbers: along 16 rays from the probe's light, the largest rise in the tone-mapped, encoded
/// profile in 1/255, and the relative error against the reference outside 2 texels from the source
/// (the largest, the mean, and how many samples are over 5%, of how many).
#[derive(Clone, Copy, Debug)]
pub struct GiRinging {
    /// The total over every sample against the reference's: 1 emits the same light.
    pub total: f64,
    pub rise: f64,
    pub worst: f64,
    pub mean: f64,
    pub over: usize,
    pub samples: usize,
}

pub fn gi_ringing(d: engine_render::gi::internal::Domain, irradiance: &[[f32; 4]]) -> GiRinging {
    let reference = gi_field!("ringing_probe", "fluence");
    let (mut got_sum, mut want_sum) = (0.0f64, 0.0f64);
    let mut report = GiRinging {
        total: 0.0,
        rise: 0.0,
        worst: 0.0,
        mean: 0.0,
        over: 0,
        samples: 0,
    };
    for k in 0..16 {
        let angle = (k as f64 + 0.5) * std::f64::consts::TAU / 16.0;
        let (dx, dy) = (engine_core::math::cos(angle), engine_core::math::sin(angle));
        let mut last: Option<f64> = None;
        for r in 3..110 {
            let (x, y) = (128.0 + dx * r as f64, 128.0 + dy * r as f64);
            let got = gi_texel_at(d, irradiance, (x, y))[0];
            let want = reference[3 * (y.floor() as usize * 256 + x.floor() as usize)] as f64
                / std::f64::consts::TAU;
            let error = (got as f64 - want).abs() / want.max(1e-6);
            got_sum += got as f64;
            want_sum += want;
            report.worst = report.worst.max(error);
            report.mean += error;
            report.samples += 1;
            if error > 0.05 {
                report.over += 1;
            }
            let v = gi_shown(got as f64);
            if let Some(before) = last {
                report.rise = report.rise.max(v - before);
            }
            last = Some(v);
        }
    }
    report.mean /= report.samples as f64;
    report.total = got_sum / want_sum;
    report
}

/// The mean of `field`'s red over the thin walls' probe region.
pub fn gi_thin_region(d: engine_render::gi::internal::Domain, field: &[[f32; 4]]) -> f64 {
    let mut sum = 0.0;
    for y in 56..72 {
        for x in 88..104 {
            sum += gi_texel_at(d, field, (x as f64 + 0.5, y as f64 + 0.5))[0] as f64;
        }
    }
    sum / 256.0
}

/// A profile's numbers along 16 rays from `center`, against `want(distance)`: the largest rise after
/// tone mapping and encoding in 1/255, and the relative error (largest, mean, share over 5%).
pub fn gi_profile(
    d: engine_render::gi::internal::Domain,
    irradiance: &[[f32; 4]],
    center: (f64, f64),
    from: u32,
    to: u32,
    want: impl Fn(f64) -> f64,
) -> [f64; 4] {
    let (mut rise, mut worst, mut mean, mut over, mut n) = (0.0f64, 0.0f64, 0.0, 0.0, 0.0);
    for k in 0..16 {
        let angle = (k as f64 + 0.5) * std::f64::consts::TAU / 16.0;
        let (dx, dy) = (engine_core::math::cos(angle), engine_core::math::sin(angle));
        let mut last: Option<f64> = None;
        for r in from..to {
            let at = (center.0 + dx * r as f64, center.1 + dy * r as f64);
            let got = gi_texel_at(d, irradiance, at)[0];
            // What that whole texel should hold: its own centre's distance, not the sample point's.
            let middle =
                |v: f64, origin: f64| origin + (((v - origin) / d.texel).floor() + 0.5) * d.texel;
            let (mx, my) = (middle(at.0, d.origin.0), middle(at.1, d.origin.1));
            let (ox, oy) = (mx - center.0, my - center.1);
            let expect = want((ox * ox + oy * oy).sqrt());
            let error = (got as f64 - expect).abs() / expect.max(1e-6);
            worst = worst.max(error);
            mean += error;
            n += 1.0;
            if error > 0.05 {
                over += 1.0;
            }
            let v = gi_shown(got as f64);
            if let Some(before) = last {
                rise = rise.max(v - before);
            }
            last = Some(v);
        }
    }
    [rise, worst, mean / n, over / n]
}

/// Q1 (`DECISIONS.md`, "3b-GI M5"), from [`gi_profile`]'s numbers along a point light's rays: no
/// visible rise, mean error at most 5%, worst at most 10%.
pub fn check_gi_point_profile(name: &str, profile: [f64; 4]) -> Result<(), String> {
    let [rise, worst, mean, over] = profile;
    eprintln!(
        "GI Q1 {name}: rise {rise:.2}/255, worst {:.1}%, mean {:.1}%, over 5% {:.0}%",
        100.0 * worst,
        100.0 * mean,
        100.0 * over
    );
    if rise > 1.0 || mean > 0.05 || worst > 0.10 {
        return Err(format!(
            "{name}: rise {rise}, mean {mean}, worst {worst}; bars 1/255, 5%, 10%"
        ));
    }
    Ok(())
}

/// Q2: a thin wall's probe region gets at most 1% of the open value, and shows at most 1/255 above
/// a thick wall's after tone mapping and encoding.
pub fn check_gi_thin_wall(name: &str, got: f64, thick: f64, open: f64) -> Result<(), String> {
    if got > 0.01 * open || gi_shown(got) - gi_shown(thick) > 1.0 {
        return Err(format!(
            "{name}: {got} behind it, {thick} behind a thick wall, {open} open"
        ));
    }
    Ok(())
}

/// Q4 (`DECISIONS.md`, "3b-GI M5"): brightness at a fixed point, frame by frame: no step above 3 × the
/// mean of the steps either side, so a pop stands out and a smooth rise, however steep, doesn't.
/// Steps of at most 0.002 are too small to see, and count as that much next to another step.
pub fn check_gi_entry(name: &str, values: &[f64]) -> Result<(), String> {
    let floor = 0.002;
    if values.iter().all(|v| *v < 0.01) {
        return Err(format!("{name}: the light never arrived: {values:?}"));
    }
    let steps: Vec<f64> = values.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    let mut worst = 0.0f64;
    for i in 1..steps.len().saturating_sub(1) {
        if steps[i] > floor {
            let around = (steps[i - 1] + steps[i + 1]) / 2.0;
            worst = worst.max(steps[i] / around.max(floor));
        }
    }
    eprintln!("GI Q4 {name}: the worst step is {worst:.2} × those either side");
    if worst > 3.0 {
        return Err(format!(
            "{name}: a step {worst} × those either side: {values:?}"
        ));
    }
    Ok(())
}

/// A lamp at x 64, and a wall at x 96 `thickness` thick across a 512-wide grid (none at 0), for
/// [`check_gi_leak`]: how far behind a wall its shadow holds.
pub fn gi_far_wall(thickness: f64) -> engine_testkit::gi_reference::GiScene {
    use engine_testkit::gi_scenes::{Paint, Shape, draw};
    let mut scene = engine_testkit::gi_reference::GiScene::new((512, 512));
    let lamp = Shape::Disc {
        center: (64.0, 256.0),
        radius: 3.0,
    };
    draw(&mut scene, &lamp, &Paint::light([8.0; 3]));
    if thickness > 0.0 {
        let wall = Shape::Rect {
            center: (96.0, 256.0),
            size: (thickness, 512.0),
            angle: 0.0,
        };
        draw(&mut scene, &wall, &Paint::solid(0.0));
    }
    scene
}

/// Q2 at every distance (`DECISIONS.md`, "3b-GI M5"): behind the wall no band of texels takes more
/// than 1% of what it takes with the wall gone. A plain merge once let 63% through here.
pub fn check_gi_leak(
    name: &str,
    d: engine_render::gi::internal::Domain,
    walled: &[[f32; 4]],
    open: &[[f32; 4]],
) -> Result<(), String> {
    let band = |field: &[[f32; 4]], x: u32| {
        let sum: f64 = (240..272)
            .map(|y| gi_texel_at(d, field, (x as f64 + 0.5, y as f64 + 0.5))[0] as f64)
            .sum();
        sum / 32.0
    };
    let mut worst = 0.0f64;
    for x in 104..500 {
        let (got, without) = (band(walled, x), band(open, x));
        worst = worst.max(got / without);
        if got > 0.01 * without {
            return Err(format!(
                "{name}: {} behind the wall, {got} against {without} with none",
                x as i64 - 96
            ));
        }
    }
    eprintln!(
        "GI Q2 {name}: at most {:.3}% behind the wall",
        100.0 * worst
    );
    Ok(())
}

/// A small emitter at `at` in a dark 256-square view around it, its size in GI texels at full scale.
pub fn draw_gi_small_emitter(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    at: (f64, f64),
    size: f64,
    budget: usize,
    walls: &[(f64, f64, f64, f64)],
) {
    let mut atlas = AtlasBuilder::new(4);
    atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: budget,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View::new((128.0, 128.0), 1.0));
    let sprite = Visual::Sprite(Sprite {
        size: (size, size),
        anchor: (0.5, 0.5),
        ..white_sprite(1.0, Color::WHITE)
    });
    let node = scene.add(Pass::World, None, 0, sprite, Transform::at(at.0, at.1));
    let glow = Color::linear(8.0, 8.0, 8.0, 1.0);
    scene.set_gi(node, Some(GiNode::emitter(glow))).unwrap();
    for &(x, y, across, down) in walls {
        let wall = Visual::Sprite(Sprite {
            size: (across, down),
            ..white_sprite(1.0, Color::WHITE)
        });
        scene.add(Pass::World, None, 0, wall, Transform::at(x, y));
    }
    let viewport = (target.size.0 as f64, target.size.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// A small glowing shape as a disc, against the reference (`DECISIONS.md`, "3b-GI, small glowing
/// shapes"): no visible rise, and the same total light within 5%. The reference is a square, whose
/// width differs by direction as a disc's can't, so its per-direction errors are printed, not held.
/// `profile` is [`gi_profile`] against the disc's exact curve, held as point lights are.
pub fn check_gi_disc(name: &str, r: GiRinging, profile: [f64; 4]) -> Result<(), String> {
    eprintln!(
        "GI disc {name}: rise {:.2}/255, total {:.3} of the reference, per direction worst {:.1}%, \
         mean {:.1}%; own curve worst {:.1}%, mean {:.1}%",
        r.rise,
        r.total,
        100.0 * r.worst,
        100.0 * r.mean,
        100.0 * profile[1],
        100.0 * profile[2]
    );
    if r.rise > 1.0 || (r.total - 1.0).abs() > 0.05 || profile[0] > 1.0 {
        return Err(format!("{name}: {r:?}; {profile:?}; bars 1/255 and 5%"));
    }
    if profile[2] > 0.05 || profile[1] > 0.10 {
        return Err(format!(
            "{name}: its own curve: {profile:?}; bars 5% and 10%"
        ));
    }
    Ok(())
}

/// The light from an opaque square `size` wide as its disc, radiance 8, at distance `r`.
pub fn gi_disc_curve(size: f64, r: f64) -> f64 {
    let radius = 2.0 * size / std::f64::consts::PI;
    8.0 * 2.0 * engine_core::math::asin(radius / r) / std::f64::consts::TAU
}

/// M10's wall scene's target (`DECISIONS.md`, "3b-GI M10, height-aware occlusion").
pub const GI_HEIGHT_WALL_SIZE: (u32, u32) = (128, 64);

/// M10's wall scene, at full scale in [`GI_HEIGHT_WALL_SIZE`], the view on world (20, 0): a lamp at
/// (0, 0) at height 16; a wall 4 wide and 24 long from x = 10 (`wall` none: no wall, its height
/// none: none set); a white floor taking no part in GI; and a white patch from x = 24 to 36,
/// raised to `raised` if given, else on the floor. GI's domain treats height as `heights`.
pub fn draw_gi_height_wall(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    heights: engine_render::gi::GiHeights,
    wall: Option<Option<f32>>,
    raised: Option<f32>,
) {
    use engine_render::light::{Light, LightRange, PointLight};
    if renderer.region(GI_WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(4);
        atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0).heights(heights)],
            bounce: 0.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene
        .set_lighting(vec![LightRange::new(-10..=10, Color::BLACK)])
        .unwrap();
    scene.teleport_view(View::new((20.0, 0.0), 1.0));
    let floor = Visual::Sprite(Sprite {
        size: (200.0, 120.0),
        ..white_sprite(1.0, Color::WHITE)
    });
    let at = Transform::at(-80.0, -60.0);
    let node = scene.add(Pass::World, None, -1, floor, at);
    scene.set_gi(node, Some(GiNode::none())).unwrap();
    let patch = Visual::Sprite(Sprite {
        size: (12.0, 12.0),
        ..white_sprite(1.0, Color::WHITE)
    });
    let node = scene.add(Pass::World, None, 0, patch, Transform::at(24.0, -6.0));
    let receives = match raised {
        Some(h) => GiNode::none().height(h),
        None => GiNode::none(),
    };
    scene.set_gi(node, Some(receives)).unwrap();
    if let Some(height) = wall {
        let visual = Visual::Sprite(Sprite {
            size: (4.0, 24.0),
            ..white_sprite(1.0, Color::linear(0.1, 0.1, 0.1, 1.0))
        });
        let node = scene.add(Pass::World, None, 0, visual, Transform::at(10.0, -12.0));
        let rock = GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
            .albedo(Color::linear(0.0, 0.0, 0.0, 1.0));
        let rock = match height {
            Some(h) => rock.height(h),
            None => rock,
        };
        scene.set_gi(node, Some(rock)).unwrap();
    }
    let mut lamp = PointLight::new(Color::linear(4.0, 4.0, 4.0, 1.0), 200.0, 8.0);
    lamp.height = 16.0;
    let light = Visual::Light(Light::Point(lamp));
    scene.add(Pass::World, None, 0, light, Transform::at(0.0, 0.0));
    let viewport = (target.size.0 as f64, target.size.1 as f64);
    for _ in 0..3 {
        let frame = scene.frame(1.0, viewport);
        renderer.render(gpu, &frame, viewport, target, Color::BLACK);
    }
}

/// The linear red light of [`draw_gi_height_wall`]'s frame at world (`x`, `y`).
pub fn gi_height_light(frame: &[u8], x: f64, y: f64) -> f64 {
    let (w, h) = GI_HEIGHT_WALL_SIZE;
    let px = (x - 20.0 + w as f64 / 2.0).floor() as u32;
    let py = (y + h as f64 / 2.0).floor() as u32;
    let v = frame[4 * (py * w + px) as usize] as f64 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        engine_core::math::pow((v + 0.055) / 1.055, 2.4)
    }
}

/// M10's measure (design 6.2; `DECISIONS.md`, "3b-GI M10, height-aware occlusion"): the CPU
/// reference's heights scene drawn 1:1 at full scale, its columns as occluders at their heights,
/// a lamp at height 16 where the reference's is; each floor texel's share of the lamp is GI's
/// irradiance with the walls over that with the room's walls alone (as `examples/gi_heights.rs`).
#[cfg(not(target_arch = "wasm32"))]
pub fn gi_height_visibility(gpu: &Gpu, heights: engine_render::gi::GiHeights) -> Vec<f64> {
    use engine_render::light::{Light, LightRange, PointLight};
    let scene = engine_testkit::gi_scenes::height_walls();
    let (w, h) = scene.size;
    // Each height's columns: the room's (64) always, the inner walls only with `walls`.
    let masks = |walls: bool| -> Vec<(f64, Vec<u8>)> {
        let mut out: Vec<(f64, Vec<u8>)> = Vec::new();
        for i in 0..(w * h) as usize {
            let height = scene.heights[i];
            if height <= 0.0 || (!walls && height < 64.0) {
                continue;
            }
            let k = match out.iter().position(|c| c.0 == height) {
                Some(k) => k,
                None => {
                    out.push((height, vec![0; (w * h * 4) as usize]));
                    out.len() - 1
                }
            };
            out[k].1[4 * i..4 * i + 4].copy_from_slice(&[255; 4]);
        }
        out
    };
    let target = Target::new(gpu, scene.size);
    let viewport = (w as f64, h as f64);
    let light_with = |walls: bool| -> Vec<f64> {
        let mut renderer = Renderer::with_samples(gpu, 1).unwrap();
        let set = masks(walls);
        let mut atlas = AtlasBuilder::new(0);
        for (k, (_, mask)) in set.iter().enumerate() {
            let image = Image::new((w, h), mask.clone()).unwrap();
            atlas.add(TextureId(970 + k as u32), image);
        }
        renderer.load_atlas(gpu, &atlas).unwrap();
        renderer
            .set_groups(vec![LayerGroup::new(-10..=10)])
            .unwrap();
        renderer
            .set_gi(Some(Gi {
                preset: GI_FULL,
                domains: vec![GiDomain::group(0..=0).heights(heights)],
                bounce: 0.0,
                rim: engine_render::gi::GI_RIM,
                disc_budget: 0,
                elevation: engine_render::gi::GI_ELEVATION,
                height_scale: engine_render::gi::GI_HEIGHT_SCALE,
                sky: GiSky::Ambient,
            }))
            .unwrap();
        let mut s = Scene::default();
        super::untoned(&mut s);
        s.set_lighting(vec![LightRange::new(-10..=10, Color::BLACK)])
            .unwrap();
        s.teleport_view(View::new((w as f64 / 2.0, h as f64 / 2.0), 1.0));
        for (k, (height, _)) in set.iter().enumerate() {
            let visual = Visual::Sprite(Sprite {
                texture: TextureId(970 + k as u32),
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: w as f64,
                    height: h as f64,
                },
                size: (w as f64, h as f64),
                anchor: (0.0, 0.0),
                tint: Color::WHITE,
            });
            let node = s.add(Pass::World, None, 0, visual, Transform::IDENTITY);
            let rock = GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
                .albedo(Color::linear(0.0, 0.0, 0.0, 1.0))
                .height(*height as f32);
            s.set_gi(node, Some(rock)).unwrap();
        }
        let lamp = scene.lamps[0];
        let mut point = PointLight::new(Color::linear(8.0, 8.0, 8.0, 1.0), 400.0, 4.0);
        point.height = lamp.center[2];
        let at = Transform::at(lamp.center[0], lamp.center[1]);
        s.add(Pass::World, None, 0, Visual::Light(Light::Point(point)), at);
        for _ in 0..3 {
            let frame = s.frame(1.0, viewport);
            renderer.render(gpu, &frame, viewport, &target, Color::BLACK);
        }
        let d = engine_testkit::pixels::block_on(renderer.read_gi_inputs(gpu, 0))
            .unwrap()
            .domain;
        let irradiance =
            engine_testkit::pixels::block_on(renderer.read_gi_irradiance(gpu, 0)).unwrap();
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| irradiance[gi_grid_index(d, x, y)][0] as f64)
            .collect()
    };
    let lit = light_with(true);
    let free = light_with(false);
    lit.iter()
        .zip(&free)
        .map(|(l, f)| {
            if *f > 1e-9 {
                (l / f).clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
        .collect()
}

/// [`gi_height_visibility`] against the reference's visibility, over floor texels a texel or more
/// from any column: a mean error of at most 0.08, at least 95% on the same side of half-lit, and
/// the shadow past the 8-tall wall within 3 texels of the reference's (M10 measured 0.056, 97.1%
/// and 14 against 13 on WARP).
pub fn check_gi_height_reference(share: &[f64]) -> Result<(), String> {
    let scene = engine_testkit::gi_scenes::height_walls();
    let reference = gi_field!("heights", "visibility");
    let (w, h) = scene.size;
    let column = |x: i32, y: i32| {
        x < 0
            || y < 0
            || x >= w as i32
            || y >= h as i32
            || scene.heights[scene.index(x as u32, y as u32)] > 0.0
    };
    let (mut sum, mut n, mut agree) = (0.0, 0.0, 0.0);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if (-1..=1).any(|dy| (-1..=1).any(|dx| column(x + dx, y + dy))) {
                continue;
            }
            let i = scene.index(x as u32, y as u32);
            let (g, r) = (share[i], reference[i] as f64);
            sum += (g - r).abs();
            n += 1.0;
            if (g >= 0.5) == (r >= 0.5) {
                agree += 1.0;
            }
        }
    }
    let (error, agree) = (sum / n, agree / n);
    // Out from the lamp along +x past the 8-tall wall, to the first texel at least half lit.
    let shadow = |v: &dyn Fn(usize) -> f64| -> i32 {
        let mut k = 15;
        loop {
            let x = 64 + k;
            if column(x, 64) || v(scene.index(x as u32, 64)) >= 0.5 {
                return k - 15;
            }
            k += 1;
        }
    };
    let (got, want) = (shadow(&|i| share[i]), shadow(&|i| reference[i] as f64));
    eprintln!(
        "GI heights: mean error {error:.3}, {:.1}% on the same side of half-lit, shadow {got} \
         against {want}",
        100.0 * agree
    );
    if error > 0.08 {
        return Err(format!("a mean error of {error:.3}"));
    }
    if agree < 0.95 {
        return Err(format!(
            "{:.1}% on the same side of half-lit",
            100.0 * agree
        ));
    }
    if (got - want).abs() > 3 {
        return Err(format!(
            "the low wall's shadow is {got} texels, the reference's {want}"
        ));
    }
    Ok(())
}

/// M11's two-group scene (`DECISIONS.md`, "3b-GI M11, light across layer groups"), at full scale in
/// a 192 x 128 target with the view on world (20, 0): a back group (layers -20 to -11) and a front
/// group (-10 to 10), both moving with the camera, each a GI domain; a point light in the front
/// group at (0, 0) (radius 300, core 8), injected into the back group across `gap` world units
/// if given (D with depth), else not at all.
pub fn draw_gi_depth_light(gpu: &Gpu, renderer: &mut Renderer, target: &Target, gap: Option<f32>) {
    let domain = match gap {
        Some(gap) => GiDomain::group(0..=1).inject_at(1, 0, 1.0, gap),
        None => GiDomain::group(0..=1),
    };
    draw_gi_two_groups(gpu, renderer, target, domain);
}

/// [`draw_gi_depth_light`]'s scene with its GI domains set by `domain`.
pub fn draw_gi_two_groups(gpu: &Gpu, renderer: &mut Renderer, target: &Target, domain: GiDomain) {
    use engine_render::light::{Light, LightRange, PointLight};
    renderer
        .set_groups(vec![LayerGroup::new(-20..=-11), LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![domain],
            bounce: 0.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene
        .set_lighting(vec![LightRange::new(-20..=10, Color::BLACK)])
        .unwrap();
    scene.teleport_view(View::new((20.0, 0.0), 1.0));
    // A floor in each group, taking no part in GI but its light: a group with nothing drawn has
    // no domain.
    if renderer.region(GI_WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(4);
        atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    for layer in [-15, -5] {
        let floor = Visual::Sprite(Sprite {
            size: (400.0, 400.0),
            ..white_sprite(1.0, Color::WHITE)
        });
        let node = scene.add(
            Pass::World,
            None,
            layer,
            floor,
            Transform::at(-200.0, -200.0),
        );
        scene.set_gi(node, Some(GiNode::none())).unwrap();
    }
    let lamp = PointLight::new(Color::linear(4.0, 4.0, 4.0, 1.0), 300.0, 8.0);
    let light = Visual::Light(Light::Point(lamp));
    scene.add(Pass::World, None, 0, light, Transform::at(0.0, 0.0));
    let viewport = (target.size.0 as f64, target.size.1 as f64);
    for _ in 0..3 {
        let frame = scene.frame(1.0, viewport);
        renderer.render(gpu, &frame, viewport, target, Color::BLACK);
    }
}

/// The red surface light of group `group` at world (`x`, `y`).
#[cfg(not(target_arch = "wasm32"))]
pub fn gi_surface_at(gpu: &Gpu, renderer: &Renderer, group: usize, x: f64, y: f64) -> f64 {
    use engine_testkit::pixels::block_on;
    let d = block_on(renderer.read_gi_inputs(gpu, group))
        .unwrap()
        .domain;
    let surface = block_on(renderer.read_gi_surface(gpu, group)).unwrap();
    let tx = ((x - d.origin.0) / d.texel).floor() as u32;
    let ty = ((y - d.origin.1) / d.texel).floor() as u32;
    surface[(ty * d.size.0 + tx) as usize][0] as f64
}

/// A wall of M12's view scene: where, its size, and its height.
type GiViewsWall = ((f64, f64), (f64, f64), Option<f32>);

/// M12's debug view scene's target (`DECISIONS.md`, "3b-GI M12").
pub const GI_VIEWS_SIZE: (u32, u32) = (160, 120);

/// M12's debug view scene, as `examples/gi_views.rs`: a height-aware room at full scale, the view
/// on (0, 0), with a lamp at height 16, walls of heights 8 (x 20 to 24) and 32 (x -36 to -32), a
/// full-height wall (y 24 to 28), a wall one texel thin (x 40 to 41), an orange glow and a pale
/// medium, drawn 4 frames with `view` on.
pub fn draw_gi_views(gpu: &Gpu, renderer: &mut Renderer, target: &Target, view: Option<GiDebug>) {
    use engine_render::light::{Light, LightRange, PointLight};
    if renderer.region(GI_WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(4);
        atlas.add(GI_WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0).heights(engine_render::gi::GiHeights::March)],
            bounce: 1.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    renderer.set_gi_debug(view);
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene
        .set_lighting(vec![LightRange::new(
            -10..=10,
            Color::linear(0.02, 0.02, 0.03, 1.0),
        )])
        .unwrap();
    let floor = Visual::Sprite(Sprite {
        size: (400.0, 400.0),
        ..white_sprite(1.0, Color::linear(0.7, 0.7, 0.7, 1.0))
    });
    let node = scene.add(Pass::World, None, -1, floor, Transform::at(-200.0, -200.0));
    scene.set_gi(node, Some(GiNode::none())).unwrap();
    let walls: [GiViewsWall; 4] = [
        ((20.0, -20.0), (4.0, 30.0), Some(8.0)),
        ((-36.0, -20.0), (4.0, 30.0), Some(32.0)),
        ((-30.0, 24.0), (60.0, 4.0), None),
        ((40.0, 10.0), (1.0, 30.0), None),
    ];
    for ((x, y), size, height) in walls {
        let wall = Visual::Sprite(Sprite {
            size,
            ..white_sprite(1.0, Color::WHITE)
        });
        let node = scene.add(Pass::World, None, 0, wall, Transform::at(x, y));
        let rock = GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
            .albedo(Color::linear(0.6, 0.45, 0.35, 1.0));
        let rock = match height {
            Some(h) => rock.height(h),
            None => rock,
        };
        scene.set_gi(node, Some(rock)).unwrap();
    }
    let glow = Visual::Sprite(Sprite {
        size: (6.0, 6.0),
        ..white_sprite(1.0, Color::WHITE)
    });
    let node = scene.add(Pass::World, None, 0, glow, Transform::at(-60.0, -40.0));
    scene
        .set_gi(
            node,
            Some(GiNode::emitter(Color::linear(3.0, 1.2, 0.3, 1.0))),
        )
        .unwrap();
    let mist = Visual::Sprite(Sprite {
        size: (24.0, 16.0),
        ..white_sprite(1.0, Color::linear(1.0, 1.0, 1.0, 0.4))
    });
    let node = scene.add(Pass::World, None, 0, mist, Transform::at(50.0, -50.0));
    scene
        .set_gi(
            node,
            Some(GiNode::medium(Color::linear(0.8, 0.8, 0.8, 1.0))),
        )
        .unwrap();
    let mut lamp = PointLight::new(Color::linear(3.0, 2.6, 2.0, 1.0), 200.0, 6.0);
    lamp.height = 16.0;
    let light = Visual::Light(Light::Point(lamp));
    scene.add(Pass::World, None, 0, light, Transform::at(0.0, 0.0));
    let viewport = (target.size.0 as f64, target.size.1 as f64);
    for _ in 0..4 {
        let frame = scene.frame(1.0, viewport);
        renderer.render(gpu, &frame, viewport, target, Color::BLACK);
    }
}

/// [`draw_gi_views`]'s frame's linear RGB at world (`x`, `y`).
pub fn gi_views_at(frame: &[u8], x: f64, y: f64) -> [f64; 3] {
    let (w, h) = GI_VIEWS_SIZE;
    let px = (x + w as f64 / 2.0).floor() as u32;
    let py = (y + h as f64 / 2.0).floor() as u32;
    let i = 4 * (py * w + px) as usize;
    let linear = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            engine_core::math::pow((v + 0.055) / 1.055, 2.4)
        }
    };
    [linear(frame[i]), linear(frame[i + 1]), linear(frame[i + 2])]
}
