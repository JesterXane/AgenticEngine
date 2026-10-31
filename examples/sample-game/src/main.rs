//! Runs the sample game in a native window: `cargo run -p sample-game`. Nothing is drawn yet;
//! sounds and scene changes are printed.

fn main() {
    if let Err(error) = engine_host::run(sample_game::host::SampleGame::new()) {
        eprintln!("sample-game: {error}");
        std::process::exit(1);
    }
}
