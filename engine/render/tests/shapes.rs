//! Shapes on the CPU: paths and helpers, flattening, dashes, gradient ramps, validation,
//! tessellation (checked by area), and the per-zoom tessellation buckets.

use engine_core::math::{cos, sin};
use engine_render::color::Color;
use engine_render::scene::MeshId;
use engine_render::shapes::{
    BucketCache, Cap, Dash, EVICT_AFTER, FillRule, Join, MAX_BUCKET, MIN_BUCKET, MeshData, Paint,
    Part, Path, Polyline, RAMP_WIDTH, Shape, Spread, Stop, Stroke, TOLERANCE_PX, bucket,
    bucket_scale, bucket_tolerance, dash, ramp, tessellate,
};
use std::f32::consts::{FRAC_PI_2, PI};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RED: Color = Color {
    r: 1.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};
const BLUE: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 1.0,
    a: 1.0,
};

fn close(a: (f32, f32), b: (f32, f32), eps: f32) -> bool {
    (a.0 - b.0).abs() <= eps && (a.1 - b.1).abs() <= eps
}

fn area(mesh: &MeshData) -> f32 {
    let mut total = 0.0;
    for t in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = [0, 1, 2].map(|k| mesh.vertices[t[k] as usize].position);
        total += ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0;
    }
    total
}

fn fill(path: Path) -> Shape {
    Shape {
        parts: vec![Part::fill(path, Paint::Solid(RED))],
        pen: None,
    }
}

fn stroke(path: Path, stroke: Stroke) -> Shape {
    Shape {
        parts: vec![Part::stroke(path, stroke, Paint::Solid(RED))],
        pen: None,
    }
}

fn mesh(shape: &Shape) -> MeshData {
    tessellate(shape, &[0; 8], 0.01).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_meshs_area_is_its_triangles() {
    // "3b-GI's cost": GI weighs a mesh's light by its area. A 10 by 4 rectangle and a right
    // triangle with legs 6 and 8.
    let rect = fill(Path::polygon(&[
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 4.0),
        (0.0, 4.0),
    ]));
    assert!((mesh(&rect).area() - 40.0).abs() < 1e-3);
    let triangle = fill(Path::polygon(&[(0.0, 0.0), (6.0, 0.0), (0.0, 8.0)]));
    assert!((mesh(&triangle).area() - 24.0).abs() < 1e-3);
}

// Paths and flattening.

#[test]
fn a_rect_flattens_to_a_closed_square_path() {
    let lines = Path::rect(1.0, 2.0, 3.0, 4.0).flatten(0.1);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].closed);
    assert_eq!(
        lines[0].points,
        [(1.0, 2.0), (4.0, 2.0), (4.0, 6.0), (1.0, 6.0)]
    );
}

#[test]
fn polylines_stay_open_and_polygons_close() {
    let pts = [(0.0, 0.0), (5.0, 0.0), (5.0, 5.0)];
    let open = Path::polyline(&pts).flatten(0.1);
    assert_eq!(open[0].points, pts);
    assert!(!open[0].closed);
    let shut = Path::polygon(&pts).flatten(0.1);
    assert_eq!(shut[0].points, pts);
    assert!(shut[0].closed);
}

#[test]
fn commands_build_subpaths_in_order() {
    let mut path = Path::new();
    path.move_to(0.0, 0.0)
        .line_to(10.0, 0.0)
        .close()
        .move_to(20.0, 0.0)
        .quad_to(25.0, 10.0, 30.0, 0.0)
        .cubic_to(32.0, 5.0, 38.0, 5.0, 40.0, 0.0);
    let lines = path.flatten(0.01);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].points, [(0.0, 0.0), (10.0, 0.0)]);
    assert!(lines[0].closed);
    let curve = &lines[1];
    assert!(!curve.closed);
    assert_eq!(curve.points[0], (20.0, 0.0));
    assert_eq!(*curve.points.last().unwrap(), (40.0, 0.0));
    // The quadratic's peak is halfway to its control point: (25, 5).
    let top = curve.points.iter().map(|p| p.1).fold(0.0, f32::max);
    assert!((top - 5.0).abs() < 0.02, "{top}");
    assert!(curve.points.len() > 10, "curves are flattened");
}

