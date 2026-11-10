//! `--relations`: the relation-heavy benchmark against `flecs_ecs` (`DECISIONS.md`, "ECS relation
//! benchmarks, step 11"). 10K, 100K and 1M sources (`DECISIONS.md`, "ECS Phase 7, scale and platform
//! proof"), with 10 `Likes` pairs each, in two shapes: targets spread over
//! 1,000 entities, and the same 10 targets for all. Flecs keeps its default, fragmenting pairs. Our side
//! keeps its default, the relation index, for spread, and sets `Likes` FRAGMENTING for shared
//! (`DECISIONS.md`, "ECS fragmenting visit for the shared gate, step 11"). Both queries are cached.
//!
//! - **wildcard visit** (gated, within 10% of Flecs): a `(Likes, *)` visit reaching every pair.
//! - **one target** (reported): the sources of the most-liked target.
//! - **build** (reported): adding every pair to spawned sources, on a fresh world.
//! - **churn** (reported): 1% of sources swap one target for another and back.
//!
//! Each round times both engines, the first rotating, and a ratio is the median of each round's own
//! ratio, as the other benchmarks do.

use ecs_compare::{
    PAIRS_PER_SOURCE, SEED, SHAPES, SIZES, Target, median, meets, paired_ratio, passes_for,
    pick_targets, rounds_for,
};
use engine_ecs::entity::Entity;
use engine_ecs::query::QueryState;
use engine_ecs::relation::{Pairs, Relation};
use engine_ecs::world::World;
use flecs_ecs::prelude as fl;
// Flecs's traits, unnamed, so its `World` and `Entity` stay apart from ours.
use flecs_ecs::prelude::{
    Builder as _, FlecsConstantId as _, IdOperations as _, QueryAPI as _, QueryBuilderImpl as _,
};
use std::hint::black_box;
use std::time::Instant;

struct Likes;
impl Relation for Likes {
    type Data = ();
}

/// `Likes` with our opt-in for hot paths.
struct FragmentingLikes;
impl Relation for FragmentingLikes {
    type Data = ();
    const FRAGMENTING: bool = true;
}

/// Builds take a fresh world each, so they get fewer rounds.
const BUILD_ROUNDS: u32 = 11;

/// How many sources churn: 1%.
fn churn_for(sources: usize) -> usize {
    sources / 100
}

fn time(operations: u64, run: impl FnOnce()) -> f64 {
    let begun = Instant::now();
    run();
    begun.elapsed().as_secs_f64() * 1e9 / operations as f64
}

/// Our side of one shape: the world, its sources and targets, and the cached wildcard query.
struct Ours<R: Relation<Data = ()>> {
    query: QueryState<(Entity, Pairs<R>)>,
    world: World,
    sources: Vec<Entity>,
    targets: Vec<Entity>,
}

fn build_ours<R: Relation<Data = ()>>(picks: &[Vec<u32>], pool: u32) -> Ours<R> {
    let mut world = World::new();
    let targets: Vec<Entity> = (0..pool).map(|_| world.spawn(())).collect();
    let sources: Vec<Entity> = (0..picks.len()).map(|_| world.spawn(())).collect();
    for (source, picked) in sources.iter().zip(picks) {
        for t in picked {
            world.relate::<R>(*source, targets[*t as usize], ());
        }
    }
    let query = QueryState::new(&mut world);
    Ours {
        query,
        world,
        sources,
        targets,
    }
}

/// Flecs's side of one shape. The queries are fields before the world, so they drop first.
struct Flecs {
    wildcard: fl::Query<()>,
    one_target: fl::Query<()>,
    likes: fl::Entity,
    sources: Vec<fl::Entity>,
    targets: Vec<fl::Entity>,
    world: fl::World,
}

