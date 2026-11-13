//! The asset loader's state machine, headless (track G, M16 steps 2 to 4): named load groups,
//! fetched one pack at a time in the order asked for, progress, retries with backoff then a
//! failure the player can retry, per-file hashes, and decoding time-sliced by a clock. Fetch
//! results are scripted and the clock is the test kit's fake one; plus a replay golden.

use engine_core::state_hash::state_hash;
use engine_host::loader::{
    Command, Decoder, GroupSpec, GroupState, Loader, PackSpec, Progress, RetryPolicy,
};
use engine_host::pack::write_pack;
use engine_platform::timing::Clock;
use engine_testkit::clock::FakeClock;
use engine_testkit::replay::{Checkpoint, assert_golden};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MS: u64 = 1_000_000;

fn title_pack() -> Vec<u8> {
    write_pack(&[("logo.png", &[1u8; 100][..]), ("font.txt", &[2u8; 50][..])]).unwrap()
}

fn world_pack() -> Vec<u8> {
    write_pack(&[
        ("a.png", &[3u8; 10][..]),
        ("b.png", &[4u8; 10][..]),
        ("c.png", &[5u8; 10][..]),
    ])
    .unwrap()
}

fn policy() -> RetryPolicy {
    RetryPolicy {
        attempts: 3,
        first_delay_ns: 500 * MS,
        max_delay_ns: 4_000 * MS,
    }
}

fn loader() -> Loader {
    Loader::new(
        vec![
            GroupSpec {
                name: "title".into(),
                packs: vec![PackSpec {
                    file: "title.pck".into(),
                    size: title_pack().len() as u64,
                }],
                optional: false,
            },
            GroupSpec {
                name: "world".into(),
                packs: vec![PackSpec {
                    file: "world.pck".into(),
                    size: world_pack().len() as u64,
                }],
                optional: false,
            },
            GroupSpec {
                name: "extras".into(),
                packs: vec![PackSpec {
                    file: "extras.pck".into(),
                    size: 10,
                }],
                optional: true,
            },
        ],
        policy(),
    )
}

fn fetch(file: &str) -> Command {
    Command::Fetch { file: file.into() }
}

/// Records what it decodes, taking `cost_ns` of the clock per file.
struct Recording {
    clock: FakeClock,
    cost_ns: u64,
    decoded: Vec<String>,
    fail_on: Option<String>,
}

impl Recording {
    fn new(clock: &FakeClock, cost_ns: u64) -> Self {
        Recording {
            clock: clock.clone(),
            cost_ns,
            decoded: Vec::new(),
            fail_on: None,
        }
    }
}

impl Decoder for Recording {
    fn decode(&mut self, group: &str, pack: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.clock.advance(self.cost_ns);
        if self.fail_on.as_deref() == Some(name) {
            return Err(format!("{name} is not an image"));
        }
        self.decoded
            .push(format!("{group}/{pack}/{name} ({} bytes)", bytes.len()));
        Ok(())
    }
}

#[test]
fn nothing_loads_until_a_group_is_asked_for() {
    let mut loader = loader();
    assert_eq!(loader.poll(0), []);
    assert_eq!(loader.state("title"), GroupState::Idle);
}

#[test]
fn groups_fetch_one_pack_at_a_time_in_the_order_asked() {
    let mut loader = loader();
    loader.request("title");
    loader.request("world");
    assert_eq!(loader.poll(0), [fetch("title.pck")]);
    assert_eq!(loader.poll(0), [], "one fetch at a time");
    loader.fetch_done("title.pck", title_pack(), 0);
    assert_eq!(loader.poll(0), [fetch("world.pck")]);
    assert_eq!(
        loader.state("title"),
        GroupState::Loading,
        "fetched, not yet decoded"
    );
}

#[test]
fn asking_again_or_for_an_unknown_group_changes_nothing() {
    let mut loader = loader();
    loader.request("title");
    loader.request("title");
    assert_eq!(loader.poll(0), [fetch("title.pck")]);
    loader.request("no such group");
    assert_eq!(loader.poll(0), []);
    assert_eq!(loader.state("no such group"), GroupState::Unknown);
}

#[test]
fn progress_counts_bytes_received_then_files_decoded() {
    let clock = FakeClock::new(0);
    let mut loader = loader();
    let total = title_pack().len() as u64;
    loader.request("title");
    loader.poll(0);
    assert_eq!(
        loader.progress("title"),
        Progress {
            received: 0,
            total,
            decoded: 0,
            to_decode: 0,
        }
    );
    loader.fetch_progress("title.pck", 64);
    assert_eq!(loader.progress("title").received, 64);
    assert!((loader.progress("title").fraction() - 64.0 / (2.0 * total as f64)).abs() < 1e-12);
    loader.fetch_done("title.pck", title_pack(), 0);
    let p = loader.progress("title");
    assert_eq!((p.received, p.decoded, p.to_decode), (total, 0, 2));
    let mut decoder = Recording::new(&clock, MS);
    loader.decode(&clock, 100 * MS, &mut decoder);
    let p = loader.progress("title");
    assert_eq!((p.decoded, p.to_decode), (2, 2));
    assert_eq!(p.fraction(), 1.0);
    assert_eq!(loader.state("title"), GroupState::Ready);
}

