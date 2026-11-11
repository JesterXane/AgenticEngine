//! The limits report (`DECISIONS.md`, "ECS Phase 7, scale and platform proof", step 8): where the
//! design stops scaling, per scenario and platform. A limit is the first size where time per entity
//! grows more than 2x over the size below, or where a realistic scene passes 16.7 ms a frame or the ECS's
//! own share passes 0.5 ms. A size that didn't run (a web page out of memory) is a limit too. Each limit
//! gets a cause, written in by hand once measured; the report starts each at "cause not found".
//!
//! It reads saved run output: the main comparison's table, `--budgets`' lines, and `ecs-scale-bench`'s
//! lines. Other tables in the files are kept out of the judging.

/// More than this times the size below's time per entity is a limit.
pub const GROWTH_LIMIT: f64 = 2.0;
/// A frame at 60 Hz.
pub const FRAME_MS: f64 = 1000.0 / 60.0;
/// The ECS's own share of a frame.
pub const OVERHEAD_MS: f64 = 0.5;

/// The platforms a report covers, in its order; one missing from a run is listed as not run, and the
/// Deck as unverified (`DECISIONS.md`, "ECS Phase 7 step 5").
pub const PLATFORMS: [&str; 4] = ["native", "web-threaded", "web-single", "steam-deck"];

/// One scenario at one size.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub scenario: String,
    pub size: u64,
    /// Time per entity, ns: what the growth rule compares.
    pub per_entity_ns: f64,
    /// A realistic scene's frame and ECS share, ms.
    pub frame_ms: Option<f64>,
    pub overhead_ms: Option<f64>,
}

/// Where a scenario stopped scaling, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    pub scenario: String,
    pub size: u64,
    pub reason: String,
}

fn cells(line: &str) -> Vec<&str> {
    line.split('|').map(str::trim).collect()
}

/// The trailing number of a main-table name, `insert 100000`, and the name before it.
fn split_size(name: &str) -> Option<(&str, u64)> {
    let (scenario, size) = name.rsplit_once(' ')?;
    Some((scenario, size.parse().ok()?))
}

/// The points in a run's saved output.
pub fn parse_report(text: &str) -> Vec<Point> {
    let mut points = Vec::new();
    for line in text.lines() {
        let c = cells(line);
        // ecs-scale-bench: scene | size | frame median | p99 | overhead median | p99
        if c.len() == 6
            && let (Ok(size), Ok(frame), Ok(overhead)) = (
                c[1].parse::<u64>(),
                c[2].parse::<f64>(),
                c[4].parse::<f64>(),
            )
        {
            points.push(Point {
                scenario: c[0].to_owned(),
                size,
                per_entity_ns: frame * 1e6 / size.max(1) as f64,
                frame_ms: Some(frame),
                overhead_ms: Some(overhead),
            });
            continue;
        }
        // --budgets: name | size | median ms | budget ms | result
        if c.len() == 5
            && let (Ok(size), Ok(ms)) = (c[1].parse::<u64>(), c[2].parse::<f64>())
        {
            points.push(Point {
                scenario: c[0].to_owned(),
                size,
                per_entity_ns: ms * 1e6 / size.max(1) as f64,
                frame_ms: None,
                overhead_ms: None,
            });
            continue;
        }
        // The main comparison: "insert 10000 | ours ns | bevy ns | ratio | hecs ns | target | result".
        // The original fragmented 520 has no size to grow from, so it's left out.
        if c.len() == 7
            && c[0] != "fragmented 520"
            && let (Some((scenario, size)), Ok(ns)) = (split_size(c[0]), c[1].parse::<f64>())
        {
            points.push(Point {
                scenario: scenario.to_owned(),
                size,
                per_entity_ns: ns,
                frame_ms: None,
                overhead_ms: None,
            });
        }
    }
    points
}

/// Each scenario's first limit, by the rules.
pub fn limits(points: &[Point]) -> Vec<Limit> {
    let mut names: Vec<&str> = points.iter().map(|p| p.scenario.as_str()).collect();
    names.dedup();
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for name in names {
        if seen.contains(&name) {
            continue;
        }
        seen.push(name);
        let mut runs: Vec<&Point> = points.iter().filter(|p| p.scenario == name).collect();
        runs.sort_by_key(|p| p.size);
        let mut below: Option<&Point> = None;
        for p in runs {
            let mut reasons = Vec::new();
            if let Some(b) = below
                && b.per_entity_ns > 0.0
                && p.per_entity_ns > b.per_entity_ns * GROWTH_LIMIT
            {
                reasons.push(format!(
                    "time per entity {:.2}x the {} size's",
                    p.per_entity_ns / b.per_entity_ns,
                    b.size
                ));
            }
            if let Some(frame) = p.frame_ms
                && frame > FRAME_MS
            {
                reasons.push(format!("a frame takes {frame:.1} ms, past {FRAME_MS:.1}"));
            }
            if let Some(overhead) = p.overhead_ms
                && overhead > OVERHEAD_MS
            {
                reasons.push(format!(
                    "the ECS's share is {overhead:.2} ms, past {OVERHEAD_MS}"
                ));
            }
            if !reasons.is_empty() {
                out.push(Limit {
                    scenario: name.to_owned(),
                    size: p.size,
                    reason: reasons.join("; "),
                });
                break;
            }
            below = Some(p);
        }
    }
    out
}

