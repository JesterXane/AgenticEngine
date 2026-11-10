//! The ECS benchmark suite and judging its timings: medians, the plan's targets and baselines
//! (`docs/design/ecs.md`, "Performance targets and benchmark plan"; `DECISIONS.md`, "ECS benchmarks"
//! and "ECS Phase 7, scale and platform proof"). The suite lives here rather than in the binary, so the
//! web build runs the same code (step 4).

/// A line of the report: printed natively, and kept for a web page to read either way.
macro_rules! say {
    ($($arg:tt)*) => {
        $crate::out::line(format!($($arg)*))
    };
}

pub mod budgets;
pub mod clock;
pub mod compare;
pub mod limits;
pub mod out;
// flecs_ecs builds natively only (`DECISIONS.md`, "ECS relation benchmarks, step 11").
#[cfg(not(target_arch = "wasm32"))]
pub mod relations;
pub mod scheduling;
pub mod snapshots;
#[cfg(target_arch = "wasm32")]
mod web;

/// What one scenario must do against `bevy_ecs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// "Match or beat". Within [`FLOOR`] counts as a match, since the plan's floor is that no
    /// scenario is more than 10% slower (my reading of the two together).
    Match,
    /// Faster, with no allowance.
    Beat,
}

/// No scenario may be slower than this times `bevy_ecs`.
pub const FLOOR: f64 = 1.10;

/// A change slowing a scenario past this times its baseline fails the gate.
pub const REGRESSION: f64 = 1.05;

/// The hard Gate 1 check: ECS overhead per frame at 100,000 entities on desktop (`DECISIONS.md`, "ECS
/// Phase 1 plan").
pub const OVERHEAD_BUDGET_NS: f64 = 500_000.0;

/// How many passes over `rows` rows one timed sample takes, so that a sample touches at least
/// [`SAMPLE_ROWS`] rows. Windows' clock ticks every 100 ns (measured here: a 520-row pass took 400 or
/// 500 ns and nothing between), so a short pass can't be told apart from a slightly longer one.
pub fn passes_for(rows: u64) -> u64 {
    SAMPLE_ROWS.div_ceil(rows).max(1)
}

/// The fewest rows a timed iteration sample touches: at about 1 ns a row, that's 100,000 ns, or a
/// thousand clock ticks, so one tick is 0.1% of a sample.
pub const SAMPLE_ROWS: u64 = 100_000;

/// The sizes every scenario runs at (`DECISIONS.md`, "ECS Phase 7, scale and platform proof").
pub const SIZES: [u64; 3] = [10_000, 100_000, 1_000_000];

/// Rounds at a size: 101 up to 10K, 31 up to 100K, 11 beyond (`DECISIONS.md`, "ECS Phase 7, scale and
/// platform proof"). `--rounds` overrides it for every size.
pub fn rounds_for(size: u64) -> u32 {
    match size {
        0..=10_000 => 101,
        10_001..=100_000 => 31,
        _ => 11,
    }
}

/// Entities per archetype in the scaled fragmented scenario, as in the original 520.
pub const FRAGMENT_ROWS: u64 = 20;

/// Marker components whose combinations make the scaled fragmented scenario's archetypes: 16 give
/// 65,536, enough for 1M entities at 20 each.
pub const MARKERS: u32 = 16;

/// How many archetypes the fragmented scenario has at `size` entities (`DECISIONS.md`, "ECS Phase 7
/// step 1, fragmented at scale").
pub fn fragment_archetypes(size: u64) -> u64 {
    (size / FRAGMENT_ROWS).max(1)
}

/// The markers an archetype carries: the bits of its number. Inserted lowest bit first, every
/// archetype on the way is itself one of the numbers below it, so filling makes no extra archetypes.
pub fn marker_bits(archetype: u64) -> impl Iterator<Item = u32> {
    (0..MARKERS).filter(move |bit| archetype & (1 << bit) != 0)
}

/// The agent's per-frame budget (`DECISIONS.md`, "ECS Phase 4 plan"), which one query must fit in, ms.
pub const AGENT_BUDGET_MS: f64 = 2.0;

/// The design's warm restart target on desktop: save, restart and restore, ms.
pub const RESTART_BUDGET_MS: f64 = 2_000.0;

/// The size the design states both budgets at; other sizes are reported against them, not gated.
pub const BUDGET_SIZE: u64 = 100_000;

