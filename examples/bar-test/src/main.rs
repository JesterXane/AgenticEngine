//! The bar test's vignette in a window (`docs/design/bar-test.md`, step 6): `cargo run -p
//! bar-test --bin bar-test-window --release`. Arrows or A/D move, Space, Up or W jumps.

fn main() {
    if let Err(error) = engine_host::run(bar_test::vignette::VignetteGame::default()) {
        eprintln!("bar-test: {error}");
        std::process::exit(1);
    }
}
