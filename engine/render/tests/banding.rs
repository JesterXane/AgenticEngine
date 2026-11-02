//! Checklist trait 7, banding-free gradients (`DECISIONS.md`, the "3b-P gate, trait 7" rows):
//! dark ramps at 1920×1080 through the final pass, the 99th-percentile run of one output level
//! along each ramp at most 12 px on every path, and a no-dither control that fails the same check.

#![cfg(not(target_arch = "wasm32"))]

use engine_platform::viewport::Rect as DeviceRect;
use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::gpu::{Gpu, Target, read_pixels};
use engine_render::hdr::{Levels, Output};
use engine_render::present::Presenter;
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Scene, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape, Spread, Stop};
use engine_render::transform::Transform;
use engine_testkit::pixels::{Rasterizer, block_on, gpu, pixel_hash};

const W: u32 = 1920;
const H: u32 = 1080;
/// The ramps run from black to 10% linear.
const TOP: f32 = 0.1;
/// The radial glow's radius: past it the ramp is flat black, which isn't measured.
const RADIUS: f32 = 900.0;
/// The widest the 99th-percentile run of one level may be.
const MAX_P99_RUN: usize = 12;

#[derive(Clone, Copy, Debug)]
enum Ramp {
    Horizontal,
    Vertical,
    Radial,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Path_ {
    /// HDR rendering, SDR output, with the dither.
    Hdr,
    /// 8-bit rendering with the default finish.
    EightBit,
    /// HDR output as HDR10, measured in 10-bit codes.
    Hdr10,
    /// HDR rendering with the dither off.
    Control,
}

const RAMPS: [Ramp; 3] = [Ramp::Horizontal, Ramp::Vertical, Ramp::Radial];
const PATHS: [Path_; 4] = [Path_::Hdr, Path_::EightBit, Path_::Hdr10, Path_::Control];

fn shape(ramp: Ramp) -> Shape {
    let black = Color::linear(0.0, 0.0, 0.0, 1.0);
    let grey = Color::linear(TOP, TOP, TOP, 1.0);
    let stops = |a, b| {
        vec![
            Stop {
                offset: 0.0,
                color: a,
            },
            Stop {
                offset: 1.0,
                color: b,
            },
        ]
    };
    let paint = match ramp {
        Ramp::Horizontal => Paint::Linear {
            start: (0.0, 0.0),
            end: (W as f32, 0.0),
            stops: stops(black, grey),
            spread: Spread::Pad,
        },
        Ramp::Vertical => Paint::Linear {
            start: (0.0, 0.0),
            end: (0.0, H as f32),
            stops: stops(black, grey),
            spread: Spread::Pad,
        },
        Ramp::Radial => Paint::Radial {
            center: (W as f32 / 2.0, H as f32 / 2.0),
            radius: RADIUS,
            stops: stops(grey, black),
            spread: Spread::Pad,
        },
    };
    Shape {
        parts: vec![Part::fill(Path::rect(0.0, 0.0, W as f32, H as f32), paint)],
        pen: None,
    }
}

/// The ramp drawn on `path`: the output's bytes, and each pixel's red channel as a level (8-bit,
/// or 10-bit for HDR10).
fn render(gpu: &Gpu, ramp: Ramp, path: Path_) -> (Vec<u8>, Vec<u32>) {
    let mut renderer = Renderer::with_samples(gpu, 1).unwrap();
    let id = MeshId(1);
    renderer.add_shape(gpu, id, shape(ramp)).unwrap();
    let levels = Levels {
        paper_white_nits: 200.0,
        peak_nits: 1000.0,
        unit_nits: 80.0,
    };
    match path {
        Path_::EightBit => renderer.set_hdr(gpu, false).unwrap(),
        Path_::Hdr10 => renderer.set_hdr_output(gpu, Some(levels)).unwrap(),
        Path_::Hdr | Path_::Control => {}
    }
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (W as f64 / 2.0, H as f64 / 2.0),
        zoom: 1.0,
    });
    let finish = Finish {
        dither: path != Path_::Control,
        ..Finish::DEFAULT
    };
    scene.teleport_finish(finish).unwrap();
    let mesh = Visual::Mesh {
        mesh: id,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, mesh, Transform::at(0.0, 0.0));
    let target = Target::with_format(gpu, (W, H), renderer.output_format());
    let viewport = (W as f64, H as f64);
    renderer.render(
        gpu,
        &scene.frame(1.0, viewport),
        viewport,
        &target,
        Color::BLACK,
    );
    if path == Path_::Hdr10 {
        let (format, _) = Output::Hdr10.surface().unwrap();
        let surface = Target::with_format(gpu, (W, H), format);
        let presenter = Presenter::hdr(gpu, Output::Hdr10, &levels).unwrap();
        let rect = DeviceRect {
            x: 0,
            y: 0,
            width: W,
            height: H,
        };
        presenter.present(gpu, &target, &surface, rect, Color::BLACK);
        let bytes = block_on(read_pixels(gpu, &surface)).unwrap();
        let codes = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| u32::from_le_bytes(*p) & 0x3ff)
            .collect();
        (bytes, codes)
    } else {
        let bytes = block_on(read_pixels(gpu, &target)).unwrap();
        let levels = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0] as u32)
            .collect();
        (bytes, levels)
    }
}

