//! The cut-paper letters (`DECISIONS.md`, "Cut-paper letters"): Meat Grinder's `src/letters.js`
//! ported. Reference values come from running that file under node 22.15.1 (Meat Grinder's
//! gore-engine branch, Nov 1, 2026).

use engine_render::color::Color;
use engine_render::letters::{
    CutLetter, GLYPHS, Lettering, Stack, bottom_at, cut_line, fit_line, hash, line_seed,
};
use engine_render::shapes::{FillRule, Paint, Style};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const LETTERING: Lettering = Lettering::DEFAULT;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn area(poly: &[(f64, f64)]) -> f64 {
    (0..poly.len())
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum()
}

#[test]
fn the_lettering_defaults_to_meat_grinders() {
    let l = LETTERING;
    assert_eq!((l.cap, l.tracking, l.rough, l.step), (0.72, 6.0, 2.2, 8.0));
    assert_eq!((l.tilt, l.lift), (0.035, 2.5));
}

#[test]
fn the_glyph_table_is_meat_grinders() {
    assert_eq!(
        GLYPHS.len(),
        39,
        "A to Z, 0 to 9, '.', the apostrophe and space"
    );
    let find = |ch| GLYPHS.iter().find(|g| g.ch == ch).unwrap();
    for (ch, width, strokes) in [
        ('M', 80.0, 4),
        ('B', 58.0, 6),
        ('S', 54.0, 7),
        ('2', 54.0, 6),
        ('.', 24.0, 1),
        ('\'', 20.0, 1),
        (' ', 26.0, 0),
    ] {
        let g = find(ch);
        assert_eq!((g.width, g.polys.len()), (width, strokes), "{ch:?}");
    }
    for ch in ('A'..='Z').chain('0'..='9') {
        assert!(GLYPHS.iter().any(|g| g.ch == ch), "{ch}");
    }
    for g in GLYPHS {
        for poly in g.polys {
            assert!(
                area(poly) >= 0.0,
                "{:?}: every stroke wound the same way",
                g.ch
            );
        }
    }
}

#[test]
fn the_hash_and_line_seed_match_meat_grinders() {
    let cases = [
        ((0, 0), 0.0),
        ((1, 0), 0.32561142705526436),
        ((5, 3), 0.10751349048223346),
        ((1009, 1), 0.42302085621486185),
        ((259999, 2), 0.49260649755888153),
        ((3700000, 4), 0.677835409814179),
        ((17, 1), 0.06731167519092196),
        ((123457, 2), 0.9135636909777531),
    ];
    for ((i, k), want) in cases {
        assert!(
            near(hash(i, k), want),
            "hash({i}, {k}) = {}, not {want}",
            hash(i, k)
        );
    }
    assert_eq!(line_seed("MEAT 42"), 68673);
}

