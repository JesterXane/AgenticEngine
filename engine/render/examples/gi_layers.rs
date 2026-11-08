//! 3b-GI M11's accuracy measurement (`DECISIONS.md`, "3b-GI M11, light across layer groups";
//! design 4.7 and 6.3): the CPU reference's layered diorama (a background card at parallax 0.5
//! with a cool glow, the playfield with ground, two pillars and a warm lamp, foreground leaves at
//! parallax 1.2) as three layer groups, each card drawn where it appears on screen, on WARP at
//! full scale. Under options A (each group alone), B (one shared domain), D (each group, plus
//! every group's emitters injected into the others at a strength) and C (each group, plus its
//! neighbours' surface light coupled in at a strength), each of the reference's six
//! receivers' light, in units of the playfield's own light at its receiver by the lamp, against
//! the reference's (`layers.bin`, light by source layer), and the strength per (from, to) pair at
//! which D's injected light would match the reference's.
//!
//! `cargo run -p engine-render --example gi_layers --release`

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::color::Color;
    use engine_render::gi::{
        Gi, GiDomain, GiLayers, GiNode, GiPreset, GiQuality, GiSky, Occlusion,
    };
    use engine_render::gpu::{Gpu, Target};
    use engine_render::groups::LayerGroup;
    use engine_render::image::Image;
    use engine_render::light::LightRange;
    use engine_render::renderer::Renderer;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::transform::Transform;
    use engine_testkit::gi_layers::LayeredScene;
    use engine_testkit::gi_scenes::LAYERED_RECEIVERS;
    use engine_testkit::pixels::{Rasterizer, block_on};

    const FULL: GiPreset = GiPreset::Custom(GiQuality {
        scale: 1.0,
        spacing: 1,
        margin: 0.25,
        rays: 1,
        fix_under: engine_render::gi::GI_FIX_UNDER,
    });

    /// Back to front: each card's group's parallax and its one layer.
    const PARALLAX: [f64; 3] = [0.5, 1.0, 1.2];
    const LAYERS: [i32; 3] = [-25, 0, 25];
    const NAMES: [&str; 3] = ["background", "playfield", "foreground"];
    const LAMP: TextureId = TextureId(990);

    /// How far a card's world lies from the reference's grid, so its center sits at the screen's
    /// center with the camera on (64, 64).
    fn offset(k: usize) -> f64 {
        64.0 * (PARALLAX[k] - 1.0)
    }

    fn groups() -> Vec<LayerGroup> {
        (0..3)
            .map(|k| {
                let mut g = LayerGroup::new(LAYERS[k] - 5..=LAYERS[k] + 5);
                g.parallax = (PARALLAX[k], PARALLAX[k]);
                g
            })
            .collect()
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Across {
        Alone,
        Shared,
        Injected(f32),
        Coupled(f32),
    }

    fn gi(across: Across) -> Gi {
        let domain = GiDomain::group(0..=2);
        let domain = match across {
            Across::Alone => domain,
            Across::Shared => domain.shared(),
            Across::Injected(s) => {
                let mut d = domain;
                for from in 0..3 {
                    for to in 0..3 {
                        if from != to {
                            d = d.inject(from, to, s);
                        }
                    }
                }
                d
            }
            // Neighbours, both ways: the background and the playfield, the playfield and the
            // foreground.
            Across::Coupled(s) => domain
                .couple(0, 1, s)
                .couple(1, 0, s)
                .couple(1, 2, s)
                .couple(2, 1, s),
        };
        Gi {
            preset: FULL,
            domains: vec![domain],
            bounce: 0.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }
    }

    /// A card's texels by class (emission, opacity per channel), each a mask: (node, texture, art).
    fn classes(scene: &LayeredScene, k: usize, base: u32) -> Vec<(GiNode, TextureId, Image)> {
        let grid = &scene.layers[k].grid;
        let (w, h) = grid.size;
        let mut keys: Vec<([f32; 3], [f32; 3])> = Vec::new();
        let mut masks: Vec<Vec<u8>> = Vec::new();
        for i in 0..(w * h) as usize {
            let (opacity, emission) = (grid.opacity[i], grid.emission[i]);
            let solid = opacity.iter().all(|&o| o >= 1.0);
            let partial = !solid && opacity.iter().any(|&o| o > 0.0);
            if !solid && !partial && emission == [0.0; 3] {
                continue;
            }
            let key = (emission, if solid { [1.0; 3] } else { opacity });
            let c = match keys.iter().position(|x| *x == key) {
                Some(c) => c,
                None => {
                    keys.push(key);
                    masks.push(vec![0; (w * h * 4) as usize]);
                    keys.len() - 1
                }
            };
            let texel = if solid || !partial {
                [255; 4]
            } else {
                // As the GPU tests' grids: a = 1 - max t, the color making the rest.
                let t = opacity.map(|o| 1.0 - o);
                let most = t.iter().fold(0.0f32, |m, &v| m.max(v));
                let a = 1.0 - most;
                let color = t.map(|v| ((v / most.max(1e-6) - most) / a.max(1e-6)).clamp(0.0, 1.0));
                let srgb = |v: f32| {
                    if v <= 0.0031308 {
                        12.92 * v
                    } else {
                        1.055 * engine_core::math::pow(v as f64, 1.0 / 2.4) as f32 - 0.055
                    }
                };
                let byte = |v: f32| (v * 255.0).round() as u8;
                let color = color.map(srgb);
                [byte(color[0]), byte(color[1]), byte(color[2]), byte(a)]
            };
            masks[c][4 * i..4 * i + 4].copy_from_slice(&texel);
        }
        keys.iter()
            .zip(masks)
            .enumerate()
            .map(|(c, ((emission, opacity), mask))| {
                let node = if *emission != [0.0; 3] {
                    GiNode::emitter(Color::linear(emission[0], emission[1], emission[2], 1.0))
                } else if k == 0 {
                    // The background is a backdrop: it takes light and blocks none.
                    GiNode::none()
                } else if *opacity == [1.0; 3] {
                    GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
                } else {
                    GiNode::occluder(Occlusion::Transmittance)
                };
                let node = node.albedo(Color::linear(0.0, 0.0, 0.0, 1.0));
                (
                    node,
                    TextureId(base + c as u32),
                    Image::new((w, h), mask).unwrap(),
                )
            })
            .collect()
    }

    fn lamp_art() -> Image {
        let n = 32u32;
        let mut rgba = vec![0u8; (n * n * 4) as usize];
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = (x as f64 + 0.5 - 16.0, y as f64 + 0.5 - 16.0);
                let a = (16.0 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                let i = 4 * (y * n + x) as usize;
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, (a * 255.0).round() as u8]);
            }
        }
        Image::new((n, n), rgba).unwrap()
    }

    type Cards = Vec<Vec<(GiNode, TextureId, Image)>>;

    fn scene_of(reference: &LayeredScene, cards: &Cards) -> Scene {
        let mut scene = Scene::default();
        let finish = engine_render::finish::Finish {
            tone_map: false,
            dither: false,
            ..engine_render::finish::Finish::DEFAULT
        };
        scene.teleport_finish(finish).unwrap();
        scene.teleport_view(View {
            center: (64.0, 64.0),
            zoom: 1.0,
        });
        scene
            .set_lighting(vec![LightRange::new(-30..=30, Color::BLACK)])
            .unwrap();
        // The background is emissive only (`DECISIONS.md`, "3b-GI M11", B's occluders).
        scene
            .set_gi_layers(vec![GiLayers::emissive_only(-30..=-20)])
            .unwrap();
        let (w, h) = (reference.size.0 as f64, reference.size.1 as f64);
        for (k, card) in cards.iter().enumerate() {
            for (node, texture, _) in card {
                let visual = Visual::Sprite(Sprite {
                    texture: *texture,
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
                let at = Transform::at(offset(k), offset(k));
                let handle = scene.add(Pass::World, None, LAYERS[k], visual, at);
                scene.set_gi(handle, Some(*node)).unwrap();
            }
        }
        // The reference's lamp, a sphere of radius 3, as a disc emitter where it is.
        for (k, lamp) in &reference.lamps {
            let r = lamp.radius;
            let visual = Visual::Sprite(Sprite {
                texture: LAMP,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 32.0,
                    height: 32.0,
                },
                size: (2.0 * r, 2.0 * r),
                anchor: (0.5, 0.5),
                tint: Color::WHITE,
            });
            let at = Transform::at(lamp.center[0] + offset(*k), lamp.center[1] + offset(*k));
            let handle = scene.add(Pass::World, None, LAYERS[*k], visual, at);
            let [r, g, b] = lamp.radiance.map(|v| v as f32);
            let node = GiNode::emitter(Color::linear(r, g, b, 1.0))
                .albedo(Color::linear(0.0, 0.0, 0.0, 1.0));
            scene.set_gi(handle, Some(node)).unwrap();
        }
        scene
    }

    /// Each receiver's red light after a few frames, read from the domain its group reads, where
    /// the receiver appears on screen.
    fn receivers(
        gpu: &Gpu,
        reference: &LayeredScene,
        cards: &Cards,
        across: Across,
        target: &Target,
    ) -> Result<Vec<f64>, String> {
        let mut renderer = Renderer::with_samples(gpu, 1)?;
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(LAMP, lamp_art());
        for card in cards {
            for (_, id, art) in card {
                atlas.add(*id, art.clone());
            }
        }
        renderer.load_atlas(gpu, &atlas)?;
        renderer.set_groups(groups())?;
        renderer.set_gi(Some(gi(across)))?;
        let scene = scene_of(reference, cards);
        let viewport = (reference.size.0 as f64, reference.size.1 as f64);
        for _ in 0..3 {
            let frame = scene.frame(1.0, viewport);
            renderer.render(gpu, &frame, viewport, target, Color::BLACK);
        }
        let mut out = Vec::new();
        for (_, p) in LAYERED_RECEIVERS {
            let k = if p[2] > 30.0 {
                0
            } else if p[2] < -1.0 {
                2
            } else {
                1
            };
            // A shared domain lies in the playfield's world, where its cards sit at no offset.
            let (group, shift) = match across {
                Across::Shared => (1, offset(1)),
                _ => (k, offset(k)),
            };
            let d = block_on(renderer.read_gi_inputs(gpu, group))?.domain;
            // The surface light: what receivers read, and where coupling (C) adds.
            let values = block_on(renderer.read_gi_surface(gpu, group))?;
            let x = ((p[0] + shift - d.origin.0) / d.texel).floor() as u32;
            let y = ((p[1] + shift - d.origin.1) / d.texel).floor() as u32;
            out.push(values[(y * d.size.0 + x) as usize][0] as f64);
        }
        Ok(out)
    }

    pub fn run() -> Result<(), String> {
        let reference = engine_testkit::gi_scenes::layered_diorama();
        // Per receiver: RGB from each layer, back to front, then the sky.
        let want = engine_testkit::gi_files::decode(include_bytes!(
            "../../testkit/references/gi/layers.bin"
        ))?;
        let from = |r: usize, source: usize| want[r * 12 + source * 3] as f64;
        let cards: Cards = (0..3)
            .map(|k| classes(&reference, k, 991 + 16 * k as u32))
            .collect();
        let gpu = engine_testkit::pixels::gpu(Rasterizer::Warp)?;
        let target = Target::new(&gpu, reference.size);
        let alone = receivers(&gpu, &reference, &cards, Across::Alone, &target)?;
        let shared = receivers(&gpu, &reference, &cards, Across::Shared, &target)?;
        let injected = receivers(&gpu, &reference, &cards, Across::Injected(1.0), &target)?;
        let coupled = receivers(&gpu, &reference, &cards, Across::Coupled(1.0), &target)?;
        // C at the strength its behind-the-playfield receivers matched at (0.04).
        let fitted = receivers(&gpu, &reference, &cards, Across::Coupled(0.04), &target)?;
        // Units: each side's playfield light at its receiver by the lamp.
        let unit_ref = from(0, 1);
        let unit_gpu = alone[0];
        println!(
            "red light at the reference's receivers, in units of the playfield's own light by the lamp \
             (WARP, full scale):"
        );
        println!(
            "  receiver: reference total (back, play, front) | A | B | D at 1 | C at 1 | C at 0.04"
        );
        for (r, (name, _)) in LAYERED_RECEIVERS.iter().enumerate() {
            let total: f64 = (0..3).map(|s| from(r, s)).sum();
            println!(
                "  {name}: {:.4} ({:.4}, {:.4}, {:.4}) | {:.4} | {:.4} | {:.4} | {:.4} | {:.4}",
                total / unit_ref,
                from(r, 0) / unit_ref,
                from(r, 1) / unit_ref,
                from(r, 2) / unit_ref,
                alone[r] / unit_gpu,
                shared[r] / unit_gpu,
                injected[r] / unit_gpu,
                coupled[r] / unit_gpu,
                fitted[r] / unit_gpu
            );
        }
        // D's injected and C's coupled light are each at 1 less A; the strength that matches is the
        // reference's light from the other cards over it, per receiver.
        for (option, at_one) in [("D", &injected), ("C", &coupled)] {
            println!(
                "  {option}'s matching strength (reference's light from the other cards / added at 1):"
            );
            for (r, (name, p)) in LAYERED_RECEIVERS.iter().enumerate() {
                let own = if p[2] > 30.0 {
                    0
                } else if p[2] < -1.0 {
                    2
                } else {
                    1
                };
                let added = (at_one[r] - alone[r]) / unit_gpu;
                let other: f64 = (0..3)
                    .filter(|&s| s != own)
                    .map(|s| from(r, s))
                    .sum::<f64>()
                    / unit_ref;
                if added > 1e-9 {
                    println!("    {name} ({}): {:.4}", NAMES[own], other / added);
                } else {
                    println!("    {name} ({}): nothing added", NAMES[own]);
                }
            }
        }
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match native::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}
