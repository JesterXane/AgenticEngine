//! The market's systems, as the library the showcase reloads (`DECISIONS.md`, "ECS Phase 5 showcase,
//! Change the game while it runs"). Built as v1, they're the market's own `wander` and `trade`; built
//! with the `v2` feature, walkers turn twice as often and merchants are paid double. Edit this crate and
//! rebuild while the window runs, and the game picks it up.

#[cfg(feature = "v2")]
use ecs_rewind::sim::{Clock, Festival, Ledger, Pos, Stride, Vel, WalkerId};
#[cfg(feature = "v2")]
use engine_ecs::query::Query;
use engine_ecs::schedule::Phase;
#[cfg(feature = "v2")]
use engine_ecs::schedule::{Res, ResMut};
use engine_reload::dylib::Registrar;

/// Which build this is, for the showcase's panel.
pub const VARIANT: &str = if cfg!(feature = "v2") { "v2" } else { "v1" };

/// v2: each walker turns every 45 steps rather than 90.
#[cfg(feature = "v2")]
fn wander(
    mut walkers: Query<(&WalkerId, &mut Pos, &mut Vel, &Stride)>,
    clock: Res<Clock>,
    festival: Res<Festival>,
) {
    let step = clock.step;
    let pull = festival.on;
    walkers.for_each(|(id, pos, vel, stride)| {
        if (step + u64::from(id.0) * 7) % (ecs_rewind::sim::TURN_EVERY / 2) == 0 {
            let (x, y) = ecs_rewind::sim::heading(id.0, step);
            (vel.x, vel.y) = (x * stride.speed, y * stride.speed);
        }
        if pull {
            let length = (pos.x * pos.x + pos.y * pos.y).sqrt().max(1.0);
            vel.x = vel.x * 0.9 - pos.x / length * stride.speed * 0.1;
            vel.y = vel.y * 0.9 - pos.y / length * stride.speed * 0.1;
        }
        pos.x += vel.x;
        pos.y += vel.y;
        let half = ecs_rewind::sim::HALF;
        if pos.x.abs() > half.0 {
            pos.x = pos.x.clamp(-half.0, half.0);
            vel.x = -vel.x;
        }
        if pos.y.abs() > half.1 {
            pos.y = pos.y.clamp(-half.1, half.1);
            vel.y = -vel.y;
        }
    });
}

/// v2: merchants are paid double: after the market's trade, each payee gets one coin more per payment.
#[cfg(feature = "v2")]
fn trade(mut walkers: ecs_rewind::sim::Traders<'_, '_>, mut ledger: ResMut<Ledger>) {
    for payee in ecs_rewind::sim::trade_with(&mut walkers, &mut ledger) {
        if let Some((_, _, _, _, purse, _)) = walkers.get_mut(payee) {
            purse.coins += 1;
        }
    }
}

/// Adds the library's systems under the names the market's own have.
pub fn register(registrar: &mut Registrar<'_>) {
    #[cfg(not(feature = "v2"))]
    {
        registrar.system("wander", Phase::Physics, ecs_rewind::sim::wander);
        registrar.system("trade", Phase::PostPhysics, ecs_rewind::sim::trade);
    }
    #[cfg(feature = "v2")]
    {
        registrar.system("wander", Phase::Physics, wander);
        registrar.system("trade", Phase::PostPhysics, trade);
    }
}

engine_reload::export_systems!(register);
