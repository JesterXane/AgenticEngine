//! Declaring components and the registry that gives each one an id (`DECISIONS.md`, "ECS
//! component declarations").
//!
//! A component is any `Send + Sync + 'static` type with `impl Component for T {}`. A zero-sized
//! one is a tag: it is in its archetype's signature but has no column.

use crate::bundle::{ConstShared, PerChunk, Shared};
use crate::dsl::short_name;
use crate::error::EcsError;
use crate::fast_hash::FastMap;
use crate::shared::SharedRef;
use crate::storage::{CellSpec, ChunkLayout, LayoutSpec};
use std::any::TypeId;
use std::hash::Hash;

/// A type entities can have. The derive arrives with Phase 3's schema work.
pub trait Component: Send + Sync + 'static {
    /// Whether [`crate::world::World::set_enabled`] can turn it on and off without moving the
    /// row. It costs one bit per row, per chunk.
    const ENABLEABLE: bool = false;

    /// Where its values live. Sparse suits a component added and removed often.
    const STORAGE: Storage = Storage::Chunked;

    /// How finely its changes are tracked. A sparse component is always tracked per entity
    /// (`DECISIONS.md`, "ECS Phase 2 plan": the plan's `#[component(track = "entity")]` until
    /// Phase 3's derive).
    const TRACK: Track = Track::Chunk;

    /// What runs as an entity gains, replaces or loses it (`DECISIONS.md`, "ECS hooks, step 3").
    const HOOKS: Hooks = Hooks::NONE;

    /// What instantiating a prefab does with it (`DECISIONS.md`, "ECS IsA prefabs, step 10").
    const INSTANCE: Instance = Instance::Copy;

    /// How tools, saves and agents reach it without its type, or `None` to keep it opaque
    /// (`DECISIONS.md`, "ECS reflection, step 1"). The derive sets it; by hand it's
    /// `Some(Reflection::of::<Self>())` beside an `impl Reflect`.
    const REFLECT: Option<crate::reflect::Reflection> = None;

    /// Whether it's opaque by choice, `#[component(opaque)]`, so the reflection lint lists it apart
    /// rather than flagging it (`DECISIONS.md`, "ECS reflection lint, step 11").
    const OPAQUE_ON_PURPOSE: bool = false;

    /// An instance's own copy, for [`Instance::Copy`] and for
    /// [`crate::world::World::override_component`]. A component that's copied implements it, usually as
    /// `self.clone()` or `*self`, since a constant can't require `Clone`.
    fn instance_copy(&self) -> Self
    where
        Self: Sized,
    {
        panic!(
            "`{}` is copied when a prefab is instantiated or overridden, so it needs \
             `fn instance_copy`, such as `self.clone()`; or set `const INSTANCE` to `Inherit` or `Skip`",
            std::any::type_name::<Self>()
        )
    }
}

/// Every version below `version` has exactly one step, and none starts elsewhere (`DECISIONS.md`,
/// "ECS migrations, step 5").
fn check_migrations(
    name: &'static str,
    version: u32,
    migrations: &[crate::reflect::Migration],
) -> Result<(), EcsError> {
    for (i, m) in migrations.iter().enumerate() {
        let repeated = migrations[..i].iter().any(|n| n.from == m.from);
        if m.from == 0 || m.from >= version || repeated {
            return Err(EcsError::StrayMigration {
                name,
                from: m.from,
                version,
            });
        }
    }
    if let Some(from) = (1..version).find(|v| !migrations.iter().any(|m| m.from == *v)) {
        return Err(EcsError::MissingMigration {
            name,
            from,
            version,
        });
    }
    Ok(())
}

/// What instantiating a prefab does with one of its components.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instance {
    /// The instance gets its own copy, from [`Component::instance_copy`].
    Copy,
    /// The instance reads the prefab's value through `IsA`, storing nothing; `&mut T` reaches only owned
    /// values, so a write needs `override_component` first.
    Inherit,
    /// The instance doesn't get it.
    Skip,
}

/// Copies one component from a prefab onto an instance, as its info keeps it.
pub(crate) type CopyFn = fn(&mut crate::world::World, crate::entity::Entity, crate::entity::Entity);

