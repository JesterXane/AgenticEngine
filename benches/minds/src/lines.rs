//! How long the dialogue model takes to write a line, against R12's half a second. The weights
//! are random, which changes what a line says and not how long it takes to write.

use engine_minds_nn::Device;
use engine_minds_nn::dialogue::DialogueModel;
use engine_minds_nn::tokenizer::Token;

use crate::batches::WARM_RUNS;
use crate::clock::time;

/// Tokens in the prefix a line is written after: the state and the intent.
pub const PREFIX: usize = 24;
/// Tokens written: the spec's example line.
pub const WRITTEN: usize = 24;

/// R12's bar for a line: half a second, in nanoseconds.
pub const R12_LINE_NS: f64 = 5.0e8;

/// A prefix of made-up tokens, all of them bytes.
fn prefix() -> Vec<Token> {
    (0..PREFIX).map(|at| (at * 7 % 90 + 32) as Token).collect()
}

/// How long a line of [`WRITTEN`] tokens takes on `device`, in nanoseconds, once for each of
/// `rounds`. The end token is never drawn, so every round writes the same number of tokens.
pub fn time_lines(model: &DialogueModel, device: &Device, rounds: u32) -> Vec<f64> {
    let prefix = prefix();
    let write = || {
        let mut draws = (0_u32..).map(|n| (n as f32 * 0.618).fract());
        let line = model.write_full(
            &prefix,
            WRITTEN,
            1.0,
            || draws.next().unwrap_or(0.5),
            device,
        );
        std::hint::black_box(line);
    };
    for _ in 0..WARM_RUNS {
        write();
    }
    (0..rounds).map(|_| time(write)).collect()
}
