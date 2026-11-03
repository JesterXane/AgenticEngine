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

/// The viewport, in logical pixels, and the target, one pixel each: High's GI texel is then one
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

/// Draws the GI scene: one layer group with GI at High, the shapes on layer 0.
pub fn draw_gi_inputs_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    draw_gi_inputs_scene_at(gpu, renderer, target, GiPreset::High);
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
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
    add_gi_shapes(&mut scene, &shapes);
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// Adds the scene's shapes to `scene` on layer 0, giving each one's node.
fn add_gi_shapes(scene: &mut Scene, shapes: &[GiShape]) -> Vec<engine_core::world::Handle> {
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
    if inputs.domain.origin != (-72.0, -48.0) || inputs.domain.size != (144, 96) {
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
    // Inside: occluding (opacity ≥ 0.5) or emitting (`DECISIONS.md`, "3b-GI M3, the march").
    let coverage: Vec<u8> = inputs
        .transmittance
        .iter()
        .zip(&inputs.emission)
        .map(|(t, e)| {
            let opacity = 1.0 - (t[0] + t[1] + t[2]) / 3.0;
            let emits = e[0] > 0.0 || e[1] > 0.0 || e[2] > 0.0;
            if opacity >= 0.5 || emits { 255 } else { 0 }
        })
        .collect();
    let exact = engine_render::glyphs::distance_field(&coverage, (w, h));
    let mut worst = (0.0f32, 0usize);
    for (i, (&got, &e)) in distance.iter().zip(&exact).enumerate() {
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
/// light only (bounce is M4), occluders by the 0.5 rule. Every 6th texel in free space is sampled;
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
        let opaque = 1.0 - (t[0] + t[1] + t[2]) / 3.0 >= 0.5;
        scene.opacity[i] = if opaque { [1.0; 3] } else { [0.0; 3] };
        let u = if opaque {
            1.0
        } else {
            inputs.domain.texel as f32
        };
        scene.emission[i] = [e[0] * u, e[1] * u, e[2] * u];
        *free = !opaque && e[0] <= 0.0 && e[1] <= 0.0 && e[2] <= 0.0;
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

/// Holds High's irradiance to M3's bar (`DECISIONS.md`, "3b-GI M3, the intervals"): at most 2% of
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
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom,
    });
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
            return Err(format!("{name}, sample {i}: {s} against High's {h}"));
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
        preset: GiPreset::High,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        sky: GiSky::Ambient,
    });
    renderer.set_gi(settings).unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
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

/// Shape lights and rays emit exactly what they add to 3b's light buffer (design 4.6): each
/// pixel of `frame` (the [`draw_gi_lights`] scene without GI, sRGB bytes) against the same point
/// of `inputs`' emission (with GI), in linear light within 3/255, which 8-bit light / 2 allows.
pub fn check_gi_lights(inputs: &GiInputData, frame: &[u8]) -> Result<(), String> {
    let d = inputs.domain;
    let (w, h) = GI_SIZE;
    let (left, top) = (-(w as f64) / 2.0, -(h as f64) / 2.0);
    let mut lit = 0;
    for y in 0..h {
        for x in 0..w {
            let i = 4 * (y * w + x) as usize;
            let c = Color::srgb8(frame[i], frame[i + 1], frame[i + 2], 255);
            let tx = ((x as f64 + left - d.origin.0) / d.texel) as u32;
            let ty = ((y as f64 + top - d.origin.1) / d.texel) as u32;
            let e = inputs.emission[(ty * d.size.0 + tx) as usize];
            for (got, want) in [(e[0], c.r), (e[1], c.g), (e[2], c.b)] {
                if (got - want).abs() > 3.0 / 255.0 {
                    return Err(format!("({x}, {y}): emission {e:?} against {c:?}"));
                }
            }
            if c.r > 0.05 {
                lit += 1;
            }
        }
    }
    if lit < 500 {
        return Err(format!("only {lit} pixels lit"));
    }
    Ok(())
}