/// Copies `T` from `from`, which owns it, onto `to`, keeping it off if it was off.
fn copy_onto<T: Component>(
    world: &mut crate::world::World,
    from: crate::entity::Entity,
    to: crate::entity::Entity,
) {
    let Some(value) = world.get_owned::<T>(from).map(T::instance_copy) else {
        return;
    };
    let off = world.is_enabled::<T>(from) == Some(false);
    world.insert(to, value);
    if off {
        world.set_enabled::<T>(to, false);
    }
}

/// A component hook: the world as a hook sees it, and the entity it fires for.
pub type Hook = fn(&mut crate::hook::HookWorld<'_>, crate::entity::Entity);

/// A component's hooks, each optional. They fire on every path, commands and direct world calls alike.
/// `on_add` and `on_insert` fire after the value is in place; `on_replace` and `on_remove` before it
/// goes, so the old value can be read. Gaining it fires `on_add` then `on_insert`; replacing it fires
/// `on_replace` then `on_insert`; losing it, by removal or despawn, fires `on_replace` then
/// `on_remove`.
#[derive(Clone, Copy, Debug)]
pub struct Hooks {
    pub on_add: Option<Hook>,
    pub on_insert: Option<Hook>,
    pub on_replace: Option<Hook>,
    pub on_remove: Option<Hook>,
}

impl Hooks {
    pub const NONE: Hooks = Hooks {
        on_add: None,
        on_insert: None,
        on_replace: None,
        on_remove: None,
    };

    /// Whether any is set.
    pub fn any(&self) -> bool {
        self.on_add.is_some()
            || self.on_insert.is_some()
            || self.on_replace.is_some()
            || self.on_remove.is_some()
    }

    pub(crate) fn get(&self, kind: HookKind) -> Option<Hook> {
        match kind {
            HookKind::Add => self.on_add,
            HookKind::Insert => self.on_insert,
            HookKind::Replace => self.on_replace,
            HookKind::Remove => self.on_remove,
        }
    }
}

/// Which hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum HookKind {
    Add,
    Insert,
    Replace,
    Remove,
}

impl HookKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            HookKind::Add => "on_add",
            HookKind::Insert => "on_insert",
            HookKind::Replace => "on_replace",
            HookKind::Remove => "on_remove",
        }
    }
}

/// How finely a component's changes and additions are tracked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    /// A tick per chunk: `Changed<T>` and `Added<T>` pass every row of a chunk where any changed.
    /// It costs 16 bytes per chunk and nothing per row.
    Chunk,
    /// A tick per row as well, so they pass only the rows that changed. It costs 16 bytes per row
    /// and a write on every change, so it suits what needs precision, such as anything replicated.
    Entity,
}

/// Where a component's values live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// In a column of its archetype's chunks: fast to iterate, but adding or removing it moves the
    /// row to another archetype.
    Chunked,
    /// In a sparse set: adding and removing it are O(1) and move nothing, but iterating is slower.
    Sparse,
}

/// A type with one value per chunk rather than per entity, such as a chunk's bounds. Every new
/// chunk starts with the default. Entities ask for one with [`crate::bundle::PerChunk`].
pub trait ChunkComponent: Default + Send + Sync + 'static {
    /// How saves reach its values, or `None` to leave it out (`DECISIONS.md`, "ECS saves, step 6").
    const REFLECT: Option<crate::reflect::ChunkReflection> = None;
}

/// A type whose values many entities can share, deduplicated by value. Entities ask for one with
/// [`crate::bundle::Shared`], or with [`crate::bundle::ConstShared`] to group chunks by it as well.
pub trait SharedComponent: Eq + Hash + Send + Sync + 'static {
    /// How saves reach its values, as `Shared<T>` and as `ConstShared<T>`, or `None` to leave it out
    /// (`DECISIONS.md`, "ECS saves, step 6").
    const REFLECT: Option<crate::reflect::SharedReflection> = None;
}

/// A const-shared component's mark in a signature: the value itself lives in the chunk's group.
struct ConstMark;
impl Component for ConstMark {
    const INSTANCE: Instance = Instance::Skip;
}

