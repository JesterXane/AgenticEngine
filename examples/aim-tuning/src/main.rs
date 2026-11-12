//! Runs the tuning scene in a native window: `cargo run -p aim-tuning --release`.

fn main() {
    if let Err(error) = engine_host::run(aim_tuning::Tuning::new()) {
        eprintln!("aim-tuning: {error}");
        std::process::exit(1);
    }
}
