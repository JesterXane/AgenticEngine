//! `cargo xtask gi-reference`: the 3b-GI CPU references (`DECISIONS.md`, the "3b-GI M1 step 3"
//! rows), traced in release and committed under [`DIR`].
//!
//! It first checks the tracer against the continuous disc formula at R = 128 (within 1%), then
//! runs every job on its own thread, at most one per core. Each job doubles its rays from
//! 1,024 until its spot values change by under 0.5%, refuses a trace whose bounce didn't
//! converge, and writes f32 data with a manifest (`engine_testkit::gi_files`).
//! - **Full fields** (20 scenes): fluence per texel, and reflected light per reflecting texel,
//!   rounded to f32 before the final fluence pass so the spot check can recompute it exactly.
//! - **Thin walls:** each variant's mean direct fluence over the 16×16 texels round the probe.
//! - **Spheres:** the 64 radiance bins at the 5 sphere texels' read points, bounce included.
//! - **Heights:** the lamp's visible share at every floor texel, and the 3D fluence on a
//!   4-texel floor grid.
//! - **Layers:** the diorama receivers' fluence by source layer and sky.

use engine_testkit::gi_files::{Manifest, encode, hash};
use engine_testkit::gi_heights::{self as heights, HeightScene};
use engine_testkit::gi_layers::{self as layers, LayeredScene};
use engine_testkit::gi_reference::{
    BINS, GiScene, MAX_BOUNCES, emitters, fluence_at, fluence_with, radiance_bins, reflecting,
    texel_center, trace,
};
use engine_testkit::gi_scenes::{self as scenes, Mode, SphereLights};
use engine_testkit::gi_sprites::{SPHERE_TEXELS, read_point};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// Where the references live, from the repo root.
pub const DIR: &str = "engine/testkit/references/gi";

/// The first ray count, and the most before a job gives up settling.
const START_RAYS: u32 = 1024;
const MAX_RAYS: u32 = 65536;

/// Whether `after` is within 0.5% of `before`, value by value; values at most `floor` in both
/// count as settled (so near-zero leaks don't need ever more rays).
pub fn settled(before: &[f64], after: &[f64], floor: f64) -> bool {
    before.len() == after.len()
        && before.iter().zip(after).all(|(&b, &a)| {
            (b.abs() <= floor && a.abs() <= floor)
                || b == a
                || (b != 0.0 && (a / b - 1.0).abs() <= 0.005)
        })
}

/// Runs `run` at 1,024 rays, then doubling, until its values settle; gives the last result and
/// its ray count.
pub fn settle<T>(
    mut run: impl FnMut(u32) -> Result<(T, Vec<f64>), String>,
    floor: f64,
) -> Result<(T, u32), String> {
    let mut rays = START_RAYS;
    let (_, mut before) = run(rays)?;
    while rays < MAX_RAYS {
        rays *= 2;
        let (result, after) = run(rays)?;
        if settled(&before, &after, floor) {
            return Ok((result, rays));
        }
        before = after;
    }
    Err(format!("didn't settle by {MAX_RAYS} rays"))
}

/// Up to 8 spot texels: free texels (no opacity) whose fluence (summed over channels) is at
/// least 1% of the brightest free texel's, drawn with the engine's Pcg32 from `seed`.
pub fn spot_texels(scene: &GiScene, fluence: &[[f64; 3]], seed: u64) -> Vec<(u32, u32)> {
    let sum = |i: usize| fluence[i].iter().sum::<f64>();
    let free: Vec<usize> = (0..scene.opacity.len())
        .filter(|&i| scene.opacity[i] == [0.0; 3])
        .collect();
    let brightest = free.iter().map(|&i| sum(i)).fold(0.0, f64::max);
    let lit: Vec<usize> = free
        .into_iter()
        .filter(|&i| brightest > 0.0 && sum(i) >= 0.01 * brightest)
        .collect();
    let picked = if lit.len() <= 8 {
        lit
    } else {
        let mut rng = engine_core::rng::Pcg32::new(seed, 0x6131);
        let mut picked = Vec::new();
        while picked.len() < 8 {
            let i = lit[(rng.next_u32() as usize) % lit.len()];
            if !picked.contains(&i) {
                picked.push(i);
            }
        }
        picked
    };
    let w = scene.size.0 as usize;
    picked
        .into_iter()
        .map(|i| ((i % w) as u32, (i / w) as u32))
        .collect()
}