fn build_flecs(picks: &[Vec<u32>], pool: u32, popular: u32) -> Flecs {
    let world = fl::World::new();
    let likes = world.entity().id();
    let targets: Vec<fl::Entity> = (0..pool).map(|_| world.entity().id()).collect();
    let sources: Vec<fl::Entity> = (0..picks.len()).map(|_| world.entity().id()).collect();
    for (source, picked) in sources.iter().zip(picks) {
        let view = world.entity_from_id(*source);
        for t in picked {
            view.add((likes, targets[*t as usize]));
        }
    }
    let wildcard = world
        .query::<()>()
        .with((likes, fl::flecs::Wildcard::ID))
        .set_cache_kind(fl::QueryCacheKind::Auto)
        .build();
    let one_target = world
        .query::<()>()
        .with((likes, targets[popular as usize]))
        .set_cache_kind(fl::QueryCacheKind::Auto)
        .build();
    Flecs {
        wildcard,
        one_target,
        likes,
        sources,
        targets,
        world,
    }
}

/// Visits every pair, folding each (source, target) into a sum so none is skipped. A fragmenting
/// relation's chunks share their targets, so that visit goes once per target over a chunk's rows, as
/// Flecs's goes once per pair over a table's; otherwise it goes row by row.
fn visit_ours<R: Relation<Data = ()>>(ours: &mut Ours<R>) -> u64 {
    let mut sum = 0u64;
    if R::FRAGMENTING {
        ours.query.for_each_chunk(&mut ours.world, |chunk| {
            let pairs = chunk
                .pairs::<R>()
                .expect("a fragmenting relation without data");
            for (target, ()) in pairs {
                let target = target.to_bits();
                for source in chunk.entities() {
                    sum = sum.wrapping_add(source.to_bits() ^ target);
                }
            }
        });
        return sum;
    }
    visit_rows_ours(ours)
}

/// The row-by-row visit, which every relation has.
fn visit_rows_ours<R: Relation<Data = ()>>(ours: &mut Ours<R>) -> u64 {
    let mut sum = 0u64;
    ours.query.for_each(&mut ours.world, |(source, pairs)| {
        for (target, ()) in pairs {
            sum = sum.wrapping_add(source.to_bits() ^ target.to_bits());
        }
    });
    sum
}

/// Visits every pair: Flecs gives each matching pair of a table its own result.
fn visit_flecs(flecs: &Flecs) -> u64 {
    let mut sum = 0u64;
    flecs.wildcard.run(|mut it| {
        while it.next() {
            let target = *it.pair(0).second_id().id();
            for i in it.iter() {
                sum = sum.wrapping_add(*it.entity_id(i) ^ target);
            }
        }
    });
    sum
}

/// How many pairs a visit reaches, untimed, to check both engines see them all.
fn count_ours<R: Relation<Data = ()>>(ours: &mut Ours<R>) -> u64 {
    let mut count = 0;
    ours.query
        .for_each(&mut ours.world, |(_, pairs)| count += pairs.len() as u64);
    count
}

fn count_flecs(flecs: &Flecs) -> u64 {
    let mut count = 0;
    flecs.wildcard.run(|mut it| {
        while it.next() {
            count += it.count() as u64;
        }
    });
    count
}

fn one_target_ours<R: Relation<Data = ()>>(ours: &Ours<R>, popular: u32) -> u64 {
    ours.world
        .sources::<R>(ours.targets[popular as usize])
        .fold(0u64, |sum, e| sum.wrapping_add(e.to_bits()))
}

fn one_target_flecs(flecs: &Flecs) -> u64 {
    let mut sum = 0u64;
    flecs.one_target.run(|mut it| {
        while it.next() {
            for i in it.iter() {
                sum = sum.wrapping_add(*it.entity_id(i));
            }
        }
    });
    sum
}