/// The lines measured along `ramp`: every 4th row or column, or 32 rays out from the glow's
/// middle to its radius, stepping a pixel at a time.
fn lines(ramp: Ramp) -> Vec<Vec<(u32, u32)>> {
    match ramp {
        Ramp::Horizontal => (0..H)
            .step_by(4)
            .map(|y| (0..W).map(|x| (x, y)).collect())
            .collect(),
        Ramp::Vertical => (0..W)
            .step_by(4)
            .map(|x| (0..H).map(|y| (x, y)).collect())
            .collect(),
        Ramp::Radial => (0..32)
            .map(|k| {
                let a = k as f64 * std::f64::consts::TAU / 32.0;
                let (c, s) = (engine_core::math::cos(a), engine_core::math::sin(a));
                let (cx, cy) = (W as f64 / 2.0, H as f64 / 2.0);
                let mut ray: Vec<(u32, u32)> = Vec::new();
                for r in 0..RADIUS as u32 {
                    let (x, y) = (cx + c * r as f64, cy + s * r as f64);
                    if x < 0.0 || y < 0.0 || x >= W as f64 || y >= H as f64 {
                        break;
                    }
                    ray.push((x as u32, y as u32));
                }
                ray
            })
            .collect(),
    }
}

/// The 99th-percentile (nearest-rank) length of the runs of one level along `lines`.
fn p99_run(levels: &[u32], lines: &[Vec<(u32, u32)>]) -> usize {
    let mut runs = Vec::new();
    for line in lines {
        let mut last = None;
        let mut len = 0;
        for &(x, y) in line {
            let v = levels[(y * W + x) as usize];
            if Some(v) == last {
                len += 1;
            } else {
                if len > 0 {
                    runs.push(len);
                }
                (last, len) = (Some(v), 1);
            }
        }
        runs.push(len);
    }
    runs.sort_unstable();
    runs[(runs.len() * 99).div_ceil(100) - 1]
}

/// Recorded on Nov 1, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe: every dithered output's
/// bytes, ramp by ramp, path by path.
const BANDING_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x25b53785a2881875),
    (Rasterizer::Lavapipe, 0x079bd20133dda652),
];

#[test]
fn dark_ramps_are_banding_free_on_every_path_and_the_undithered_control_is_not() {
    for r in [Rasterizer::Warp, Rasterizer::Lavapipe] {
        let gpu = gpu(r).unwrap();
        let mut all = Vec::new();
        for ramp in RAMPS {
            let lines = lines(ramp);
            for path in PATHS {
                let (bytes, levels) = render(&gpu, ramp, path);
                let run = p99_run(&levels, &lines);
                if path == Path_::Control {
                    assert!(
                        run > MAX_P99_RUN,
                        "{r:?} {ramp:?}: the undithered control's p99 run is {run} px, \
                         so the check can't catch banding"
                    );
                } else {
                    assert!(
                        run <= MAX_P99_RUN,
                        "{r:?} {ramp:?} {path:?}: p99 run {run} px, over {MAX_P99_RUN}"
                    );
                    all.extend(bytes);
                }
            }
        }
        let hash = pixel_hash((W, H), &all);
        let golden = BANDING_GOLDENS.iter().find(|g| g.0 == r).map(|g| g.1);
        assert_eq!(golden, Some(hash), "banding on {r:?}: got {hash:#018x}");
    }
}
