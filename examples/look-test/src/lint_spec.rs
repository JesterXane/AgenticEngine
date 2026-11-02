//! What the look test's scenes mean, for the scene lint (`engine_render::lint`, `DECISIONS.md`,
//! "3b-lint plan"): what stands on or is rooted in the ground, which overlaps are meant, and
//! findings accepted on purpose, each with its reason.

use crate::*;
use engine_render::lint::{Check, LintSpec, Select};

/// The camera's pan repeats every 2π / 0.8 seconds ([`camera_x`]).
pub const CAMERA_CYCLE: f64 = std::f64::consts::TAU / 0.8;

/// The moments the diorama is linted at: the golden one, then 8 across one camera cycle.
pub fn lint_times() -> Vec<f64> {
    std::iter::once(GOLDEN_TIME)
        .chain((0..8).map(|k| k as f64 * CAMERA_CYCLE / 8.0))
        .collect()
}

/// What both the diorama and the grid's tiles mean.
fn common() -> LintSpec {
    let ground = Select::texture(GROUND);
    let grass = Select::texture(GRASS);
    let arch = Select::texture(ROCK);
    LintSpec::new()
        .backdrop(Select::mesh(SKY))
        .backdrop(Select::texture(HILLS))
        // The ground is the floor everything stands in front of or in.
        .backdrop(ground)
        .surface(ground)
        .rooted_in(arch, ground)
        .rooted_in(Select::texture(ROCK_PLAIN), ground)
        .rooted_in(Select::texture(TORCH), ground)
        .rooted_in(grass, ground)
        .stands_on(Select::mesh(CART), ground)
        .stands_on(Select::mesh(CART_EXACT), ground)
        // Tufts grow into each other and in front of the arch's legs; the torch and the cart
        // stand in front of the grass, the cart in front of the arch's leg.
        .may_overlap(grass, grass)
        .may_overlap(grass, arch)
        .may_overlap(Select::texture(TORCH), grass)
        .may_overlap(Select::mesh(CART), grass)
        .may_overlap(Select::mesh(CART), arch)
        // Roots and the coal bed sit behind the ground's grassy lip, the bed behind the grass.
        .may_hide(ground, grass)
        .may_hide(ground, Select::texture(EMBER))
        .may_hide(grass, Select::texture(EMBER))
        .accept(
            Check::Repetition,
            ground,
            "the ground is one seamless texture tiled edge to edge",
        )
}

/// The diorama's spec.
pub fn diorama_spec() -> LintSpec {
    common().accept(
        Check::Crossing,
        Select::mesh(TITLE),
        "the title is drawn over the scene on the screen pass",
    )
}

/// The night diorama's spec: the day's, with the night sky as backdrop.
pub fn diorama_night_spec() -> LintSpec {
    diorama_spec().backdrop(Select::mesh(NIGHT_SKY))
}

/// The spec for the grid's panel named `panel`.
pub fn grid_spec(panel: &str) -> LintSpec {
    let spec = common();
    if panel != "compression" {
        return spec;
    }
    let reason = "the close-up crops the arch's feet below the tile, where there is no ground";
    spec.accept(Check::Floating, Select::texture(ROCK), reason)
        .accept(Check::Floating, Select::texture(ROCK_PLAIN), reason)
}
