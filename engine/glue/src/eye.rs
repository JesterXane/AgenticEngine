//! M5 first person (`docs/design/g-ecs-glue.md`, section 5, "M5 first person"): the eye, whose
//! eye draws and listens, the eye standing over its body, which painted view each billboard shows,
//! and the view the game's render sync gives the scene.

use engine_core::first_person::{DirectionView, EyePose, direction_view};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec3;
use engine_ecs::Component;
use engine_ecs::component::Component;
use engine_ecs::query::{Query, QueryState, With};
use engine_ecs::schedule::ResMut;
use engine_ecs::world::World;
use engine_render::first_person::view_from_pose;
use engine_render::scene::View;

use crate::bodies::Body;
use crate::shots::CardForward;

/// A first-person eye: M5's [`EyePose`]. Its hash is the pose's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye(pub EyePose);

/// Not reflected yet: saves come with the glue's step 13.
impl Component for Eye {}

impl StateHash for Eye {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// Marks the eye that draws and listens. One at a time.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[component(opaque)]
pub struct Viewer;

/// How high an eye stands over its body's middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeHeight(pub f64);

/// Not reflected yet, as [`Eye`].
impl Component for EyeHeight {}

/// A painted billboard's heading on the floor plan (radians, 0 along +y, as M5 counts), how many
/// views it has painted evenly round, and whether the far side's are drawn mirrored. The game sets
/// the heading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facing {
    pub heading: f64,
    pub views: u32,
    pub mirror: bool,
}

/// Not reflected yet, as [`Eye`].
impl Component for Facing {}

/// The view a billboard shows the viewer, which [`direction_views`] sets. Which sprite each view
/// is stays the game's. Not saved: it's worked out again every step.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(opaque)]
pub struct ShownView(pub DirectionView);

impl Default for ShownView {
    fn default() -> Self {
        ShownView(DirectionView {
            index: 0,
            mirrored: false,
        })
    }
}

/// For `Phase::Physics`, after `move_bodies`: each eye with a [`Body`] and an [`EyeHeight`] stands
/// over the body's middle at that height. Its turn, look and field of view are left alone.
pub fn eye_follows_body(mut eyes: Query<(&Body, &EyeHeight, &mut Eye)>) {
    eyes.for_each(|(body, height, eye)| {
        eye.0.position = Vec3::from_plane(body.middle(), height.0);
    });
}

/// The one viewer's yaw, if there is one. Panics if there are several.
fn viewer_pose(viewers: &mut Query<&Eye, With<Viewer>>) -> Option<EyePose> {
    let mut found: Option<EyePose> = None;
    let mut count = 0;
    viewers.for_each(|eye| {
        count += 1;
        found = Some(eye.0);
    });
    assert!(
        count <= 1,
        "{count} entities have a Viewer; one draws at a time"
    );
    found
}

/// For `Phase::PostPhysics`: each [`Facing`]'s [`ShownView`] from its heading against the
/// viewer's yaw ([`direction_view`]). With no viewer nothing changes.
pub fn direction_views(
    mut viewers: Query<&Eye, With<Viewer>>,
    mut billboards: Query<(&Facing, &mut ShownView)>,
) {
    let Some(pose) = viewer_pose(&mut viewers) else {
        return;
    };
    billboards.for_each(|(facing, shown)| {
        shown.0 = direction_view(facing.heading, pose.yaw, facing.views, facing.mirror);
    });
}

/// For `Phase::Physics`, before `cards`: hurt cards face the viewer, so [`CardForward`] becomes
/// the viewer's forward. A game whose cards face some other way sets [`CardForward`] itself and
/// leaves this out. With no viewer it's left as it is.
pub fn viewer_forward(mut viewers: Query<&Eye, With<Viewer>>, mut forward: ResMut<CardForward>) {
    if let Some(pose) = viewer_pose(&mut viewers) {
        forward.0 = pose.forward();
    }
}

/// The view the viewer's eye draws through, for a viewport `logical_height` logical pixels tall
/// ([`view_from_pose`]), for the game's render sync to give `Scene::set_view`. `None` with no
/// viewer; panics with several.
pub fn view(world: &mut World, logical_height: f64) -> Option<View> {
    let mut poses: Vec<EyePose> = Vec::new();
    QueryState::<&Eye, With<Viewer>>::new(world).for_each(world, |eye| poses.push(eye.0));
    assert!(
        poses.len() <= 1,
        "{} entities have a Viewer; one draws at a time",
        poses.len()
    );
    poses
        .first()
        .map(|pose| view_from_pose(pose, logical_height))
}