#[test]
fn shapes_combine_subpaths() {
    let mut path = Path::rect(0.0, 0.0, 1.0, 1.0);
    path.extend(&Path::circle(5.0, 5.0, 1.0));
    assert_eq!(path.flatten(0.1).len(), 2);
}

#[test]
fn circles_and_ellipses_flatten_within_the_tolerance() {
    let tol = 0.05;
    for line in Path::circle(3.0, 4.0, 10.0).flatten(tol) {
        assert!(line.closed);
        for (x, y) in line.points {
            let r = ((x - 3.0) * (x - 3.0) + (y - 4.0) * (y - 4.0)).sqrt();
            assert!((r - 10.0).abs() <= tol + 1e-4, "{r}");
        }
    }
    let line = &Path::ellipse(0.0, 0.0, 8.0, 2.0).flatten(tol)[0];
    let xs = line.points.iter().map(|p| p.0.abs()).fold(0.0, f32::max);
    let ys = line.points.iter().map(|p| p.1.abs()).fold(0.0, f32::max);
    assert!(
        (xs - 8.0).abs() < 0.01 && (ys - 2.0).abs() < 0.01,
        "{xs} {ys}"
    );
}

#[test]
fn an_arc_sweeps_from_the_current_point() {
    // A quarter turn clockwise (y down) from (10, 0) around the origin ends at (0, 10).
    let mut path = Path::new();
    path.move_to(10.0, 0.0)
        .arc(0.0, 0.0, 10.0, 10.0, FRAC_PI_2, 0.0);
    let line = &path.flatten(0.01)[0];
    assert!(close(*line.points.last().unwrap(), (0.0, 10.0), 1e-3));
}

#[test]
fn a_rounded_rect_cuts_its_corners() {
    let line = &Path::rounded_rect(0.0, 0.0, 20.0, 10.0, 4.0).flatten(0.01)[0];
    assert!(line.closed);
    for &(x, y) in &line.points {
        assert!((-1e-3..=20.001).contains(&x) && (-1e-3..=10.001).contains(&y));
        assert!(!close((x, y), (0.0, 0.0), 0.5), "the corner is rounded off");
    }
    assert!(line.points.iter().any(|&p| close(p, (4.0, 0.0), 1e-3)));
}

// Dashes.

fn segment(len: f32) -> Vec<Polyline> {
    vec![Polyline {
        points: vec![(0.0, 0.0), (len, 0.0)],
        closed: false,
    }]
}

fn spans(dashes: &[Vec<(f32, f32)>]) -> Vec<(f32, f32)> {
    dashes
        .iter()
        .map(|d| (d[0].0, d.last().unwrap().0))
        .collect()
}

fn pattern(on_off: &[f32], offset: f32) -> Dash {
    Dash {
        pattern: on_off.to_vec(),
        offset,
    }
}

#[test]
fn dashes_follow_the_pattern() {
    let d = dash(&segment(10.0), &pattern(&[2.0, 1.0], 0.0));
    assert_eq!(spans(&d), [(0.0, 2.0), (3.0, 5.0), (6.0, 8.0), (9.0, 10.0)]);
}

#[test]
fn the_offset_shifts_the_pattern_and_wraps_both_ways() {
    let d = dash(&segment(10.0), &pattern(&[2.0, 1.0], 1.0));
    assert_eq!(spans(&d), [(0.0, 1.0), (2.0, 4.0), (5.0, 7.0), (8.0, 10.0)]);
    let back = dash(&segment(10.0), &pattern(&[2.0, 1.0], -2.0));
    let forward = dash(&segment(10.0), &pattern(&[2.0, 1.0], 1.0));
    assert_eq!(spans(&back), spans(&forward), "-2 is 1 on a 3-long pattern");
}

