//! Track B2, B3 and B5 shown (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan"), in
//! the same time-lapse panels as track C's:
//!
//! - **c11:** a one-way ledge, risen through and stood on (teal), and dropped through (red);
//! - **c12:** a lift carrying a rider and pushing a crate; **c13:** a crate squished on a wall;
//! - **c14:** corner correction, off (red) and on (teal); **c15:** the ledge climb-up, off and on;
//! - **c16:** a plain wall clung to (teal), a no-cling one not (red); **c17:** running on plain
//!   ground (teal) and on ice (red); **c18:** walking over thorns, a hazard.
//!
//! Special solids are drawn over in their own colours (mine): a one-way plank tan, a lift violet,
//! a crate brown, a no-cling wall slate blue, ice pale blue, thorns red.

use engine_core::vec::IVec2;
use engine_physics::{Actor, SolidBox, SolidId, Solids, Surface};
use engine_platformer::{Controls, Event, Motion, Powers, Tuning, read_tuning};
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::renderer::Renderer;

use crate::{
    BODY, DT, FLOOR, Panel, RED, TEAL, TUNING, Trail, b, body_at, bounds, draw, feet_of, room, run,
    tuning,
};

const PLANK: [f32; 4] = [0.68, 0.46, 0.2, 1.0];
const LIFT: [f32; 4] = [0.35, 0.25, 0.6, 1.0];
const CRATE: [f32; 4] = [0.45, 0.25, 0.08, 1.0];
const SLATE: [f32; 4] = [0.12, 0.18, 0.4, 1.0];
const ICE: [f32; 4] = [0.55, 0.8, 0.95, 1.0];
const THORNS: [f32; 4] = [0.6, 0.03, 0.03, 1.0];

fn with(extra: &str) -> Tuning {
    read_tuning(&format!("{TUNING}\n{extra}\n")).expect("the tuning reads")
}

/// A box drawn over in `color`.
fn paint(panel: &mut Panel, aabb: engine_physics::Aabb, color: Color, layer: i32) {
    panel.rect(
        (aabb.pos.x as f64, aabb.pos.y as f64),
        (aabb.size.x as f64, aabb.size.y as f64),
        color,
        layer,
    );
}

fn handle(solids: &Solids, id: u32) -> engine_physics::SolidHandle {
    solids.handle(SolidId(id)).expect("a live box")
}

fn clung(trail: &Trail) -> bool {
    trail
        .events
        .iter()
        .any(|(_, e)| matches!(e, Event::Clung(_)))
}

/// A body stood with its feet at `feet`, x `x`.
fn body_on(x: f64, feet: i32) -> (Motion, Actor) {
    let (m, mut a) = body_at(x);
    a.pos.y = feet - BODY.1 as i32;
    (m, a)
}