#[test]
fn decoding_stops_once_a_frames_budget_is_spent() {
    let clock = FakeClock::new(0);
    let mut loader = loader();
    loader.request("world");
    loader.poll(0);
    loader.fetch_done("world.pck", world_pack(), 0);
    let mut decoder = Recording::new(&clock, 3 * MS);
    // A 4 ms budget: the first file takes 3, the second takes it to 6, past the budget, so it
    // stops there. At least one file is decoded each call, however long it takes.
    assert_eq!(loader.decode(&clock, 4 * MS, &mut decoder), 2);
    assert_eq!(
        decoder.decoded,
        [
            "world/world.pck/a.png (10 bytes)",
            "world/world.pck/b.png (10 bytes)"
        ]
    );
    assert_eq!(loader.state("world"), GroupState::Loading);
    assert_eq!(loader.decode(&clock, 1, &mut decoder), 1, "at least one");
    assert_eq!(loader.state("world"), GroupState::Ready);
    assert_eq!(
        loader.decode(&clock, 100 * MS, &mut decoder),
        0,
        "nothing left"
    );
}

#[test]
fn groups_decode_in_the_order_asked() {
    let clock = FakeClock::new(0);
    let mut loader = loader();
    loader.request("title");
    loader.request("world");
    loader.poll(0);
    loader.fetch_done("title.pck", title_pack(), 0);
    loader.poll(0);
    loader.fetch_done("world.pck", world_pack(), 0);
    let mut decoder = Recording::new(&clock, MS);
    loader.decode(&clock, 100 * MS, &mut decoder);
    let packs: Vec<&str> = decoder.decoded.iter().map(|d| &d[..5]).collect();
    assert_eq!(packs, ["title", "title", "world", "world", "world"]);
}

#[test]
fn a_failed_fetch_retries_with_doubling_delays_then_fails() {
    let mut loader = loader();
    loader.request("title");
    assert_eq!(loader.poll(0), [fetch("title.pck")]);
    loader.fetch_failed("title.pck", "network error", 1_000 * MS);
    assert_eq!(loader.poll(1_000 * MS + 499 * MS), [], "waiting 500 ms");
    assert_eq!(loader.poll(1_500 * MS), [fetch("title.pck")]);
    loader.fetch_failed("title.pck", "network error", 2_000 * MS);
    assert_eq!(loader.poll(2_999 * MS), [], "waiting 1 s");
    assert_eq!(loader.poll(3_000 * MS), [fetch("title.pck")]);
    loader.fetch_failed("title.pck", "network error", 4_000 * MS);
    assert_eq!(
        loader.state("title"),
        GroupState::Failed {
            error: "title.pck: network error".into()
        },
        "three attempts"
    );
    assert_eq!(
        loader.poll(100_000 * MS),
        [],
        "no more until the player retries"
    );
    assert_eq!(loader.blocking_failure(), Some("title".to_string()));
}

#[test]
fn backoff_is_capped() {
    let mut loader = Loader::new(
        vec![GroupSpec {
            name: "g".into(),
            packs: vec![PackSpec {
                file: "g.pck".into(),
                size: 1,
            }],
            optional: false,
        }],
        RetryPolicy {
            attempts: 10,
            first_delay_ns: 1_000 * MS,
            max_delay_ns: 3_000 * MS,
        },
    );
    loader.request("g");
    let mut now = 0;
    let mut waits = Vec::new();
    for _ in 0..4 {
        assert_eq!(loader.poll(now), [fetch("g.pck")]);
        loader.fetch_failed("g.pck", "offline", now);
        let next = loader.retry_at("g.pck").unwrap();
        assert_eq!(loader.poll(next - 1), [], "not before");
        waits.push((next - now) / MS);
        now = next;
    }
    assert_eq!(waits, [1_000, 2_000, 3_000, 3_000]);
}

#[test]
fn the_player_can_retry_a_failed_group() {
    let mut loader = loader();
    loader.request("title");
    for t in [0, 10_000, 20_000] {
        loader.poll(t * MS);
        loader.fetch_failed("title.pck", "offline", t * MS);
    }
    assert!(matches!(loader.state("title"), GroupState::Failed { .. }));
    loader.retry("title");
    assert_eq!(loader.state("title"), GroupState::Loading);
    assert_eq!(loader.poll(20_000 * MS), [fetch("title.pck")], "at once");
}