/// Whether a time at a size passes a budget: `Some` where the size is gated, `None` where it's only
/// reported.
pub fn budget_check(size: u64, ms: f64, budget_ms: f64) -> Option<bool> {
    (size == BUDGET_SIZE).then_some(ms <= budget_ms)
}

/// The middle value, or the mean of the middle two.
pub fn median(samples: &[f64]) -> f64 {
    assert!(!samples.is_empty(), "a median needs samples");
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    } else {
        sorted[mid]
    }
}

/// The median, over rounds, of one side's time divided by the other's from the same round. A slow
/// stretch of the machine then hits both sides of a ratio, where a ratio of two medians can land one
/// side's stretch in the middle of its samples and not the other's.
pub fn paired_ratio(ours: &[f64], theirs: &[f64]) -> f64 {
    assert_eq!(ours.len(), theirs.len(), "a round times both sides");
    let ratios: Vec<f64> = ours.iter().zip(theirs).map(|(a, b)| a / b).collect();
    median(&ratios)
}

/// Whether a ratio to `bevy_ecs` meets its target.
pub fn meets(target: Target, ratio: f64) -> bool {
    match target {
        Target::Match => ratio <= FLOOR,
        Target::Beat => ratio < 1.0,
    }
}

/// One line of a report: a scenario's name and its time in nanoseconds per operation.
pub fn format_baseline(lines: &[(String, f64)]) -> String {
    let mut text = String::new();
    for (name, ns) in lines {
        text.push_str(&format!("{name} {ns:.3}\n"));
    }
    text
}

/// Reads [`format_baseline`]'s text. Panics on a malformed line, since a baseline is committed.
pub fn parse_baseline(text: &str) -> Vec<(String, f64)> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (name, ns) = line
                .rsplit_once(' ')
                .expect("a baseline line has two parts");
            (
                name.to_owned(),
                ns.parse().expect("a baseline time is a number"),
            )
        })
        .collect()
}

/// Scenarios reported but not failed against their baseline (`DECISIONS.md`, "ECS Gate 0"): this one
/// varies between process runs by more than the limit, and Phase 1's queries replace its code path,
/// so it is measured again then.
pub const REPORT_ONLY: [&str; 1] = ["fragmented 520"];

/// The scenarios slower than their baseline allows, with each ratio. A scenario with no baseline
/// entry isn't judged.
pub fn regressions(baseline: &[(String, f64)], now: &[(String, f64)]) -> Vec<(String, f64)> {
    now.iter()
        .filter_map(|(name, ns)| {
            let (_, base) = baseline.iter().find(|(b, _)| b == name)?;
            let ratio = ns / base;
            (ratio > REGRESSION).then(|| (name.clone(), ratio))
        })
        .collect()
}

/// Whether a regression fails the check, rather than only being reported.
pub fn fails_check(name: &str) -> bool {
    !REPORT_ONLY.contains(&name)
}

/// A file-safe name for a device: lowercase letters and digits, with single dashes between runs.
pub fn device_key(name: &str) -> String {
    let mut key = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            key.push(c.to_ascii_lowercase());
        } else if !key.ends_with('-') && !key.is_empty() {
            key.push('-');
        }
    }
    key.trim_end_matches('-').to_owned()
}

/// The builds a device is measured on, each with its own baseline (`DECISIONS.md`, "ECS Phase 7, scale
/// and platform proof"): native, and the web's single-thread and threaded builds.
pub const BUILDS: [&str; 3] = ["native", "web-single", "web-threaded"];

/// A baseline's file stem: the device's key and the build's, so each platform has its own.
pub fn baseline_key(device: &str, build: &str) -> String {
    format!("{}--{}", device_key(device), device_key(build))
}

/// A sample's value at a fraction of the way up it, from 0 to 1.
pub fn percentile(samples: &[f64], fraction: f64) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let place = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[place]
}

/// How many changes per row per second make a sparse component cost the same as a chunked one, for rows
/// read `reads_per_second` times a second: a read costs `extra_read` more when sparse, and a change costs
/// `saved_change` less.
pub fn break_even(reads_per_second: f64, extra_read: f64, saved_change: f64) -> f64 {
    reads_per_second * extra_read / saved_change
}


/// Each source's `Likes` pairs.
pub const PAIRS_PER_SOURCE: usize = 10;

/// The two target shapes, each gated: a name, how many targets the pairs are drawn from, and whether
/// our side's relation is FRAGMENTING.
pub const SHAPES: [(&str, u32, bool); 2] = [("spread", 1_000, false), ("shared", 10, true)];

