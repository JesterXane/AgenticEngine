//! Cut-paper letters (`DECISIONS.md`, "Cut-paper letters"), ported from Meat Grinder's
//! `src/letters.js`: heavy, condensed block capitals built from straight strokes, each edge
//! roughed as if cut by hand and each letter set a little off true. Nothing random: the same text
//! always cuts the same. [`CutLine::to_shape`] makes a line a vector shape, optionally with Meat
//! Grinder's poster stack behind it.

use crate::color::Color;
use crate::shapes::{Paint, Part, Path, Shape};
use engine_core::math;

/// Meat Grinder's `lettering.hand`, in units of a 100-tall letter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lettering {
    /// The cap height, as a share of the line's size.
    pub cap: f64,
    /// The gap between letters.
    pub tracking: f64,
    /// How far each point along an edge is nudged off true, at most, with a point every `step`
    /// along each edge.
    pub rough: f64,
    pub step: f64,
    /// Radians each letter is turned, at most.
    pub tilt: f64,
    /// How far each letter sits above or below the line, at most.
    pub lift: f64,
}

impl Lettering {
    pub const DEFAULT: Lettering = Lettering {
        cap: 0.72,
        tracking: 6.0,
        rough: 2.2,
        step: 8.0,
        tilt: 0.035,
        lift: 2.5,
    };
}

/// A character on a 100-tall grid (y down from the cap line to the baseline): its width and the
/// strokes it's built from, each wound the same way so overlapping strokes fill as one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub ch: char,
    pub width: f64,
    pub polys: &'static [&'static [(f64, f64)]],
}

