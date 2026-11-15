//! M5 first person (`docs/design/g-ecs-glue.md`, section 5, "M5 first person"): the eye, whose
//! eye draws and listens, the eye standing over its body, which painted view each billboard shows,
//! and the view the game's render sync gives the scene.

use core::f64::consts::{PI, TAU};

use engine_core::first_person::{DirectionView, EyePose, direction_view};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec3;
use engine_ecs::query::{Query, QueryState, With};
use engine_ecs::schedule::{Res, ResMut};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_render::first_person::view_from_pose;
use engine_render::scene::View;

use crate::bodies::Body;
use crate::shots::CardForward;

/// A first-person eye: M5's [`EyePose`]. Its hash is the pose's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye(pub EyePose);

impl StateHash for Eye {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// Marks the eye that draws and listens. One at a time.
#[derive(Component, Reflect, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[component(id = "engine_glue::Viewer")]
pub struct Viewer;

/// How high an eye stands over its body's middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeHeight(pub f64);

/// A painted billboard's heading on the floor plan (radians, 0 along +y, as M5 counts), how many
/// views it has painted evenly round, and whether the far side's are drawn mirrored. The game sets
/// the heading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facing {
    pub heading: f64,
    pub views: u32,
    pub mirror: bool,
}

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

/// How far past the edge between two painted views (radians) a billboard must turn before
/// [`direction_views_with_margin`] changes the view it shows. The game's setting; 0 is
/// [`direction_views`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewMargin(pub f64);

/// For `Phase::PostPhysics`, in place of [`direction_views`]: each [`Facing`]'s [`ShownView`]
/// from its heading against the viewer's yaw, as [`direction_view`] picks it, except that the
/// view it already shows is kept until the heading is [`ViewMargin`] past that view's edge.
/// A heading wavering on the edge between two views otherwise flickered the card between them
/// every step (`DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"). With a margin of 0
/// (or below) it is [`direction_views`]. With no viewer nothing changes.
///
/// `ShownView` isn't saved, so after a load (or on a new billboard) the kept view starts from
/// view 0, and is changed at once unless the heading is within the margin of view 0.
pub fn direction_views_with_margin(
    margin: Res<ViewMargin>,
    mut viewers: Query<&Eye, With<Viewer>>,
    mut billboards: Query<(&Facing, &mut ShownView)>,
) {
    let Some(pose) = viewer_pose(&mut viewers) else {
        return;
    };
    let margin = margin.0;
    billboards.for_each(|(facing, shown)| {
        let fresh = direction_view(facing.heading, pose.yaw, facing.views, facing.mirror);
        let keep = margin > 0.0 && near_view(facing, pose.yaw, shown.0, margin);
        if fresh != shown.0 && !keep {
            shown.0 = fresh;
        }
    });
}

/// Whether `facing`, against an eye of `yaw`, is within `margin` past the edges of view
/// `shown`: the region `direction_view` gives it, widened by `margin` each side. False for a
/// view `facing` can't show.
fn near_view(facing: &Facing, yaw: f64, shown: DirectionView, margin: f64) -> bool {
    let relative = facing.heading - yaw - PI;
    if !relative.is_finite() {
        return false;
    }
    let count = facing.views;
    // The view's middle, and half its width.
    let (middle, half) = match count {
        0 => return false,
        // One view, mirrored when the node faces past a half turn: two halves of a turn.
        1 if facing.mirror => {
            let middle = if shown.mirrored { 1.5 * PI } else { 0.5 * PI };
            (middle, 0.5 * PI)
        }
        1 => return false,
        _ => {
            // A mirrored view is the far side's, `count - index` round.
            let index = if shown.mirrored {
                count.checked_sub(shown.index)
            } else {
                Some(shown.index)
            };
            let shows = |i: u32| i < count && shown.mirrored == (facing.mirror && i > count / 2);
            match index {
                Some(i) if shows(i) => {
                    let width = TAU / f64::from(count);
                    (f64::from(i) * width, width / 2.0)
                }
                _ => return false,
            }
        }
    };
    let off = (relative - middle + PI).rem_euclid(TAU) - PI;
    off.abs() <= half + margin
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