/// A traced reference: its manifest and data files.
pub struct Reference {
    pub manifest: Manifest,
    pub files: Vec<(String, Vec<f32>)>,
}

/// A named reference to make.
pub struct Job {
    pub name: String,
    pub make: Box<dyn Fn() -> Result<Reference, String> + Send + Sync>,
}

fn job(
    name: &str,
    make: impl Fn(&str) -> Result<Reference, String> + Send + Sync + 'static,
) -> Job {
    let owned = name.to_string();
    Job {
        name: name.to_string(),
        make: Box::new(move || make(&owned)),
    }
}

/// A reference with its files' hashes filled into its manifest.
fn reference(mut manifest: Manifest, files: Vec<(String, Vec<f32>)>) -> Reference {
    manifest.files = files
        .iter()
        .map(|(f, v)| (f.clone(), hash(&encode(v))))
        .collect();
    Reference { manifest, files }
}

fn seed(name: &str) -> u64 {
    hash(name.as_bytes())
}

/// A full field: fluence everywhere and reflected light on reflecting texels.
fn field(name: &str, scene: &GiScene) -> Result<Reference, String> {
    let mut spots: Option<Vec<(u32, u32)>> = None;
    let (traced, rays) = settle(
        |rays| {
            let t = trace(scene, rays);
            if !t.converged {
                return Err(format!(
                    "{name}: the bounce didn't converge in {MAX_BOUNCES} passes at {rays} rays"
                ));
            }
            let spots = spots.get_or_insert_with(|| spot_texels(scene, &t.fluence, seed(name)));
            let values = spots
                .iter()
                .flat_map(|&(x, y)| t.fluence[t.index(x, y)])
                .collect();
            Ok((t, values))
        },
        0.0,
    )?;
    // The final pass runs from the reflected light as committed, rounded to f32.
    let rounded: Vec<[f64; 3]> = traced
        .reflected
        .iter()
        .map(|r| r.map(|v| v as f32 as f64))
        .collect();
    let lights = emitters(scene);
    let fluence: Vec<f32> = (0..scene.opacity.len())
        .flat_map(|i| {
            fluence_with(
                scene,
                &lights,
                Some(&rounded),
                texel_center(scene.size, i),
                rays,
            )
        })
        .map(|v| v as f32)
        .collect();
    let reflected: Vec<f32> = reflecting(scene)
        .into_iter()
        .flat_map(|i| rounded[i])
        .map(|v| v as f32)
        .collect();
    let manifest = Manifest {
        name: name.into(),
        kind: "field".into(),
        size: scene.size,
        rays,
        bounces: traced.bounces,
        converged: true,
        layout: "fluence: RGB per texel, row by row from the top; reflected: RGB per reflecting \
                 texel (engine_testkit::gi_reference::reflecting), in order"
            .into(),
        spots: spots.unwrap_or_default(),
        files: Vec::new(),
    };
    Ok(reference(
        manifest,
        vec![
            (format!("{name}.fluence.bin"), fluence),
            (format!("{name}.reflected.bin"), reflected),
        ],
    ))
}

/// The thin walls' probe region's top left: the 16×16 texels round `THIN_WALL_PROBE`.
const THIN_REGION: (u32, u32) = (88, 56);

/// The mean direct fluence over the thin walls' probe region.
fn thin_mean(scene: &GiScene, rays: u32) -> [f64; 3] {
    let mut sum = [0.0; 3];
    for y in THIN_REGION.1..THIN_REGION.1 + 16 {
        for x in THIN_REGION.0..THIN_REGION.0 + 16 {
            let f = fluence_at(scene, None, (x as f64 + 0.5, y as f64 + 0.5), rays);
            for c in 0..3 {
                sum[c] += f[c] / 256.0;
            }
        }
    }
    sum
}