#[test]
fn an_odd_pattern_repeats_to_even() {
    let d = dash(&segment(10.0), &pattern(&[3.0], 0.0));
    assert_eq!(spans(&d), [(0.0, 3.0), (6.0, 9.0)]);
}

#[test]
fn a_dash_keeps_the_corners_it_crosses() {
    let lines = [Polyline {
        points: vec![(0.0, 0.0), (4.0, 0.0), (4.0, 4.0)],
        closed: false,
    }];
    let d = dash(&lines, &pattern(&[6.0, 1.0], 0.0));
    assert_eq!(d[0], [(0.0, 0.0), (4.0, 0.0), (4.0, 2.0)]);
    assert_eq!(d[1], [(4.0, 3.0), (4.0, 4.0)]);
}

#[test]
fn closed_lines_dash_their_closing_side_and_each_subpath_restarts() {
    let lines = [
        Polyline {
            points: vec![(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)],
            closed: true,
        },
        Polyline {
            points: vec![(10.0, 0.0), (20.0, 0.0)],
            closed: false,
        },
    ];
    let d = dash(&lines, &pattern(&[3.0, 2.0], 0.0));
    // The square is 16 long: dashes at 0-3, 5-8, 10-13 and 15-16 (on the closing side).
    assert_eq!(d[3], [(0.0, 1.0), (0.0, 0.0)]);
    // The next subpath starts its pattern again.
    assert_eq!(d[4], [(10.0, 0.0), (13.0, 0.0)]);
}

#[test]
fn zero_length_dashes_are_dropped() {
    let d = dash(&segment(10.0), &pattern(&[0.0, 2.0], 0.0));
    assert!(d.is_empty());
}

// Gradient ramps.

fn texel(row: &[u8], i: usize) -> [u8; 4] {
    [row[i * 4], row[i * 4 + 1], row[i * 4 + 2], row[i * 4 + 3]]
}

fn stop(offset: f32, color: Color) -> Stop {
    Stop { offset, color }
}

#[test]
fn a_ramp_is_256_texels_interpolated_in_linear_light() {
    assert_eq!(RAMP_WIDTH, 256);
    let row = ramp(&[stop(0.0, Color::BLACK), stop(1.0, Color::WHITE)]);
    assert_eq!(row.len(), 256 * 4);
    for i in [0, 1, 64, 128, 200, 255] {
        let v = (i as f32 + 0.5) / 256.0;
        let expected = Color::linear(v, v, v, 1.0).to_srgb8_premultiplied();
        assert_eq!(texel(&row, i), expected, "texel {i}");
    }
}

#[test]
fn ramps_hold_their_end_colors_past_the_first_and_last_stops() {
    let row = ramp(&[stop(0.25, RED), stop(0.75, BLUE)]);
    assert_eq!(texel(&row, 0), [255, 0, 0, 255]);
    assert_eq!(texel(&row, 63), [255, 0, 0, 255]);
    assert_eq!(texel(&row, 192), [0, 0, 255, 255]);
    assert_eq!(texel(&row, 255), [0, 0, 255, 255]);
    let single = ramp(&[stop(0.5, BLUE)]);
    assert!((0..256).all(|i| texel(&single, i) == [0, 0, 255, 255]));
}

#[test]
fn equal_offsets_make_a_hard_stop() {
    let row = ramp(&[stop(0.5, RED), stop(0.5, BLUE)]);
    assert_eq!(texel(&row, 127), [255, 0, 0, 255]);
    assert_eq!(texel(&row, 128), [0, 0, 255, 255]);
}

