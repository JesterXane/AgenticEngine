//! The benchmark's arithmetic and its baseline files, with nothing timed in here. The baseline's
//! format and a device's file name are `benches/ecs-compare`'s, so the two read alike.

/// A line slower than this times its baseline is a regression. My judgment: wider than the ECS
/// benchmark's 1.05, since a GPU round trip and a whole frame of systems vary more from run to
/// run than a loop over rows does.
pub const REGRESSION: f64 = 1.25;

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

/// A sample's value at a fraction of the way up it, from 0 to 1.
pub fn percentile(samples: &[f64], fraction: f64) -> f64 {
    assert!(!samples.is_empty(), "a percentile needs samples");
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let place = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[place]
}

/// The batch size where the GPU overtakes the CPU: the smallest measured size at which the GPU is
/// no slower, and stays no slower at every larger measured size. Each entry is a batch size, the
/// CPU's time and the GPU's, in order of size. Nothing if the GPU never overtakes for good.
pub fn crossover(sizes: &[(usize, f64, f64)]) -> Option<usize> {
    let mut found = None;
    for &(size, cpu, gpu) in sizes {
        if gpu <= cpu {
            found = found.or(Some(size));
        } else {
            found = None;
        }
    }
    found
}

/// The spec's tier table, as mind ticks: 50 Near minds ten times a second, 200 Mid minds once a
/// second and 750 Far minds once a minute, which is its 712.5 ticks a second.
pub const TIER_BATCHES: [(usize, f64); 3] = [(50, 10.0), (200, 1.0), (750, 1.0 / 60.0)];

/// The mean time a frame spends on mind ticks, given each tier's batch time in [`TIER_BATCHES`]'
/// order and the frames a second: each batch's time times how often it runs, spread over a
/// second's frames.
pub fn mean_per_frame(batch_times: [f64; 3], frames_per_second: f64) -> f64 {
    TIER_BATCHES
        .iter()
        .zip(batch_times)
        .map(|((_, per_second), time)| time * per_second)
        .sum::<f64>()
        / frames_per_second
}

/// A report's lines as a baseline file: a name and a time in nanoseconds on each.
pub fn format_baseline(lines: &[(String, f64)]) -> String {
    let mut text = String::new();
    for (name, ns) in lines {
        text.push_str(&format!("{name} {ns:.3}\n"));
    }
    text
}

/// Reads [`format_baseline`]'s text. A line that isn't a name and a number is an error naming it.
pub fn parse_baseline(text: &str) -> Result<Vec<(String, f64)>, String> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (name, ns) = line
                .rsplit_once(' ')
                .ok_or_else(|| format!("not a name and a time: {line:?}"))?;
            let ns = ns
                .parse()
                .map_err(|_| format!("not a time in nanoseconds: {line:?}"))?;
            Ok((name.to_owned(), ns))
        })
        .collect()
}

/// The lines slower than their baseline allows, each with its ratio. A line with no baseline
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

/// A baseline's file stem: the device's key and the build's, so each platform has its own.
pub fn baseline_key(device: &str, build: &str) -> String {
    format!("{}--{}", device_key(device), device_key(build))
}

