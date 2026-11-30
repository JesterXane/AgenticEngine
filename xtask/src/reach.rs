//! `cargo xtask reach --tuning <file> --body <w>x<h> <room files>...` (track D step 4;
//! `DECISIONS.md`, 2026-11-30, "Track D step 4, the reach report"): each room's ways proved by
//! engine-reach with only the controller's moves, and the report printed. A game's own moves
//! (lanternfold's flare and paper) are reported as unknown here; a game with its own moves runs the
//! report from its own binary. The tuning and the body are required: the engine ships no default
//! tuning (track C).

use engine_reach::{ROOM_BUDGET, check, report};
use engine_rooms::{Room, solids};

/// The command's arguments.
#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    pub tuning: String,
    pub body: (u32, u32),
    pub rooms: Vec<String>,
}

/// Reads `--tuning <file> --body <w>x<h> <room files>...`, in any order.
pub fn parse(args: &[String]) -> Result<Args, String> {
    let usage = "usage: cargo xtask reach --tuning <file> --body <w>x<h> <room files>...";
    let (mut tuning, mut body, mut rooms) = (None, None, Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--tuning" => tuning = Some(it.next().ok_or(usage)?.clone()),
            "--body" => {
                let b = it.next().ok_or(usage)?;
                let (w, h) = b
                    .split_once('x')
                    .ok_or(format!("--body {b}: give it as <w>x<h>, e.g. 56x120"))?;
                let n = |s: &str| {
                    s.parse::<u32>()
                        .ok()
                        .filter(|&v| v > 0)
                        .ok_or(format!("--body {b}: give it as <w>x<h>, e.g. 56x120"))
                };
                body = Some((n(w)?, n(h)?));
            }
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag}; {usage}")),
            room => rooms.push(room.to_string()),
        }
    }
    let tuning = tuning.ok_or(format!("--tuning is required (no default tuning); {usage}"))?;
    let body = body.ok_or(format!("--body is required; {usage}"))?;
    if rooms.is_empty() {
        return Err(format!("no room files; {usage}"));
    }
    Ok(Args {
        tuning,
        body,
        rooms,
    })
}

/// The report for each room, from the tuning's text and the rooms' (file name, text); and whether
/// any room had a problem.
pub fn reports(
    tuning: &str,
    body: (u32, u32),
    rooms: &[(String, String)],
) -> Result<(String, bool), String> {
    let tuning = engine_platformer::read_tuning(tuning).map_err(|e| format!("the tuning: {e}"))?;
    let body = (f64::from(body.0), f64::from(body.1));
    let mut out = String::new();
    let mut problems = false;
    for (file, text) in rooms {
        let room = Room::read(text).map_err(|e| format!("{file}: {e}"))?;
        let bounds = (0.0, 0.0, room.size.0, room.size.1);
        let c = check(
            &room,
            &solids(&room, (0, 0)),
            &tuning,
            body,
            bounds,
            ROOM_BUDGET,
        );
        problems |= !c.problems.is_empty();
        out += &format!("{file}\n{}\n", report(&room, &c));
    }
    Ok((out, problems))
}

/// Runs the command: reads the files, prints the reports; fails when a room has a problem.
pub fn run(args: &Args) -> Result<bool, String> {
    let read = |f: &str| std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"));
    let tuning = read(&args.tuning)?;
    let rooms = args
        .rooms
        .iter()
        .map(|f| Ok((f.clone(), read(f)?)))
        .collect::<Result<Vec<_>, String>>()?;
    let (text, problems) = reports(&tuning, args.body, &rooms)?;
    print!("{text}");
    Ok(!problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn the_tuning_and_body_are_required() {
        let a = parse(&s(&[
            "--tuning",
            "t.toml",
            "--body",
            "56x120",
            "a.room.toml",
            "b.room.toml",
        ]))
        .unwrap();
        assert_eq!(
            a,
            Args {
                tuning: "t.toml".into(),
                body: (56, 120),
                rooms: s(&["a.room.toml", "b.room.toml"]),
            }
        );
        assert!(
            parse(&s(&["--body", "56x120", "a.room.toml"]))
                .unwrap_err()
                .contains("--tuning")
        );
        assert!(
            parse(&s(&["--tuning", "t", "a.room.toml"]))
                .unwrap_err()
                .contains("--body")
        );
        assert!(
            parse(&s(&["--tuning", "t", "--body", "56", "a"]))
                .unwrap_err()
                .contains("56x120")
        );
        assert!(
            parse(&s(&["--tuning", "t", "--body", "56x120"]))
                .unwrap_err()
                .contains("no room")
        );
        assert!(
            parse(&s(&["--fast", "a"]))
                .unwrap_err()
                .contains("unknown flag --fast")
        );
    }

    #[test]
    fn each_room_is_reported_and_a_problem_fails_the_command() {
        let tuning = include_str!("../../engine/platformer/tests/data/movement.toml");
        let room = |needs: &str| {
            format!(
                "[room]\nname = \"t/r\"\nchapter = \"t\"\nsize = [2000, 1200]\n\n\
                 [[solid]]\nbox = [0, 1000, 2000, 200]\n\n[[solid]]\nbox = [1000, 900, 600, 100]\n\n\
                 [[solid]]\nbox = [-40, -800, 40, 2000]\n\n[[solid]]\nbox = [2000, -800, 40, 2000]\n\n\
                 [[area]]\nname = \"floor\"\nbox = [0, 700, 900, 300]\n\n\
                 [[area]]\nname = \"step\"\nbox = [1000, 600, 600, 300]\n\n\
                 [[way]]\nfrom = \"floor\"\nto = \"step\"\nneeds = [{needs}]\n"
            )
        };
        let (text, problems) =
            reports(tuning, (56, 120), &[("r.room.toml".into(), room(""))]).unwrap();
        assert!(!problems, "{text}");
        assert!(
            text.starts_with("r.room.toml\nt/r: 1 ways, 0 with problems"),
            "{text}"
        );
        assert!(text.contains("proved"), "{text}");
        // A move this command can't know: reported, and the command fails.
        let (text, problems) = reports(
            tuning,
            (56, 120),
            &[("r.room.toml".into(), room("\"flare\""))],
        )
        .unwrap();
        assert!(problems && text.contains("no move named flare"), "{text}");
    }
}