/// A component type's number in one world, in registration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentId(u32);

impl ComponentId {
    pub fn from_index(index: u32) -> ComponentId {
        ComponentId(index)
    }

    #[inline]
    pub fn index(self) -> u32 {
        self.0
    }
}

/// How often a component has been added to and removed from entities that already existed, which
/// is what decides whether it suits sparse storage (`docs/design/ecs.md`, G1). Spawning, despawning
/// and replacing a value don't count (my judgment: only these cost a move for a chunked component).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Churn {
    pub adds: u64,
    pub removes: u64,
}

/// What the registry knows about one component type.
#[derive(Clone, Copy, Debug)]
pub struct ComponentInfo {
    pub name: &'static str,
    pub spec: CellSpec,
    pub enableable: bool,
    /// One value per chunk, rather than a value per row.
    pub per_chunk: bool,
    /// Chunks are grouped by this component's value.
    pub const_shared: bool,
    /// In a sparse set, so never in an archetype's signature.
    pub sparse: bool,
    /// Chunked with a tick per row as well as per chunk.
    pub tracked: bool,
    pub hooks: Hooks,
    pub churn: Churn,
    /// The type a sparse set is filed under.
    pub(crate) type_id: TypeId,
    /// The kind's wrapper in a query's text: `Shared`, `ConstShared` or `PerChunk`, or none.
    pub(crate) kind: Option<&'static str>,
    /// What instantiating a prefab does with it.
    pub instance: Instance,
    /// How to copy it onto an instance, for a copied component.
    pub(crate) copy: Option<CopyFn>,
    /// How to reach it without its type; none if it's opaque.
    pub reflect: Option<crate::reflect::Reflection>,
    /// Opaque by choice, so the lint lists it apart.
    pub opaque_on_purpose: bool,
}

impl ComponentInfo {
    /// The name a query uses: `Position`, or `Shared<Team>` for a kind's component.
    pub fn short_name(&self) -> String {
        let short = short_name(self.name);
        match self.kind {
            Some(kind) => format!("{kind}<{short}>"),
            None => short,
        }
    }

    /// The name with its full path, which settles two components sharing a short name.
    pub fn full_name(&self) -> String {
        match self.kind {
            Some(kind) => format!("{kind}<{}>", self.name),
            None => self.name.to_owned(),
        }
    }
}

/// The plan's proposed line for a size lint: past it, a component cuts chunk capacity enough to
/// be worth splitting.
const LINT_BYTES: u64 = 1024;

/// The component types one world knows.
#[derive(Debug)]
pub struct Components {
    chunk_bytes: u32,
    /// Looked up, never iterated, so its order can't reach the simulation.
    by_type: FastMap<TypeId, ComponentId>,
    infos: Vec<ComponentInfo>,
    lints: Vec<String>,
    /// Sparse components in the bundle being planned, which aren't in its signature.
    sparse_in_bundle: Vec<ComponentId>,
    /// Whether any registered component has a hook, so changes can skip looking when none does.
    any_hooks: bool,
    /// Sparse components with hooks, which no signature lists.
    hooked_sparse: Vec<ComponentId>,
    /// Relations and their pairs, here so a query's terms can register them as they do components.
    pub(crate) relations: crate::relation::Relations,
    /// A fragmenting relation's mark for each target it has had. Looked up, never iterated.
    pair_marks: FastMap<(crate::relation::RelationId, crate::entity::Entity), ComponentId>,
    /// Reflected components by stable type id. Looked up, never iterated.
    stable_types: FastMap<u64, ComponentId>,
}

impl Components {
    /// The same registrations with no pairs and no fragmenting marks, for a world copying this one's
    /// registries (`DECISIONS.md`, "ECS agent snapshots and transactions, Phase 4 steps 5 and 6").
    pub(crate) fn empty_copy(&self) -> Components {
        Components {
            chunk_bytes: self.chunk_bytes,
            by_type: self.by_type.clone(),
            infos: self.infos.clone(),
            lints: self.lints.clone(),
            sparse_in_bundle: Vec::new(),
            any_hooks: self.any_hooks,
            hooked_sparse: self.hooked_sparse.clone(),
            relations: self.relations.empty_copy(),
            pair_marks: FastMap::default(),
            stable_types: self.stable_types.clone(),
        }
    }

