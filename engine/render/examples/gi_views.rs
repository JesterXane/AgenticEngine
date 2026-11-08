//! 3b-GI's debug views (`DECISIONS.md`, "3b-GI M2" and "3b-GI M12"), each rendered on WARP to a
//! PNG: a small height-aware room at full scale with a lamp at height 16, walls of heights 8 and
//! 32, a full-height wall, a wall one texel thin, an orange glow and a pale grey medium.
//!
//! `cargo run -p engine-render --example gi_views --release -- <out dir>`

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::color::Color;
    use engine_render::gi::{
        Gi, GiDebug, GiDomain, GiHeights, GiNode, GiPreset, GiQuality, GiSky, Occlusion,
    };
    use engine_render::gpu::{Target, read_rgba};
    use engine_render::groups::LayerGroup;
    use engine_render::image::Image;
    use engine_render::light::{Light, LightRange, PointLight};
    use engine_render::renderer::Renderer;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::transform::Transform;
    use engine_testkit::pixels::{Rasterizer, block_on};

    const SIZE: (u32, u32) = (160, 120);
    const WHITE: TextureId = TextureId(930);

    const VIEWS: [(&str, GiDebug); 9] = [
        ("occlusion", GiDebug::Occlusion),
        ("emission", GiDebug::Emission),
        ("distance", GiDebug::DistanceField),
        ("light-only", GiDebug::LightOnly),
        ("cascade-0", GiDebug::Cascade(0)),
        ("cascade-2", GiDebug::Cascade(2)),
        ("directional", GiDebug::Directional),
        ("bounce", GiDebug::Bounce),
        ("thin", GiDebug::ThinOccluders),
    ];

    /// A wall's place and size: x, y, width, height.
    type Place = (f64, f64, f64, f64);

    fn sprite(w: f64, h: f64, tint: Color) -> Visual {
        Visual::Sprite(Sprite {
            texture: WHITE,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 4.0,
            },
            size: (w, h),
            anchor: (0.0, 0.0),
            tint,
        })
    }

    fn scene() -> Scene {
        let mut scene = Scene::default();
        let finish = engine_render::finish::Finish {
            tone_map: false,
            dither: false,
            ..engine_render::finish::Finish::DEFAULT
        };
        scene.teleport_finish(finish).unwrap();
        scene.teleport_view(View {
            center: (0.0, 0.0),
            zoom: 1.0,
        });
        scene
            .set_lighting(vec![LightRange::new(
                -10..=10,
                Color::linear(0.02, 0.02, 0.03, 1.0),
            )])
            .unwrap();
        let floor = scene.add(
            Pass::World,
            None,
            -1,
            sprite(400.0, 400.0, Color::linear(0.7, 0.7, 0.7, 1.0)),
            Transform::at(-200.0, -200.0),
        );
        scene.set_gi(floor, Some(GiNode::none())).unwrap();
        let rock = |h: Option<f32>| {
            let node = GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
                .albedo(Color::linear(0.6, 0.45, 0.35, 1.0));
            match h {
                Some(h) => node.height(h),
                None => node,
            }
        };
        let walls: [(Place, Option<f32>); 4] = [
            ((20.0, -20.0, 4.0, 30.0), Some(8.0)),
            ((-36.0, -20.0, 4.0, 30.0), Some(32.0)),
            ((-30.0, 24.0, 60.0, 4.0), None),
            ((40.0, 10.0, 1.0, 30.0), None),
        ];
        for ((x, y, w, h), height) in walls {
            let n = scene.add(
                Pass::World,
                None,
                0,
                sprite(w, h, Color::WHITE),
                Transform::at(x, y),
            );
            scene.set_gi(n, Some(rock(height))).unwrap();
        }
        let glow = scene.add(
            Pass::World,
            None,
            0,
            sprite(6.0, 6.0, Color::WHITE),
            Transform::at(-60.0, -40.0),
        );
        scene
            .set_gi(
                glow,
                Some(GiNode::emitter(Color::linear(3.0, 1.2, 0.3, 1.0))),
            )
            .unwrap();
        let mist = scene.add(
            Pass::World,
            None,
            0,
            sprite(24.0, 16.0, Color::linear(1.0, 1.0, 1.0, 0.4)),
            Transform::at(50.0, -50.0),
        );
        scene
            .set_gi(
                mist,
                Some(GiNode::medium(Color::linear(0.8, 0.8, 0.8, 1.0))),
            )
            .unwrap();
        let mut lamp = PointLight::new(Color::linear(3.0, 2.6, 2.0, 1.0), 200.0, 6.0);
        lamp.height = 16.0;
        scene.add(
            Pass::World,
            None,
            0,
            Visual::Light(Light::Point(lamp)),
            Transform::at(0.0, 0.0),
        );
        scene
    }

    pub fn run() -> Result<(), String> {
        let out =
            std::path::PathBuf::from(std::env::args().nth(1).ok_or("usage: gi_views <out dir>")?);
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let gpu = engine_testkit::pixels::gpu(Rasterizer::Warp)?;
        let target = Target::new(&gpu, SIZE);
        let viewport = (SIZE.0 as f64, SIZE.1 as f64);
        let mut views: Vec<(&str, Option<GiDebug>)> = vec![("frame", None)];
        views.extend(VIEWS.iter().map(|(n, v)| (*n, Some(*v))));
        views.push(("heights", Some(GiDebug::Heights)));
        for (name, view) in views {
            let mut renderer = Renderer::with_samples(&gpu, 1)?;
            let mut atlas = AtlasBuilder::new(2);
            atlas.add(WHITE, Image::new((4, 4), vec![255; 64])?);
            renderer.load_atlas(&gpu, &atlas)?;
            renderer.set_groups(vec![LayerGroup::new(-10..=10)])?;
            renderer.set_gi(Some(Gi {
                preset: GiPreset::Custom(GiQuality {
                    scale: 1.0,
                    spacing: 1,
                    margin: 0.25,
                    rays: 1,
                    fix_under: engine_render::gi::GI_FIX_UNDER,
                }),
                domains: vec![GiDomain::group(0..=0).heights(GiHeights::March)],
                bounce: 1.0,
                rim: engine_render::gi::GI_RIM,
                disc_budget: 0,
                elevation: engine_render::gi::GI_ELEVATION,
                height_scale: engine_render::gi::GI_HEIGHT_SCALE,
                sky: GiSky::Ambient,
            }))?;
            renderer.set_gi_debug(view);
            let scene = scene();
            for _ in 0..4 {
                let frame = scene.frame(1.0, viewport);
                renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
            }
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let png = Image::new(SIZE, rgba)?.encode_png()?;
            let path = out.join(format!("{name}.png"));
            std::fs::write(&path, png).map_err(|e| e.to_string())?;
            println!("{name}: {}", path.display());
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
