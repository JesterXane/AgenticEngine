//! The web fetcher in headless Chrome (track G, M16 step 3): packs fetched with `fetch` and read
//! in counted chunks, reported to the loader; a missing file fails and retries like any other.
//! The pack is served as a `data:` URL, so the test needs no file server.

#![cfg(target_arch = "wasm32")]

use engine_host::loader::{Decoder, GroupSpec, GroupState, Loader, PackSpec, RetryPolicy};
use engine_host::pack::write_pack;
use engine_host::web_fetch::WebFetcher;
use engine_platform::storage::base64;
use engine_testkit::clock::FakeClock;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

const MS: u64 = 1_000_000;

fn loader(file: &str, size: u64) -> Loader {
    Loader::new(
        vec![GroupSpec {
            name: "title".into(),
            packs: vec![PackSpec {
                file: file.into(),
                size,
            }],
            optional: false,
        }],
        RetryPolicy {
            attempts: 2,
            first_delay_ns: 10 * MS,
            max_delay_ns: 10 * MS,
        },
    )
}

/// Lets the browser run the fetches until the fetcher has nothing in flight.
async fn settle(fetcher: &WebFetcher) {
    for _ in 0..500 {
        if fetcher.idle() {
            return;
        }
        let tick = js_sys::Promise::new(&mut |resolve, _| {
            web_sys::window()
                .unwrap()
                .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 10)
                .unwrap();
        });
        wasm_bindgen_futures::JsFuture::from(tick).await.unwrap();
    }
    panic!("the fetch never finished");
}

struct Names(Vec<String>);

impl Decoder for Names {
    fn decode(&mut self, _: &str, _: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.0.push(format!("{name} {}", bytes.len()));
        Ok(())
    }
}

#[wasm_bindgen_test]
async fn a_fetched_pack_reaches_the_loader_with_its_bytes_counted() {
    let pack = write_pack(&[("logo.png", &[9u8; 3000][..])]).unwrap();
    // The fetcher asks for `<base><file>`.
    let file = base64::encode(&pack);
    let mut loader = loader(&file, pack.len() as u64);
    let mut fetcher = WebFetcher::new("data:application/octet-stream;base64,");
    loader.request("title");
    fetcher.run(loader.poll(0));
    assert!(!fetcher.idle());
    settle(&fetcher).await;
    fetcher.apply(&mut loader, 0);
    let progress = loader.progress("title");
    assert_eq!(progress.received, pack.len() as u64);
    assert_eq!(progress.to_decode, 1);
    let clock = FakeClock::new(0);
    let mut names = Names(Vec::new());
    loader.decode(&clock, MS, &mut names);
    assert_eq!(names.0, ["logo.png 3000"]);
    assert_eq!(loader.state("title"), GroupState::Ready);
}

#[wasm_bindgen_test]
async fn a_missing_file_fails_and_retries() {
    let mut loader = loader("no-such-pack.pck", 10);
    let mut fetcher = WebFetcher::new("/definitely-missing/");
    loader.request("title");
    fetcher.run(loader.poll(0));
    settle(&fetcher).await;
    fetcher.apply(&mut loader, 0);
    assert_eq!(
        loader.retry_at("no-such-pack.pck"),
        Some(10 * MS),
        "retrying"
    );
    fetcher.run(loader.poll(10 * MS));
    settle(&fetcher).await;
    fetcher.apply(&mut loader, 10 * MS);
    match loader.state("title") {
        GroupState::Failed { error } => assert!(error.contains("no-such-pack.pck"), "{error}"),
        other => panic!("{other:?}"),
    }
}

#[wasm_bindgen_test]
async fn a_fetched_packs_size_comes_from_its_index() {
    // The game doesn't know the pack's size (track G, packaging a game outside the engine, Q6
    // (a), step E12): the fetcher reports the pack's index from its first bytes.
    let pack = write_pack(&[("logo.png", &[7u8; 5000][..])]).unwrap();
    let file = base64::encode(&pack);
    let mut loader = Loader::new(
        vec![GroupSpec {
            name: "title".into(),
            packs: vec![PackSpec::size_from_index(&file)],
            optional: false,
        }],
        RetryPolicy {
            attempts: 1,
            first_delay_ns: MS,
            max_delay_ns: MS,
        },
    );
    let mut fetcher = WebFetcher::new("data:application/octet-stream;base64,");
    loader.request("title");
    assert_eq!(loader.progress("title").total, 0);
    fetcher.run(loader.poll(0));
    settle(&fetcher).await;
    fetcher.apply(&mut loader, 0);
    let progress = loader.progress("title");
    assert_eq!(progress.total, pack.len() as u64);
    assert_eq!(progress.received, pack.len() as u64);
}
