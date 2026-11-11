//! The glassworks: its camera path, its layout and its setup (`docs/design/gi-proof-level.md`).
//! Pixel checks wait for the owner's review of its look; it holds no goldens.

use engine_render::gi::{GiNodeKind, Occlusion};
use engine_render::light::Light;
use engine_render::scene::Visual;
use glassworks::{BIG_STONE, HALL_SLABS, RAFT_HALF, RAFT_STONE, SLAB_LEG_HALF};
use glassworks::{
    CISTERN, COLOUR_ROOM_START, FURNACE, FURNACE_LIGHT, HOLD, PAN, PATH_LENGTH, PLASTER_LAYER,
    POOL, SCREEN_WALL, SCREENS, SKYLIGHTS, VIEWPORT, WALL_BRICK, WALL_LAYER, WATER_DEPTH,
    camera_at, ceiling_at, floor_at, gi, groups, hold_time, level, raft_at,
};

#[test]
fn the_camera_holds_each_screen_and_pans_smoothly_between() {
    assert_eq!(PATH_LENGTH, 4.0 * HOLD + 3.0 * PAN);
    for (k, x) in SCREENS.iter().enumerate() {
        assert_eq!(camera_at(hold_time(k)), (*x, 0.0), "screen {k}");
        // Held for the whole hold.
        let start = k as f64 * (HOLD + PAN);
        assert_eq!(camera_at(start + 0.01).0, *x);
        assert_eq!(camera_at(start + HOLD - 0.01).0, *x);
    }
    // Continuous: no step bigger than a fast pan's, 1/60 s apart, all the way round but the wrap.
    let mut last = camera_at(0.0).0;
    let mut t = 1.0 / 60.0;
    while t < PATH_LENGTH {
        let x = camera_at(t).0;
        assert!((x - last).abs() < 8.0, "at {t}: {last} to {x}");
        last = x;
        t += 1.0 / 60.0;
    }
}

#[test]
fn the_rooms_stand_where_the_design_puts_them() {
    // The skylights open the hall's ceiling; the floor steps down to the hall's pool and the cistern.
    for (x0, x1) in SKYLIGHTS {
        assert!(x0 < x1 && x1 < SCREENS[0] + 480.0 && x0 > SCREENS[0] - 480.0);
    }
    assert!(floor_at(SCREENS[0]) > floor_at(SCREENS[1]));
    assert!(floor_at(SCREENS[3]) > floor_at(SCREENS[2]));
    assert!(ceiling_at(0.0) < floor_at(0.0) - 300.0);
    // The furnace on its screen, the raft on the cistern's water, inside it.
    assert!(FURNACE.0 > SCREENS[2] - 480.0 && FURNACE.1 < SCREENS[2] + 480.0);
    for t in [0.0, 3.0, 11.0, 30.0] {
        let (x, y) = raft_at(t);
        assert!(x > CISTERN.0 + 60.0 && x < CISTERN.1 - 60.0, "raft at {x}");
        assert!((y - CISTERN.2).abs() < 8.0);
    }
}

