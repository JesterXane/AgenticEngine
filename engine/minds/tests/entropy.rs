//! Living Minds Phase 0 step 2: the passed-in entropy source, one key per world, a ChaCha20 stream
//! per NPC, reseeding on a setting, and timing mixed into each new key.

use engine_ecs::component::Component;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, Schedule};
use engine_ecs::world::World;
use engine_minds::entropy::{
    Entropy, EntropyError, EntropySettings, EntropySource, FixedEntropy, NpcStream, OsEntropy,
    advance_entropy,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A source that hands out zeros, so the key is ChaCha20's all-zero test key.
struct Zeros;

impl EntropySource for Zeros {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        out.fill(0);
        Ok(())
    }
}

/// A source that works `good` times, then fails.
struct FailsAfter {
    good: u32,
    inner: FixedEntropy,
}

impl EntropySource for FailsAfter {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        if self.good == 0 {
            return Err(EntropyError::Source("the test source ran dry".into()));
        }
        self.good -= 1;
        self.inner.fill(out)
    }
}

fn fixed(seed: u64) -> Entropy {
    Entropy::new(FixedEntropy::new(seed), EntropySettings::default()).unwrap()
}

/// One reseed per second at 60 steps a second.
fn every_second() -> EntropySettings {
    EntropySettings {
        reseed_seconds: 1.0,
        step_hz: 60,
    }
}

fn draw(entropy: &Entropy, stream: &mut NpcStream, count: usize) -> Vec<u32> {
    let mut rng = entropy.rng(stream);
    (0..count).map(|_| rng.next_u32()).collect()
}

// --- the generator ---

/// The first stream of an all-zero key is ChaCha20's published keystream: the values in
/// rand_chacha 0.10.0's own `test_chacha_true_values_a`, which cites test vectors 1 and 2 of
/// draft-nir-cfrg-chacha20-poly1305-04.
#[test]
fn the_generator_is_chacha20() {
    let mut entropy = Entropy::new(Zeros, EntropySettings::default()).unwrap();
    let mut stream = entropy.new_stream();
    assert_eq!(stream.number(), 0);
    assert_eq!(
        draw(&entropy, &mut stream, 4),
        [0xade0b876, 0x903df1a0, 0xe56a5d40, 0x28bd8653]
    );
}

#[test]
fn the_same_fixed_entropy_gives_the_same_draws() {
    let (mut a, mut b) = (fixed(7), fixed(7));
    let (mut sa, mut sb) = (a.new_stream(), b.new_stream());
    assert_eq!(draw(&a, &mut sa, 32), draw(&b, &mut sb, 32));
}

#[test]
fn different_fixed_entropy_gives_different_draws() {
    let (mut a, mut b) = (fixed(7), fixed(8));
    let (mut sa, mut sb) = (a.new_stream(), b.new_stream());
    assert_ne!(draw(&a, &mut sa, 8), draw(&b, &mut sb, 8));
}

/// Two fills from the OS matching by chance has odds of 2^-256.
#[test]
fn os_entropy_fills_and_does_not_repeat() {
    let mut os = OsEntropy;
    let (mut a, mut b) = ([0u8; 32], [0u8; 32]);
    os.fill(&mut a).unwrap();
    os.fill(&mut b).unwrap();
    assert_ne!(a, b);
    assert_ne!(a, [0u8; 32]);
}

#[test]
fn a_world_can_start_from_os_entropy() {
    let mut entropy = Entropy::new(OsEntropy, EntropySettings::default()).unwrap();
    let mut stream = entropy.new_stream();
    assert_eq!(draw(&entropy, &mut stream, 4).len(), 4);
}

// --- a stream per NPC ---

#[test]
fn a_stream_is_sixteen_bytes() {
    assert_eq!(size_of::<NpcStream>(), 16);
}

#[test]
fn every_npc_gets_its_own_stream_number() {
    let mut entropy = fixed(1);
    let numbers: Vec<u64> = (0..100).map(|_| entropy.new_stream().number()).collect();
    for (i, number) in numbers.iter().enumerate() {
        assert!(!numbers[i + 1..].contains(number), "stream {number} twice");
    }
}