/// Thin walls at `angle` degrees (or, with none, the open room): each variant's mean direct
/// fluence behind the wall, thickness 0.5 to 4 by 0.25, then offset 0 to 15/16 of a texel.
fn thin_walls(name: &str, angle: Option<f64>) -> Result<Reference, String> {
    let variants: Vec<GiScene> = match angle {
        Some(angle) => (0..15)
            .flat_map(|t| {
                (0..16)
                    .map(move |o| scenes::thin_wall(0.5 + 0.25 * t as f64, o as f64 / 16.0, angle))
            })
            .collect(),
        None => vec![scenes::thin_wall(0.0, 0.0, 0.0)],
    };
    let (means, rays) = settle(
        |rays| {
            let means: Vec<[f64; 3]> = variants.iter().map(|s| thin_mean(s, rays)).collect();
            let values = means.iter().flatten().copied().collect();
            Ok((means, values))
        },
        1e-6,
    )?;
    let manifest = Manifest {
        name: name.into(),
        kind: "thin-walls".into(),
        size: (variants.len() as u32, 1),
        rays,
        bounces: 0,
        converged: true,
        layout: "RGB mean direct fluence over texels 88..104 x 56..72, per variant: thickness \
                 0.5 to 4 by 0.25, then offset 0 to 15/16 (offset fastest); open: no wall"
            .into(),
        spots: Vec::new(),
        files: Vec::new(),
    };
    let data = means.iter().flatten().map(|&v| v as f32).collect();
    Ok(reference(manifest, vec![(format!("{name}.bin"), data)]))
}

/// A sphere scene: the 64 bins at each sphere texel's read point, bounce included.
fn sphere(name: &str, lights: SphereLights) -> Result<Reference, String> {
    let scene = scenes::sphere_room(lights);
    let ((bins, bounces), rays) = settle(
        |rays| {
            let t = trace(&scene, rays);
            if !t.converged {
                return Err(format!(
                    "{name}: the bounce didn't converge in {MAX_BOUNCES} passes at {rays} rays"
                ));
            }
            let per_bin = rays / BINS as u32;
            let bins: Vec<Vec<[f64; 3]>> = SPHERE_TEXELS
                .iter()
                .map(|&(x, y)| radiance_bins(&scene, Some(&t.reflected), read_point(x, y), per_bin))
                .collect();
            let values = bins
                .iter()
                .flat_map(|b| (0..3).map(move |c| b.iter().map(|v| v[c]).sum::<f64>()))
                .collect();
            Ok(((bins, t.bounces), values))
        },
        0.0,
    )?;
    let manifest = Manifest {
        name: name.into(),
        kind: "sphere-bins".into(),
        size: (SPHERE_TEXELS.len() as u32, BINS as u32),
        rays,
        bounces,
        converged: true,
        layout: "RGB mean radiance per bin (64), per sphere texel (SPHERE_TEXELS order) at its \
                 read point"
            .into(),
        spots: SPHERE_TEXELS.to_vec(),
        files: Vec::new(),
    };
    let data = bins.iter().flatten().flatten().map(|&v| v as f32).collect();
    Ok(reference(manifest, vec![(format!("{name}.bin"), data)]))
}

/// Azimuths and elevations for a 3D ray count (a power of two from 1,024): as square as can
/// be, azimuths the larger.
fn sphere_split(rays: u32) -> (u32, u32) {
    let elevations = 1 << (rays.trailing_zeros() / 2);
    (rays / elevations, elevations)
}

/// The heights scene: visibility at every floor texel, and the 3D fluence on a 4-texel grid.
fn heights_reference(name: &str) -> Result<Reference, String> {
    let scene: HeightScene = scenes::height_walls();
    let (w, h) = scene.size;
    let (gw, gh) = (w / 4, h / 4);
    let point = |i: u32, j: u32| [4.0 * i as f64 + 2.5, 4.0 * j as f64 + 2.5, 0.0];
    let mut spots: Option<Vec<(u32, u32)>> = None;
    let (fluence, rays) = settle(
        |rays| {
            let (az, el) = sphere_split(rays);
            let grid: Vec<[f64; 3]> = (0..gh)
                .flat_map(|j| (0..gw).map(move |i| (i, j)))
                .map(|(i, j)| heights::fluence_at(&scene, point(i, j), az, el))
                .collect();
            let spots = spots.get_or_insert_with(|| {
                // The grid points, columns marked opaque, for the shared rule.
                let mut points = GiScene::new((gw, gh));
                for j in 0..gh {
                    for i in 0..gw {
                        let p = point(i, j);
                        if scene.heights[scene.index(p[0] as u32, p[1] as u32)] > 0.0 {
                            let k = points.index(i, j);
                            points.opacity[k] = [1.0; 3];
                        }
                    }
                }
                spot_texels(&points, &grid, seed(name))
            });
            let values = spots
                .iter()
                .flat_map(|&(i, j)| grid[(j * gw + i) as usize])
                .collect();
            Ok((grid, values))
        },
        0.0,
    )?;
    let visibility: Vec<f32> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| heights::visibility(&scene, [x as f64 + 0.5, y as f64 + 0.5, 0.0], 0, 256))
        .map(|v| v as f32)
        .collect();
    let (az, el) = sphere_split(rays);
    let manifest = Manifest {
        name: name.into(),
        kind: "heights".into(),
        size: (w, h),
        rays,
        bounces: 0,
        converged: true,
        layout: format!(
            "visibility: the lamp's share per floor texel (256 samples), row by row; fluence: \
             RGB 3D fluence at floor points (4i + 2.5, 4j + 2.5, 0), row by row, {az} azimuths \
             × {el} elevations; spots are grid points"
        ),
        spots: spots.unwrap_or_default(),
        files: Vec::new(),
    };
    let fluence = fluence.iter().flatten().map(|&v| v as f32).collect();
    Ok(reference(
        manifest,
        vec![
            (format!("{name}.visibility.bin"), visibility),
            (format!("{name}.fluence.bin"), fluence),
        ],
    ))
}