#[test]
fn the_level_has_what_each_screen_proves() {
    let scene = level((0.0, 0.0), 1.0, 5.0);
    let frame = scene.frame(1.0, VIEWPORT);
    let items = &frame.world.items;
    // Media and glass natively; on the web the dust rays carry no density.
    let native = !cfg!(target_arch = "wasm32");
    let dusty = items
        .iter()
        .filter(|i| matches!(i.visual, Visual::Light(Light::Ray(r)) if r.density > 0.0))
        .count();
    assert_eq!(
        dusty,
        if native { 2 } else { 0 },
        "a dusty shaft through each skylight"
    );
    let beams = items
        .iter()
        .filter(|i| matches!(i.visual, Visual::Ray(_)))
        .count();
    assert_eq!(
        beams,
        SKYLIGHTS.len(),
        "a beam in the air through each skylight"
    );
    let glass = items
        .iter()
        .filter(|i| {
            i.gi.is_some_and(|g| g.kind == GiNodeKind::Occluder(Occlusion::Transmittance))
                && i.gi
                    .is_some_and(|g| g.albedo.is_some() || g.height.is_none())
        })
        .count();
    assert!(
        glass >= 3 + 32,
        "the stained glass's 3 panes and the racks' bottles: {glass}"
    );
    let emitters = items
        .iter()
        .filter(|i| {
            i.gi.is_some_and(|g| matches!(g.kind, GiNodeKind::Emitter(_)))
        })
        .count();
    assert_eq!(
        emitters, 2,
        "the furnace's mouth and the gather of hot glass"
    );
    let points = items
        .iter()
        .filter(|i| matches!(i.visual, Visual::Light(Light::Point(_))))
        .count();
    assert_eq!(
        points, 5,
        "the furnace's light and port, the gather, the lantern and the cistern's lamp; daylight is GI's sky"
    );
    // The lantern drifts with the raft.
    let lantern_x = |t: f64| {
        level((0.0, 0.0), 1.0, t)
            .frame(1.0, VIEWPORT)
            .world
            .items
            .iter()
            .filter(|i| matches!(i.visual, Visual::Light(Light::Point(_))))
            .map(|i| i.transform.m[4])
            .fold(f64::MIN, f64::max)
    };
    assert_ne!(lantern_x(1.0), lantern_x(9.0));
}

#[test]
fn the_setup_is_valid() {
    let checked = engine_render::groups::validate(&groups()).unwrap();
    assert_eq!(checked.len(), 4);
    let settings = gi(engine_render::gi::GiPreset::Medium);
    assert_eq!(settings.check(), Ok(()));
    // The back wall and the playfield have GI; the playfield's lights reach the back wall.
    assert_eq!(
        (settings.domains[0].first, settings.domains[0].last),
        (1, 2)
    );
    let reach = settings.domains[0].injections[0];
    assert_eq!((reach.from, reach.to), (2, 1));
    assert!(reach.gap > 0.0);
    assert!(reach.strength > 0.0 && reach.strength <= 1.0);
    // Its emitting art on the back wall's plane far lower than its lights across the gap.
    assert!(reach.art > 0.0 && reach.art < reach.strength / 10.0);
    // The back wall's own domain runs coarser than the game's preset.
    assert_eq!(
        settings.domains[0].caps,
        vec![(1, glassworks::BACK_WALL_GI)]
    );
    // It skips its cascades: its art is under the threshold.
    assert_eq!(
        settings.domains[0].skip_below(1),
        Some(glassworks::BACK_WALL_SKIP)
    );
    assert!(reach.art < glassworks::BACK_WALL_SKIP);
}

#[test]
fn the_halls_brick_meets_the_colour_rooms_plaster_with_no_gap() {
    // The version 5 review: the last tile was dropped, leaving the back wall showing through.
    let scene = level((0.0, 0.0), 1.0, 5.0);
    let frame = scene.frame(1.0, VIEWPORT);
    let right = frame
        .world
        .items
        .iter()
        .filter(|i| i.layer == WALL_LAYER && i.transform.m[4] < COLOUR_ROOM_START)
        .map(|i| i.transform.m[4] + WALL_BRICK)
        .fold(f64::MIN, f64::max);
    assert!(
        (right - COLOUR_ROOM_START).abs() < 1e-9,
        "the hall's brick ends at {right}"
    );
}

