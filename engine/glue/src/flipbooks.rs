//! M6 flipbooks (`docs/design/g-ecs-glue.md`, section 5, "M6 animation"): each entity's clip
//! player, the clips the game keeps, the players stepped in scaled seconds with what they fire
//! sent as messages, and the frame each one shows drawn through extraction's [`Drawn`].

use engine_core::animation::{Clip, Fired, Player};
use engine_core::scaled_clock::ScaledClock;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::Component;
use engine_ecs::commands::Commands;
use engine_ecs::entity::Entity;
use engine_ecs::message::MessageWriter;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};
use engine_extract::Drawn;
use engine_render::color::Color;
use engine_render::flipbook::FrameImage;
use engine_render::scene::Visual;

use crate::clock::FixedDt;
use crate::keys::Key;

/// An entity's clip player. Its fields are private to M6, so it isn't saved (Q4). Its hash is
/// the player's.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(opaque)]
pub struct Animated(pub Player);

impl StateHash for Animated {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// The clips players name by `ClipId`: the game's data, with frames of type `F` (for drawing,
/// [`FrameImage`]) and events of type `E`. Not saved.
pub struct Clips<F, E>(pub Vec<Clip<F, E>>);

/// This step's length in scaled seconds, which [`animate`] steps players by. [`advance_clock`]
/// sets it from the game's [`ScaledClock`]; a game without hit-stops sets it to its fixed step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScaledDt(pub f64);

/// For the start of `Phase::Input` (optional): advances the game's [`ScaledClock`] by the fixed
/// step and sets [`ScaledDt`] to the scaled seconds that passed.
pub fn advance_clock(
    dt: Res<FixedDt>,
    mut clock: ResMut<ScaledClock>,
    mut scaled: ResMut<ScaledDt>,
) {
    scaled.0 = clock.advance(dt.0);
}

/// For `Phase::Physics`: every [`Animated`] advances [`ScaledDt`] through its clips, and what
/// it fires is sent as `(Key, Fired<E>)` messages, by key, then in the order the player fired
/// them, so the order rows are stored in never shows. Events fired this step reach systems
/// ordered after it this step, or the next step.
pub fn animate<F: Send + Sync + 'static, E: Clone + Send + Sync + 'static>(
    (clips, scaled): (Res<Clips<F, E>>, Res<ScaledDt>),
    mut players: Query<(&Key, &mut Animated)>,
    mut sent: MessageWriter<(Key, Fired<E>)>,
) {
    let mut fired: Vec<(Key, Fired<E>)> = Vec::new();
    players.for_each(|(&key, animated)| {
        for f in animated.0.advance(&clips.0, scaled.0) {
            fired.push((key, f));
        }
    });
    // Stable, so each player's own events keep their order.
    fired.sort_by_key(|f| f.0);
    for f in fired {
        sent.send(f);
    }
}

/// For `Phase::PostPhysics`, before the render sync: each [`Animated`] with a [`Drawn`] shows
/// the sprite of its frame, keeping the tint its sprite has (white if it isn't a sprite yet).
/// `Drawn` is replaced only when the sprite changed, so a still sprite costs extraction nothing.
pub fn show_frames<E: Send + Sync + 'static>(
    clips: Res<Clips<FrameImage, E>>,
    mut commands: Commands,
    mut drawn: Query<(Entity, &Animated, &Drawn)>,
) {
    drawn.for_each(|(e, animated, drawn)| {
        let tint = match drawn.visual {
            Visual::Sprite(sprite) => sprite.tint,
            _ => Color::WHITE,
        };
        let visual = Visual::Sprite(animated.0.image(&clips.0).sprite(tint));
        if drawn.visual != visual {
            commands.insert(e, Drawn { visual, ..*drawn });
        }
    });
}
