//! Living Minds' neural networks, their training and dialogue, on Burn (track G).
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds joins track G"): Burn is pinned exactly and named
//! only by this crate, so a game that uses Living Minds without networks never compiles it.
//!
//! Details: `docs/spec/minds.md`.

pub use burn::tensor::Device;

pub mod corpus;
pub mod dialogue;
pub mod nets;
#[cfg(feature = "train")]
pub mod spike;
pub mod tokenizer;
#[cfg(feature = "train")]
pub mod train;

/// The device that runs a network on the CPU, on every target: Burn's pure-Rust Flex backend.
///
/// It names Flex because Burn's default device is the first backend compiled in, GPU ones first
/// (`burn_tensor::Device`'s docs, 0.22.1), so it would change with a build's cargo features.
pub fn cpu() -> Device {
    Device::flex()
}

/// A device that runs a network on the GPU, through Burn's wgpu backend. Only with the `gpu`
/// feature.
///
/// It is Burn's default wgpu device: the adapter wgpu picks as high-power. Which adapter Living
/// Minds should use, and sharing the renderer's device and queue, are decided with the benchmarks
/// (step 14).
#[cfg(feature = "gpu")]
pub fn gpu() -> Device {
    Device::wgpu(burn::tensor::DeviceKind::DefaultDevice)
}

/// The first NVIDIA GPU, through Burn's CUDA backend. Only with the `cuda` feature, and it needs
/// CUDA 12.x's `bin` on the `PATH` (burn-cuda 0.22.1's README). The dialogue spike trains on it
/// (`DECISIONS.md`, "Living Minds dialogue spike, step 16").
#[cfg(feature = "cuda")]
pub fn cuda() -> Device {
    Device::cuda(0)
}

/// A device's name for a report: the adapter's, as Burn gives it, or the CPU backend's.
pub fn device_name(device: &Device) -> String {
    if matches!(device.as_dispatch(), burn::backend::DispatchDevice::Flex(_)) {
        return "CPU (Flex)".to_owned();
    }
    // Burn reports who a device is only for its GPU backends, which need the `gpu` or the `cuda`
    // feature.
    #[cfg(any(feature = "gpu", feature = "cuda"))]
    if let Some(identity) = device.identity() {
        return identity.name;
    }
    "unknown device".to_owned()
}