/// Track B's panels, after track C's.
pub(crate) async fn shots(
    gpu: &Gpu,
    renderer: &mut Renderer,
    each: &mut impl FnMut(String, Vec<u8>) -> Result<(), String>,
    notice: &mut impl FnMut(String),
) -> Result<(), String> {
    let t = tuning();
    let none = Powers::default();

    // c11: a one-way ledge, 160 above the floor.
    let mut ledged = room(vec![b(200, FLOOR - 160, 400, 20)]);
    ledged.set_one_way(handle(&ledged, 1), true);
    let up = run(
        body_at(300.0),
        none,
        &ledged,
        90,
        |step, _: &Motion| Controls {
            jump_pressed: step == 4,
            jump_held: (4..40).contains(&step),
            ..Controls::default()
        },
        None,
        &t,
    );
    let down = run(
        body_on(470.0, FLOOR - 160),
        none,
        &ledged,
        70,
        |step, _: &Motion| Controls {
            jump_pressed: step == 10,
            jump_held: step == 10,
            climb: if step == 10 { 1.0 } else { 0.0 },
            ..Controls::default()
        },
        None,
        &t,
    );
    notice(format!(
        "one-way: rose through and stood on it at {:.0}; dropped through to {:.0}",
        up.feet.last().unwrap().1,
        down.feet.last().unwrap().1
    ));
    let mut panel = Panel::new(&ledged, bounds(&[&up, &down], &[]));
    paint(
        &mut panel,
        ledged.box_of(handle(&ledged, 1)).unwrap().aabb,
        rgba(PLANK),
        1,
    );
    panel.trail(&down, RED, 6);
    panel.trail(&up, TEAL, 6);
    each("c11-one-way".into(), draw(gpu, renderer, panel).await?)?;

    // c12: a lift at the floor, going right 160 then up 120, a rider on it and a crate in its way.
    let mut lifted = room(Vec::new());
    let lift = lifted.add_box(SolidBox {
        aabb: engine_physics::Aabb::new(IVec2::new(0, FLOOR - 50), IVec2::new(200, 20)),
        layer: 1,
        height: None,
    });
    let (mut m, mut rider) = body_on(70.0, FLOOR - 50);
    let mut crate_box = Actor::new(IVec2::new(300, FLOOR - 60), IVec2::new(60, 60), 1, u32::MAX);
    let mut trail = Trail {
        feet: vec![feet_of(&rider)],
        events: Vec::new(),
    };
    let start = (rider.pos, crate_box.pos);
    let mut lifts = Vec::new();
    let mut crates = Vec::new();
    for step in 0..140 {
        let by = if step < 80 {
            IVec2::new(2, 0)
        } else {
            IVec2::new(0, -2)
        };
        lifted.move_solid(lift, by, &mut [&mut rider, &mut crate_box]);
        m.step(&mut rider, &Controls::default(), none, &t, &lifted, DT);
        crate_box.move_y(4.0, &lifted);
        trail.feet.push(feet_of(&rider));
        if step % 20 == 0 {
            lifts.push(lifted.box_of(lift).unwrap().aabb);
            crates.push(crate_box.aabb());
        }
    }
    let top = lifted.box_of(lift).unwrap().aabb.pos.y;
    notice(format!(
        "lift: {}, carried {} across and {} up; the crate pushed {} across",
        if rider.pos.y + rider.size.y == top {
            "the rider still riding"
        } else {
            "the rider fell off"
        },
        rider.pos.x - start.0.x,
        start.0.y - rider.pos.y,
        crate_box.pos.x - start.1.x
    ));
    let mut panel = Panel::new(&lifted, bounds(&[&trail], &[(560.0, 1000.0)]));
    for (k, aabb) in lifts.iter().enumerate() {
        let alpha = 0.2 + 0.5 * k as f32 / lifts.len() as f32;
        paint(&mut panel, *aabb, Color::linear(0.35, 0.25, 0.6, alpha), 1);
    }
    for (k, aabb) in crates.iter().enumerate() {
        let alpha = 0.2 + 0.5 * k as f32 / crates.len() as f32;
        paint(&mut panel, *aabb, Color::linear(0.45, 0.25, 0.08, alpha), 1);
    }
    paint(&mut panel, lifted.box_of(lift).unwrap().aabb, rgba(LIFT), 2);
    paint(&mut panel, crate_box.aabb(), rgba(CRATE), 2);
    panel.trail(&trail, TEAL, 20);
    each("c12-lift".into(), draw(gpu, renderer, panel).await?)?;

    // c13: the lift pushes a crate into a wall; squished, it stops (the game's choice here).
    let mut walled = room(vec![b(500, FLOOR - 400, 100, 400)]);
    let lift = walled.add_box(SolidBox {
        aabb: engine_physics::Aabb::new(IVec2::new(0, FLOOR - 50), IVec2::new(200, 20)),
        layer: 1,
        height: None,
    });
    let mut crate_box = Actor::new(IVec2::new(300, FLOOR - 60), IVec2::new(60, 60), 1, u32::MAX);
    let mut squished = None;
    let mut lifts = Vec::new();
    for step in 0..120 {
        if !walled
            .move_solid(lift, IVec2::new(3, 0), &mut [&mut crate_box])
            .is_empty()
        {
            squished = Some(step);
            break;
        }
        if step % 10 == 0 {
            lifts.push(walled.box_of(lift).unwrap().aabb);
        }
    }
    notice(format!(
        "squish: {}",
        squished.map_or("nothing squished".into(), |s| format!(
            "the crate squished at step {s} against the wall"
        ))
    ));
    let mut panel = Panel::new(&walled, ((-60.0, 600.0), (640.0, 1000.0)));
    for (k, aabb) in lifts.iter().enumerate() {
        let alpha = 0.2 + 0.5 * k as f32 / lifts.len() as f32;
        paint(&mut panel, *aabb, Color::linear(0.35, 0.25, 0.6, alpha), 1);
    }
    paint(&mut panel, walled.box_of(lift).unwrap().aabb, rgba(LIFT), 2);
    paint(&mut panel, crate_box.aabb(), rgba(THORNS), 3);
    each("c13-squish".into(), draw(gpu, renderer, panel).await?)?;

    // c14: a ceiling whose corner overlaps the body by 4; corner correction off (red, the left
    // ceiling) and on (8, teal, the same ceiling 600 to the right).
    let ceiled = room(vec![b(152, 700, 300, 60), b(752, 700, 300, 60)]);
    let jump = |step: usize, _: &Motion| Controls {
        jump_pressed: step == 4,
        jump_held: (4..40).contains(&step),
        ..Controls::default()
    };
    let off = run(body_at(100.0), none, &ceiled, 60, jump, None, &t);
    let on = run(
        body_at(700.0),
        none,
        &ceiled,
        60,
        jump,
        None,
        &with("corner_correction = 8"),
    );
    let head = |tr: &Trail| tr.feet.iter().map(|f| f.1).fold(f64::MAX, f64::min) - BODY.1;
    let nudged = 700.0 + BODY.0 / 2.0 - on.feet.last().unwrap().0;
    notice(format!(
        "corner: off, the head stopped at {:.0}; on, nudged {nudged:.0} and {}",
        head(&off),
        if head(&on) < 700.0 {
            "rose past"
        } else {
            "stopped too"
        }
    ));
    let mut panel = Panel::new(&ceiled, bounds(&[&off, &on], &[(1060.0, 600.0)]));
    panel.trail(&off, RED, 6);
    panel.trail(&on, TEAL, 6);
    each("c14-corner".into(), draw(gpu, renderer, panel).await?)?;

    // c15: a ledge 12 above the jump's best; the climb-up off and on (16).
    let ledge = room(vec![b(300, 730, 600, 270)]);
    let leap = |step: usize, _: &Motion| Controls {
        run: 1.0,
        jump_pressed: step == 0,
        jump_held: true,
        ..Controls::default()
    };
    let off = run(body_at(100.0), none, &ledge, 90, leap, None, &t);
    let on = run(
        body_at(100.0),
        none,
        &ledge,
        90,
        leap,
        None,
        &with("ledge_climb = 16"),
    );
    let end = |tr: &Trail| tr.feet.last().unwrap().1;
    notice(format!(
        "climb: off, {}; on, climbed onto the ledge at {:.0}",
        if end(&off) == FLOOR as f64 {
            "back on the floor"
        } else {
            "not on the floor"
        },
        end(&on)
    ));
    let mut panel = Panel::new(&ledge, bounds(&[&off, &on], &[]));
    panel.trail(&off, RED, 6);
    panel.trail(&on, TEAL, 6);
    each("c15-climb".into(), draw(gpu, renderer, panel).await?)?;

    // c16: a plain wall on the right, a no-cling wall on the left; a leap at each.
    let mut walls = room(vec![b(600, 300, 100, 700), b(-300, 300, 100, 700)]);
    walls.set_surface(handle(&walls, 2), Surface::NO_CLING);
    let wall = Powers {
        wall_jump: true,
        ..none
    };
    let leap_at = |side: f64| {
        move |step: usize, _: &Motion| Controls {
            run: side,
            jump_pressed: step == 4,
            jump_held: (4..30).contains(&step),
            ..Controls::default()
        }
    };
    let plain = run(body_at(330.0), wall, &walls, 70, leap_at(1.0), None, &t);
    let slick = run(body_at(0.0), wall, &walls, 70, leap_at(-1.0), None, &t);
    notice(format!(
        "no-cling: {}",
        match (clung(&plain), clung(&slick)) {
            (true, false) => "clung to the plain wall only".to_string(),
            other => format!("clung (plain, no-cling) {other:?}"),
        }
    ));
    let mut panel = Panel::new(
        &walls,
        bounds(&[&plain, &slick], &[(-320.0, 900.0), (720.0, 900.0)]),
    );
    paint(
        &mut panel,
        walls.box_of(handle(&walls, 2)).unwrap().aabb,
        rgba(SLATE),
        1,
    );
    panel.trail(&slick, RED, 5);
    panel.trail(&plain, TEAL, 5);
    each("c16-no-cling".into(), draw(gpu, renderer, panel).await?)?;

    // c17: plain ground at y 1000 and ice at 1300; running right 24 steps, then turning back left.
    let floors = Solids::new(
        vec![b(-2000, FLOOR, 8000, 60), b(-2000, FLOOR + 300, 8000, 60)],
        None,
        64,
    );
    let mut floors = floors;
    floors.set_surface(handle(&floors, 1), Surface::SLIPPERY);
    let iced = with("slippery_grip = 0.15");
    let dash_then_stop = |step: usize, _: &Motion| Controls {
        run: if step < 24 { 1.0 } else { -1.0 },
        ..Controls::default()
    };
    let speed_at = |start: (Motion, Actor), step: usize| {
        let (mut m, mut a) = start;
        for k in 0..step {
            m.step(&mut a, &dash_then_stop(k, &m), none, &iced, &floors, DT);
        }
        m.vel.0
    };
    let plain = run(body_at(0.0), none, &floors, 70, dash_then_stop, None, &iced);
    let ice = run(
        body_on(0.0, FLOOR + 300),
        none,
        &floors,
        70,
        dash_then_stop,
        None,
        &iced,
    );
    let (ps, is) = (
        speed_at(body_at(0.0), 6),
        speed_at(body_on(0.0, FLOOR + 300), 6),
    );
    notice(format!(
        "slippery: {} ({is:.0} against {ps:.0} after 6 steps), and at the turn (step 24) at {:.0} against {:.0}",
        if is < ps {
            "slower to speed on the ice"
        } else {
            "no slower on the ice"
        },
        ice.feet[24].0,
        plain.feet[24].0
    ));
    let mut panel = Panel::new(&floors, bounds(&[&plain, &ice], &[]));
    paint(
        &mut panel,
        floors.box_of(handle(&floors, 1)).unwrap().aabb,
        rgba(ICE),
        1,
    );
    panel.trail(&ice, RED, 4);
    panel.trail(&plain, TEAL, 4);
    each("c17-slippery".into(), draw(gpu, renderer, panel).await?)?;

    // c18: thorns, a hazard, flush in the floor from x 300 to 500; a walk across.
    let mut thorny = Solids::new(
        vec![
            b(-2000, FLOOR, 2300, 1000),
            b(300, FLOOR, 200, 1000),
            b(500, FLOOR, 5000, 1000),
        ],
        None,
        64,
    );
    thorny.set_surface(handle(&thorny, 1), Surface::HAZARD);
    let walk = run(
        body_at(0.0),
        none,
        &thorny,
        90,
        |_, _: &Motion| Controls {
            run: 1.0,
            ..Controls::default()
        },
        None,
        &t,
    );
    let touched: Vec<usize> = walk
        .events
        .iter()
        .filter(|(_, e)| matches!(e, Event::Hazard(_)))
        .map(|(s, _)| *s)
        .collect();
    notice(format!(
        "hazard: {}",
        match (touched.first(), touched.last()) {
            (Some(a), Some(z)) => format!("touched the thorns from step {a} to {z}"),
            _ => "never touched the thorns".into(),
        }
    ));
    let mut panel = Panel::new(&thorny, bounds(&[&walk], &[]));
    panel.rect((300.0, FLOOR as f64), (200.0, 14.0), rgba(THORNS), 1);
    // The figure red on the steps it touched them.
    for &s in &touched {
        // At the trail's own spacing (every 10 steps), so the figures don't seem to slow on the thorns.
        if (s + 1) % 10 == 0 {
            panel.figure(walk.feet[s + 1], RED, 0.5, 5);
        }
    }
    panel.trail(&walk, TEAL, 10);
    each("c18-hazard".into(), draw(gpu, renderer, panel).await?)?;
    Ok(())
}

fn rgba(c: [f32; 4]) -> Color {
    Color::linear(c[0], c[1], c[2], c[3])
}