#[test]
fn two_npcs_draw_different_values() {
    let mut entropy = fixed(1);
    let (mut a, mut b) = (entropy.new_stream(), entropy.new_stream());
    assert_ne!(draw(&entropy, &mut a, 8), draw(&entropy, &mut b, 8));
}

/// What an NPC draws can't depend on which NPCs were visited before it, or a parallel system's
/// result would depend on its thread count.
#[test]
fn an_npcs_draws_do_not_depend_on_visit_order() {
    let mut entropy = fixed(3);
    let (a, b) = (entropy.new_stream(), entropy.new_stream());

    let (mut a1, mut b1) = (a.clone(), b.clone());
    let a_first = draw(&entropy, &mut a1, 8);
    let b_second = draw(&entropy, &mut b1, 8);

    let (mut a2, mut b2) = (a.clone(), b.clone());
    let b_first = draw(&entropy, &mut b2, 8);
    let a_second = draw(&entropy, &mut a2, 8);

    assert_eq!(a_first, a_second);
    assert_eq!(b_first, b_second);
}

#[test]
fn a_stream_carries_on_where_it_left_off() {
    let mut entropy = fixed(5);
    let start = entropy.new_stream();

    let mut whole = start.clone();
    let in_one_go = draw(&entropy, &mut whole, 40);

    let mut pieces = start.clone();
    let mut in_pieces = draw(&entropy, &mut pieces, 3);
    in_pieces.extend(draw(&entropy, &mut pieces, 17));
    in_pieces.extend(draw(&entropy, &mut pieces, 20));

    assert_eq!(in_one_go, in_pieces);
    assert_eq!(whole, pieces);
    assert_eq!(whole.position(), 40);
}

/// A 64-bit draw is two 32-bit draws, low half first, so the position counts in 32-bit words.
#[test]
fn a_sixty_four_bit_draw_moves_the_position_by_two() {
    let mut entropy = fixed(5);
    let mut stream = entropy.new_stream();
    let mut words = stream.clone();
    let value = entropy.rng(&mut stream).next_u64();
    let parts = draw(&entropy, &mut words, 2);
    assert_eq!(value, u64::from(parts[0]) | (u64::from(parts[1]) << 32));
    assert_eq!(stream.position(), 2);
}

#[test]
fn unit_draws_stay_in_zero_to_one() {
    let mut entropy = fixed(9);
    let mut stream = entropy.new_stream();
    let mut rng = entropy.rng(&mut stream);
    for _ in 0..2_000 {
        let (x, y) = (rng.unit_f32(), rng.unit_f64());
        assert!((0.0..1.0).contains(&x), "{x}");
        assert!((0.0..1.0).contains(&y), "{y}");
    }
}

#[test]
fn below_stays_under_its_bound_and_reaches_every_value() {
    let mut entropy = fixed(9);
    let mut stream = entropy.new_stream();
    let mut rng = entropy.rng(&mut stream);
    let mut seen = [false; 6];
    for _ in 0..600 {
        seen[rng.below(6) as usize] = true;
    }
    assert_eq!(seen, [true; 6]);
    assert_eq!(rng.below(1), 0);
}

// --- reseeding ---

#[test]
fn the_default_reseeds_every_sixty_seconds_at_sixty_steps_a_second() {
    let settings = EntropySettings::default();
    assert_eq!(settings.reseed_seconds, 60.0);
    assert_eq!(settings.step_hz, 60);
}

#[test]
fn a_reseed_comes_when_the_interval_has_passed_and_not_before() {
    let mut entropy = Entropy::new(FixedEntropy::new(1), every_second()).unwrap();
    assert_eq!(entropy.reseeds(), 0);
    for _ in 0..59 {
        entropy.step();
    }
    assert_eq!(entropy.reseeds(), 0);
    entropy.step();
    assert_eq!(entropy.reseeds(), 1);
    for _ in 0..120 {
        entropy.step();
    }
    assert_eq!(entropy.reseeds(), 3);
}