/// The first 1% of sources swap their first target for one they don't like, then back: four pair
/// changes each, leaving the world as it was.
fn churn_ours<R: Relation<Data = ()>>(ours: &mut Ours<R>, swaps: &[(u32, u32)]) {
    for (source, (from, to)) in ours.sources.iter().zip(swaps) {
        let (from, to) = (ours.targets[*from as usize], ours.targets[*to as usize]);
        ours.world.unrelate::<R>(*source, from);
        ours.world.relate::<R>(*source, to, ());
        ours.world.unrelate::<R>(*source, to);
        ours.world.relate::<R>(*source, from, ());
    }
}

fn churn_flecs(flecs: &Flecs, swaps: &[(u32, u32)]) {
    for (source, (from, to)) in flecs.sources.iter().zip(swaps) {
        let (from, to) = (flecs.targets[*from as usize], flecs.targets[*to as usize]);
        let view = flecs.world.entity_from_id(*source);
        view.remove((flecs.likes, from));
        view.add((flecs.likes, to));
        view.remove((flecs.likes, to));
        view.add((flecs.likes, from));
    }
}

/// Each churning source's (first target, a target it doesn't like), or `None` if it likes them all.
fn swaps_for(picks: &[Vec<u32>], pool: u32) -> Option<Vec<(u32, u32)>> {
    picks[..churn_for(picks.len())]
        .iter()
        .map(|picked| {
            let spare = (0..pool).find(|t| !picked.contains(t))?;
            Some((picked[0], spare))
        })
        .collect()
}

/// The target most sources like, the first of them on a tie.
fn most_liked(picks: &[Vec<u32>], pool: u32) -> u32 {
    let mut uses = vec![0u32; pool as usize];
    for t in picks.iter().flatten() {
        uses[*t as usize] += 1;
    }
    (0..pool)
        .max_by_key(|t| (uses[*t as usize], std::cmp::Reverse(*t)))
        .expect("a pool has targets")
}

struct Line {
    name: String,
    gated: bool,
    ours: Vec<f64>,
    flecs: Vec<f64>,
}

fn line(name: String, gated: bool) -> Line {
    Line {
        name,
        gated,
        ours: Vec::new(),
        flecs: Vec::new(),
    }
}

/// Times both engines once each, the first rotating by round.
fn both(round: u32, ours: &mut dyn FnMut(), flecs: &mut dyn FnMut()) {
    if round.is_multiple_of(2) {
        ours();
        flecs();
    } else {
        flecs();
        ours();
    }
}

/// Runs the relation-heavy benchmark and prints it; true if every gated line is within 10% of Flecs.
/// Each size takes [`rounds_for`] rounds unless `rounds` overrides them.
pub fn run(rounds: Option<u32>) -> bool {
    let mut lines = Vec::new();
    for sources in SIZES {
        let rounds = rounds.unwrap_or_else(|| rounds_for(sources));
        for (shape, pool, fragmenting) in SHAPES {
            if fragmenting {
                run_shape::<FragmentingLikes>(shape, pool, sources, rounds, &mut lines);
            } else {
                run_shape::<Likes>(shape, pool, sources, rounds, &mut lines);
            }
        }
    }
    print_lines(&lines)
}