/// The fixed seed the targets are picked with.
pub const SEED: u64 = 0x05EE_D0F1_1CE5;

/// Each source's targets: `per_source` distinct indices below `pool`, picked by a seeded generator, so
/// every run and every engine sees the same pairs.
pub fn pick_targets(sources: usize, per_source: usize, pool: usize, seed: u64) -> Vec<Vec<u32>> {
    assert!(
        per_source <= pool,
        "a source can't like more distinct targets than there are"
    );
    // SplitMix64: small, and the same everywhere.
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    (0..sources)
        .map(|_| {
            if per_source == pool {
                return (0..pool as u32).collect();
            }
            let mut targets = Vec::with_capacity(per_source);
            while targets.len() < per_source {
                let pick = (next() % pool as u64) as u32;
                if !targets.contains(&pick) {
                    targets.push(pick);
                }
            }
            targets
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn budgets_gate_only_at_their_stated_size() {
        assert_eq!(budget_check(100_000, 1.9, AGENT_BUDGET_MS), Some(true));
        assert_eq!(budget_check(100_000, 2.1, AGENT_BUDGET_MS), Some(false));
        assert_eq!(budget_check(1_000_000, 50.0, AGENT_BUDGET_MS), None);
        assert_eq!(budget_check(10_000, 0.1, RESTART_BUDGET_MS), None);
    }

    #[test]
    fn rounds_fall_with_size() {
        assert_eq!(rounds_for(10_000), 101);
        assert_eq!(rounds_for(100_000), 31);
        assert_eq!(rounds_for(1_000_000), 11);
        assert_eq!(rounds_for(520), 101);
    }

    #[test]
    fn fragmented_keeps_twenty_a_archetype_and_fits_the_markers() {
        assert_eq!(
            SIZES.map(fragment_archetypes),
            [500, 5_000, 50_000]
        );
        assert!(fragment_archetypes(*SIZES.last().unwrap()) <= 1 << MARKERS);
    }

    #[test]
    fn filling_an_archetype_passes_only_through_lower_numbered_ones() {
        for archetype in [0u64, 1, 6, 37, 49_999] {
            let mut so_far = 0u64;
            for bit in marker_bits(archetype) {
                so_far |= 1 << bit;
                assert!(so_far <= archetype, "{so_far} on the way to {archetype}");
            }
            assert_eq!(so_far, archetype);
        }
    }

    use super::*;

    #[test]
    fn a_percentile_reads_up_the_sorted_samples() {
        let samples = [5.0, 1.0, 3.0, 2.0, 4.0];
        assert_eq!(percentile(&samples, 0.0), 1.0);
        assert_eq!(percentile(&samples, 0.5), 3.0);
        assert_eq!(percentile(&samples, 1.0), 5.0);
    }

    #[test]
    fn break_even_weighs_extra_reads_against_cheaper_changes() {
        // Reading 60 times a second at 1 ns extra is 60 ns a second, which 2 changes at 30 ns less pay for.
        assert_eq!(break_even(60.0, 1.0, 30.0), 2.0);
    }

    #[test]
    fn a_short_pass_is_repeated_until_a_sample_is_long_enough() {
        assert_eq!(passes_for(520), 193);
        assert_eq!(passes_for(10_000), 10);
        assert_eq!(passes_for(100_000), 1);
        assert_eq!(passes_for(1_000_000), 1);
        for rows in [1, 520, 10_000, 99_999] {
            assert!(rows * passes_for(rows) >= SAMPLE_ROWS);
        }
    }

    #[test]
    fn a_median_takes_the_middle_or_the_mean_of_two() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(median(&[5.0]), 5.0);
    }

    #[test]
    fn matching_allows_ten_percent_and_beating_allows_nothing() {
        assert!(meets(Target::Match, 0.90));
        assert!(meets(Target::Match, 1.09));
        assert!(!meets(Target::Match, 1.11));
        assert!(meets(Target::Beat, 0.99));
        assert!(!meets(Target::Beat, 1.0));
    }

    #[test]
    fn a_slow_stretch_hitting_both_sides_leaves_the_paired_ratio_alone() {
        // Ours is always 0.9x, but rounds 3 to 5 ran on a slow stretch.
        let bevy = [100.0, 100.0, 200.0, 200.0, 200.0];
        let ours: Vec<f64> = bevy.iter().map(|b| b * 0.9).collect();
        assert!((paired_ratio(&ours, &bevy) - 0.9).abs() < 1e-9);
        // A ratio of medians can't see that once the stretches line up unevenly.
        let shifted = [90.0, 180.0, 180.0, 180.0, 90.0];
        assert!(median(&shifted) / median(&[100.0, 100.0, 100.0, 200.0, 100.0]) > 1.7);
    }

    #[test]
    #[should_panic(expected = "a round times both sides")]
    fn a_paired_ratio_needs_as_many_samples_on_each_side() {
        paired_ratio(&[1.0], &[1.0, 2.0]);
    }

    #[test]
    fn a_baseline_round_trips_through_text() {
        let lines = vec![
            ("insert 10000".to_owned(), 12.5),
            ("iterate 100".to_owned(), 0.75),
        ];
        assert_eq!(parse_baseline(&format_baseline(&lines)), lines);
    }

    #[test]
    fn only_a_scenario_past_five_percent_is_a_regression() {
        let base = vec![("a".to_owned(), 100.0), ("b".to_owned(), 100.0)];
        let now = vec![
            ("a".to_owned(), 104.0),
            ("b".to_owned(), 106.0),
            ("new".to_owned(), 999.0),
        ];
        let found = regressions(&base, &now);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "b");
    }

    #[test]
    fn only_the_named_scenario_is_report_only() {
        assert!(!fails_check("fragmented 520"));
        assert!(fails_check("iterate 100000"));
        assert!(fails_check("add-remove 10000"));
        assert!(fails_check("fragmented 521"));
        assert_eq!(REPORT_ONLY.len(), 1, "report-only stays the exception");
    }

    #[test]
    fn each_source_likes_distinct_targets_from_the_pool() {
        let picked = pick_targets(2_000, PAIRS_PER_SOURCE, 1_000, SEED);
        assert_eq!(picked.len(), 2_000);
        for targets in &picked {
            assert_eq!(targets.len(), PAIRS_PER_SOURCE);
            assert!(targets.iter().all(|t| *t < 1_000));
            let mut sorted = targets.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), PAIRS_PER_SOURCE, "no target twice");
        }
    }

    #[test]
    fn the_same_seed_picks_the_same_targets() {
        assert_eq!(
            pick_targets(100, 10, 1_000, 7),
            pick_targets(100, 10, 1_000, 7)
        );
        assert_ne!(
            pick_targets(100, 10, 1_000, 7),
            pick_targets(100, 10, 1_000, 8)
        );
    }

    #[test]
    fn a_pool_as_small_as_the_pairs_gives_every_source_the_same_targets() {
        let picked = pick_targets(50, 10, 10, SEED);
        assert!(picked.iter().all(|t| *t == (0..10).collect::<Vec<u32>>()));
    }

    #[test]
    fn the_spread_shape_reaches_every_target_about_evenly() {
        let (sources, pool) = (SIZES[1] as usize, SHAPES[0].1 as usize);
        // Spread is gated on our default; shared with our side fragmenting (`DECISIONS.md`, "ECS
        // fragmenting visit for the shared gate, step 11").
        assert_eq!(SHAPES, [("spread", 1_000, false), ("shared", 10, true)]);
        let mut uses = vec![0u32; pool];
        for targets in pick_targets(sources, PAIRS_PER_SOURCE, pool, SEED) {
            for t in targets {
                uses[t as usize] += 1;
            }
        }
        // 1M pairs over 1,000 targets is 1,000 each on average.
        assert!(
            uses.iter().all(|n| (700..1_300).contains(n)),
            "from {:?} to {:?}",
            uses.iter().min(),
            uses.iter().max()
        );
    }

    #[test]
    fn each_build_of_a_device_has_its_own_baseline() {
        let keys = BUILDS.map(|b| baseline_key("Intel(R) Core(TM) Ultra 7 155H", b));
        assert_eq!(keys[0], "intel-r-core-tm-ultra-7-155h--native");
        assert_eq!(keys[2], "intel-r-core-tm-ultra-7-155h--web-threaded");
        assert!(keys[0] != keys[1] && keys[1] != keys[2]);
        assert_eq!(baseline_key("steam-deck", "native"), "steam-deck--native");
    }

    #[test]
    fn a_device_key_is_safe_in_a_file_name() {
        assert_eq!(
            device_key("Intel(R) Core(TM) Ultra 7 155H"),
            "intel-r-core-tm-ultra-7-155h"
        );
    }
}
