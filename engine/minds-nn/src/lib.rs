//! Living Minds' neural networks, their training and dialogue, on Burn (track G).
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds joins track G"): Burn is pinned exactly and named
//! only by this crate, so a game that uses Living Minds without networks never compiles it.
//!
//! Details: `docs/spec/minds.md`.

use burn::tensor::Device;

pub mod nets;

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
