//! A figure seen from several rigged views (`DECISIONS.md`, 2026-11-16, "Track G, the engine's
//! cut-out rig: the details", 4 and 5): a deer turning through 8 directions from 5 rigged views,
//! mirrored, as engine-glue's direction views pick them.
//!
//! Each view is a [`Rig`] with its own clips, under the same clip names in every view (clips are
//! Rust values, a view's for its own skeleton). The figure plays one clip by name, at a point in
//! its cycle (its phase, 0 to 1) that carries over when the view changes, so a walk goes on from the
//! same footfall. A new clip blends in from the pose the figure left over [`CLIP_BLEND`] seconds
//! (the builder's 0.2 s). A new view fades in over [`VIEW_FADE`] seconds (0.1 s) on top of the old
//! one, which stays solid underneath until the new one is whole, then goes. A mirrored view flips
//! its rig's x scale. A swapped part ([`Rig::with_alternate`]) is shown by [`Figure::show`] in
//! every view that has it, from then on.
//!
//! In the scene the figure is one group node (a sort root, so it sorts as one item) holding each
//! view's rig while it shows ([`engine_render::rig`]); the game moves that node.

use crate::Rig;
use engine_core::bone_clip::{BoneClip, blend};
use engine_core::skeleton::{Pose, Skeleton};
use engine_core::slots::{Slot, SlotClip, setup_slots};
use engine_render::rig::{RigNodes, RigSlots, Skin, add_rig, add_slots, sync, sync_slots};
use engine_render::scene::{NodeId, Pass, Scene, Visual};
use engine_render::transform::Transform;

/// How long a new clip takes to blend in, in seconds (the builder's own, harvest-1621
/// `DECISIONS.md`, "D38, the deer's feather and clips").
pub const CLIP_BLEND: f64 = 0.2;
/// How long a new view takes to fade in over the old one, in seconds (the owner's, same row).
pub const VIEW_FADE: f64 = 0.1;
/// The draw orders of the view fading in sit this far above the one underneath.
const OVER: i32 = 1 << 20;

/// One of a view's clips: its name (the same in every view), its length in seconds, whether it
/// loops or holds its end, its bone tracks and any slot tracks (attachments and tints).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewClip {
    pub name: String,
    pub length: f64,
    pub looping: bool,
    pub bones: BoneClip,
    pub slots: Option<SlotClip>,
}

impl ViewClip {
    /// A clip that loops.
    pub fn looping(name: &str, length: f64, bones: BoneClip) -> ViewClip {
        ViewClip {
            name: name.to_string(),
            length,
            looping: true,
            bones,
            slots: None,
        }
    }

    /// A clip that plays once and holds its end.
    pub fn once(name: &str, length: f64, bones: BoneClip) -> ViewClip {
        ViewClip {
            looping: false,
            ..ViewClip::looping(name, length, bones)
        }
    }

    /// The same clip with slot tracks.
    pub fn with_slots(self, slots: SlotClip) -> ViewClip {
        ViewClip {
            slots: Some(slots),
            ..self
        }
    }
}

/// A rigged view and its clips.
#[derive(Clone, Debug)]
pub struct View {
    pub rig: Rig,
    pub clips: Vec<ViewClip>,
}

/// What a view draws with, worked out once.
struct Built {
    skeleton: Skeleton,
    slots: Vec<Slot>,
    skin: Skin,
}

/// A view in the scene: which, whether mirrored, and its nodes.
struct Shown {
    view: usize,
    mirrored: bool,
    nodes: RigNodes,
    slots: RigSlots,
}

/// Where the figure is in the scene.
struct Placed {
    root: NodeId,
    pass: Pass,
    layer: i32,
}

/// A figure seen from several rigged views (see the module's notes).
pub struct Figure {
    views: Vec<View>,
    built: Vec<Built>,
    /// The playing clip's name and how far through its cycle it is.
    clip: String,
    phase: f64,
    /// While a new clip blends in: the pose each view had when it started, and the time since.
    left: Option<(Vec<Pose>, f64)>,
    /// Attachments shown by [`Figure::show`]: (slot, name).
    shows: Vec<(String, String)>,
    view: (usize, bool),
    placed: Option<Placed>,
    current: Option<Shown>,
    /// While a new view fades in: the old one underneath, and the time since.
    under: Option<(Shown, f64)>,
}