    pub fn new(chunk_bytes: u32) -> Components {
        Components {
            chunk_bytes,
            by_type: FastMap::default(),
            infos: Vec::new(),
            lints: Vec::new(),
            sparse_in_bundle: Vec::new(),
            any_hooks: false,
            hooked_sparse: Vec::new(),
            relations: crate::relation::Relations::default(),
            pair_marks: FastMap::default(),
            stable_types: FastMap::default(),
        }
    }

    /// The type's id, adding it on first sight. Fails if it can never be stored.
    pub fn register<T: Component>(&mut self) -> Result<ComponentId, EcsError> {
        let type_id = TypeId::of::<T>();
        if let Some(id) = self.by_type.get(&type_id) {
            return Ok(*id);
        }
        let name = std::any::type_name::<T>();
        let spec = CellSpec::of::<T>();
        if T::STORAGE == Storage::Chunked && spec.size() == 0 && std::mem::needs_drop::<T>() {
            return Err(EcsError::ZeroSizedDrop { name });
        }
        let sparse = T::STORAGE == Storage::Sparse;
        if sparse && T::ENABLEABLE {
            return Err(EcsError::SparseEnableable { name });
        }
        let id = ComponentId(u32::try_from(self.infos.len()).expect("under 2^32 components"));
        if let Some(reflect) = T::REFLECT {
            check_migrations(name, (reflect.schema)().version, &(reflect.migrations)())?;
            self.check_stable_id(name, reflect)?;
        }
        if !sparse && spec.size() > 0 && ChunkLayout::new(self.chunk_bytes, &[(id, spec)]).is_err()
        {
            return Err(EcsError::ComponentTooLarge {
                name,
                size: spec.size(),
                chunk_bytes: self.chunk_bytes,
            });
        }
        if !sparse && spec.size() > LINT_BYTES {
            self.lints.push(format!(
                "component `{name}` is {} bytes, over the {LINT_BYTES}-byte line, which cuts chunk \
                 capacity; split it into hot and cold parts or store the cold part sparse",
                spec.size()
            ));
        }
        self.by_type.insert(type_id, id);
        if let Some(reflect) = T::REFLECT {
            self.stable_types.insert((reflect.stable_id)().0, id);
        }
        if T::HOOKS.any() {
            self.any_hooks = true;
            if sparse {
                self.hooked_sparse.push(id);
            }
        }
        self.infos.push(ComponentInfo {
            name,
            spec,
            enableable: T::ENABLEABLE,
            per_chunk: false,
            const_shared: false,
            sparse,
            tracked: !sparse && T::TRACK == Track::Entity,
            hooks: T::HOOKS,
            churn: Churn::default(),
            type_id,
            kind: None,
            instance: T::INSTANCE,
            copy: (T::INSTANCE == Instance::Copy).then_some(copy_onto::<T> as CopyFn),
            reflect: T::REFLECT,
            opaque_on_purpose: T::OPAQUE_ON_PURPOSE,
        });
        Ok(id)
    }

    /// A chunk component's id, adding it on first sight. It is a different component from `T` as
    /// a row component, so a type can be both.
    pub fn register_per_chunk<T: ChunkComponent>(&mut self) -> Result<ComponentId, EcsError> {
        let type_id = TypeId::of::<PerChunk<T>>();
        if let Some(id) = self.by_type.get(&type_id) {
            return Ok(*id);
        }
        let name = std::any::type_name::<T>();
        let spec = CellSpec::per_chunk_of::<T>();
        if spec.size() == 0 {
            return Err(EcsError::ZeroSizedChunkComponent { name });
        }
        let id = ComponentId(u32::try_from(self.infos.len()).expect("under 2^32 components"));
        let fits = ChunkLayout::build(
            self.chunk_bytes,
            &LayoutSpec {
                per_chunk: &[(id, spec)],
                ..LayoutSpec::default()
            },
        );
        if fits.is_err() {
            return Err(EcsError::ComponentTooLarge {
                name,
                size: spec.size(),
                chunk_bytes: self.chunk_bytes,
            });
        }
        self.by_type.insert(type_id, id);
        self.infos.push(ComponentInfo {
            name,
            spec,
            enableable: false,
            per_chunk: true,
            const_shared: false,
            sparse: false,
            tracked: false,
            hooks: Hooks::NONE,
            churn: Churn::default(),
            type_id,
            kind: Some("PerChunk"),
            instance: Instance::Skip,
            copy: None,
            reflect: None,
            opaque_on_purpose: false,
        });
        self.file_kind(id, T::REFLECT.map(|r| r.per_chunk))?;
        Ok(id)
    }

