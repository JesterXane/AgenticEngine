//! The benchmark's arithmetic, reports and regression check (`DECISIONS.md`, "3b-P step 5" rows).

use look_test::bench::{Floor, Hitches, Report, SceneResult, Stat, compare, device_key, stat};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn the_median_is_the_middle_and_the_99th_percentile_the_nearest_rank() {
    assert_eq!(stat(&[]), None);
    assert_eq!(stat(&[3.0, 1.0, 2.0]).unwrap().median, 2.0);
    assert_eq!(stat(&[4.0, 1.0, 3.0, 2.0]).unwrap().median, 2.5);
    let hundred: Vec<f64> = (1..=100).map(f64::from).collect();
    assert_eq!(
        stat(&hundred).unwrap().p99,
        99.0,
        "rank ceil(0.99 × 100) = 99"
    );
    let six_hundred: Vec<f64> = (1..=600).rev().map(f64::from).collect();
    assert_eq!(
        stat(&six_hundred).unwrap().p99,
        594.0,
        "rank 594 of 600, in any order"
    );
    assert_eq!(
        stat(&[5.0]).unwrap(),
        Stat {
            median: 5.0,
            p99: 5.0
        }
    );
}

#[test]
fn each_floor_has_its_decided_resolution() {
    assert_eq!(Floor::parse("desktop"), Ok(Floor::Desktop));
    assert_eq!(Floor::Desktop.size(), (2560, 1440));
    assert_eq!(Floor::parse("deck").unwrap().size(), (1280, 800));
    assert_eq!(Floor::parse("phone").unwrap().size(), (1920, 1080));
    assert!(
        Floor::parse("console")
            .unwrap_err()
            .contains("desktop, deck or phone")
    );
    assert_eq!(Floor::Deck.name(), "deck");
}

#[test]
fn device_keys_are_lowercase_words_joined_by_hyphens() {
    assert_eq!(
        device_key(&["Intel(R) Arc(TM) Graphics", "Dx12"]),
        "intel-r-arc-tm-graphics-dx12"
    );
    assert_eq!(device_key(&["apple", "", "  iPhone "]), "apple-iphone");
}

fn report() -> Report {
    let s = |median, p99| Stat { median, p99 };
    Report {
        device: "intel-xe-lpg-webgpu".into(),
        info: vec![
            ("adapter".into(), "Intel(R) Arc(TM) Graphics".into()),
            ("browser".into(), "Mozilla/5.0 (Windows NT 10.0)".into()),
        ],
        floor: Floor::Phone,
        size: (1920, 1080),
        frames: (60, 600),
        hitches: Some(Hitches {
            startup_ms: 812.5,
            prewarm_ms: 120.5,
            switch_ms: 41.25,
        }),
        scenes: vec![
            SceneResult {
                name: "diorama".into(),
                cpu: Some(s(1.25, 2.5)),
                gpu: Some(s(4.0, 5.0)),
                passes: vec![
                    ("layer group".into(), s(1.0, 1.5)),
                    ("bloom".into(), s(0.5, 0.75)),
                ],
            },
            SceneResult {
                name: "grid".into(),
                cpu: Some(s(9.0, 12.0)),
                gpu: None,
                passes: vec![],
            },
        ],
    }
}

#[test]
fn a_report_round_trips_through_its_text() {
    let text = report().to_text();
    assert!(
        text.starts_with("bench 1\ndevice intel-xe-lpg-webgpu\n"),
        "{text}"
    );
    assert!(
        text.contains("\ninfo adapter Intel(R) Arc(TM) Graphics\n"),
        "{text}"
    );
    assert!(
        text.contains("\nfloor phone 1920 1080\nframes 60 600\n"),
        "{text}"
    );
    assert!(
        text.contains("\nscene diorama\ncpu 1.2500 2.5000\ngpu 4.0000 5.0000\n"),
        "{text}"
    );
    assert!(
        text.contains("\npass layer group 1.0000 1.5000\n"),
        "{text}"
    );
    assert_eq!(Report::parse(&text), Ok(report()));
}

#[test]
fn a_bad_report_says_which_line() {
    let cases = [
        ("device x\n", "line 1: a report starts with `bench 1`"),
        ("bench 1\nfloor moon 1 1\n", "line 2: "),
        ("bench 1\ncpu 1 2\n", "line 2: `cpu` comes before any scene"),
        ("bench 1\nscene a\npass b one 2\n", "line 3: "),
    ];
    for (text, wanted) in cases {
        let error = Report::parse(text).unwrap_err();
        assert!(error.starts_with(wanted), "{text:?}: {error}");
    }
}