impl Figure {
    /// A figure seen from `views` (view 0 shown first, unmirrored), playing `clip` from its start.
    /// Every view has the same clip names, each clip a length above 0 and tracks that fit its
    /// view's skeleton and slots.
    pub fn new(views: Vec<View>, clip: &str) -> Result<Figure, String> {
        let first = views.first().ok_or("a figure needs a view")?;
        let mut names: Vec<&str> = first.clips.iter().map(|c| c.name.as_str()).collect();
        names.sort_unstable();
        if names.windows(2).any(|w| w[0] == w[1]) {
            return Err(format!("{}: two clips share a name", first.rig.name));
        }
        if !names.contains(&clip) {
            return Err(format!("{} has no clip `{clip}`", first.rig.name));
        }
        let mut built = Vec::with_capacity(views.len());
        for view in &views {
            let mut these: Vec<&str> = view.clips.iter().map(|c| c.name.as_str()).collect();
            these.sort_unstable();
            if these != names {
                return Err(format!(
                    "{}'s clips are {these:?}, not the first view's {names:?}",
                    view.rig.name
                ));
            }
            let skeleton = view.rig.skeleton();
            let slots = view.rig.slots();
            for c in &view.clips {
                if !(c.length > 0.0 && c.length.is_finite()) {
                    return Err(format!("{}'s `{}` has no length", view.rig.name, c.name));
                }
                c.bones
                    .check(&skeleton)
                    .map_err(|e| format!("{}'s `{}`: {e}", view.rig.name, c.name))?;
                if let Some(s) = &c.slots {
                    s.check(&slots)
                        .map_err(|e| format!("{}'s `{}`: {e}", view.rig.name, c.name))?;
                }
            }
            built.push(Built {
                skeleton,
                slots,
                skin: view.rig.skin(),
            });
        }
        Ok(Figure {
            views,
            built,
            clip: clip.to_string(),
            phase: 0.0,
            left: None,
            shows: Vec::new(),
            view: (0, false),
            placed: None,
            current: None,
            under: None,
        })
    }

    /// Adds the figure to `scene` on `layer` under `parent` at `at`, showing its view. Gives its
    /// node, which the game moves.
    pub fn add_to(
        &mut self,
        scene: &mut Scene,
        pass: Pass,
        parent: Option<NodeId>,
        layer: i32,
        at: Transform,
    ) -> NodeId {
        let root = scene.add(pass, parent, layer, Visual::Group, at);
        scene.set_sort_root(root, true);
        self.placed = Some(Placed { root, pass, layer });
        let (view, mirrored) = self.view;
        self.current = self.spawn(scene, view, mirrored, 0);
        self.sync(scene);
        root
    }

    /// The figure's node, once added.
    pub fn root(&self) -> Option<NodeId> {
        self.placed.as_ref().map(|p| p.root)
    }

    /// The views.
    pub fn views(&self) -> &[View] {
        &self.views
    }

    /// The view shown (or fading in), and whether it is mirrored.
    pub fn view(&self) -> (usize, bool) {
        self.view
    }

    /// The playing clip and how far through its cycle it is (0 to 1).
    pub fn clip(&self) -> (&str, f64) {
        (&self.clip, self.phase)
    }

    /// Plays clip `name` from its start, blending in from the pose now over [`CLIP_BLEND`]
    /// seconds; the clip already playing carries on.
    pub fn play(&mut self, name: &str) -> Result<(), String> {
        if !self.views[0].clips.iter().any(|c| c.name == name) {
            return Err(format!("{} has no clip `{name}`", self.views[0].rig.name));
        }
        if name == self.clip {
            return Ok(());
        }
        let left = (0..self.views.len()).map(|v| self.pose_of(v)).collect();
        self.left = Some((left, 0.0));
        self.clip = name.to_string();
        self.phase = 0.0;
        Ok(())
    }

    /// Shows view `view`, mirrored or not: it fades in over the one shown, carrying the clip on
    /// at the same point in its cycle. During a fade the view fading in gives way to the new one
    /// (or, asked for the view underneath, the fade is dropped and that view stays).
    pub fn face(&mut self, scene: &mut Scene, view: usize, mirrored: bool) -> Result<(), String> {
        if view >= self.views.len() {
            return Err(format!(
                "{} has {} views, not a view {view}",
                self.views[0].rig.name,
                self.views.len()
            ));
        }
        if (view, mirrored) == self.view {
            return Ok(());
        }
        self.view = (view, mirrored);
        if self.placed.is_none() {
            return Ok(());
        }
        if let Some((under, _)) = self.under.take() {
            if let Some(gone) = self.current.take() {
                scene.remove(gone.nodes.root);
            }
            if (under.view, under.mirrored) == (view, mirrored) {
                self.current = Some(under);
                self.sync(scene);
                return Ok(());
            }
            self.under = Some((under, 0.0));
        } else if let Some(old) = self.current.take() {
            self.under = Some((old, 0.0));
        }
        self.current = self.spawn(scene, view, mirrored, OVER);
        self.sync(scene);
        Ok(())
    }