#[test]
fn the_playfield_wall_stands_over_the_hall_and_the_colour_room_only() {
    // Owner's choice (Nov 9): shafts and tinted pools land on the playfield's own wall; behind the
    // furnace and the cistern the back group is the wall, so the lantern reaches it across depth.
    let scene = level((0.0, 0.0), 1.0, 5.0);
    let frame = scene.frame(1.0, VIEWPORT);
    let xs: Vec<f64> = frame
        .world
        .items
        .iter()
        .filter(|i| i.layer == WALL_LAYER)
        .map(|i| i.transform.m[4])
        .collect();
    assert!(!xs.is_empty(), "the playfield has its wall");
    assert!(
        xs.iter().all(|x| x + WALL_BRICK <= COLOUR_ROOM_START),
        "brick only over the hall"
    );
    assert!(COLOUR_ROOM_START < SCREEN_WALL.0);
    // The colour room's plaster, one piece, up to the stained-glass screen.
    let plaster = frame
        .world
        .items
        .iter()
        .filter(|i| i.layer == PLASTER_LAYER)
        .count();
    assert_eq!(plaster, 1, "the colour room's plaster");
    assert!(
        xs.iter().any(|x| *x < SCREENS[0]),
        "it reaches into the hall"
    );
}

#[test]
fn the_furnace_light_reaches_the_colour_room_through_gis_margin() {
    // GI's domain is the view and a margin each side, and lights fade in across the margin; one
    // beyond it adds nothing. At the colour room's hold the furnace's light must be on screen or at
    // least half faded in, with the stained-glass screen in view.
    for preset in [
        engine_render::gi::GiPreset::Medium,
        engine_render::gi::GiPreset::High,
    ] {
        let margin = preset.quality().margin as f64 * VIEWPORT.0;
        let right = SCREENS[1] + VIEWPORT.0 / 2.0;
        assert!(
            FURNACE_LIGHT.0 < right + margin / 2.0,
            "{preset:?}: the furnace light at {} past {}",
            FURNACE_LIGHT.0,
            right + margin / 2.0
        );
        assert!(SCREEN_WALL.1 < right && SCREEN_WALL.0 > SCREENS[1] - VIEWPORT.0 / 2.0);
    }
}

#[test]
fn a_web_page_can_start_at_a_held_view_with_gi_off() {
    // `cargo xtask web-shots` loads the page with a query per held view.
    use glassworks::host::Glassworks;
    let game = Glassworks::from_query("?hold=2&gi=0");
    assert_eq!(game.path_time(), hold_time(2));
    assert!(game.paused() && !game.gi_on());
    let plain = Glassworks::from_query("");
    assert_eq!(plain.path_time(), 0.0);
    assert!(!plain.paused() && plain.gi_on());
    // Out of range or unknown: ignored.
    let odd = Glassworks::from_query("?hold=9&gi=maybe&x=1");
    assert!(!odd.paused() && odd.gi_on());
}

#[test]
fn the_blowpipe_rests_on_a_stand_on_the_floor() {
    // Grounding (docs/demo-checklist.md item 1): the pipe lies above the floor, along its length
    // where the stand holds it, on the furnace's screen.
    use glassworks::{PIPE_AT, PIPE_STAND_AT};
    let stand = PIPE_AT.0 + PIPE_STAND_AT;
    assert!(floor_at(stand) - PIPE_AT.1 > 20.0, "room for a stand");
    const {
        assert!(
            PIPE_STAND_AT > 0.0 && PIPE_STAND_AT < 190.0,
            "under the pipe"
        )
    };
    assert!(stand > SCREENS[2] - 480.0 && stand < FURNACE.0);
}

