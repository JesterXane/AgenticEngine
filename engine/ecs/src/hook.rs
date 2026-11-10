//! The world as a component hook sees it (`DECISIONS.md`, "ECS hooks, step 3").
//!
//! A hook can read and change components and resources, but nothing moves under it: it records
//! spawns, inserts, removals and despawns as commands, which apply in the same flush, after the batch
//! or the direct call that fired it. Hooks fire on those in turn, and past [`HOOK_DEPTH`] rounds that
//! keep recording, the world panics naming the hooks in the chain.

use crate::commands::CommandBuffer;
use crate::component::Component;
use crate::entity::Entity;
use crate::world::World;

/// How many rounds of hook commands a flush applies before it decides the hooks will never stop.
pub const HOOK_DEPTH: u32 = 16;

/// What a hook can reach.
pub struct HookWorld<'w> {
    pub(crate) world: &'w mut World,
    pub(crate) commands: &'w mut CommandBuffer,
}

impl std::fmt::Debug for HookWorld<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HookWorld").finish_non_exhaustive()
    }
}

impl HookWorld<'_> {
    /// An entity's component, if it has one.
    pub fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        self.world.get::<T>(entity)
    }

    /// An entity's component to change in place, if it has one with a column. Asking is a change.
    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Option<&mut T> {
        self.world.get_mut::<T>(entity)
    }

    /// Whether the handle is live.
    pub fn contains(&self, entity: Entity) -> bool {
        self.world.contains(entity)
    }

    /// A resource, if it's set.
    pub fn resource<T: Send + Sync + 'static>(&self) -> Option<&T> {
        self.world.resource::<T>()
    }

    /// A resource to change, if it's set. Asking is a change.
    pub fn resource_mut<T: Send + Sync + 'static>(&mut self) -> Option<&mut T> {
        self.world.resource_mut::<T>()
    }

    /// Where to record structural changes. They apply in the same flush, after what fired this hook.
    pub fn commands(&mut self) -> &mut CommandBuffer {
        self.commands
    }
}
