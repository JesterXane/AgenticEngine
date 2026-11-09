//! The glassworks in a window: `cargo run -p glassworks --bin glassworks-window --release`. Space
//! pauses the camera path, the arrow keys step between held views, G turns GI off and on.

fn main() {
    if let Err(error) = engine_host::run(glassworks::host::Glassworks::new()) {
        eprintln!("glassworks: {error}");
        std::process::exit(1);
    }
}
