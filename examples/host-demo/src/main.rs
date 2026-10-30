//! Runs the demo in a native window: `cargo run -p host-demo`.

fn main() {
    if let Err(error) = engine_host::run(host_demo::Demo::new()) {
        eprintln!("host-demo: {error}");
        std::process::exit(1);
    }
}
