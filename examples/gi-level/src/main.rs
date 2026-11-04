//! The 3b-GI sample level in a window: `cargo run -p gi-level --bin gi-level-window --release`.
//! The arrow keys pan; G turns GI off and on.

fn main() {
    if let Err(error) = engine_host::run(gi_level::host::GiLevel::new()) {
        eprintln!("gi-level: {error}");
        std::process::exit(1);
    }
}