/// One shape's lines, with our side's relation `R`.
fn run_shape<R: Relation<Data = ()>>(
    shape: &str,
    pool: u32,
    sources_made: u64,
    rounds: u32,
    lines: &mut Vec<Line>,
) {
    let pairs = sources_made * PAIRS_PER_SOURCE as u64;
    let churned = churn_for(sources_made as usize);
    let shape = &format!("{shape} {sources_made}");
    eprintln!("shape {shape}: building");
    let picks = pick_targets(
        sources_made as usize,
        PAIRS_PER_SOURCE,
        pool as usize,
        SEED,
    );
    let popular = most_liked(&picks, pool);
    let mut ours = build_ours::<R>(&picks, pool);
    let flecs = build_flecs(&picks, pool, popular);
    assert_eq!(count_ours(&mut ours), pairs, "our visit reaches every pair");
    assert_eq!(
        visit_ours(&mut ours),
        visit_rows_ours(&mut ours),
        "the timed visit sums the same pairs as the row-by-row one"
    );
    assert_eq!(
        count_flecs(&flecs),
        pairs,
        "Flecs's visit reaches every pair"
    );

    let ours_kind = if R::FRAGMENTING {
        ", ours fragmenting"
    } else {
        ""
    };
    let mut visit = line(
        format!("{shape}{ours_kind}: wildcard visit {pairs} pairs"),
        true,
    );
    let mut lookup = line(format!("{shape}: one target"), false);
    let mut churn = line(format!("{shape}: churn {churned} sources"), false);
    let mut build = line(format!("{shape}: build {pairs} pairs"), false);
    let swaps = swaps_for(&picks, pool);
    let passes = passes_for(pairs);
    let sources = ours
        .world
        .sources::<R>(ours.targets[popular as usize])
        .count() as u64;
    for round in 0..rounds {
        eprint!("\rshape {shape}: round {}/{rounds}", round + 1);
        both(
            round,
            &mut || {
                black_box(visit_ours(&mut ours));
                let ns = time(pairs * passes, || {
                    for _ in 0..passes {
                        black_box(visit_ours(&mut ours));
                    }
                });
                visit.ours.push(ns);
            },
            &mut || {
                black_box(visit_flecs(&flecs));
                let ns = time(pairs * passes, || {
                    for _ in 0..passes {
                        black_box(visit_flecs(&flecs));
                    }
                });
                visit.flecs.push(ns);
            },
        );
        let lookup_passes = passes_for(sources);
        both(
            round,
            &mut || {
                let ns = time(sources * lookup_passes, || {
                    for _ in 0..lookup_passes {
                        black_box(one_target_ours(&ours, popular));
                    }
                });
                lookup.ours.push(ns);
            },
            &mut || {
                let ns = time(sources * lookup_passes, || {
                    for _ in 0..lookup_passes {
                        black_box(one_target_flecs(&flecs));
                    }
                });
                lookup.flecs.push(ns);
            },
        );
        if let Some(swaps) = &swaps {
            both(
                round,
                &mut || {
                    churn
                        .ours
                        .push(time(churned as u64 * 4, || churn_ours(&mut ours, swaps)))
                },
                &mut || {
                    churn
                        .flecs
                        .push(time(churned as u64 * 4, || churn_flecs(&flecs, swaps)))
                },
            );
        }
        if round < BUILD_ROUNDS.min(rounds) {
            both(
                round,
                &mut || {
                    let begun = Instant::now();
                    black_box(build_ours::<R>(&picks, pool).sources.len());
                    build
                        .ours
                        .push(begun.elapsed().as_secs_f64() * 1e9 / pairs as f64);
                },
                &mut || {
                    let begun = Instant::now();
                    black_box(build_flecs(&picks, pool, popular).sources.len());
                    build
                        .flecs
                        .push(begun.elapsed().as_secs_f64() * 1e9 / pairs as f64);
                },
            );
        }
    }
    eprintln!();
    lines.push(visit);
    lines.push(lookup);
    if swaps.is_some() {
        lines.push(churn);
    }
    lines.push(build);
}

/// Prints every line; true if each gated one is within 10% of Flecs.
fn print_lines(lines: &[Line]) -> bool {
    println!("scenario | engine-ecs ns | flecs_ecs ns | ratio | target | result");
    let mut met = true;
    for l in lines {
        let ratio = paired_ratio(&l.ours, &l.flecs);
        let ok = !l.gated || meets(Target::Match, ratio);
        met &= ok;
        println!(
            "{} | {:.3} | {:.3} | {ratio:.2} | {} | {}",
            l.name,
            median(&l.ours),
            median(&l.flecs),
            if l.gated { "within 10%" } else { "report" },
            match (l.gated, ok) {
                (false, _) => "-",
                (true, true) => "pass",
                (true, false) => "MISS",
            }
        );
    }
    met
}