    fn add(&mut self, type_id: TypeId, info: ComponentInfo) -> ComponentId {
        if let Some(id) = self.by_type.get(&type_id) {
            return *id;
        }
        let id = ComponentId(u32::try_from(self.infos.len()).expect("under 2^32 components"));
        self.by_type.insert(type_id, id);
        self.infos.push(info);
        id
    }

    /// The mark a fragmenting relation's pair puts in its source's signature, made on first use: a
    /// zero-size component per (relation, target).
    pub(crate) fn pair_mark(
        &mut self,
        relation: crate::relation::RelationId,
        target: crate::entity::Entity,
    ) -> ComponentId {
        if let Some(id) = self.pair_marks.get(&(relation, target)) {
            return *id;
        }
        let id = ComponentId(u32::try_from(self.infos.len()).expect("under 2^32 components"));
        self.infos.push(ComponentInfo {
            name: "pair",
            spec: CellSpec::of::<crate::relation::PairMark>(),
            enableable: false,
            per_chunk: false,
            const_shared: false,
            sparse: false,
            tracked: false,
            hooks: Hooks::NONE,
            churn: Churn::default(),
            type_id: TypeId::of::<crate::relation::PairMark>(),
            kind: Some("Pair"),
            instance: Instance::Skip,
            copy: None,
            reflect: None,
            opaque_on_purpose: false,
        });
        self.pair_marks.insert((relation, target), id);
        id
    }

    /// A fragmenting relation's mark for a target, if one was ever made.
    pub(crate) fn existing_pair_mark(
        &self,
        relation: crate::relation::RelationId,
        target: crate::entity::Entity,
    ) -> Option<ComponentId> {
        self.pair_marks.get(&(relation, target)).copied()
    }

