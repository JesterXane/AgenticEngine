//! M10 aim assist (`docs/design/g-ecs-glue.md`, section 5, "M10 aim assist"): the aiming eye's
//! assist state, the marks on what may be aimed at, the target chosen each step, the assisted
//! look, and the bend a shot gets at fire time. When to fire is the game's.

use engine_core::aim_assist::{
    AimCandidate, AimTarget, AimWindow, AssistSettings, AssistState, LookSource, assist_look,
    choose_target,
};
use engine_core::first_person::Look;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{Vec2, Vec3};
use engine_ecs::Component;
use engine_ecs::component::Component;
use engine_ecs::query::{Query, With};
use engine_ecs::schedule::{Res, ResMut};
use engine_physics::{BendTarget, ProjectileKind, bend_shot, mark_hidden};

use crate::bodies::{Body, Scenery, Velocity};
use crate::clock::FixedDt;
use crate::eye::{Eye, Viewer};
use crate::keys::Key;

/// Assist's state on the aiming eye: M10's [`AssistState`], keyed by [`Key`]. Its hash is the
/// state's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Assist(pub AssistState<Key>);

/// Not reflected yet: saves come with the glue's step 13.
impl Component for Assist {}

impl StateHash for Assist {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// Something assist may aim at: its size around its aim point, its priority among ties, and the
/// aim point and velocity the game writes each step (`DECISIONS.md`, 2026-11-13, "Track G, ECS
/// glue step 9: where aim candidates come from"), as [`aim_from_bodies`] can for ground animals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimMark {
    pub radius: f64,
    pub priority: i32,
    pub point: Vec3,
    pub velocity: Vec3,
}

/// Not reflected yet, as [`Assist`].
impl Component for AimMark {}

/// How high above its body's middle [`aim_from_bodies`] puts an [`AimMark`]'s point.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(opaque)]
pub struct AimHeight(pub f64);

/// The game's aim settings: the window, the assist's tuning, the look, and the solid layers that
/// hide a target from the eye (the shots' mask).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimSettings {
    pub window: AimWindow,
    pub tuning: AssistSettings,
    pub look: Look,
    pub cover_mask: u32,
}

/// This step's look sources, which the game writes from its input map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LookInput(pub Vec<LookSource>);

/// The target [`aim`] chose this step, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AimNow(pub Option<AimTarget<Key>>);

/// For `Phase::PostPhysics`, after the moves: each [`AimMark`] with a [`Body`] and an
/// [`AimHeight`] gets its point over the body's middle at that height, and its velocity from the
/// body's [`Velocity`] (none without one), ready for the next step's [`aim`]. Optional: a game
/// with other targets writes the marks itself.
pub fn aim_from_bodies(mut marks: Query<(&Body, Option<&Velocity>, &AimHeight, &mut AimMark)>) {
    marks.for_each(|(body, velocity, height, mark)| {
        mark.point = Vec3::from_plane(body.middle(), height.0);
        mark.velocity = velocity.map_or(Vec3::ZERO, |v| Vec3::from_plane(v.0, 0.0));
    });
}

/// For `Phase::PrePhysics`: the aiming eye (the [`Viewer`] with an [`Assist`]) gets this step's
/// target. Every [`AimMark`] is a candidate, in key order; those the scenery hides from the eye
/// on [`AimSettings::cover_mask`] are marked hidden ([`mark_hidden`]); [`choose_target`] picks.
/// With no aiming eye there is no target.
pub fn aim(
    (settings, scenery): (Res<AimSettings>, Res<Scenery>),
    mut now: ResMut<AimNow>,
    mut marks: Query<(&Key, &AimMark)>,
    mut eyes: Query<(&Eye, &mut Assist), With<Viewer>>,
) {
    let mut candidates: Vec<AimCandidate<Key>> = Vec::new();
    marks.for_each(|(&key, mark)| {
        candidates.push(AimCandidate {
            velocity: mark.velocity,
            priority: mark.priority,
            ..AimCandidate::new(key, mark.point, mark.radius)
        });
    });
    candidates.sort_by_key(|c| c.key);
    now.0 = None;
    eyes.for_each(|(eye, assist)| {
        let mut seen = candidates.clone();
        mark_hidden(&scenery.0, eye.0.position, &mut seen, settings.cover_mask);
        now.0 = choose_target(&eye.0, &seen, &settings.window, &mut assist.0);
    });
}

/// For `Phase::PrePhysics`, after [`aim`]: the viewer's look from [`LookInput`]. With an
/// [`Assist`], [`assist_look`] toward [`AimNow`]; without one, [`Look::apply`] on the sources'
/// summed deltas and sticks.
pub fn look(
    (dt, settings, input, target): (Res<FixedDt>, Res<AimSettings>, Res<LookInput>, Res<AimNow>),
    mut eyes: Query<(&mut Eye, Option<&mut Assist>), With<Viewer>>,
) {
    eyes.for_each(|(eye, assist)| match assist {
        Some(assist) => {
            assist_look(
                &settings.look,
                &mut eye.0,
                &input.0,
                dt.0,
                target.0.as_ref(),
                &settings.tuning,
                &mut assist.0,
            );
        }
        None => {
            let (mut delta, mut stick) = ((0.0, 0.0), (0.0, 0.0));
            for s in &input.0 {
                delta = (delta.0 + s.delta.0, delta.1 + s.delta.1);
                stick = (stick.0 + s.stick.0, stick.1 + s.stick.1);
            }
            settings.look.apply(&mut eye.0, delta, stick, dt.0);
        }
    });
}

/// The bend at fire time: a shot of `kind` from `origin` at `velocity` in `wind`, bent toward
/// `target` within the cone the assist gives a weapon of cone `weapon_cone`
/// ([`AssistSettings::bend_cone`], [`bend_shot`]). Without a target it's `velocity` unchanged.
#[expect(
    clippy::too_many_arguments,
    reason = "each is a different input of the bend"
)]
pub fn bend_at_fire(
    settings: &AimSettings,
    state: &AssistState<Key>,
    target: Option<&AimTarget<Key>>,
    kind: &ProjectileKind,
    origin: Vec3,
    velocity: Vec3,
    wind: Vec2,
    weapon_cone: f64,
) -> Vec3 {
    let Some(target) = target else {
        return velocity;
    };
    let cone = settings
        .tuning
        .bend_cone(state.last_class, weapon_cone, target);
    let goal = BendTarget {
        point: target.point,
        velocity: target.velocity,
    };
    bend_shot(kind, origin, velocity, wind, &goal, cone).velocity
}