/// One platform's part of the report: its points, its limits and the runs that didn't finish.
pub struct Section {
    pub platform: String,
    pub points: Vec<Point>,
    pub failed: Vec<String>,
}

/// The report in Markdown, for `docs/reports/ecs-limits-<device>.md`.
pub fn render(device: &str, date: &str, sections: &[Section]) -> String {
    let mut out = format!(
        "# ECS limits report: {device}\n\nRun {date}. Rules (`DECISIONS.md`, \"ECS Phase 7, scale and platform proof\"): a limit is the first size where time per entity grows more than {GROWTH_LIMIT}x over the size below, or where a realistic scene passes {FRAME_MS:.1} ms a frame or the ECS's own share passes {OVERHEAD_MS} ms. Each cause is measured by hand; until then it reads \"cause not found\".\n"
    );
    for platform in PLATFORMS {
        let section = sections.iter().find(|s| s.platform == platform);
        out.push_str(&format!("\n## {platform}\n\n"));
        let Some(section) = section else {
            if platform == "steam-deck" {
                out.push_str(
                    "Not run: unverified until a Deck runs it (`benches/ecs-compare/DECK.md`).\n",
                );
            } else {
                out.push_str("Not run.\n");
            }
            continue;
        };
        let found = limits(&section.points);
        if found.is_empty() && section.failed.is_empty() {
            out.push_str("No limit reached at 10K, 100K or 1M.\n");
        } else {
            out.push_str("| Scenario | First size | Why | Cause |\n| --- | --- | --- | --- |\n");
            for l in &found {
                out.push_str(&format!(
                    "| {} | {} | {} | cause not found |\n",
                    l.scenario, l.size, l.reason
                ));
            }
            for f in &section.failed {
                out.push_str(&format!(
                    "| {f} | - | didn't finish (see the run's output) | cause not found |\n"
                ));
            }
        }
        out.push_str(&format!("\n{} points read.\n", section.points.len()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(scenario: &str, size: u64, ns: f64) -> Point {
        Point {
            scenario: scenario.into(),
            size,
            per_entity_ns: ns,
            frame_ms: None,
            overhead_ms: None,
        }
    }

    #[test]
    fn each_report_format_is_read() {
        let text = "\
insert 10000 | 56.760 | 50.000 | 1.10 | 60.000 | Match | pass
fragmented 520 | 0.539 | 0.5 | 1.0 | 0.6 | Match | pass
agent query, a 100-row page | 100000 | 1.500 | 2 | pass
village | 10000 | 12.000 | 14.000 | 0.300 | 0.400
scenario | engine-ecs ns | bevy_ecs ns | ratio | hecs ns | target | result
";
        let points = parse_report(text);
        assert_eq!(points.len(), 3, "{points:?}");
        assert_eq!(points[0], point("insert", 10_000, 56.76));
        assert_eq!(points[1].scenario, "agent query, a 100-row page");
        assert!((points[1].per_entity_ns - 15.0).abs() < 1e-9);
        assert_eq!(points[2].frame_ms, Some(12.0));
        assert_eq!(points[2].overhead_ms, Some(0.3));
    }

    #[test]
    fn growth_past_twice_is_the_first_limit() {
        let points = [
            point("iterate", 10_000, 1.0),
            point("iterate", 100_000, 1.9),
            point("iterate", 1_000_000, 4.0),
        ];
        let found = limits(&points);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].size, 1_000_000);
        assert!(found[0].reason.contains("2.11x"), "{}", found[0].reason);
    }

    #[test]
    fn a_scene_past_its_frame_or_share_is_a_limit() {
        let mut p = point("village", 10_000, 1.0);
        p.frame_ms = Some(20.0);
        p.overhead_ms = Some(0.2);
        let found = limits(&[p]);
        assert_eq!(found[0].size, 10_000);
        assert!(found[0].reason.contains("20.0 ms"));
        let mut q = point("pooled", 10_000, 1.0);
        q.frame_ms = Some(1.0);
        q.overhead_ms = Some(0.6);
        assert!(limits(&[q])[0].reason.contains("0.60 ms"));
    }

    #[test]
    fn the_report_marks_the_deck_unverified_and_lists_what_failed() {
        let sections = [Section {
            platform: "native".into(),
            points: vec![point("insert", 10_000, 1.0)],
            failed: vec!["main 1000000".into()],
        }];
        let text = render("laptop", "2026-11-10", &sections);
        assert!(text.contains("## steam-deck\n\nNot run: unverified"));
        assert!(text.contains("## web-single\n\nNot run."));
        assert!(text.contains("| main 1000000 | - | didn't finish"));
    }
}