    /// The sparse components' ids, in registration order.
    pub(crate) fn sparse_ids(&self) -> impl Iterator<Item = ComponentId> + '_ {
        self.infos
            .iter()
            .enumerate()
            .filter(|(_, info)| info.sparse)
            .map(|(index, _)| ComponentId(index as u32))
    }

    /// A shared component's id: a column of references to its values. It is a different component
    /// from `T` as a row component or a const-shared one.
    pub fn register_shared<T: SharedComponent>(&mut self) -> ComponentId {
        let id = self.add(
            TypeId::of::<Shared<T>>(),
            ComponentInfo {
                name: std::any::type_name::<T>(),
                spec: CellSpec::of::<SharedRef>(),
                enableable: false,
                per_chunk: false,
                const_shared: false,
                sparse: false,
                tracked: false,
                hooks: Hooks::NONE,
                churn: Churn::default(),
                type_id: TypeId::of::<Shared<T>>(),
                kind: Some("Shared"),
                instance: Instance::Skip,
                copy: None,
                reflect: None,
                opaque_on_purpose: false,
            },
        );
        if let Err(error) = self.file_kind(id, T::REFLECT.map(|r| r.shared)) {
            panic!("{error}");
        }
        id
    }

    /// A const-shared component's id: no column, since the value belongs to the chunk's group.
    pub fn register_const_shared<T: SharedComponent>(&mut self) -> ComponentId {
        let id = self.add(
            TypeId::of::<ConstShared<T>>(),
            ComponentInfo {
                name: std::any::type_name::<T>(),
                spec: CellSpec::of::<ConstMark>(),
                enableable: false,
                per_chunk: false,
                const_shared: true,
                sparse: false,
                tracked: false,
                hooks: Hooks::NONE,
                churn: Churn::default(),
                type_id: TypeId::of::<ConstShared<T>>(),
                kind: Some("ConstShared"),
                instance: Instance::Skip,
                copy: None,
                reflect: None,
                opaque_on_purpose: false,
            },
        );
        if let Err(error) = self.file_kind(id, T::REFLECT.map(|r| r.const_shared)) {
            panic!("{error}");
        }
        id
    }

    /// Whether a sparse component has already been seen in the bundle being planned.
    pub(crate) fn is_sparse_in_bundle(&self, id: ComponentId) -> bool {
        self.sparse_in_bundle.contains(&id)
    }

    pub(crate) fn mark_sparse_in_bundle(&mut self, id: ComponentId) {
        self.sparse_in_bundle.push(id);
    }

    /// Call when a bundle's plan is done.
    pub(crate) fn clear_sparse_in_bundle(&mut self) {
        self.sparse_in_bundle.clear();
    }

    /// The type's id, if it has been registered.
    #[inline]
    pub fn id_of(&self, type_id: TypeId) -> Option<ComponentId> {
        self.by_type.get(&type_id).copied()
    }

    /// Counts a component added to an entity that already existed.
    #[inline]
    pub(crate) fn count_add(&mut self, id: ComponentId) {
        self.infos[id.0 as usize].churn.adds += 1;
    }

    /// Counts a component removed from an entity that stays.
    #[inline]
    pub(crate) fn count_remove(&mut self, id: ComponentId) {
        self.infos[id.0 as usize].churn.removes += 1;
    }

    #[inline]
    pub fn info(&self, id: ComponentId) -> &ComponentInfo {
        &self.infos[id.0 as usize]
    }

    /// Every registered component, in registration order.
    pub fn ids(&self) -> impl Iterator<Item = ComponentId> {
        (0..self.infos.len()).map(|i| ComponentId(i as u32))
    }

    /// The registered components with this short name or full path, in registration order.
    /// Refuses a reflected component whose stable id another already has.
    fn check_stable_id(
        &self,
        name: &'static str,
        reflect: crate::reflect::Reflection,
    ) -> Result<(), EcsError> {
        match self.stable_types.get(&(reflect.stable_id)().0) {
            Some(first) => Err(EcsError::DuplicateStableId {
                path: (reflect.schema)().path.to_owned(),
                first: self.infos[first.0 as usize].name,
                second: name,
            }),
            None => Ok(()),
        }
    }

    /// Files a special kind's reflection under its stable id, refusing one that's taken.
    fn file_kind(
        &mut self,
        id: ComponentId,
        reflect: Option<crate::reflect::Reflection>,
    ) -> Result<(), EcsError> {
        let Some(reflect) = reflect else {
            return Ok(());
        };
        let name = self.infos[id.0 as usize].name;
        check_migrations(name, (reflect.schema)().version, &(reflect.migrations)())?;
        if self.infos[id.0 as usize].reflect.is_none() {
            self.check_stable_id(name, reflect)?;
            self.infos[id.0 as usize].reflect = Some(reflect);
            self.stable_types.insert((reflect.stable_id)().0, id);
        }
        Ok(())
    }

    /// The reflected component registered under a stable type id.
    pub fn by_stable_id(&self, id: crate::reflect::StableTypeId) -> Option<ComponentId> {
        self.stable_types.get(&id.0).copied()
    }

    pub fn by_name(&self, name: &str) -> Vec<ComponentId> {
        (0..self.infos.len())
            .filter(|i| self.infos[*i].short_name() == name || self.infos[*i].full_name() == name)
            .map(|i| ComponentId(i as u32))
            .collect()
    }

    /// Warnings about registered components, for agents and tools.
    /// Whether any registered component has a hook.
    #[inline]
    pub(crate) fn any_hooks(&self) -> bool {
        self.any_hooks
    }

    /// The sparse components with hooks.
    pub(crate) fn hooked_sparse(&self) -> &[ComponentId] {
        &self.hooked_sparse
    }

    pub fn lints(&self) -> &[String] {
        &self.lints
    }
}