#[test]
fn coloured_bounce_is_staged_out_of_the_fires_direct_light() {
    // The kiln wall stands right of the furnace and its light, short of the ceiling; the glazed
    // ceiling spans it, inside the furnace's screen; a ray from the fire to the corner behind
    // the wall hits the wall, and one to the glazed ceiling passes over it.
    use glassworks::{FURNACE_LIGHT, GLAZED_CEILING, KILN_WALL_AT, KILN_WALL_GAP};
    let top = ceiling_at(KILN_WALL_AT) + KILN_WALL_GAP;
    assert!(KILN_WALL_AT > FURNACE.1 && KILN_WALL_AT < SCREENS[2] + 480.0);
    let at_wall = |to: (f64, f64)| {
        let t = (KILN_WALL_AT - FURNACE_LIGHT.0) / (to.0 - FURNACE_LIGHT.0);
        FURNACE_LIGHT.1 + t * (to.1 - FURNACE_LIGHT.1)
    };
    for corner in [
        (KILN_WALL_AT + 80.0, floor_at(KILN_WALL_AT) - 20.0),
        (KILN_WALL_AT + 120.0, top + 30.0),
    ] {
        assert!(at_wall(corner) > top, "the wall shades {corner:?}");
    }
    let glaze = (
        GLAZED_CEILING.0 + GLAZED_CEILING.1 / 2.0,
        ceiling_at(GLAZED_CEILING.0),
    );
    assert!(
        at_wall(glaze) < top,
        "the fire reaches the glaze over the wall"
    );
    assert!(
        GLAZED_CEILING.0 - GLAZED_CEILING.1 < KILN_WALL_AT
            && GLAZED_CEILING.0 + GLAZED_CEILING.1 > KILN_WALL_AT
    );
}

#[test]
fn the_flythrough_follows_the_camera_path_once_at_60_a_second() {
    use glassworks::{flythrough_at, flythrough_frames};
    assert_eq!(flythrough_frames(), 2340);
    assert_eq!(flythrough_at(0), (camera_at(0.0), 0.0));
    // Each held view is in it.
    for (k, x) in SCREENS.iter().enumerate() {
        let frame = (hold_time(k) * 60.0).round() as usize;
        assert_eq!(flythrough_at(frame).0, (*x, 0.0));
    }
    // Frames are 1/60 s apart.
    let (_, a) = flythrough_at(100);
    let (_, b) = flythrough_at(101);
    assert!((b - a - 1.0 / 60.0).abs() < 1e-9);
}

#[test]
fn the_lantern_crosses_the_cistern_during_its_hold() {
    // Q8 needs the light moving while the camera holds: across the hold the raft drifts at least
    // 300 units.
    let start = hold_time(3) - HOLD / 2.0;
    let xs: Vec<f64> = (0..=60)
        .map(|k| raft_at(start + HOLD * k as f64 / 60.0).0)
        .collect();
    let spread =
        xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
    assert!(spread > 300.0, "the raft drifts {spread} during the hold");
}

#[test]
fn the_hall_pool_and_the_cistern_mirror_from_their_surfaces() {
    // `docs/spec/water.md`: a water node over each, its top edge on the surface, spanning the
    // water, on the playfield's group so the hall and the raft's lantern reflect.
    let scene = level((0.0, 0.0), 1.0, 5.0);
    let frame = scene.frame(1.0, VIEWPORT);
    let mut waters: Vec<_> = frame
        .world
        .items
        .iter()
        .filter_map(|i| match i.visual {
            Visual::Water(w) => Some((w, i.transform.apply((0.0, 0.0)), i.layer)),
            _ => None,
        })
        .collect();
    waters.sort_by(|a, b| a.1.0.total_cmp(&b.1.0));
    assert_eq!(waters.len(), 2, "the hall's pool and the cistern");
    let play = &groups()[2];
    for ((water, corner, layer), (from, to, surface)) in waters.into_iter().zip([POOL, CISTERN]) {
        assert_eq!(water.check(), Ok(()));
        assert_eq!(corner, (from, surface), "its top edge on the surface");
        assert_eq!(water.size, (to - from, WATER_DEPTH));
        assert!(play.layers.contains(&layer), "on the playfield's group");
    }
}