/// The layered diorama's receivers: fluence by source layer, then the sky.
fn layers_reference(name: &str) -> Result<Reference, String> {
    let scene: LayeredScene = scenes::layered_diorama();
    let (out, rays) = settle(
        |rays| {
            let (az, el) = sphere_split(rays);
            let out: Vec<layers::Fluence> = scenes::LAYERED_RECEIVERS
                .iter()
                .map(|(_, p)| layers::fluence_at(&scene, *p, az, el))
                .collect();
            let values = out.iter().flat_map(|f| f.total()).collect();
            Ok((out, values))
        },
        0.0,
    )?;
    let (az, el) = sphere_split(rays);
    let receivers = scenes::LAYERED_RECEIVERS.len() as u32;
    let manifest = Manifest {
        name: name.into(),
        kind: "layers".into(),
        size: (receivers, scene.layers.len() as u32 + 1),
        rays,
        bounces: 0,
        converged: true,
        layout: format!(
            "per receiver (LAYERED_RECEIVERS order): RGB from each layer (back to front), then \
             from the sky; {az} azimuths × {el} elevations"
        ),
        spots: (0..receivers).map(|i| (i, 0)).collect(),
        files: Vec::new(),
    };
    let data = out
        .iter()
        .flat_map(|f| f.by_layer.iter().copied().chain([f.sky]))
        .flatten()
        .map(|v| v as f32)
        .collect();
    Ok(reference(manifest, vec![(format!("{name}.bin"), data)]))
}

/// A scene builder.
type Build = fn() -> GiScene;

/// Every reference to make.
pub fn jobs() -> Vec<Job> {
    let fields: Vec<(&str, Build)> = vec![
        ("closed_box_0.9", || scenes::closed_box(0.9)),
        ("closed_box_0.99", || scenes::closed_box(0.99)),
        ("ringing_probe", scenes::ringing_probe),
        ("small_lights_1", || scenes::small_lights(1)),
        ("small_lights_10", || scenes::small_lights(10)),
        ("small_lights_100", || scenes::small_lights(100)),
        ("small_lights_1000", || scenes::small_lights(1000)),
        ("area_lights", scenes::area_lights),
        ("dense_occluders", scenes::dense_occluders),
        ("bleed_box_red", || scenes::bleed_box(true)),
        ("bleed_box_grey", || scenes::bleed_box(false)),
        ("switch_on", || scenes::switch_room(true)),
        ("lit_wall", scenes::lit_wall),
        ("soft_rock_binary", || scenes::soft_rock(Mode::Binary)),
        ("soft_rock_fractional", || {
            scenes::soft_rock(Mode::Fractional)
        }),
        ("glow_over_wall", scenes::glow_over_wall),
        ("glass_binary", || scenes::glass(Mode::Binary)),
        ("glass_fractional", || scenes::glass(Mode::Fractional)),
        ("threshold_0.5", || scenes::threshold(0.5)),
        ("threshold_0.49", || scenes::threshold(0.49)),
    ];
    let mut jobs: Vec<Job> = fields
        .into_iter()
        .map(|(name, build)| job(name, move |name| field(name, &build())))
        .collect();
    for (name, angle) in [
        ("thin_walls_0", Some(0.0)),
        ("thin_walls_30", Some(30.0)),
        ("thin_walls_45", Some(45.0)),
        ("thin_walls_open", None),
    ] {
        jobs.push(job(name, move |name| thin_walls(name, angle)));
    }
    let mut spheres: Vec<(String, SphereLights)> = (0..8)
        .map(|k| (format!("sphere_orbit_{k}"), SphereLights::Orbit(k)))
        .collect();
    spheres.push(("sphere_opposite".into(), SphereLights::Opposite));
    spheres.push(("sphere_strip".into(), SphereLights::Strip));
    for (name, lights) in spheres {
        jobs.push(job(&name, move |name| sphere(name, lights)));
    }
    jobs.push(job("heights", heights_reference));
    jobs.push(job("layers", layers_reference));
    jobs
}