    /// Shows attachment `name` in slot `slot` in every view that has it, from now on, over what
    /// the clip keys: the slot's own part (its id) or a swapped part.
    pub fn show(&mut self, slot: &str, name: &str) -> Result<(), String> {
        let mut any = false;
        for (view, built) in self.views.iter().zip(&self.built) {
            let mut pose = setup_slots(&built.slots);
            any |= view.rig.show(&mut pose, slot, name).is_ok();
        }
        if !any {
            return Err(format!(
                "no view of {} has `{name}` in slot `{slot}`",
                self.views[0].rig.name
            ));
        }
        self.shows.retain(|(s, _)| s != slot);
        self.shows.push((slot.to_string(), name.to_string()));
        Ok(())
    }

    /// Moves the figure on `dt` seconds: its clip, any blend and any fade (the old view removed
    /// once the new one is whole), then sets each shown view's bones and slots in `scene` (after
    /// the scene's `begin_step`).
    pub fn step(&mut self, scene: &mut Scene, dt: f64) {
        let (length, looping) = {
            let clip = self.clip_of(self.view.0);
            (clip.length, clip.looping)
        };
        self.phase += dt / length;
        self.phase = if looping {
            self.phase.rem_euclid(1.0)
        } else {
            self.phase.min(1.0)
        };
        if let Some((_, since)) = &mut self.left {
            *since += dt;
            if *since >= CLIP_BLEND {
                self.left = None;
            }
        }
        if let Some((_, since)) = &mut self.under {
            *since += dt;
            if *since >= VIEW_FADE {
                if let Some((gone, _)) = self.under.take() {
                    scene.remove(gone.nodes.root);
                }
                if let Some(current) = &self.current {
                    order(scene, current, 0);
                }
            }
        }
        self.sync(scene);
    }

    /// The shown view's pose now.
    pub fn pose(&self) -> Pose {
        self.pose_of(self.view.0)
    }

    /// View `v`'s clip of the playing clip's name.
    fn clip_of(&self, v: usize) -> &ViewClip {
        self.views[v]
            .clips
            .iter()
            .find(|c| c.name == self.clip)
            .expect("every view has every clip")
    }

    /// View `v`'s pose now: its clip at the figure's point in the cycle, blended from the pose it
    /// left while a new clip blends in.
    fn pose_of(&self, v: usize) -> Pose {
        let clip = self.clip_of(v);
        let pose = clip
            .bones
            .pose_at(&self.built[v].skeleton, self.phase * clip.length);
        match &self.left {
            Some((left, since)) => blend(&left[v], &pose, (since / CLIP_BLEND).min(1.0)),
            None => pose,
        }
    }

    /// Adds view `view`'s rig under the figure's node, mirrored or not, its slots drawn from
    /// `base` on.
    fn spawn(&self, scene: &mut Scene, view: usize, mirrored: bool, base: i32) -> Option<Shown> {
        let placed = self.placed.as_ref()?;
        let built = &self.built[view];
        let flip = Transform {
            scale: (if mirrored { -1.0 } else { 1.0 }, 1.0),
            ..Transform::IDENTITY
        };
        let nodes = add_rig(
            scene,
            placed.pass,
            Some(placed.root),
            placed.layer,
            flip,
            &built.skeleton,
        );
        scene.set_sort_root(nodes.root, false);
        let slots = add_slots(scene, &nodes, &built.slots, &[&built.skin]);
        let shown = Shown {
            view,
            mirrored,
            nodes,
            slots,
        };
        order(scene, &shown, base);
        Some(shown)
    }

    /// Sets each shown view's bones and slots: its pose, its clip's slot keys with the shown
    /// attachments over them, and the view fading in at its fade's alpha.
    fn sync(&self, scene: &mut Scene) {
        let fading = self.under.as_ref().map(|(_, since)| since / VIEW_FADE);
        let shown = self
            .current
            .iter()
            .map(|s| (s, fading.unwrap_or(1.0)))
            .chain(self.under.iter().map(|(s, _)| (s, 1.0)));
        for (s, alpha) in shown {
            let v = s.view;
            sync(scene, &s.nodes, &self.pose_of(v));
            let clip = self.clip_of(v);
            let built = &self.built[v];
            let mut slots = match &clip.slots {
                Some(c) => c.pose_at(&built.slots, self.phase * clip.length),
                None => setup_slots(&built.slots),
            };
            for (slot, name) in &self.shows {
                // A view without that slot or attachment keeps its own.
                let _ = self.views[v].rig.show(&mut slots, slot, name);
            }
            for state in &mut slots.slots {
                state.color[3] *= alpha.clamp(0.0, 1.0);
            }
            sync_slots(scene, &s.slots, &slots);
        }
    }
}

/// Draws `shown`'s slots from `base` on, in slot order.
fn order(scene: &mut Scene, shown: &Shown, base: i32) {
    for (i, nodes) in shown.slots.slots.iter().enumerate() {
        for (_, node, _) in nodes {
            scene.set_draw_order(*node, Some(base + i as i32));
        }
    }
}
