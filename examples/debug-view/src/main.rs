//! Track A's demo, natively ([`debug_view`] has the scenes): every shot on this machine's GPU and
//! on WARP, with the `debug-view` feature.
//!
//! `cargo run -p debug-view --features debug-view --bin debug-view-shots --release -- <out dir>`
//! writes `<shot>-<device>.png` for each shot (`gpu` or `warp`) and prints the lint's findings and
//! the strips' steps. The browser's renders come from `tests/web_shots.rs`.

// Built for wasm too so the check can lint every target; its native helpers go unused there.
#![cfg_attr(
    any(target_arch = "wasm32", not(feature = "debug-view")),
    allow(unused)
)]

#[cfg(all(feature = "debug-view", not(target_arch = "wasm32")))]
fn wait<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

/// This machine's GPU (high performance), as the host would pick it.
#[cfg(all(feature = "debug-view", not(target_arch = "wasm32")))]
fn this_gpu() -> Result<engine_render::gpu::Gpu, String> {
    use engine_render::wgpu;
    let mut last = String::from("no backends to try");
    for backends in engine_host::hdr_output::native_backends(cfg!(windows)) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = wait(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }));
        match adapter {
            Ok(adapter) => return wait(engine_render::gpu::Gpu::new(adapter)),
            Err(e) => last = format!("no GPU adapter on {backends:?}: {e}"),
        }
    }
    Err(last)
}

#[cfg(all(feature = "debug-view", not(target_arch = "wasm32")))]
fn run() -> Result<(), String> {
    use engine_testkit::pixels::Rasterizer;
    let out = std::env::args()
        .nth(1)
        .ok_or("usage: debug-view-shots <out dir>")?;
    let out = std::path::Path::new(&out);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let devices = [
        ("gpu", this_gpu()?),
        ("warp", engine_testkit::pixels::gpu(Rasterizer::Warp)?),
    ];
    for (device, gpu) in &devices {
        println!("{device}: {:?}", gpu.adapter.get_info());
        let save = |name: String, rgba: Vec<u8>| -> Result<(), String> {
            let path = out.join(format!("{name}-{device}.png"));
            let png = debug_view::png(debug_view::size_of(&name), rgba)?;
            std::fs::write(&path, png).map_err(|e| e.to_string())?;
            println!("wrote {}", path.display());
            Ok(())
        };
        wait(debug_view::shots(gpu, save, |n| println!("{device}: {n}")))?;
    }
    Ok(())
}

#[cfg(not(all(feature = "debug-view", not(target_arch = "wasm32"))))]
fn run() -> Result<(), String> {
    Err(
        "a native tool with the debug-view feature on; the browser's renders come from \
         tests/web_shots.rs"
            .into(),
    )
}

/// The stack the shots run on. Windows gives the main thread 1 MB, which a debug build runs
/// through on WARP (its software driver works on the calling thread).
const STACK_BYTES: usize = 16 << 20;

fn main() -> std::process::ExitCode {
    let ran = std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(run)
        .map_err(|e| e.to_string())
        .and_then(|shots| {
            shots
                .join()
                .unwrap_or_else(|_| Err("the shots panicked".into()))
        });
    match ran {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("FAILED: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