/// The tracer against the continuous formula: an emitting disc of radius 128 (radiance 1,
/// drawn by the engine's occluder rule) lights a point d away by 2·asin(R/d), within 1%. At
/// R = 64 the square texels' outline alone is about 1% wide of the circle (`DECISIONS.md`,
/// "3b-GI M1, the disc check at R = 128").
pub fn disc_check() -> Result<String, String> {
    const R: f64 = 128.0;
    let mut scene = GiScene::new((1536, 1536));
    let disc = scenes::Shape::Disc {
        center: (768.0, 768.0),
        radius: R,
    };
    scenes::draw(&mut scene, &disc, &scenes::Paint::light([1.0; 3]));
    let mut worst: f64 = 0.0;
    for d in [2.0 * R, 3.0 * R, 4.0 * R] {
        for (dx, dy) in [(1.0, 0.0), (0.6, 0.8)] {
            let p = (768.0 + dx * d, 768.0 + dy * d);
            let got = fluence_at(&scene, None, p, MAX_RAYS)[0];
            let want = 2.0 * engine_core::math::asin(R / d);
            let error = (got / want - 1.0).abs();
            if error > 0.01 {
                return Err(format!(
                    "the disc check: at d {d} ({dx}, {dy}), {got} against 2·asin(R/d) = {want}"
                ));
            }
            worst = worst.max(error);
        }
    }
    Ok(format!(
        "disc check: within {:.3}% of 2·asin(R/d)",
        worst * 100.0
    ))
}

/// Makes the references (`only`: just the one named) under `root`'s [`DIR`], in parallel.
pub fn run(root: &Path, only: Option<&str>) -> Result<Vec<String>, String> {
    let mut report = vec![disc_check()?];
    eprintln!("{}", report[0]);
    let jobs: Vec<Job> = jobs()
        .into_iter()
        .filter(|j| only.is_none_or(|o| j.name == o))
        .collect();
    if jobs.is_empty() {
        return Err(format!("no reference named {}", only.unwrap_or("")));
    }
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(jobs.len());
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let start = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(k) else { break };
                    let made = (job.make)().and_then(|r| write(&dir, &r).map(|()| r.manifest));
                    let line = match &made {
                        Ok(m) => format!(
                            "{}: {} rays, {} bounces ({:.0} s in)",
                            m.name,
                            m.rays,
                            m.bounces,
                            start.elapsed().as_secs_f64()
                        ),
                        Err(e) => format!("{}: FAILED: {e}", job.name),
                    };
                    eprintln!("{line}");
                    results.lock().unwrap().push((k, made.is_ok(), line));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let failed: Vec<String> = results
        .iter()
        .filter(|r| !r.1)
        .map(|r| r.2.clone())
        .collect();
    if !failed.is_empty() {
        return Err(failed.join("\n"));
    }
    report.extend(results.into_iter().map(|r| r.2));
    Ok(report)
}