#[test]
fn a_measure_is_slower_past_its_margin_and_by_a_tenth_of_a_millisecond() {
    // Frame totals fail on their median and 99th percentile, passes on their median only
    // (`DECISIONS.md`, "3b-P step 5, what can fail a check").
    let baseline = report();
    assert_eq!(compare(&baseline, &baseline), []);
    let mut now = report();
    // Median +10% is the limit; +12% over 4 ms is 0.48 ms: slower.
    now.scenes[0].gpu = Some(Stat {
        median: 4.48,
        p99: 5.0,
    });
    // A pass's 99th percentile +30%, 0.225 ms: reported, not checked.
    now.scenes[0].passes[1].1 = Stat {
        median: 0.5,
        p99: 0.975,
    };
    // A frame total's 99th percentile +30%, 3.6 ms: slower.
    now.scenes[1].cpu = Some(Stat {
        median: 9.0,
        p99: 15.6,
    });
    // A pass's median +20%, 0.2 ms: slower.
    let mut pass = report();
    pass.scenes[0].passes[0].1.median = 1.2;
    // +100%, but only 0.05 ms: noise, not slower.
    now.scenes[0].cpu = Some(Stat {
        median: 1.25,
        p99: 2.5,
    });
    now.scenes[0].passes[0].1 = Stat {
        median: 1.05,
        p99: 1.5,
    };
    let slower = compare(&now, &baseline);
    let named: Vec<(&str, &str, &str)> = slower
        .iter()
        .map(|s| (s.scene.as_str(), s.measure.as_str(), s.which))
        .collect();
    assert_eq!(
        named,
        [("diorama", "gpu", "median"), ("grid", "cpu", "p99")]
    );
    assert_eq!((slower[0].baseline, slower[0].now), (4.0, 4.48));
    let pass_slower = compare(&pass, &baseline);
    assert_eq!(pass_slower.len(), 1);
    assert_eq!(
        (pass_slower[0].measure.as_str(), pass_slower[0].which),
        ("layer group", "median")
    );
    // A measure the baseline lacks isn't compared.
    let mut extra = report();
    extra.scenes[1].gpu = Some(Stat {
        median: 100.0,
        p99: 100.0,
    });
    assert_eq!(compare(&extra, &baseline), []);
}

#[test]
fn the_bench_takes_a_floor_a_device_frames_save_and_compare() {
    use look_test::bench::{BenchArgs, Floor, MEASURED, WARMUP};
    let defaults = BenchArgs::parse(&[]).unwrap();
    assert_eq!(
        defaults,
        BenchArgs {
            floor: Floor::Desktop,
            device: None,
            frames: (WARMUP, MEASURED),
            runs: None,
            save: false,
            compare: None,
            gi_lights: false,
            preset: None,
        }
    );
    let args = [
        "--floor",
        "deck",
        "--device",
        "steam-deck-oled",
        "--frames",
        "10",
        "100",
        "--save",
    ];
    let parsed = BenchArgs::parse(&args).unwrap();
    assert_eq!(parsed.floor, Floor::Deck);
    assert_eq!(parsed.device.as_deref(), Some("steam-deck-oled"));
    assert_eq!(parsed.frames, (10, 100));
    assert!(parsed.save);
    let compare = BenchArgs::parse(&["--compare", "iphone.txt"]).unwrap();
    assert_eq!(compare.compare.as_deref(), Some("iphone.txt"));
    assert!(
        BenchArgs::parse(&["--floor"])
            .unwrap_err()
            .contains("--floor")
    );
    assert!(BenchArgs::parse(&["--frames", "1"]).is_err());
    assert!(
        BenchArgs::parse(&["--fast"])
            .unwrap_err()
            .contains("--fast")
    );
}

#[test]
fn results_and_baselines_are_kept_by_device_and_floor() {
    use look_test::bench::{baseline_path, result_path};
    let root = std::path::Path::new("/repo");
    let r = report();
    assert_eq!(
        baseline_path(root, &r),
        root.join("bench/baselines/intel-xe-lpg-webgpu-phone.txt")
    );
    assert_eq!(
        result_path(root, &r),
        root.join("bench/results/intel-xe-lpg-webgpu-phone.txt")
    );
}

