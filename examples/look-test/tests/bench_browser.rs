//! The web build's bench mode in headless Chrome (`DECISIONS.md`, "3b-P step 5" rows): the
//! page reads its query, runs a short bench and shows the report: CPU times only on SwiftShader's
//! WebGL2, CPU and per-pass GPU times on WebGPU.

#![cfg(target_arch = "wasm32")]

use look_test::bench::{Floor, MEASURED, Report, WARMUP};
use look_test::bench_web::{Query, RUNS, page};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn the_query_asks_for_a_floor_a_device_and_frames() {
    assert_eq!(Query::parse(""), Ok(None));
    assert_eq!(Query::parse("?gpu=webgl2"), Ok(None));
    assert_eq!(
        Query::parse("?bench"),
        Ok(Some(Query {
            floor: Floor::Phone,
            device: None,
            frames: (WARMUP, MEASURED),
            runs: RUNS,
        }))
    );
    let full = Query::parse("?bench=deck&device=steam-deck-oled&frames=2,20&runs=1").unwrap();
    assert_eq!(
        full,
        Some(Query {
            floor: Floor::Deck,
            device: Some("steam-deck-oled".into()),
            frames: (2, 20),
            runs: 1,
        })
    );
    assert!(Query::parse("?bench=moon").is_err());
    assert!(Query::parse("?bench&frames=3").is_err());
    assert!(Query::parse("?bench&runs=0").is_err());
}

#[wasm_bindgen_test]
async fn the_page_runs_a_short_bench_and_shows_its_report() {
    let query = Query {
        floor: Floor::Deck,
        device: Some("test".into()),
        frames: (1, 3),
        runs: 2,
    };
    page(query).await;
    let document = web_sys::window().unwrap().document().unwrap();
    let text = document
        .get_element_by_id("bench")
        .expect("the report's element")
        .text_content()
        .unwrap_or_default();
    let report = Report::parse(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
    assert_eq!(report.device, "test");
    assert_eq!(report.size, (1280, 800));
    let names: Vec<&str> = report.scenes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["diorama", "grid"]);
    let webgpu = engine_testkit::pixels::browser_webgpu();
    for scene in &report.scenes {
        assert!(scene.cpu.is_some(), "{text}");
        assert_eq!(
            scene.gpu.is_some(),
            webgpu,
            "GPU times only on WebGPU: {text}"
        );
    }
    let tier = report
        .info
        .iter()
        .find(|(k, _)| k == "tier")
        .map(|(_, v)| v.as_str());
    assert_eq!(tier, Some(if webgpu { "webgpu" } else { "webgl2" }));
    assert!(
        report.info.contains(&("runs".to_string(), "2".to_string())),
        "{text}"
    );
}

#[wasm_bindgen_test]
async fn each_frame_waits_only_until_the_gpu_is_done() {
    use look_test::bench::run;
    use look_test::bench_web::{open_gpu, pause};
    // A bug: on WebGL2 the work-done callback only fires when the device is polled, and the
    // wait didn't poll, so every frame sat through its whole limit (1000 pauses).
    let gpu = open_gpu().await.unwrap();
    let pauses = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let counted = pauses.clone();
    let counting = move || {
        counted.set(counted.get() + 1);
        pause()
    };
    let measured = run(&gpu, (64, 36), (1, 2), counting).await.unwrap();
    assert_eq!(measured.scenes.len(), 2);
    // 17 frames wait on the GPU (the startup frame, 2 scenes of 1 warm-up, 1 settling and 2
    // measured, and the switch's 10; no timestamps on WebGL2 to flush for), plus 4 settles of 10
    // pauses. Hanging, each wait takes its 1000; SwiftShader takes about 90 a frame.
    assert!(
        pauses.get() < 3000,
        "{} pauses for 2 scenes of 4 frames",
        pauses.get()
    );
}