/// Writes a reference's data files and its manifest (`<name>.txt`).
fn write(dir: &Path, reference: &Reference) -> Result<(), String> {
    let put = |file: &str, bytes: &[u8]| {
        let path = dir.join(file);
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    };
    for (file, values) in &reference.files {
        put(file, &encode(values))?;
    }
    put(
        &format!("{}.txt", reference.manifest.name),
        reference.manifest.to_text().as_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_settle_within_half_a_percent() {
        assert!(settled(&[1.0, 2.0], &[1.004, 1.991], 0.0));
        assert!(!settled(&[1.0, 2.0], &[1.006, 2.0], 0.0));
        assert!(settled(&[0.0], &[0.0], 0.0), "dark stays dark");
        assert!(
            !settled(&[0.0], &[1e-3], 0.0),
            "light appearing hasn't settled"
        );
        assert!(settled(&[1e-10], &[3e-10], 1e-9), "under the floor in both");
        assert!(!settled(&[1.0], &[1.0, 1.0], 0.0), "different lengths");
    }

    #[test]
    fn rays_double_until_the_values_settle() {
        // A value approaching 1 as 1 + 8 / rays: from 1,024 rays, 1 + 1/128 to 1 + 1/256 is a
        // 0.39% change, so it settles at the first doubling; a slower one needs more.
        let mut seen = Vec::new();
        let (last, rays) = settle(
            |rays| {
                seen.push(rays);
                Ok((rays * 10, vec![1.0 + 8.0 / rays as f64]))
            },
            0.0,
        )
        .unwrap();
        assert_eq!((seen.clone(), last, rays), (vec![1024, 2048], 20480, 2048));
        let (_, rays) = settle(|rays| Ok(((), vec![1.0 + 64.0 / rays as f64])), 0.0).unwrap();
        assert_eq!(rays, 16384);
        let never = settle(|rays| Ok(((), vec![rays as f64])), 0.0);
        assert!(never.unwrap_err().contains("settle"));
        let failing = settle(|_| Err::<((), Vec<f64>), _>("no convergence".into()), 0.0);
        assert_eq!(failing.unwrap_err(), "no convergence");
    }

    #[test]
    fn spot_texels_are_eight_lit_free_texels_drawn_by_seed() {
        // A 16×16 grid: an opaque column at x = 0, light falling off to the right as 0.2^x.
        let mut scene = GiScene::new((16, 16));
        for y in 0..16 {
            let i = scene.index(0, y);
            scene.opacity[i] = [1.0; 3];
        }
        let fluence: Vec<[f64; 3]> = (0..256)
            .map(|i| [engine_core::math::pow(0.2, (i % 16) as f64); 3])
            .collect();
        let spots = spot_texels(&scene, &fluence, 7);
        assert_eq!(spots.len(), 8);
        let mut unique = spots.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 8);
        // Free, and at least 1% of the brightest free texel (x = 1, 0.2): 0.2^4 is 0.8%, so x ≤ 3.
        assert!(
            spots.iter().all(|&(x, _)| (1..=3).contains(&x)),
            "{spots:?}"
        );
        assert_eq!(spot_texels(&scene, &fluence, 7), spots, "deterministic");
        assert_ne!(spot_texels(&scene, &fluence, 8), spots, "seeded");
        // Fewer candidates than 8: all of them.
        let dark: Vec<[f64; 3]> = (0..256)
            .map(|i| {
                if i == 17 || i == 33 {
                    [1.0; 3]
                } else {
                    [0.0; 3]
                }
            })
            .collect();
        let mut few = spot_texels(&scene, &dark, 7);
        few.sort();
        assert_eq!(few, vec![(1, 1), (1, 2)]);
    }

    #[test]
    fn the_jobs_cover_the_decided_references() {
        let names: Vec<String> = jobs().into_iter().map(|j| j.name).collect();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
        // 20 full fields, thin walls at 3 angles and open, 10 sphere scenes, heights, layers.
        assert_eq!(names.len(), 36);
        for name in [
            "closed_box_0.9",
            "closed_box_0.99",
            "ringing_probe",
            "small_lights_1000",
            "bleed_box_red",
            "bleed_box_grey",
            "glass_fractional",
            "threshold_0.49",
            "thin_walls_30",
            "thin_walls_open",
            "sphere_orbit_7",
            "sphere_strip",
            "heights",
            "layers",
        ] {
            assert!(names.iter().any(|n| n == name), "{name}");
        }
        assert!(
            !names.iter().any(|n| n.contains("entry")),
            "no entry references"
        );
    }

    #[test]
    fn three_d_rays_split_into_azimuths_and_elevations() {
        assert_eq!(sphere_split(1024), (32, 32));
        assert_eq!(sphere_split(2048), (64, 32));
        assert_eq!(sphere_split(4096), (64, 64));
    }
}
