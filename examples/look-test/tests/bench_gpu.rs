//! A short benchmark run on WARP (`DECISIONS.md`, "3b-P step 5" rows): both scenes come back
//! with CPU, GPU and per-pass measures, and a report naming the device.

#![cfg(not(target_arch = "wasm32"))]

use engine_testkit::pixels::{Rasterizer, block_on, gpu};
use look_test::bench::{Floor, Report, native_device, run};

#[test]
fn a_short_run_measures_both_scenes_on_the_cpu_and_per_pass_on_the_gpu() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let measured = block_on(run(&gpu, (480, 270), (2, 5), || async {})).unwrap();
    // Trait 2: startup to the first finished frame, and the switch's longest frame.
    let hitches = measured.hitches;
    assert!(
        hitches.startup_ms > 0.0 && hitches.prewarm_ms > 0.0 && hitches.switch_ms > 0.0,
        "{hitches:?}"
    );
    let scenes = measured.scenes;
    let names: Vec<&str> = scenes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["diorama", "grid"]);
    for scene in &scenes {
        let cpu = scene.cpu.expect("CPU times");
        assert!(cpu.median > 0.0 && cpu.p99 >= cpu.median, "{scene:?}");
        let gpu_ms = scene.gpu.expect("WARP has timestamp queries");
        assert!(gpu_ms.median > 0.0, "{scene:?}");
        assert!(!scene.passes.is_empty(), "{scene:?}");
    }
    let labels: Vec<&str> = scenes[0].passes.iter().map(|(l, _)| l.as_str()).collect();
    for pass in ["layer group", "scene", "bloom", "frame"] {
        assert!(labels.contains(&pass), "the diorama's passes: {labels:?}");
    }
    let (key, info) = native_device(&gpu);
    assert_eq!(key, "microsoft-basic-render-driver-dx12");
    assert!(
        info.iter()
            .any(|(k, v)| k == "driver" && v.contains("1.0.20")),
        "{info:?}"
    );
    let report = Report {
        device: key,
        info,
        floor: Floor::Desktop,
        size: (480, 270),
        frames: (2, 5),
        hitches: Some(hitches),
        scenes,
    };
    // Reports keep 4 decimals: the text reads back to the same text.
    let text = report.to_text();
    assert_eq!(Report::parse(&text).unwrap().to_text(), text);
}

#[test]
fn the_native_bench_opens_the_backend_games_open() {
    use engine_render::wgpu::Backend;
    // DX12 first on Windows, as the host does (`DECISIONS.md`, "3b-P gate follow-ups").
    let gpu = look_test::bench::native_gpu().unwrap();
    let backend = gpu.adapter.get_info().backend;
    if cfg!(windows) {
        assert_eq!(backend, Backend::Dx12);
    } else {
        assert_ne!(backend, Backend::Noop);
    }
}