#[test]
fn the_summary_lists_each_measure_against_its_baseline() {
    use look_test::bench::summary;
    let baseline = report();
    let mut now = report();
    now.scenes[0].gpu = Some(Stat {
        median: 4.48,
        p99: 5.0,
    });
    let text = summary(&now, Some(&baseline));
    assert!(text.contains("diorama gpu: median 4.480 ms (baseline 4.000, +12.0%), p99 5.000 ms (baseline 5.000, +0.0%)"), "{text}");
    assert!(text.contains("SLOWER: diorama gpu median"), "{text}");
    assert!(
        text.contains("diorama bloom: median 0.500 ms (baseline 0.500, +0.0%), p99 0.750 ms (baseline 0.750, +0.0%, not checked)"),
        "{text}"
    );
    let alone = summary(&now, None);
    assert!(
        alone.contains("no baseline for intel-xe-lpg-webgpu-phone"),
        "{alone}"
    );
    assert!(
        alone.contains("diorama cpu: median 1.250 ms, p99 2.500 ms"),
        "{alone}"
    );
}

#[test]
fn several_runs_merge_into_the_median_of_each_measure() {
    use look_test::bench::merge;
    let mut runs = vec![report(), report(), report()];
    runs[0].scenes[0].gpu = Some(Stat {
        median: 3.0,
        p99: 9.0,
    });
    runs[1].scenes[0].gpu = Some(Stat {
        median: 5.0,
        p99: 4.0,
    });
    // A pass only one run has still counts, from that run.
    runs[2].scenes[0].passes.push((
        "rays".into(),
        Stat {
            median: 0.2,
            p99: 0.3,
        },
    ));
    let merged = merge(&runs).unwrap();
    assert_eq!(
        merged.scenes[0].gpu,
        Some(Stat {
            median: 4.0,
            p99: 5.0
        }),
        "medians of 3, 5, 4 and 9, 4, 5"
    );
    assert_eq!(merged.scenes[0].cpu, report().scenes[0].cpu);
    assert_eq!(
        merged.scenes[0].passes.last(),
        Some(&(
            "rays".to_string(),
            Stat {
                median: 0.2,
                p99: 0.3
            }
        ))
    );
    assert_eq!(merged.frames, (60, 600));
    assert!(merged.info.contains(&("runs".to_string(), "3".to_string())));
    assert_eq!(merge(&[]), None);
}

#[test]
fn saving_takes_five_runs_and_checking_three_unless_told() {
    use look_test::bench::BenchArgs;
    assert_eq!(BenchArgs::parse(&[]).unwrap().runs(), 3);
    assert_eq!(BenchArgs::parse(&["--save"]).unwrap().runs(), 5);
    assert_eq!(
        BenchArgs::parse(&["--save", "--runs", "2"]).unwrap().runs(),
        2
    );
    assert!(BenchArgs::parse(&["--runs", "0"]).is_err());
}

#[test]
fn startup_and_the_switch_round_trip_merge_and_show_in_the_summary() {
    use look_test::bench::{merge, summary};
    // Trait 2 (`DECISIONS.md`, "3b-P gate, trait 2: hitches"): reported, not checked yet.
    let text = report().to_text();
    assert!(
        text.contains("\nstartup 812.5000\nprewarm 120.5000\nswitch 41.2500\n"),
        "{text}"
    );
    assert_eq!(Report::parse(&text), Ok(report()));
    // Reports from before trait 2 have none.
    let old: String = text
        .lines()
        .filter(|l| {
            !["startup ", "prewarm ", "switch "]
                .iter()
                .any(|k| l.starts_with(k))
        })
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(Report::parse(&old).unwrap().hitches, None);
    // Runs merge to the median of each.
    let mut runs = vec![report(), report(), report()];
    runs[0].hitches = Some(Hitches {
        startup_ms: 900.0,
        prewarm_ms: 300.0,
        switch_ms: 10.0,
    });
    runs[1].hitches = Some(Hitches {
        startup_ms: 700.0,
        prewarm_ms: 50.0,
        switch_ms: 90.0,
    });
    assert_eq!(
        merge(&runs).unwrap().hitches,
        Some(Hitches {
            startup_ms: 812.5,
            prewarm_ms: 120.5,
            switch_ms: 41.25,
        })
    );
    let shown = summary(&report(), None);
    assert!(shown.contains("startup: 812.500 ms"), "{shown}");
    assert!(
        shown.contains("prewarm: 120.500 ms (the night diorama, ahead of the switch)"),
        "{shown}"
    );
    assert!(
        shown.contains("switch: 41.250 ms (longest of 10 frames after the switch)"),
        "{shown}"
    );
}