#[test]
fn a_damaged_download_is_retried_like_a_failed_one() {
    let clock = FakeClock::new(0);
    let mut loader = loader();
    loader.request("title");
    loader.poll(0);
    let mut damaged = title_pack();
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    loader.fetch_done("title.pck", damaged, 0);
    let mut decoder = Recording::new(&clock, MS);
    loader.decode(&clock, 100 * MS, &mut decoder);
    assert_eq!(loader.state("title"), GroupState::Loading, "retrying");
    assert_eq!(loader.poll(500 * MS), [fetch("title.pck")]);
    // The cut-short and the not-a-pack are caught before any decoding.
    loader.fetch_done("title.pck", b"<html>".to_vec(), 500 * MS);
    assert_eq!(loader.poll(1_499 * MS), []);
    assert_eq!(loader.poll(1_500 * MS), [fetch("title.pck")]);
    loader.fetch_done("title.pck", title_pack(), 1_500 * MS);
    loader.decode(&clock, 100 * MS, &mut decoder);
    assert_eq!(loader.state("title"), GroupState::Ready);
}

#[test]
fn a_file_that_wont_decode_fails_its_group_without_retrying() {
    let clock = FakeClock::new(0);
    let mut loader = loader();
    loader.request("world");
    loader.poll(0);
    loader.fetch_done("world.pck", world_pack(), 0);
    let mut decoder = Recording::new(&clock, MS);
    decoder.fail_on = Some("b.png".into());
    loader.decode(&clock, 100 * MS, &mut decoder);
    assert_eq!(
        loader.state("world"),
        GroupState::Failed {
            error: "world.pck: b.png is not an image".into()
        }
    );
    assert_eq!(loader.poll(100_000 * MS), []);
}

#[test]
fn an_optional_group_that_fails_doesnt_block() {
    let mut loader = loader();
    loader.request("extras");
    for t in [0, 10_000, 20_000] {
        loader.poll(t * MS);
        loader.fetch_failed("extras.pck", "offline", t * MS);
    }
    assert!(matches!(loader.state("extras"), GroupState::Failed { .. }));
    assert_eq!(
        loader.blocking_failure(),
        None,
        "the game plays on without it"
    );
}

#[test]
fn a_ready_groups_pack_stays_readable() {
    let clock = FakeClock::new(0);
    let mut loader = loader();
    loader.request("title");
    loader.poll(0);
    loader.fetch_done("title.pck", title_pack(), 0);
    loader.decode(&clock, 100 * MS, &mut Recording::new(&clock, 0));
    let pack = loader.pack("title.pck").unwrap();
    assert_eq!(pack.get("font.txt").unwrap(), &[2u8; 50][..]);
}

/// One step of a scripted load.
type Action<'a> = &'a dyn Fn(&mut Loader, &mut Recording);

/// GOLDEN: recorded on its first run, 2026-11-13, the same natively and as Wasm in Node.
const LOADER_GOLDEN: [Checkpoint; 4] = [
    (0, 0xeb71ed3c7b489882),
    (4, 0x611b3204d830a93d),
    (8, 0xd877a746c2cac0da),
    (10, 0x8366b6d0b7fbd342),
];

#[test]
fn a_scripted_load_replays_to_its_golden_hashes() {
    let clock = FakeClock::new(0);
    let mut loader = loader();
    let mut decoder = Recording::new(&clock, 2 * MS);
    let mut checkpoints = vec![(0, state_hash(&loader))];
    let script: [Action; 10] = [
        &|l, _| l.request("title"),
        &|l, _| l.request("world"),
        &|l, _| assert_eq!(l.poll(clock.now_ns()), [fetch("title.pck")]),
        &|l, _| l.fetch_progress("title.pck", 100),
        &|l, _| l.fetch_done("title.pck", title_pack(), clock.now_ns()),
        &|l, d| {
            l.decode(&clock, 3 * MS, d);
        },
        &|l, _| assert_eq!(l.poll(clock.now_ns()), [fetch("world.pck")]),
        &|l, _| l.fetch_failed("world.pck", "offline", clock.now_ns()),
        &|l, d| {
            l.decode(&clock, 3 * MS, d);
        },
        &|l, _| l.retry("world"),
    ];
    for (i, action) in script.iter().enumerate() {
        clock.advance(MS);
        action(&mut loader, &mut decoder);
        let done = i as u64 + 1;
        if done.is_multiple_of(4) || done == 10 {
            checkpoints.push((done, state_hash(&loader)));
        }
    }
    assert_golden(&checkpoints, &LOADER_GOLDEN);
}