#[test]
fn ramps_are_premultiplied() {
    let row = ramp(&[stop(0.0, Color::TRANSPARENT), stop(1.0, Color::WHITE)]);
    let mid = texel(&row, 127);
    let expected = Color::linear(1.0, 1.0, 1.0, 127.5 / 256.0).to_srgb8_premultiplied();
    assert_eq!(mid, expected);
    let first = Color::linear(1.0, 1.0, 1.0, 0.5 / 256.0).to_srgb8_premultiplied();
    assert_eq!(texel(&row, 0), first);
}

// Validation.

fn invalid(shape: Shape) -> String {
    shape.validate().unwrap_err()
}

#[test]
fn bad_strokes_dashes_and_gradients_are_rejected() {
    let line = || Path::polyline(&[(0.0, 0.0), (5.0, 0.0)]);
    assert!(invalid(stroke(line(), Stroke::new(0.0))).contains("width"));
    assert!(invalid(stroke(line(), Stroke::new(f32::NAN))).contains("width"));
    let mut s = Stroke::new(1.0);
    s.miter_limit = 0.5;
    assert!(invalid(stroke(line(), s)).contains("miter"));
    for bad in [vec![], vec![1.0, -1.0], vec![0.0, 0.0]] {
        let mut s = Stroke::new(1.0);
        s.dash = Some(pattern(&bad, 0.0));
        assert!(invalid(stroke(line(), s)).contains("dash"), "{bad:?}");
    }
    let gradient = |stops: Vec<Stop>| Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 1.0, 1.0),
            Paint::Linear {
                start: (0.0, 0.0),
                end: (1.0, 0.0),
                stops,
                spread: Spread::Pad,
            },
        )],
        pen: None,
    };
    assert!(invalid(gradient(vec![])).contains("stop"));
    assert!(invalid(gradient(vec![stop(0.6, RED), stop(0.4, BLUE)])).contains("stop"));
    assert!(invalid(gradient(vec![stop(1.5, RED)])).contains("stop"));
    let flat = Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 1.0, 1.0),
            Paint::Linear {
                start: (2.0, 2.0),
                end: (2.0, 2.0),
                stops: vec![stop(0.0, RED)],
                spread: Spread::Pad,
            },
        )],
        pen: None,
    };
    assert!(invalid(flat).contains("gradient"));
    let dot = Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 1.0, 1.0),
            Paint::Radial {
                center: (0.0, 0.0),
                radius: 0.0,
                stops: vec![stop(0.0, RED)],
                spread: Spread::Pad,
            },
        )],
        pen: None,
    };
    assert!(invalid(dot).contains("radius"));
    assert_eq!(fill(Path::rect(0.0, 0.0, 1.0, 1.0)).validate(), Ok(()));
}

// Tessellation.

#[test]
fn a_filled_rect_covers_its_area() {
    let m = mesh(&fill(Path::rect(0.0, 0.0, 6.0, 4.0)));
    assert_eq!(area(&m), 24.0);
}

#[test]
fn a_filled_circle_covers_its_area_within_the_tolerance() {
    let m = tessellate(&fill(Path::circle(0.0, 0.0, 10.0)), &[0], 0.1).unwrap();
    let a = area(&m);
    assert!((PI * 9.9 * 9.9..=PI * 100.0 + 1e-3).contains(&a), "{a}");
}

#[test]
fn even_odd_leaves_the_middle_of_a_star_empty() {
    let star: Vec<(f32, f32)> = (0..5)
        .map(|k| {
            let a = k as f64 * 4.0 * std::f64::consts::PI / 5.0;
            ((10.0 * cos(a)) as f32, (10.0 * sin(a)) as f32)
        })
        .collect();
    let with = |rule| Shape {
        parts: vec![Part {
            path: Path::polygon(&star),
            style: engine_render::shapes::Style::Fill(rule),
            paint: Paint::Solid(RED),
        }],
        pen: None,
    };
    let non_zero = area(&mesh(&with(FillRule::NonZero)));
    let even_odd = area(&mesh(&with(FillRule::EvenOdd)));
    // The hole is the inner pentagon: circumradius r = 10 cos 72° / cos 36°, area
    // 5/2 r² sin 72°.
    let deg = std::f64::consts::PI / 180.0;
    let r = 10.0 * cos(72.0 * deg) / cos(36.0 * deg);
    let hole = (2.5 * r * r * sin(72.0 * deg)) as f32;
    assert!(
        (non_zero - even_odd - hole).abs() < 0.01,
        "{even_odd} vs {non_zero}, hole {hole}"
    );
}

