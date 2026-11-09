//! Prints the hash the worklet should show, rendered natively through the same exports.
//! Usage: `cargo run --release --bin reference -- <sample rate>` (default 48000).

fn main() {
    let rate = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(48_000u32);
    assert_eq!(p10_audio_worklet::p10_init(rate), 1, "the graph builds");
    while p10_audio_worklet::p10_hash_done() == 0 {
        p10_audio_worklet::p10_render();
    }
    let hash =
        ((p10_audio_worklet::p10_hash_hi() as u64) << 32) | p10_audio_worklet::p10_hash_lo() as u64;
    println!(
        "rate {rate} Hz: first {} frames hash {hash:016x}",
        p10_audio_worklet::HASH_FRAMES
    );
}
