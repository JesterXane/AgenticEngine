//! The pixel-camera scene in a window: `cargo run -p pixel-camera --bin pixel-camera-window
//! --release`. The window scales the 256 by 144 view by whole steps, with bars; space pauses the
//! camera.

fn main() {
    if let Err(error) = engine_host::run(pixel_camera::host::PixelCamera::new()) {
        eprintln!("pixel-camera: {error}");
        std::process::exit(1);
    }
}