#[test]
fn stroke_caps_add_their_area() {
    let line = || Path::polyline(&[(0.0, 0.0), (10.0, 0.0)]);
    let mut s = Stroke::new(2.0);
    assert_eq!(s.join, Join::Miter);
    assert_eq!(s.cap, Cap::Butt);
    assert_eq!(s.miter_limit, 4.0);
    assert!((area(&mesh(&stroke(line(), s.clone()))) - 20.0).abs() < 1e-3);
    s.cap = Cap::Square;
    assert!((area(&mesh(&stroke(line(), s.clone()))) - 24.0).abs() < 1e-3);
    s.cap = Cap::Round;
    let round = area(&mesh(&stroke(line(), s)));
    assert!((round - (20.0 + PI)).abs() < 0.05, "{round}");
}

#[test]
fn a_dashed_stroke_covers_only_its_dashes() {
    let mut s = Stroke::new(2.0);
    s.dash = Some(pattern(&[2.0, 1.0], 0.0));
    let m = mesh(&stroke(Path::polyline(&[(0.0, 0.0), (10.0, 0.0)]), s));
    // On lengths 2 + 2 + 2 + 1, two units wide.
    assert!((area(&m) - 14.0).abs() < 1e-3, "{}", area(&m));
}

#[test]
fn solid_vertices_carry_their_color() {
    let m = mesh(&fill(Path::rect(0.0, 0.0, 1.0, 1.0)));
    for v in &m.vertices {
        assert_eq!(v.paint, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(v.mode, [0.0, 0.0]);
    }
}

#[test]
fn linear_gradients_put_the_ramp_position_on_each_vertex() {
    let shape = Shape {
        parts: vec![
            Part::fill(Path::rect(0.0, 0.0, 1.0, 1.0), Paint::Solid(RED)),
            Part::fill(
                Path::rect(0.0, 0.0, 10.0, 4.0),
                Paint::Linear {
                    start: (0.0, 0.0),
                    end: (10.0, 0.0),
                    stops: vec![stop(0.0, RED), stop(1.0, BLUE)],
                    spread: Spread::Reflect,
                },
            ),
        ],
        pen: None,
    };
    let m = tessellate(&shape, &[0, 7], 0.1).unwrap();
    let gradient: Vec<_> = m.vertices.iter().filter(|v| v.mode[0] == 1.0).collect();
    assert_eq!(gradient.len(), 4);
    for v in gradient {
        assert_eq!(v.paint, [v.position[0] / 10.0, 0.0, 7.0, 0.0]);
        assert_eq!(v.mode, [1.0, 2.0], "linear, reflect");
    }
}

#[test]
fn radial_gradients_put_the_offset_from_the_center_on_each_vertex() {
    let shape = Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 10.0, 10.0),
            Paint::Radial {
                center: (5.0, 5.0),
                radius: 5.0,
                stops: vec![stop(0.0, RED), stop(1.0, BLUE)],
                spread: Spread::Repeat,
            },
        )],
        pen: None,
    };
    let m = tessellate(&shape, &[3], 0.1).unwrap();
    for v in &m.vertices {
        let [x, y] = v.position;
        assert_eq!(v.paint, [(x - 5.0) / 5.0, (y - 5.0) / 5.0, 3.0, 0.0]);
        assert_eq!(v.mode, [2.0, 1.0], "radial, repeat");
    }
}