/// Meat Grinder's handLine('MEAT 42', 100): each letter's left edge, width, its strokes' point
/// counts, and its first stroke's first point and last stroke's last point.
type Expected = (char, f64, f64, &'static [usize], Option<[(f64, f64); 2]>);
const MEAT_42: [Expected; 7] = [
    (
        'M',
        -153.35999999999999,
        57.599999999999994,
        &[32, 32, 27, 27],
        Some([
            (-151.86830349801517, -35.02771749418533),
            (-114.16414814301852, -31.043669577057585),
        ]),
    ),
    (
        'E',
        -91.44,
        36.0,
        &[32, 20, 18, 20],
        Some([
            (-89.95634600199527, -37.68546312608132),
            (-92.44014559523815, 25.07587394765074),
        ]),
    ),
    (
        'A',
        -51.12,
        44.64,
        &[32, 32, 16],
        Some([
            (-49.26905598114929, 36.360726006151936),
            (-39.970853203226554, 10.905180550213846),
        ]),
    ),
    (
        'T',
        -2.1599999999999966,
        43.199999999999996,
        &[22, 32],
        Some([
            (-0.4289352926296528, -38.87869367037504),
            (9.953871764859748, -33.116519452759945),
        ]),
    ),
    (' ', 45.36, 18.72, &[], None),
    (
        '4',
        68.4,
        41.76,
        &[22, 22, 32],
        Some([
            (68.03374892139631, -35.04283670099552),
            (91.56541747389336, -29.474424107766417),
        ]),
    ),
    (
        '2',
        114.48,
        38.879999999999995,
        &[16, 18, 20, 22, 20, 14],
        Some([
            (117.96122028961217, -34.42911638947628),
            (114.37259120840339, -29.943060406518036),
        ]),
    ),
];

fn ends(letter: &CutLetter) -> Option<[(f64, f64); 2]> {
    let first = *letter.polys.first()?.first()?;
    let last = *letter.polys.last()?.last()?;
    Some([first, last])
}

#[test]
fn a_cut_line_matches_meat_grinders() {
    let line = cut_line("MEAT 42", 100.0, &LETTERING);
    assert!(near(line.width, 306.71999999999997), "{}", line.width);
    assert_eq!((line.size, line.letters.len()), (100.0, 7));
    assert!(line.replaced.is_empty());
    for (letter, (ch, x, width, counts, points)) in line.letters.iter().zip(MEAT_42) {
        assert_eq!(letter.ch, ch);
        assert!(
            near(letter.x, x) && near(letter.width, width),
            "{ch}: {letter:?}"
        );
        let got: Vec<usize> = letter.polys.iter().map(Vec::len).collect();
        assert_eq!(got, counts, "{ch}");
        match (ends(letter), points) {
            (Some([a, b]), Some([c, d])) => {
                let close = |p: (f64, f64), q: (f64, f64)| near(p.0, q.0) && near(p.1, q.1);
                assert!(
                    close(a, c) && close(b, d),
                    "{ch}: {a:?} {b:?}, not {c:?} {d:?}"
                );
            }
            (None, None) => {}
            other => panic!("{ch}: {other:?}"),
        }
    }
}

#[test]
fn a_line_is_centered_and_cuts_the_same_every_time() {
    let line = cut_line("CUT", 50.0, &LETTERING);
    assert!(near(line.letters[0].x, -line.width / 2.0));
    let last = line.letters.last().unwrap();
    assert!(near(last.x + last.width, line.width / 2.0));
    assert_eq!(cut_line("CUT", 50.0, &LETTERING), line);
    assert_ne!(
        cut_line("CUP", 50.0, &LETTERING).letters[0],
        line.letters[0],
        "a new seed"
    );
}

#[test]
fn lowercase_is_cut_as_capitals_and_other_characters_as_spaces() {
    let lower = cut_line("cut!", 50.0, &LETTERING);
    let upper = cut_line("CUT ", 50.0, &LETTERING);
    let counts = |l: &engine_render::letters::CutLine| -> Vec<usize> {
        l.letters.iter().map(|l| l.polys.len()).collect()
    };
    assert_eq!(counts(&lower), counts(&upper));
    assert_eq!(
        lower.letters[0].ch, 'c',
        "each letter keeps its own character"
    );
    assert_eq!(lower.replaced, ['!']);
    assert!(near(lower.width, upper.width));
}

#[test]
fn a_line_too_wide_shrinks_to_fit_as_meat_grinders_does() {
    let line = fit_line("MEAT 42", 100.0, 200.0, &LETTERING);
    assert!(near(line.size, 65.20605112154408), "{}", line.size);
    assert!(line.width <= 200.0 + 1e-9);
    let narrow = fit_line("MEAT 42", 100.0, 1000.0, &LETTERING);
    assert_eq!(
        narrow,
        cut_line("MEAT 42", 100.0, &LETTERING),
        "already narrow enough"
    );
}

#[test]
fn the_bottom_of_a_letter_matches_meat_grinders() {
    let line = cut_line("MEAT 42", 100.0, &LETTERING);
    let m = &line.letters[0];
    let bottom = bottom_at(m, m.x + 10.0).unwrap();
    assert!(near(bottom, 35.017887636436875), "{bottom}");
    assert_eq!(bottom_at(m, m.x - 50.0), None, "x misses it");
}

#[test]
fn a_line_becomes_a_shape_with_its_stack_behind() {
    let line = cut_line("CUT", 50.0, &LETTERING);
    let strokes: usize = line.letters.iter().map(|l| l.polys.len()).sum();
    let red = Color::srgb8(200, 30, 20, 255);
    let shape = line.to_shape(red, None);
    assert_eq!(shape.parts.len(), 1);
    assert_eq!(shape.pen, None);
    let part = &shape.parts[0];
    assert_eq!(part.style, Style::Fill(FillRule::NonZero));
    assert_eq!(part.paint, Paint::Solid(red));
    let rings = part.path.flatten(0.01);
    assert_eq!(rings.len(), strokes);
    assert!(rings.iter().all(|r| r.closed));

    let stack = Stack {
        shadow: 6.0,
        shadow_color: Color::BLACK,
        offset_color: Color::WHITE,
        offset_share: 0.5,
    };
    assert_eq!(Stack::new(6.0, Color::BLACK, Color::WHITE), stack);
    let stacked = line.to_shape(red, Some(stack));
    let paints: Vec<&Paint> = stacked.parts.iter().map(|p| &p.paint).collect();
    assert_eq!(
        paints,
        [
            &Paint::Solid(Color::BLACK),
            &Paint::Solid(Color::WHITE),
            &Paint::Solid(red)
        ]
    );
    let first = |i: usize| stacked.parts[i].path.flatten(0.01)[0].points[0];
    let (x, y) = first(2);
    assert_eq!(first(0), (x + 6.0, y + 6.0), "the shadow, down and right");
    assert_eq!(first(1), (x + 3.0, y + 3.0), "the offset copy, halfway");
}
