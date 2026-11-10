//! The reflection lint (`DECISIONS.md`, "ECS Phase 3 plan" step 11 and "ECS reflection lint, step 11"):
//! what saves, snapshots and agents can't see, as text and JSON, with deliberate opt-outs listed apart.

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::lint::FindingKind;
use engine_ecs::reflect::RelationReflection;
use engine_ecs::relation::Relation;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, Default, PartialEq)]
struct Health {
    max: u16,
    #[reflect(skip)]
    cache: u32,
}

/// No reflection, and nobody said so.
#[derive(Clone, Debug)]
struct Mood(#[allow(dead_code, reason = "only its being stored matters")] u8);
impl Component for Mood {}

/// Opaque on purpose.
#[derive(Component, Reflect, Clone, Debug)]
#[component(opaque)]
struct GpuHandle(u64);

/// Over 1 KB, so it cuts a chunk's rows.
#[derive(Component, Clone, Debug)]
#[component(opaque)]
struct Big(#[allow(dead_code, reason = "only its being stored matters")] [u8; 2048]);

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Score(u32);

/// A resource saves can't hold.
struct Cache(#[allow(dead_code, reason = "only its being stored matters")] Vec<u8>);

/// A relation saves can't hold.
struct Likes;
impl Relation for Likes {
    type Data = ();
}

struct Owes;
impl Relation for Owes {
    type Data = u32;
    const REFLECT: Option<RelationReflection> = Some(RelationReflection::of::<Owes>("game::Owes"));
}

/// A signal payload saves can't hold.
#[derive(Clone, Debug)]
struct Whisper(#[allow(dead_code, reason = "only its being stored matters")] u8);

fn world() -> (World, Entity) {
    let mut world = World::new();
    world.register::<Health>().unwrap();
    world.register::<Mood>().unwrap();
    world.register::<GpuHandle>().unwrap();
    world.register::<Big>().unwrap();
    world.register_reflected_resource::<Score>();
    world.insert_resource(Score(0));
    world.insert_resource(Cache(Vec::new()));
    world.register_relation::<Likes>();
    world.register_relation::<Owes>();
    let e = world.spawn((Health::default(),));
    world.signal_after(e, Whisper(1), 1.0);
    (world, e)
}

#[test]
fn it_finds_everything_saves_snapshots_and_agents_cant_see() {
    let (world, _) = world();
    let lint = world.reflection_lint();
    let found: Vec<(FindingKind, String, Option<String>)> = lint
        .findings
        .iter()
        .map(|f| (f.kind, f.name.clone(), f.field.clone()))
        .collect();
    assert_eq!(
        found,
        [
            (FindingKind::OpaqueComponent, "Mood".to_owned(), None),
            (
                FindingKind::SkippedField,
                "Health".to_owned(),
                Some("cache".to_owned())
            ),
            (FindingKind::UnreflectedResource, "Cache".to_owned(), None),
            (FindingKind::UnreflectedRelation, "Likes".to_owned(), None),
            (FindingKind::UnreflectedSignal, "Whisper".to_owned(), None),
            (FindingKind::LargeComponent, "Big".to_owned(), None),
        ]
    );
    let big = lint.findings.last().unwrap();
    assert_eq!(big.bytes, Some(2048));
    assert_eq!(lint.opaque_on_purpose, ["GpuHandle", "Big"]);
}

#[test]
fn the_report_reads_as_text_and_as_json() {
    let (world, _) = world();
    let lint = world.reflection_lint();
    let text = lint.to_text();
    assert!(text.starts_with("reflection lint: 6 findings\n"), "{text}");
    assert!(text.contains("- opaque component `Mood`: "), "{text}");
    assert!(text.contains("- skipped field `Health.cache`: "), "{text}");
    assert!(
        text.contains("- large component `Big` (2048 bytes): "),
        "{text}"
    );
    assert!(
        text.ends_with("opaque on purpose: GpuHandle, Big\n"),
        "{text}"
    );
    let json = lint.to_json();
    assert!(
        json.starts_with(r#"{"findings":[{"kind":"opaque_component","name":"Mood","why":"#),
        "{json}"
    );
    assert!(
        json.contains(r#"{"kind":"skipped_field","name":"Health","field":"cache","why":"#),
        "{json}"
    );
    assert!(
        json.contains(r#"{"kind":"large_component","name":"Big","bytes":2048,"why":"#),
        "{json}"
    );
    assert!(
        json.ends_with(r#"],"opaque_on_purpose":["GpuHandle","Big"]}"#),
        "{json}"
    );
}

#[test]
fn a_world_with_everything_reflected_has_no_findings() {
    let mut world = World::new();
    world.register::<GpuHandle>().unwrap();
    world.register_reflected_resource::<Score>();
    world.insert_resource(Score(1));
    world.register_relation::<Owes>();
    let lint = world.reflection_lint();
    assert!(lint.findings.is_empty(), "{:?}", lint.findings);
    assert_eq!(
        lint.to_text(),
        "reflection lint: no findings\nopaque on purpose: GpuHandle\n"
    );
    assert_eq!(
        lint.to_json(),
        r#"{"findings":[],"opaque_on_purpose":["GpuHandle"]}"#
    );
}