#[test]
fn the_bench_takes_gi_lights() {
    use look_test::bench::BenchArgs;
    assert!(!BenchArgs::parse(&[]).unwrap().gi_lights);
    assert!(BenchArgs::parse(&["--gi-lights"]).unwrap().gi_lights);
}

fn scene_with(name: &str, passes: &[(&str, f64)]) -> SceneResult {
    SceneResult {
        name: name.into(),
        cpu: None,
        gpu: None,
        passes: passes
            .iter()
            .map(|(label, ms)| {
                let stat = Stat {
                    median: *ms,
                    p99: *ms,
                };
                (label.to_string(), stat)
            })
            .collect(),
    }
}

#[test]
fn gi_lights_stay_within_m3s_gate() {
    // `DECISIONS.md`, "3b-GI M3, part (e)": the cascades at 1,000 emitters at most 3× those of 1,
    // and drawing the emitters at most 0.5 ms at 1,000.
    use look_test::bench::gi_lights_misses;
    let one = scene_with("gi-points-1", &[("gi cascade", 10.0), ("gi inject", 0.1)]);
    let within = scene_with(
        "gi-points-1000",
        &[("gi cascade", 29.0), ("gi inject", 0.3), ("gi marks", 0.15)],
    );
    assert!(gi_lights_misses(&[one.clone(), within]).is_empty());
    let slow = scene_with(
        "gi-points-1000",
        &[("gi cascade", 31.0), ("gi inject", 0.4), ("gi marks", 0.2)],
    );
    let misses = gi_lights_misses(&[one.clone(), slow]);
    assert_eq!(misses.len(), 2, "{misses:?}");
    assert!(misses[0].contains("gi cascade"), "{misses:?}");
    assert!(misses[1].contains("emitters"), "{misses:?}");
    // Moving lights are held against the points' 1.
    let moving = scene_with("gi-moving-1000", &[("gi cascade", 31.0)]);
    let misses = gi_lights_misses(&[one, moving]);
    assert_eq!(misses.len(), 1, "{misses:?}");
    assert!(misses[0].contains("gi-moving-1000"), "{misses:?}");
}

#[test]
fn gi_light_rooms_are_seeded_and_counted() {
    use engine_render::light::Light;
    use engine_render::scene::Visual;
    use look_test::bench::{GiLightKind, gi_light_scene};
    let lights = |kind, n, time| {
        let scene = gi_light_scene(kind, n, (1280.0, 720.0), time);
        let frame = scene.frame(1.0, (1280.0, 720.0));
        frame
            .world
            .items
            .iter()
            .filter_map(|item| match item.visual {
                Visual::Light(Light::Point(_)) => Some(("point", item.transform.apply((0.0, 0.0)))),
                Visual::Light(_) => Some(("shape", item.transform.apply((0.0, 0.0)))),
                Visual::Sprite(s) if s.tint.a == 0.0 => {
                    Some(("glow", item.transform.apply((0.0, 0.0))))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(lights(GiLightKind::Point, 0, 0.0).len(), 0);
    let points = lights(GiLightKind::Point, 100, 0.0);
    assert_eq!(points.len(), 100);
    assert!(points.iter().all(|p| p.0 == "point"));
    assert_eq!(
        points,
        lights(GiLightKind::Point, 100, 1.0),
        "seeded and still"
    );
    assert!(
        lights(GiLightKind::Shape, 10, 0.0)
            .iter()
            .all(|p| p.0 == "shape")
    );
    assert!(
        lights(GiLightKind::Emissive, 10, 0.0)
            .iter()
            .all(|p| p.0 == "glow")
    );
    assert_ne!(
        lights(GiLightKind::Moving, 10, 0.0),
        lights(GiLightKind::Moving, 10, 1.0)
    );
    // Inside the view, so inside the domain.
    assert!(
        points
            .iter()
            .all(|(_, (x, y))| x.abs() < 640.0 && y.abs() < 360.0)
    );
}

#[test]
fn the_bench_takes_a_gi_preset_by_name() {
    use engine_render::gi::GiPreset;
    use look_test::bench::BenchArgs;
    assert_eq!(BenchArgs::parse(&[]).unwrap().preset, None);
    let parsed = BenchArgs::parse(&["--gi-lights", "--preset", "ultra"]).unwrap();
    assert_eq!(parsed.preset, Some(GiPreset::Ultra));
    assert!(BenchArgs::parse(&["--preset", "huge"]).is_err());
    assert!(BenchArgs::parse(&["--preset"]).is_err());
}