/// Checks the surface pass (`DECISIONS.md`, "3b-GI M3, part (b)" and "wall speckle"): free texels
/// keep their irradiance; an occluder's texel holds a mean of free texels' just past its surface,
/// so within the range of those within its depth and 4 texels; some occluder texels are lit, where
/// a probe inside sees nothing; and at most 100 zigzags (a texel brighter or darker than both its
/// neighbours along a row or column by over 0.01, in red and sky visibility), which a single
/// landing texel exceeds.
pub fn check_gi_surface(
    inputs: &GiInputData,
    distance: &[f32],
    irradiance: &[[f32; 4]],
    surface: &[[f32; 4]],
) -> Result<(), String> {
    let (w, h) = (inputs.domain.size.0 as i32, inputs.domain.size.1 as i32);
    let opaque = |i: usize| {
        let t = inputs.transmittance[i];
        1.0 - (t[0] + t[1] + t[2]) / 3.0 >= 0.5
    };
    let mut lit = 0;
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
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
            if surface[i] == [0.0, 0.0, 0.0, 1.0] {
                continue;
            }
            let reach = distance[i].abs().ceil() as i32 + 4;
            let (mut low, mut high) = ([f32::MAX; 4], [f32::MIN; 4]);
            for ny in (y - reach).max(0)..(y + reach + 1).min(h) {
                for nx in (x - reach).max(0)..(x + reach + 1).min(w) {
                    let n = (ny * w + nx) as usize;
                    if !opaque(n) {
                        for c in 0..4 {
                            low[c] = low[c].min(irradiance[n][c]);
                            high[c] = high[c].max(irradiance[n][c]);
                        }
                    }
                }
            }
            for c in 0..4 {
                let margin = 0.01 + 0.02 * high[c].abs();
                if surface[i][c] < low[c] - margin || surface[i][c] > high[c] + margin {
                    return Err(format!(
                        "occluder ({x}, {y}), depth {}: {:?} outside {low:?} to {high:?}",
                        distance[i], surface[i]
                    ));
                }
            }
        }
    }
    if lit < 100 {
        return Err(format!("only {lit} occluder texels lit"));
    }
    let mut zigzags = 0;
    let (uw, uh) = (w as usize, h as usize);
    for y in 1..uh - 1 {
        for x in 1..uw - 1 {
            let i = y * uw + x;
            if !opaque(i) {
                continue;
            }
            for (a, b) in [(i - 1, i + 1), (i - uw, i + uw)] {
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
            preset: GiPreset::High,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
    let [r, g, b] = GI_LIT_AMBIENT;
    scene
        .set_lighting(vec![LightRange::new(-10..=10, Color::linear(r, g, b, 1.0))])
        .unwrap();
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
/// light / 2 allows; light above 2 clamps in 8-bit and is skipped. High, so a pixel is a texel.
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

/// A sealed room under strong ambient, with a point light inside (dark until K2), a sprite on a
/// layer outside the ambient's range and a node set unlit, for [`check_gi_room`].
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
            preset: GiPreset::High,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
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
    let lamp = Visual::Light(Light::Point(PointLight::new(Color::WHITE, 30.0, 10.0)));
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
/// sealed room, even with a point light there; what the room leaves outside; about half on a
/// wall's outer face, since it faces away from half the sky. What ambient doesn't cover, or a node set unlit, keeps
/// its color.
pub fn check_gi_room(frame: &[u8]) -> Result<(), String> {
    let (w, _) = GI_SIZE;
    let at = |wx: i32, wy: i32| {
        let (x, y) = ((wx + 48) as usize, (wy + 32) as usize);
        let i = 4 * (y * w as usize + x);
        Color::srgb8(frame[i], frame[i + 1], frame[i + 2], 255).r
    };
    let near = |name: &str, got: f32, want: f32, within: f32| {
        if (got - want).abs() > within {
            return Err(format!("{name}: {got}, expected {want} within {within}"));
        }
        Ok(())
    };
    near("inside the room", at(0, 0), 0.0, 0.01)?;
    // The room's corners span 55 of 360 degrees from here, so it sees 0.847 of the sky.
    near("in the open", at(40, 26), 0.4236, 0.01)?;
    near("beyond the ambient's range", at(-43, -27), 0.25, 0.02)?;
    near("set unlit", at(-33, -27), 0.25, 0.02)?;
    near("the outer face", at(0, -15), 0.25, 0.1)?;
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
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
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
            preset: GiPreset::High,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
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

/// The mapped and plain sprites of [`draw_gi_mapped`] read the same, and lit.
pub fn check_gi_mapped(frame: &[u8]) -> Result<(), String> {
    let (w, h) = GI_SIZE;
    let at = |wx: i32, wy: i32| {
        let (x, y) = ((wx + w as i32 / 2) as usize, (wy + h as i32 / 2) as usize);
        frame[4 * (y * w as usize + x)]
    };
    let (mapped, plain) = (at(-8, 0), at(8, 0));
    if mapped.abs_diff(plain) > 1 || plain < 100 {
        return Err(format!("mapped {mapped}, plain {plain}"));
    }
    Ok(())
}

/// A plain scene with point lights at world `lights` for the K2 checks: nothing else occludes or
/// emits, at `preset` and `zoom`, in a `viewport`-sized target.
pub fn draw_gi_points(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    preset: GiPreset,
    zoom: f64,
    lights: &[engine_render::light::PointLight],
    at: &[Transform],
) {
    use engine_render::light::Light;
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    super::untoned(&mut scene);
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom,
    });
    for (light, place) in lights.iter().zip(at) {
        let visual = Visual::Light(Light::Point(*light));
        scene.add(Pass::World, None, 0, visual, *place);
    }
    let viewport = (target.size.0 as f64, target.size.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(gpu, &frame, viewport, target, Color::BLACK);
}

/// Each light's mark is in emission's alpha as its cluster's first row + 1, its colour stays out
/// of emission's rgb, and the field is inside it (`DECISIONS.md`, "3b-GI M3, part (c), K2"). The
/// scene: two touching lights at world (-10, 0) and (-7, 0), one alone at (20, 10), at High.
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
        (20.0, 10.0, 3.0),
        (22.5, 12.5, 3.0),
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
        if distance[i] >= 0.0 {
            return Err(format!("({x}, {y}): field {}", distance[i]));
        }
    }
    for (x, y) in [(-13.5, 0.0), (0.0, 0.0), (20.0, 14.0)] {
        let i = at(x, y);
        if inputs.emission[i][3] != 0.0 || distance[i] < 0.0 {
            return Err(format!(
                "({x}, {y}) is marked: alpha {}, field {}",
                inputs.emission[i][3], distance[i]
            ));
        }
    }
    Ok(())
}