/// An interval that isn't a whole number of steps rounds up, as the ECS's `signal_after` does.
#[test]
fn a_part_step_rounds_the_interval_up() {
    let settings = EntropySettings {
        reseed_seconds: 0.51,
        step_hz: 10,
    };
    let mut entropy = Entropy::new(FixedEntropy::new(1), settings).unwrap();
    for _ in 0..5 {
        entropy.step();
    }
    assert_eq!(entropy.reseeds(), 0);
    entropy.step();
    assert_eq!(entropy.reseeds(), 1);
}

#[test]
fn an_interval_of_zero_means_startup_only() {
    let settings = EntropySettings {
        reseed_seconds: 0.0,
        step_hz: 60,
    };
    let mut entropy = Entropy::new(FixedEntropy::new(1), settings).unwrap();
    for _ in 0..100_000 {
        entropy.step();
    }
    assert_eq!(entropy.reseeds(), 0);
}

#[test]
fn a_reseed_changes_what_every_npc_draws_next() {
    let mut entropy = fixed(2);
    let stream = entropy.new_stream();
    let before = draw(&entropy, &mut stream.clone(), 8);
    entropy.reseed().unwrap();
    assert_eq!(entropy.reseeds(), 1);
    let after = draw(&entropy, &mut stream.clone(), 8);
    assert_ne!(before, after);
}

/// A stream keeps its number and position across a reseed: the new key alone makes the output new.
#[test]
fn a_reseed_leaves_streams_as_they_were() {
    let mut entropy = fixed(2);
    let mut stream = entropy.new_stream();
    draw(&entropy, &mut stream, 5);
    let kept = stream.clone();
    entropy.reseed().unwrap();
    assert_eq!(stream, kept);
}

#[test]
fn bad_settings_are_refused() {
    for reseed_seconds in [-1.0, f64::NAN, f64::INFINITY] {
        let settings = EntropySettings {
            reseed_seconds,
            step_hz: 60,
        };
        let error = Entropy::new(FixedEntropy::new(1), settings).err().unwrap();
        assert!(
            matches!(error, EntropyError::BadSettings(_)),
            "{reseed_seconds}: {error}"
        );
    }
    let no_rate = EntropySettings {
        reseed_seconds: 60.0,
        step_hz: 0,
    };
    let error = Entropy::new(FixedEntropy::new(1), no_rate).err().unwrap();
    assert!(matches!(error, EntropyError::BadSettings(_)), "{error}");
}

// --- when the source fails ---

#[test]
fn a_source_that_fails_at_startup_is_an_error() {
    let source = FailsAfter {
        good: 0,
        inner: FixedEntropy::new(1),
    };
    let error = Entropy::new(source, EntropySettings::default())
        .err()
        .unwrap();
    assert!(matches!(error, EntropyError::Source(_)), "{error}");
    assert!(error.to_string().contains("ran dry"), "{error}");
}

/// Degrade, never crash (`SPEC.md`, principle 6): the game carries on with the key it has.
#[test]
fn a_failed_reseed_keeps_the_key_and_is_counted() {
    let source = FailsAfter {
        good: 1,
        inner: FixedEntropy::new(1),
    };
    let mut entropy = Entropy::new(source, every_second()).unwrap();
    let stream = entropy.new_stream();
    let before = draw(&entropy, &mut stream.clone(), 8);
    for _ in 0..60 {
        entropy.step();
    }
    assert_eq!(entropy.reseeds(), 0);
    assert_eq!(entropy.failed_reseeds(), 1);
    assert_eq!(draw(&entropy, &mut stream.clone(), 8), before);

    // It tries again an interval later, not on every step.
    for _ in 0..59 {
        entropy.step();
    }
    assert_eq!(entropy.failed_reseeds(), 1);
    entropy.step();
    assert_eq!(entropy.failed_reseeds(), 2);
}

// --- timing mixed into the key ---

#[test]
fn timing_changes_the_next_key_and_not_the_current_one() {
    let (mut a, mut b) = (fixed(4), fixed(4));
    let (sa, sb) = (a.new_stream(), b.new_stream());
    a.note_timing(16_611_204);
    b.note_timing(16_702_958);
    assert_eq!(
        draw(&a, &mut sa.clone(), 8),
        draw(&b, &mut sb.clone(), 8),
        "the key in use doesn't change until a reseed"
    );
    a.reseed().unwrap();
    b.reseed().unwrap();
    assert_ne!(draw(&a, &mut sa.clone(), 8), draw(&b, &mut sb.clone(), 8));
}

