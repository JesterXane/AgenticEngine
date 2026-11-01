//! Runs the 3b look test in a native window: `cargo run -p look-test`. Space switches between
//! the diorama and the feature grid; the arrow keys push the camera.

fn main() {
    if let Err(error) = engine_host::run(look_test::host::LookTest::new()) {
        eprintln!("look-test: {error}");
        std::process::exit(1);
    }
}
