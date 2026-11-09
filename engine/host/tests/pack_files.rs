//! Native builds load the same pack files as the web, from beside the executable (track G,
//! M16 step 3, `DECISIONS.md`: "Native builds use the same pack files").
#![cfg(not(target_arch = "wasm32"))]

use engine_host::loader::{Decoder, GroupSpec, GroupState, Loader, PackSpec, RetryPolicy};
use engine_host::pack::write_pack;
use engine_host::pack_files::FileFetcher;
use engine_testkit::clock::FakeClock;
use std::path::PathBuf;

const MS: u64 = 1_000_000;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("agentic-engine-pack-files")
        .join(format!("{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn loader(size: u64) -> Loader {
    Loader::new(
        vec![GroupSpec {
            name: "title".into(),
            packs: vec![PackSpec {
                file: "title.pck".into(),
                size,
            }],
            optional: false,
        }],
        RetryPolicy {
            attempts: 2,
            first_delay_ns: 100 * MS,
            max_delay_ns: 100 * MS,
        },
    )
}

struct Names(Vec<String>);

impl Decoder for Names {
    fn decode(&mut self, _: &str, _: &str, name: &str, _: &[u8]) -> Result<(), String> {
        self.0.push(name.into());
        Ok(())
    }
}

#[test]
fn a_pack_beside_the_game_loads_through_the_same_loader() {
    let dir = dir("loads");
    let pack = write_pack(&[("logo.png", &b"png"[..])]).unwrap();
    std::fs::write(dir.join("title.pck"), &pack).unwrap();
    let mut loader = loader(pack.len() as u64);
    let mut files = FileFetcher::new(&dir);
    loader.request("title");
    let commands = loader.poll(0);
    files.run(commands, &mut loader, 0);
    assert_eq!(loader.progress("title").received, pack.len() as u64);
    let clock = FakeClock::new(0);
    let mut names = Names(Vec::new());
    loader.decode(&clock, MS, &mut names);
    assert_eq!(names.0, ["logo.png"]);
    assert_eq!(loader.state("title"), GroupState::Ready);
}

#[test]
fn a_missing_pack_fails_its_group_after_its_attempts() {
    let dir = dir("missing");
    let mut loader = loader(10);
    let mut files = FileFetcher::new(&dir);
    loader.request("title");
    let commands = loader.poll(0);
    files.run(commands, &mut loader, 0);
    assert_eq!(loader.state("title"), GroupState::Loading, "retrying");
    let commands = loader.poll(100 * MS);
    files.run(commands, &mut loader, 100 * MS);
    match loader.state("title") {
        GroupState::Failed { error } => assert!(error.starts_with("title.pck: "), "{error}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        loader.blocking_failure(),
        Some("title".into()),
        "the game shows Retry"
    );
}

#[test]
fn the_default_folder_is_the_executables() {
    let files = FileFetcher::beside_executable().unwrap();
    let exe = std::env::current_exe().unwrap();
    assert_eq!(files.dir(), exe.parent().unwrap());
}