/// A time in nanoseconds as milliseconds, to three places.
pub fn ms(ns: f64) -> String {
    format!("{:.3}", ns / 1.0e6)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn a_median_is_the_middle_or_the_mean_of_the_middle_two() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(median(&[7.0]), 7.0);
    }

    #[test]
    fn a_percentile_picks_from_the_sorted_samples() {
        let samples = [5.0, 1.0, 4.0, 2.0, 3.0];
        assert_eq!(percentile(&samples, 0.0), 1.0);
        assert_eq!(percentile(&samples, 0.5), 3.0);
        assert_eq!(percentile(&samples, 1.0), 5.0);
    }

    #[test]
    fn the_crossover_is_where_the_gpu_overtakes_for_good() {
        let overtakes = [
            (1, 10.0, 90.0),
            (50, 40.0, 95.0),
            (200, 150.0, 100.0),
            (1000, 700.0, 120.0),
        ];
        assert_eq!(crossover(&overtakes), Some(200));
    }

    #[test]
    fn a_tie_counts_as_overtaking() {
        assert_eq!(crossover(&[(1, 10.0, 90.0), (50, 95.0, 95.0)]), Some(50));
    }

    #[test]
    fn a_gpu_that_never_overtakes_has_no_crossover() {
        assert_eq!(crossover(&[(1, 10.0, 90.0), (1000, 80.0, 120.0)]), None);
        assert_eq!(crossover(&[]), None);
    }

    /// One fast GPU run in the middle isn't the crossover if the CPU wins again above it.
    #[test]
    fn a_lead_that_is_lost_again_does_not_count() {
        let wobbles = [(1, 10.0, 9.0), (50, 40.0, 95.0), (200, 150.0, 100.0)];
        assert_eq!(crossover(&wobbles), Some(200));
        let lost = [(1, 10.0, 90.0), (50, 100.0, 95.0), (200, 150.0, 200.0)];
        assert_eq!(crossover(&lost), None);
    }

    /// The spec's 712.5 ticks a second.
    #[test]
    fn the_tier_table_is_the_specs() {
        let ticks: f64 = TIER_BATCHES
            .iter()
            .map(|(minds, per_second)| *minds as f64 * per_second)
            .sum();
        assert!((ticks - 712.5).abs() < 1.0e-9);
    }

    #[test]
    fn the_mean_per_frame_spreads_each_tiers_batches_over_a_second() {
        // Ten Near batches of 6, one Mid batch of 30 and a sixtieth of a Far batch of 600, over
        // 60 frames: (60 + 30 + 10) / 60.
        let mean = mean_per_frame([6.0, 30.0, 600.0], 60.0);
        assert!((mean - 100.0 / 60.0).abs() < 1.0e-9);
        // At 30 frames a second each frame carries twice as much.
        assert!((mean_per_frame([6.0, 30.0, 600.0], 30.0) - 100.0 / 30.0).abs() < 1.0e-9);
    }

    #[test]
    fn a_baseline_reads_back_as_written() {
        let lines = vec![
            ("systems 50 frame".to_owned(), 1234.5),
            ("tick cpu 1000".to_owned(), 0.125),
        ];
        let text = format_baseline(&lines);
        assert_eq!(text, "systems 50 frame 1234.500\ntick cpu 1000 0.125\n");
        assert_eq!(parse_baseline(&text).unwrap(), lines);
        assert_eq!(parse_baseline("\n\n").unwrap(), Vec::new());
    }

    #[test]
    fn a_malformed_baseline_line_is_an_error_that_names_it() {
        assert!(parse_baseline("nothing").unwrap_err().contains("nothing"));
        assert!(
            parse_baseline("tick cpu fast")
                .unwrap_err()
                .contains("tick cpu fast")
        );
    }

    #[test]
    fn a_line_past_the_limit_is_a_regression() {
        let baseline = vec![("a".to_owned(), 100.0), ("b".to_owned(), 100.0)];
        let now = vec![
            ("a".to_owned(), 124.0),
            ("b".to_owned(), 130.0),
            ("new".to_owned(), 999.0),
        ];
        let slower = regressions(&baseline, &now);
        assert_eq!(slower.len(), 1);
        assert_eq!(slower[0].0, "b");
        assert!((slower[0].1 - 1.3).abs() < 1.0e-9);
    }

    #[test]
    fn a_device_name_becomes_a_file_name() {
        assert_eq!(
            baseline_key("AMD64 Family 26 Model 68, AuthenticAMD", "native"),
            "amd64-family-26-model-68-authenticamd--native"
        );
        assert_eq!(device_key("  --x__y  "), "x-y");
    }

    #[test]
    fn nanoseconds_print_as_milliseconds() {
        assert_eq!(ms(1_234_567.0), "1.235");
        assert_eq!(ms(600.0), "0.001");
    }
}