/// Meat Grinder's glyphs: 0 to 9, A to Z, '.', the apostrophe and space. Stems 22 to 24 thick,
/// bars 18 to 20; the round letters' corners cut off square.
pub const GLYPHS: &[Glyph] = &[
    Glyph {
        ch: '0',
        width: 56.0,
        polys: &[
            &[
                (0.0, 10.0),
                (10.0, 0.0),
                (24.0, 0.0),
                (24.0, 100.0),
                (10.0, 100.0),
                (0.0, 90.0),
            ],
            &[
                (32.0, 0.0),
                (46.0, 0.0),
                (56.0, 10.0),
                (56.0, 90.0),
                (46.0, 100.0),
                (32.0, 100.0),
            ],
            &[(10.0, 0.0), (46.0, 0.0), (46.0, 20.0), (10.0, 20.0)],
            &[(10.0, 80.0), (46.0, 80.0), (46.0, 100.0), (10.0, 100.0)],
        ],
    },
    Glyph {
        ch: '1',
        width: 34.0,
        polys: &[
            &[(10.0, 0.0), (34.0, 0.0), (34.0, 100.0), (10.0, 100.0)],
            &[
                (0.0, 12.0),
                (14.0, 0.0),
                (34.0, 0.0),
                (10.0, 24.0),
                (0.0, 24.0),
            ],
        ],
    },
    Glyph {
        ch: '2',
        width: 54.0,
        polys: &[
            &[(6.0, 0.0), (46.0, 0.0), (46.0, 20.0), (6.0, 20.0)],
            &[
                (30.0, 0.0),
                (46.0, 0.0),
                (54.0, 8.0),
                (54.0, 48.0),
                (30.0, 48.0),
            ],
            &[(0.0, 40.0), (54.0, 40.0), (54.0, 59.0), (0.0, 59.0)],
            &[(0.0, 40.0), (24.0, 40.0), (24.0, 100.0), (0.0, 100.0)],
            &[(0.0, 80.0), (54.0, 80.0), (54.0, 100.0), (0.0, 100.0)],
            &[(0.0, 0.0), (18.0, 0.0), (18.0, 28.0), (0.0, 28.0)],
        ],
    },
    Glyph {
        ch: '3',
        width: 52.0,
        polys: &[
            &[(0.0, 0.0), (44.0, 0.0), (44.0, 20.0), (0.0, 20.0)],
            &[(10.0, 40.0), (50.0, 40.0), (50.0, 59.0), (10.0, 59.0)],
            &[(0.0, 80.0), (44.0, 80.0), (44.0, 100.0), (0.0, 100.0)],
            &[
                (28.0, 0.0),
                (44.0, 0.0),
                (52.0, 8.0),
                (52.0, 92.0),
                (44.0, 100.0),
                (28.0, 100.0),
            ],
        ],
    },
    Glyph {
        ch: '4',
        width: 58.0,
        polys: &[
            &[(0.0, 0.0), (22.0, 0.0), (22.0, 58.0), (0.0, 58.0)],
            &[(0.0, 44.0), (58.0, 44.0), (58.0, 63.0), (0.0, 63.0)],
            &[(32.0, 0.0), (56.0, 0.0), (56.0, 100.0), (32.0, 100.0)],
        ],
    },
    Glyph {
        ch: '5',
        width: 54.0,
        polys: &[
            &[(0.0, 0.0), (54.0, 0.0), (54.0, 20.0), (0.0, 20.0)],
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 58.0), (0.0, 58.0)],
            &[(0.0, 40.0), (46.0, 40.0), (46.0, 59.0), (0.0, 59.0)],
            &[
                (30.0, 40.0),
                (46.0, 40.0),
                (54.0, 48.0),
                (54.0, 92.0),
                (46.0, 100.0),
                (30.0, 100.0),
            ],
            &[(0.0, 80.0), (46.0, 80.0), (46.0, 100.0), (0.0, 100.0)],
            &[(0.0, 72.0), (18.0, 72.0), (18.0, 100.0), (0.0, 100.0)],
        ],
    },
    Glyph {
        ch: '6',
        width: 54.0,
        polys: &[
            &[
                (0.0, 10.0),
                (10.0, 0.0),
                (24.0, 0.0),
                (24.0, 100.0),
                (10.0, 100.0),
                (0.0, 90.0),
            ],
            &[(10.0, 0.0), (54.0, 0.0), (54.0, 20.0), (10.0, 20.0)],
            &[(0.0, 40.0), (46.0, 40.0), (46.0, 59.0), (0.0, 59.0)],
            &[
                (30.0, 40.0),
                (46.0, 40.0),
                (54.0, 48.0),
                (54.0, 92.0),
                (46.0, 100.0),
                (30.0, 100.0),
            ],
            &[(10.0, 80.0), (50.0, 80.0), (50.0, 100.0), (10.0, 100.0)],
        ],
    },
    Glyph {
        ch: '7',
        width: 52.0,
        polys: &[
            &[(0.0, 0.0), (52.0, 0.0), (52.0, 20.0), (0.0, 20.0)],
            &[(28.0, 0.0), (52.0, 0.0), (34.0, 100.0), (10.0, 100.0)],
        ],
    },
    Glyph {
        ch: '8',
        width: 56.0,
        polys: &[
            &[
                (0.0, 8.0),
                (8.0, 0.0),
                (24.0, 0.0),
                (24.0, 100.0),
                (8.0, 100.0),
                (0.0, 92.0),
            ],
            &[(8.0, 0.0), (48.0, 0.0), (48.0, 20.0), (8.0, 20.0)],
            &[(0.0, 40.0), (56.0, 40.0), (56.0, 59.0), (0.0, 59.0)],
            &[(8.0, 80.0), (48.0, 80.0), (48.0, 100.0), (8.0, 100.0)],
            &[
                (32.0, 0.0),
                (48.0, 0.0),
                (56.0, 8.0),
                (56.0, 92.0),
                (48.0, 100.0),
                (32.0, 100.0),
            ],
        ],
    },
    Glyph {
        ch: '9',
        width: 54.0,
        polys: &[
            &[
                (30.0, 0.0),
                (44.0, 0.0),
                (54.0, 10.0),
                (54.0, 90.0),
                (44.0, 100.0),
                (30.0, 100.0),
            ],
            &[(0.0, 0.0), (44.0, 0.0), (44.0, 20.0), (0.0, 20.0)],
            &[
                (0.0, 10.0),
                (10.0, 0.0),
                (24.0, 0.0),
                (24.0, 59.0),
                (0.0, 59.0),
            ],
            &[(0.0, 40.0), (54.0, 40.0), (54.0, 59.0), (0.0, 59.0)],
            &[(0.0, 80.0), (44.0, 80.0), (44.0, 100.0), (0.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'A',
        width: 62.0,
        polys: &[
            &[(0.0, 100.0), (20.0, 0.0), (42.0, 0.0), (24.0, 100.0)],
            &[(20.0, 0.0), (42.0, 0.0), (62.0, 100.0), (38.0, 100.0)],
            &[(14.0, 60.0), (48.0, 60.0), (48.0, 78.0), (14.0, 78.0)],
        ],
    },
    Glyph {
        ch: 'B',
        width: 58.0,
        polys: &[
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
            &[(0.0, 0.0), (46.0, 0.0), (46.0, 18.0), (0.0, 18.0)],
            &[(0.0, 41.0), (50.0, 41.0), (50.0, 59.0), (0.0, 59.0)],
            &[(0.0, 82.0), (50.0, 82.0), (50.0, 100.0), (0.0, 100.0)],
            &[
                (34.0, 0.0),
                (46.0, 0.0),
                (54.0, 8.0),
                (54.0, 42.0),
                (48.0, 50.0),
                (34.0, 50.0),
            ],
            &[
                (36.0, 41.0),
                (50.0, 41.0),
                (58.0, 50.0),
                (58.0, 92.0),
                (50.0, 100.0),
                (36.0, 100.0),
            ],
        ],
    },
    Glyph {
        ch: 'C',
        width: 56.0,
        polys: &[
            &[
                (0.0, 10.0),
                (10.0, 0.0),
                (24.0, 0.0),
                (24.0, 100.0),
                (10.0, 100.0),
                (0.0, 90.0),
            ],
            &[(10.0, 0.0), (56.0, 0.0), (56.0, 20.0), (10.0, 20.0)],
            &[(10.0, 80.0), (56.0, 80.0), (56.0, 100.0), (10.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'D',
        width: 58.0,
        polys: &[
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
            &[(0.0, 0.0), (44.0, 0.0), (44.0, 20.0), (0.0, 20.0)],
            &[(0.0, 80.0), (44.0, 80.0), (44.0, 100.0), (0.0, 100.0)],
            &[
                (34.0, 0.0),
                (44.0, 0.0),
                (58.0, 14.0),
                (58.0, 86.0),
                (44.0, 100.0),
                (34.0, 100.0),
            ],
        ],
    },
    Glyph {
        ch: 'E',
        width: 50.0,
        polys: &[
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
            &[(0.0, 0.0), (50.0, 0.0), (50.0, 20.0), (0.0, 20.0)],
            &[(0.0, 40.0), (44.0, 40.0), (44.0, 59.0), (0.0, 59.0)],
            &[(0.0, 80.0), (50.0, 80.0), (50.0, 100.0), (0.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'F',
        width: 48.0,
        polys: &[
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
            &[(0.0, 0.0), (48.0, 0.0), (48.0, 20.0), (0.0, 20.0)],
            &[(0.0, 40.0), (42.0, 40.0), (42.0, 59.0), (0.0, 59.0)],
        ],
    },
    Glyph {
        ch: 'G',
        width: 58.0,
        polys: &[
            &[
                (0.0, 10.0),
                (10.0, 0.0),
                (24.0, 0.0),
                (24.0, 100.0),
                (10.0, 100.0),
                (0.0, 90.0),
            ],
            &[(10.0, 0.0), (58.0, 0.0), (58.0, 20.0), (10.0, 20.0)],
            &[(10.0, 80.0), (50.0, 80.0), (50.0, 100.0), (10.0, 100.0)],
            &[(30.0, 46.0), (58.0, 46.0), (58.0, 64.0), (30.0, 64.0)],
            &[
                (34.0, 46.0),
                (58.0, 46.0),
                (58.0, 90.0),
                (48.0, 100.0),
                (34.0, 100.0),
            ],
        ],
    },
    Glyph {
        ch: 'H',
        width: 58.0,
        polys: &[
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
            &[(34.0, 0.0), (58.0, 0.0), (58.0, 100.0), (34.0, 100.0)],
            &[(0.0, 40.0), (58.0, 40.0), (58.0, 59.0), (0.0, 59.0)],
        ],
    },
    Glyph {
        ch: 'I',
        width: 24.0,
        polys: &[&[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)]],
    },
    Glyph {
        ch: 'J',
        width: 50.0,
        polys: &[
            &[
                (26.0, 0.0),
                (50.0, 0.0),
                (50.0, 90.0),
                (40.0, 100.0),
                (26.0, 100.0),
            ],
            &[
                (0.0, 70.0),
                (24.0, 70.0),
                (24.0, 80.0),
                (40.0, 80.0),
                (40.0, 100.0),
                (10.0, 100.0),
                (0.0, 90.0),
            ],
        ],
    },
    Glyph {
        ch: 'K',
        width: 60.0,
        polys: &[
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
            &[
                (22.0, 38.0),
                (38.0, 0.0),
                (60.0, 0.0),
                (34.0, 62.0),
                (22.0, 62.0),
            ],
            &[
                (22.0, 48.0),
                (38.0, 44.0),
                (60.0, 100.0),
                (36.0, 100.0),
                (22.0, 64.0),
            ],
        ],
    },
    Glyph {
        ch: 'L',
        width: 48.0,
        polys: &[
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
            &[(0.0, 80.0), (48.0, 80.0), (48.0, 100.0), (0.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'M',
        width: 80.0,
        polys: &[
            &[(0.0, 0.0), (22.0, 0.0), (22.0, 100.0), (0.0, 100.0)],
            &[(58.0, 0.0), (80.0, 0.0), (80.0, 100.0), (58.0, 100.0)],
            &[(0.0, 0.0), (24.0, 0.0), (46.0, 80.0), (34.0, 80.0)],
            &[(56.0, 0.0), (80.0, 0.0), (46.0, 80.0), (34.0, 80.0)],
        ],
    },
    Glyph {
        ch: 'N',
        width: 60.0,
        polys: &[
            &[(0.0, 0.0), (22.0, 0.0), (22.0, 100.0), (0.0, 100.0)],
            &[(38.0, 0.0), (60.0, 0.0), (60.0, 100.0), (38.0, 100.0)],
            &[(0.0, 0.0), (22.0, 0.0), (60.0, 100.0), (38.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'O',
        width: 58.0,
        polys: &[
            &[
                (0.0, 10.0),
                (10.0, 0.0),
                (24.0, 0.0),
                (24.0, 100.0),
                (10.0, 100.0),
                (0.0, 90.0),
            ],
            &[
                (34.0, 0.0),
                (48.0, 0.0),
                (58.0, 10.0),
                (58.0, 90.0),
                (48.0, 100.0),
                (34.0, 100.0),
            ],
            &[(10.0, 0.0), (48.0, 0.0), (48.0, 20.0), (10.0, 20.0)],
            &[(10.0, 80.0), (48.0, 80.0), (48.0, 100.0), (10.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'P',
        width: 56.0,
        polys: &[
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
            &[(0.0, 0.0), (46.0, 0.0), (46.0, 20.0), (0.0, 20.0)],
            &[(0.0, 48.0), (44.0, 48.0), (44.0, 67.0), (0.0, 67.0)],
            &[
                (34.0, 0.0),
                (46.0, 0.0),
                (56.0, 10.0),
                (56.0, 58.0),
                (46.0, 67.0),
                (34.0, 67.0),
            ],
        ],
    },
    Glyph {
        ch: 'Q',
        width: 60.0,
        polys: &[
            &[
                (0.0, 10.0),
                (10.0, 0.0),
                (24.0, 0.0),
                (24.0, 100.0),
                (10.0, 100.0),
                (0.0, 90.0),
            ],
            &[
                (34.0, 0.0),
                (48.0, 0.0),
                (58.0, 10.0),
                (58.0, 90.0),
                (48.0, 100.0),
                (34.0, 100.0),
            ],
            &[(10.0, 0.0), (48.0, 0.0), (48.0, 20.0), (10.0, 20.0)],
            &[(10.0, 80.0), (48.0, 80.0), (48.0, 100.0), (10.0, 100.0)],
            &[(30.0, 70.0), (46.0, 70.0), (60.0, 100.0), (42.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'R',
        width: 58.0,
        polys: &[
            &[(0.0, 0.0), (24.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
            &[(0.0, 0.0), (46.0, 0.0), (46.0, 20.0), (0.0, 20.0)],
            &[(0.0, 48.0), (44.0, 48.0), (44.0, 67.0), (0.0, 67.0)],
            &[
                (34.0, 0.0),
                (46.0, 0.0),
                (56.0, 10.0),
                (56.0, 58.0),
                (46.0, 67.0),
                (34.0, 67.0),
            ],
            &[(26.0, 58.0), (44.0, 58.0), (58.0, 100.0), (36.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'S',
        width: 54.0,
        polys: &[
            &[(8.0, 0.0), (54.0, 0.0), (54.0, 20.0), (8.0, 20.0)],
            &[
                (0.0, 8.0),
                (8.0, 0.0),
                (24.0, 0.0),
                (24.0, 52.0),
                (0.0, 52.0),
            ],
            &[(0.0, 40.0), (46.0, 40.0), (46.0, 59.0), (0.0, 59.0)],
            &[
                (30.0, 40.0),
                (46.0, 40.0),
                (54.0, 48.0),
                (54.0, 92.0),
                (46.0, 100.0),
                (30.0, 100.0),
            ],
            &[(0.0, 80.0), (46.0, 80.0), (46.0, 100.0), (0.0, 100.0)],
            &[(36.0, 0.0), (54.0, 0.0), (54.0, 28.0), (36.0, 28.0)],
            &[(0.0, 72.0), (18.0, 72.0), (18.0, 100.0), (0.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'T',
        width: 60.0,
        polys: &[
            &[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)],
            &[(18.0, 0.0), (42.0, 0.0), (42.0, 100.0), (18.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'U',
        width: 58.0,
        polys: &[
            &[
                (0.0, 0.0),
                (24.0, 0.0),
                (24.0, 100.0),
                (10.0, 100.0),
                (0.0, 90.0),
            ],
            &[
                (34.0, 0.0),
                (58.0, 0.0),
                (58.0, 90.0),
                (48.0, 100.0),
                (34.0, 100.0),
            ],
            &[(10.0, 80.0), (48.0, 80.0), (48.0, 100.0), (10.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'V',
        width: 62.0,
        polys: &[
            &[(0.0, 0.0), (23.0, 0.0), (42.0, 100.0), (20.0, 100.0)],
            &[(39.0, 0.0), (62.0, 0.0), (42.0, 100.0), (20.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'W',
        width: 84.0,
        polys: &[
            &[(0.0, 0.0), (20.0, 0.0), (32.0, 100.0), (14.0, 100.0)],
            &[(33.0, 24.0), (51.0, 24.0), (32.0, 100.0), (14.0, 100.0)],
            &[(33.0, 24.0), (51.0, 24.0), (70.0, 100.0), (52.0, 100.0)],
            &[(64.0, 0.0), (84.0, 0.0), (70.0, 100.0), (52.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'X',
        width: 62.0,
        polys: &[
            &[(0.0, 0.0), (23.0, 0.0), (62.0, 100.0), (39.0, 100.0)],
            &[(39.0, 0.0), (62.0, 0.0), (23.0, 100.0), (0.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'Y',
        width: 62.0,
        polys: &[
            &[(0.0, 0.0), (23.0, 0.0), (42.0, 52.0), (20.0, 52.0)],
            &[(39.0, 0.0), (62.0, 0.0), (42.0, 52.0), (20.0, 52.0)],
            &[(19.0, 46.0), (43.0, 46.0), (43.0, 100.0), (19.0, 100.0)],
        ],
    },
    Glyph {
        ch: 'Z',
        width: 54.0,
        polys: &[
            &[(0.0, 0.0), (54.0, 0.0), (54.0, 20.0), (0.0, 20.0)],
            &[(0.0, 80.0), (54.0, 80.0), (54.0, 100.0), (0.0, 100.0)],
            &[(30.0, 0.0), (54.0, 0.0), (24.0, 100.0), (0.0, 100.0)],
        ],
    },
    Glyph {
        ch: '.',
        width: 24.0,
        polys: &[&[(0.0, 76.0), (24.0, 76.0), (24.0, 100.0), (0.0, 100.0)]],
    },
    Glyph {
        ch: '\'',
        width: 20.0,
        polys: &[&[(2.0, 0.0), (20.0, 0.0), (14.0, 34.0), (4.0, 34.0)]],
    },
    Glyph {
        ch: ' ',
        width: 26.0,
        polys: &[],
    },
];

fn glyph(ch: char) -> Option<&'static Glyph> {
    GLYPHS.iter().find(|g| g.ch == ch)
}

/// Meat Grinder's letter hash (its `zones.js`) to [0, 1): the fraction of
/// sin(i × 127.1 + k × 311.7) × 43758.5453, the sine from libm so it's the same everywhere.
pub fn hash(i: i64, k: i64) -> f64 {
    let v = math::sin(i as f64 * 127.1 + k as f64 * 311.7) * 43758.5453;
    v - v.floor()
}

/// A steady number for a line of text, from its UTF-16 units: the same text, the same cut.
pub fn line_seed(text: &str) -> i64 {
    let mut s: i64 = 7;
    for unit in text.encode_utf16() {
        s = (s * 31 + unit as i64) % 100_003;
    }
    s
}

/// One stroke, its edges broken into runs at most `step` long and each point nudged off true.
fn roughen(poly: &[(f64, f64)], seed: i64, lettering: &Lettering) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut n: i64 = 0;
    for (i, &(x0, y0)) in poly.iter().enumerate() {
        let (x1, y1) = poly[(i + 1) % poly.len()];
        let length = math::sqrt((x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0));
        let runs = ((length / lettering.step).ceil() as i64).max(1);
        for k in 0..runs {
            let u = k as f64 / runs as f64;
            out.push((
                x0 + (x1 - x0) * u + (2.0 * hash(seed + n, 1) - 1.0) * lettering.rough,
                y0 + (y1 - y0) * u + (2.0 * hash(seed + n, 2) - 1.0) * lettering.rough,
            ));
            n += 1;
        }
    }
    out
}

/// A laid-out letter: its character as given, its left edge and width, and its roughed strokes
/// in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct CutLetter {
    pub ch: char,
    pub x: f64,
    pub width: f64,
    pub polys: Vec<Vec<(f64, f64)>>,
}

/// A line of cut letters centered on (0, 0), in pixels, at `size`; `replaced` lists the
/// characters there's no glyph for (drawn as spaces).
#[derive(Clone, Debug, PartialEq)]
pub struct CutLine {
    pub width: f64,
    pub size: f64,
    pub letters: Vec<CutLetter>,
    pub replaced: Vec<char>,
}

/// `text` cut at `size` pixels (its cap height `lettering.cap` of it), centered on (0, 0).
/// Lowercase letters are cut as capitals; characters without a glyph as spaces.
pub fn cut_line(text: &str, size: f64, lettering: &Lettering) -> CutLine {
    let k = size * lettering.cap / 100.0;
    let space = glyph(' ').expect("a space glyph");
    let mut replaced = Vec::new();
    let glyphs: Vec<(char, &Glyph)> = text
        .chars()
        .map(|ch| {
            let found = glyph(ch).or_else(|| glyph(ch.to_ascii_uppercase()));
            if found.is_none() {
                replaced.push(ch);
            }
            (ch, found.unwrap_or(space))
        })
        .collect();
    let widths: f64 = glyphs.iter().map(|(_, g)| g.width).sum();
    let gaps = glyphs.len().saturating_sub(1) as f64;
    let width = (widths + lettering.tracking * gaps) * k;
    let line = line_seed(text);
    let mut left = -width / 2.0;
    let letters = glyphs
        .iter()
        .enumerate()
        .map(|(i, &(ch, g))| {
            let seed = line * 37 + i as i64 * 1009;
            // Off true: turned a touch about its middle, and lifted or dropped a little.
            let tilt = (2.0 * hash(seed, 3) - 1.0) * lettering.tilt;
            let lift = (2.0 * hash(seed, 4) - 1.0) * lettering.lift;
            let (c, s) = (math::cos(tilt), math::sin(tilt));
            let cx = g.width / 2.0;
            let polys = g
                .polys
                .iter()
                .enumerate()
                .map(|(j, poly)| {
                    roughen(poly, seed + j as i64 * 97, lettering)
                        .into_iter()
                        .map(|(x, y)| {
                            let (dx, dy) = (x - cx, y - 50.0);
                            (
                                left + (cx + dx * c - dy * s) * k,
                                (dx * s + dy * c + lift) * k,
                            )
                        })
                        .collect()
                })
                .collect();
            let letter = CutLetter {
                ch,
                x: left,
                width: g.width * k,
                polys,
            };
            left += (g.width + lettering.tracking) * k;
            letter
        })
        .collect();
    CutLine {
        width,
        size,
        letters,
        replaced,
    }
}

/// [`cut_line`], shrunk just enough to be no wider than `max_width`.
pub fn fit_line(text: &str, size: f64, max_width: f64, lettering: &Lettering) -> CutLine {
    let line = cut_line(text, size, lettering);
    if line.width > max_width {
        cut_line(text, size * max_width / line.width, lettering)
    } else {
        line
    }
}

/// The lowest edge of `letter` straight down `x` (pixels, as laid out), or none where `x`
/// misses it.
pub fn bottom_at(letter: &CutLetter, x: f64) -> Option<f64> {
    let mut bottom: Option<f64> = None;
    for poly in &letter.polys {
        for (i, &(x0, y0)) in poly.iter().enumerate() {
            let (x1, y1) = poly[(i + 1) % poly.len()];
            if x < x0.min(x1) || x > x0.max(x1) || x0 == x1 {
                continue;
            }
            let y = y0 + (y1 - y0) * (x - x0) / (x1 - x0);
            bottom = Some(bottom.map_or(y, |b| b.max(y)));
        }
    }
    bottom
}

/// Meat Grinder's poster stack behind a line: a drop shadow `shadow` pixels down and right in
/// `shadow_color`, and a copy `offset_share` of the way to it in `offset_color`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stack {
    pub shadow: f64,
    pub shadow_color: Color,
    pub offset_color: Color,
    pub offset_share: f64,
}

impl Stack {
    /// The offset copy halfway, as Meat Grinder's `lettering.offsetShare`.
    pub fn new(shadow: f64, shadow_color: Color, offset_color: Color) -> Stack {
        Stack {
            shadow,
            shadow_color,
            offset_color,
            offset_share: 0.5,
        }
    }
}

impl CutLine {
    /// The line as a shape in its own pixels: the stack's shadow and offset copies when given,
    /// then the letters in `color`, each a non-zero fill of every stroke.
    pub fn to_shape(&self, color: Color, stack: Option<Stack>) -> Shape {
        let layer = |d: f64, color: Color| {
            let mut path = Path::new();
            for poly in self.letters.iter().flat_map(|l| &l.polys) {
                let points: Vec<(f32, f32)> = poly
                    .iter()
                    .map(|&(x, y)| ((x + d) as f32, (y + d) as f32))
                    .collect();
                path.extend(&Path::polygon(&points));
            }
            Part::fill(path, Paint::Solid(color))
        };
        let mut parts = Vec::new();
        if let Some(s) = stack {
            parts.push(layer(s.shadow, s.shadow_color));
            parts.push(layer(s.shadow * s.offset_share, s.offset_color));
        }
        parts.push(layer(0.0, color));
        Shape { parts, pen: None }
    }
}