#[test]
fn parts_share_one_index_space() {
    let shape = Shape {
        parts: vec![
            Part::fill(Path::rect(0.0, 0.0, 1.0, 1.0), Paint::Solid(RED)),
            Part::fill(Path::rect(5.0, 5.0, 2.0, 2.0), Paint::Solid(BLUE)),
        ],
        pen: None,
    };
    let m = mesh(&shape);
    assert_eq!(area(&m), 5.0);
    assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
}

// Buckets.

#[test]
fn the_bucket_is_the_power_of_two_at_or_above_the_scale() {
    assert_eq!(TOLERANCE_PX, 0.1);
    assert_eq!(bucket(1.0), Some(0));
    assert_eq!(bucket(1.5), Some(1));
    assert_eq!(bucket(2.0), Some(1));
    assert_eq!(bucket(0.5), Some(-1));
    assert_eq!(bucket(0.3), Some(-1));
    assert_eq!(bucket(0.25), Some(-2));
    assert_eq!(bucket(1e9), Some(MAX_BUCKET));
    assert_eq!(bucket(1e-9), Some(MIN_BUCKET));
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(bucket(bad), None, "{bad}");
    }
}

#[test]
fn a_buckets_tolerance_keeps_curves_within_a_tenth_of_a_pixel() {
    assert_eq!(bucket_tolerance(0), 0.1);
    assert_eq!(bucket_tolerance(2), 0.025);
    assert_eq!(bucket_tolerance(-1), 0.2);
}

#[test]
fn a_buckets_scale_is_its_power_of_two() {
    assert_eq!(bucket_scale(0), 1.0);
    assert_eq!(bucket_scale(3), 8.0);
    assert_eq!(bucket_scale(-2), 0.25);
}

#[test]
fn inserting_replaces_a_buckets_value_and_marks_it_used() {
    let mut cache = BucketCache::default();
    cache.get_or_insert_with(MeshId(1), 0, || "first");
    cache.insert(MeshId(1), 0, "second");
    assert_eq!(cache.get(MeshId(1), 0), Some(&"second"));
    assert_eq!(cache.len(), 1);
    for _ in 0..119 {
        cache.end_frame();
    }
    cache.insert(MeshId(1), 0, "third");
    cache.end_frame();
    assert_eq!(
        cache.get(MeshId(1), 0),
        Some(&"third"),
        "used when inserted"
    );
}

#[test]
fn the_cache_makes_each_bucket_once() {
    let mut cache = BucketCache::default();
    let mut made = 0;
    for _ in 0..3 {
        cache.get_or_insert_with(MeshId(1), 2, || {
            made += 1;
            "mesh"
        });
    }
    assert_eq!(made, 1);
    cache.get_or_insert_with(MeshId(1), 3, || "zoomed");
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.get(MeshId(1), 3), Some(&"zoomed"));
    assert_eq!(cache.get(MeshId(2), 3), None);
}

#[test]
fn a_bucket_unused_for_120_frames_is_freed() {
    assert_eq!(EVICT_AFTER, 120);
    let mut cache = BucketCache::default();
    cache.get_or_insert_with(MeshId(1), 0, || ());
    cache.get_or_insert_with(MeshId(2), 0, || ());
    for _ in 0..119 {
        cache.get_or_insert_with(MeshId(2), 0, || ());
        cache.end_frame();
    }
    assert_eq!(cache.len(), 2);
    cache.get_or_insert_with(MeshId(2), 0, || ());
    cache.end_frame();
    assert!(cache.get(MeshId(1), 0).is_none(), "unused for 120 frames");
    assert!(cache.get(MeshId(2), 0).is_some(), "used every frame");
}

#[test]
fn removing_a_mesh_drops_all_its_buckets() {
    let mut cache = BucketCache::default();
    for b in -1..=1 {
        cache.get_or_insert_with(MeshId(4), b, || ());
    }
    cache.get_or_insert_with(MeshId(5), 0, || ());
    cache.remove_mesh(MeshId(4));
    assert_eq!(cache.len(), 1);
}