#[test]
fn the_same_timing_gives_the_same_key() {
    let (mut a, mut b) = (fixed(4), fixed(4));
    let (sa, sb) = (a.new_stream(), b.new_stream());
    for nanos in [16_611_204, 3, 99_000_000] {
        a.note_timing(nanos);
        b.note_timing(nanos);
    }
    a.reseed().unwrap();
    b.reseed().unwrap();
    assert_eq!(draw(&a, &mut sa.clone(), 8), draw(&b, &mut sb.clone(), 8));
}

#[test]
fn the_order_of_timings_matters() {
    let (mut a, mut b) = (fixed(4), fixed(4));
    let (sa, sb) = (a.new_stream(), b.new_stream());
    a.note_timing(1);
    a.note_timing(2);
    b.note_timing(2);
    b.note_timing(1);
    a.reseed().unwrap();
    b.reseed().unwrap();
    assert_ne!(draw(&a, &mut sa.clone(), 8), draw(&b, &mut sb.clone(), 8));
}

/// Timing carries over: what was noted before one reseed still shapes the keys after it.
#[test]
fn timing_keeps_shaping_later_keys() {
    let (mut a, mut b) = (fixed(4), fixed(4));
    let (sa, sb) = (a.new_stream(), b.new_stream());
    a.note_timing(1);
    b.note_timing(2);
    for entropy in [&mut a, &mut b] {
        entropy.reseed().unwrap();
        entropy.reseed().unwrap();
    }
    assert_ne!(draw(&a, &mut sa.clone(), 8), draw(&b, &mut sb.clone(), 8));
}

/// With no timing noted, a key is the source's block as it came, so a zero block gives the
/// published keystream after a reseed too.
#[test]
fn with_no_timing_a_key_is_the_sources_block() {
    let mut entropy = Entropy::new(Zeros, EntropySettings::default()).unwrap();
    let stream = entropy.new_stream();
    entropy.reseed().unwrap();
    assert_eq!(
        draw(&entropy, &mut stream.clone(), 2),
        [0xade0b876, 0x903df1a0]
    );
}

// --- in a world ---

struct Roll(u32);
impl Component for Roll {}

fn roll(entropy: Res<Entropy>, mut npcs: Query<(&mut NpcStream, &mut Roll)>) {
    npcs.for_each(|(stream, roll)| {
        roll.0 = entropy.rng(stream).below(1_000_000);
    });
}

/// The stream is a component, and a system draws through a shared `Res<Entropy>`.
#[test]
fn a_system_draws_for_each_npc_from_its_own_stream() {
    let mut world = World::new();
    let mut entropy = fixed(6);
    let npcs: Vec<_> = (0..50)
        .map(|_| world.spawn((entropy.new_stream(), Roll(0))))
        .collect();
    world.insert_resource(entropy);

    let mut schedule = Schedule::new();
    schedule.add(roll);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);

    let first: Vec<u32> = npcs
        .iter()
        .map(|&npc| world.get::<Roll>(npc).unwrap().0)
        .collect();
    assert!(first.iter().any(|&value| value != first[0]));
    for &npc in &npcs {
        assert_eq!(world.get::<NpcStream>(npc).unwrap().position(), 1);
    }

    schedule.run(&mut world);
    let second: Vec<u32> = npcs
        .iter()
        .map(|&npc| world.get::<Roll>(npc).unwrap().0)
        .collect();
    assert_ne!(first, second);
}

#[test]
fn the_ready_made_system_counts_steps_and_reseeds() {
    let mut world = World::new();
    world.insert_resource(Entropy::new(FixedEntropy::new(1), every_second()).unwrap());
    let mut schedule = Schedule::new();
    schedule.add(advance_entropy);
    schedule.build(&mut world).unwrap();
    for _ in 0..60 {
        schedule.run(&mut world);
    }
    assert_eq!(world.resource::<Entropy>().unwrap().reseeds(), 1);
}
