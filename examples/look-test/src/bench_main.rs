//! `look-test-bench` (`cargo xtask bench` runs it): times the look test's scenes on this
//! machine's GPU, writes the report to `bench/results/`, and checks it against the device's
//! baseline in `bench/baselines/` (`--save` makes it the baseline; `--compare <file>` checks a
//! saved report, such as a phone's, instead of running). A baseline merges 5 full runs and a
//! check 3 (`--runs <n>` to choose). Exits with an error when a measure is slower (`DECISIONS.md`,
//! "3b-P step 5" rows).

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match bench() {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::FAILURE,
        Err(error) => {
            eprintln!("look-test-bench: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// Runs or compares; false when a measure is slower than its baseline.
#[cfg(not(target_arch = "wasm32"))]
fn bench() -> Result<bool, String> {
    use look_test::bench::{
        BenchArgs, Report, baseline_path, compare, merge, native_device, result_path, run, summary,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let args = BenchArgs::parse(&args)?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let report = match &args.compare {
        Some(file) => {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
            Report::parse(&text).map_err(|e| format!("{file}: {e}"))?
        }
        None => {
            let gpu = open_gpu()?;
            let (key, info) = native_device(&gpu);
            let size = args.floor.size();
            let mut runs = Vec::new();
            for i in 0..args.runs() {
                println!("run {} of {}", i + 1, args.runs());
                let measured = block_on(run(&gpu, size, args.frames, || async {}))?;
                runs.push(Report {
                    device: args.device.clone().unwrap_or_else(|| key.clone()),
                    info: info.clone(),
                    floor: args.floor,
                    size,
                    frames: args.frames,
                    hitches: Some(measured.hitches),
                    scenes: measured.scenes,
                });
            }
            let report = merge(&runs).expect("at least one run");
            let path = result_path(&root, &report);
            write(&path, &report.to_text())?;
            println!("wrote {}", path.display());
            report
        }
    };
    let base_path = baseline_path(&root, &report);
    if args.save {
        write(&base_path, &report.to_text())?;
        println!("saved the baseline {}", base_path.display());
        return Ok(true);
    }
    let baseline = match std::fs::read_to_string(&base_path) {
        Ok(text) => {
            Some(Report::parse(&text).map_err(|e| format!("{}: {e}", base_path.display()))?)
        }
        Err(_) => None,
    };
    print!("{}", summary(&report, baseline.as_ref()));
    Ok(baseline.is_none_or(|b| compare(&report, &b).is_empty()))
}

#[cfg(not(target_arch = "wasm32"))]
fn write(path: &std::path::Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// This machine's high-performance adapter through wgpu's primary backends.
#[cfg(not(target_arch = "wasm32"))]
fn open_gpu() -> Result<engine_render::gpu::Gpu, String> {
    use engine_render::wgpu;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::PRIMARY,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| format!("no GPU adapter: {e}"))?;
    block_on(engine_render::gpu::Gpu::new(adapter))
}

/// Runs a future whose parts are ready at once natively (wgpu's requests, the bench's pauses).
#[cfg(not(target_arch = "wasm32"))]
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}