#[test]
fn wet_stone_glosses_and_glints_catch_the_light_on_glass_and_water() {
    // `docs/spec/glints.md`: every stone glossy, a glint on each bottle and along both waters.
    let scene = level((0.0, 0.0), 1.0, 5.0);
    let frame = scene.frame(1.0, VIEWPORT);
    let items = &frame.world.items;
    let glossy = items.iter().filter(|i| i.gloss.is_some()).count();
    assert!(glossy >= 2, "the cistern's two stones at least: {glossy}");
    for item in items.iter().filter(|i| i.gloss.is_some()) {
        assert_eq!(item.gloss.unwrap().check(), Ok(()));
    }
    let glints: Vec<_> = items
        .iter()
        .filter_map(|i| match i.visual {
            Visual::Glint(g) => Some((g, i.transform.apply((0.0, 0.0)))),
            _ => None,
        })
        .collect();
    for (g, _) in &glints {
        assert_eq!(g.check(), Ok(()));
    }
    let on_water = |(from, to, surface): (f64, f64, f64)| {
        glints
            .iter()
            .filter(|(_, (x, y))| *x >= from && *x <= to && (y - surface).abs() < 2.0)
            .count()
    };
    assert!(
        on_water(POOL) >= 5,
        "along the hall's pool: {}",
        on_water(POOL)
    );
    assert!(
        on_water(CISTERN) >= 3,
        "along the cistern: {}",
        on_water(CISTERN)
    );
    assert!(
        glints.len() >= 32 + 8,
        "a glint per bottle and the water's: {}",
        glints.len()
    );
    // None on what stands in the water or floats on it (the version 5 review): the slabs'
    // pedestals, the two stones out of the cistern, and the raft where it is.
    let raft = raft_at(5.0).0;
    let mut props: Vec<(f64, f64)> = HALL_SLABS
        .iter()
        .map(|(x, _)| (x - SLAB_LEG_HALF, x + SLAB_LEG_HALF))
        .collect();
    props.extend([
        (raft - RAFT_HALF, raft + RAFT_HALF),
        (
            RAFT_STONE.0 - RAFT_STONE.1 / 2.0,
            RAFT_STONE.0 + RAFT_STONE.1 / 2.0,
        ),
        (
            BIG_STONE.0 - BIG_STONE.1 / 2.0,
            BIG_STONE.0 + BIG_STONE.1 / 2.0,
        ),
    ]);
    for (_, (x, y)) in &glints {
        let on_a_surface = [POOL, CISTERN]
            .iter()
            .any(|(from, to, s)| *x >= *from && *x <= *to && (y - s).abs() < 2.0);
        if on_a_surface {
            assert!(
                !props.iter().any(|(a, b)| x > a && x < b),
                "a water glint at {x} sits on a prop"
            );
        }
    }
}

#[test]
fn the_raft_never_drifts_into_the_stone_beside_it() {
    // The version 5 review: the raft and its lantern passed through the pale stone.
    for k in 0..=2000 {
        let x = raft_at(k as f64 * PATH_LENGTH / 2000.0).0;
        assert!(
            x + RAFT_HALF < RAFT_STONE.0 - RAFT_STONE.1 / 2.0,
            "the raft reaches {} at {x}",
            x + RAFT_HALF
        );
    }
}

#[test]
fn daylight_and_the_furnace_cast_shafts_from_the_air_in_front_of_the_walls() {
    // `docs/spec/shafts.md`: a shaft under each skylight and one at the furnace's light, on a
    // layer in front of the playfield's walls (which mustn't cut them) and behind the glass.
    let scene = level((0.0, 0.0), 1.0, 5.0);
    let frame = scene.frame(1.0, VIEWPORT);
    let shafts: Vec<_> = frame
        .world
        .items
        .iter()
        .filter_map(|i| match i.visual {
            Visual::Shaft(s) => Some((s, i.layer, i.transform.apply((0.0, 0.0)))),
            _ => None,
        })
        .collect();
    assert_eq!(shafts.len(), SKYLIGHTS.len() + 1);
    for (s, layer, (x, _)) in &shafts {
        assert_eq!(s.check(), Ok(()));
        assert!(
            *layer > WALL_LAYER,
            "in front of the walls (the plaster is behind them)"
        );
        let under = SKYLIGHTS.iter().any(|(a, b)| x >= a && x <= b);
        assert!(under || (*x - FURNACE_LIGHT.0).abs() < 1e-9, "at {x}");
    }
}
