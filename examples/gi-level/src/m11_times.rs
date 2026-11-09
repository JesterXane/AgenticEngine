//! What 3b-GI M11's options cost on this machine's GPU (`DECISIONS.md`, "3b-GI M11, light across
//! layer groups"; design 4.7): `cargo run -p gi-level --bin gi-level-m11-times --release`. The
//! sample level's shaft view at Medium, 1920×1080, with GI on 1, 2 and 3 of its groups (the cavern;
//! the far group and the cavern; all three), each way light crosses: A, each group alone; D, each
//! group alone plus every group's emitters injected into the others at strength 1; and D with depth
//! (Z), the same across gaps. The far group is marked emissive-only, a backdrop. Rounds alternate
//! the options, so heat affects all alike; it prints the median GPU
//! milliseconds of GI's passes over the settled half of 60 frames, and GI's memory.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::gi::{Gi, GiDomain, GiPreset};
use engine_render::gpu::{Gpu, Target};
use engine_render::renderer::Renderer;
use engine_render::wgpu;
use gi_level::{STEP, VIEWPORT, far_layers, gi, groups, level, load};
use std::future::Future;

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn device() -> Result<Gpu, String> {
    let mut last = String::from("no backends to try");
    for backends in engine_host::hdr_output::native_backends(cfg!(windows)) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }));
        match adapter {
            Ok(adapter) => return block_on(Gpu::new(adapter)),
            Err(e) => last = format!("no GPU adapter on {backends:?}: {e}"),
        }
    }
    Err(last)
}

/// A native tool: the web build compiles it (the check lints every target for wasm) but it has
/// no browser GPU to run on.
#[cfg(target_arch = "wasm32")]
fn device() -> Result<Gpu, String> {
    Err("a native tool; run it natively".into())
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.total_cmp(b));
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

/// The level's GI over groups `first..=2` (the near group is 2, the cavern 1, the far group 0),
/// crossing as `option` says.
fn settings(first: usize, last: usize, option: char) -> Gi {
    let mut domain = GiDomain::group(first..=last);
    match option {
        'D' => {
            for from in first..=last {
                for to in first..=last {
                    if from != to {
                        domain = domain.inject(from, to, 1.0);
                    }
                }
            }
        }
        // D with depth: every pair, across a gap of 32 world units a step back or forward (the cost
        // doesn't depend on it).
        'Z' => {
            for from in first..=last {
                for to in first..=last {
                    if from != to {
                        let gap = 32.0 * from.abs_diff(to) as f32;
                        domain = domain.inject_at(from, to, 1.0, gap);
                    }
                }
            }
        }
        _ => {}
    }
    Gi {
        domains: vec![domain],
        ..gi(GiPreset::Medium)
    }
}

/// GI's median milliseconds and its memory in MiB.
fn times(gpu: &Gpu, target: &Target, gi: Gi) -> Result<(f64, f64), String> {
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    load(gpu, &mut renderer)?;
    renderer.set_groups(groups())?;
    renderer.set_gi(Some(gi))?;
    let mut all = Vec::new();
    let mut passes: Vec<(String, Vec<f64>)> = Vec::new();
    for i in 0..60 {
        let mut scene = level((-60.0, -10.0), 1.0, 4.0 + i as f64 * STEP);
        // The far group is a backdrop: it emits and blocks nothing (`DECISIONS.md`, "3b-GI M11",
        // B's occluders), under every option alike.
        scene
            .set_gi_layers(vec![engine_render::gi::GiLayers::emissive_only(
                far_layers(),
            )])
            .map_err(|e| e.to_string())?;
        // `nofog`: the level without its fog, to see what the mist's GI medium costs.
        if std::env::args().any(|a| a == "nofog") {
            scene.teleport_fog(Vec::new()).map_err(|e| e.to_string())?;
        }
        let frame = scene.frame(1.0, VIEWPORT);
        renderer.render(gpu, &frame, VIEWPORT, target, Color::BLACK);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let timings = renderer.take_gpu_timings();
        if i < 30 {
            continue;
        }
        for t in timings {
            for (label, ms) in t.passes.iter().filter(|(l, _)| l.starts_with("gi ")) {
                match passes.iter_mut().find(|(l, _)| l == label) {
                    Some((_, v)) => v.push(*ms),
                    None => passes.push((label.clone(), vec![*ms])),
                }
            }
            all.push(
                t.passes
                    .iter()
                    .filter(|(label, _)| label.starts_with("gi "))
                    .map(|(_, ms)| ms)
                    .sum(),
            );
        }
    }
    let mib = renderer.gi_target_memory() as f64 / (1024.0 * 1024.0);
    if std::env::args().nth(1).as_deref() == Some("passes") {
        let list: Vec<String> = passes
            .into_iter()
            .map(|(l, v)| format!("{l} {:.2} x{}", median(v.clone()), v.len() / 30))
            .collect();
        println!("    {}", list.join(", "));
    }
    Ok((median(all), mib))
}

fn run() -> Result<(), String> {
    let gpu = device()?;
    println!("rendering on {}", gpu.adapter.get_info().name);
    let target = Target::new(&gpu, (1920, 1080));
    // GI on the cavern; the far group and the cavern; all three.
    let spans = [("1 group", 1, 1), ("2 groups", 0, 1), ("3 groups", 0, 2)];
    let rounds = if std::env::args().any(|a| a == "nofog") {
        1
    } else {
        3
    };
    for round in 0..rounds {
        for (name, first, last) in spans {
            let options: &[char] = if first == last {
                &['A']
            } else {
                &['A', 'D', 'Z']
            };
            for &option in options {
                let (ms, mib) = times(&gpu, &target, settings(first, last, option))?;
                println!("round {round}, {name}, {option}: GI {ms:.2} ms, {mib:.1} MiB");
            }
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
