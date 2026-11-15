//! The web build fetches packs with `fetch`, reading each body in chunks so the bytes received
//! are counted for the loading bar (track G, M16; MDN, "Using readable streams"). Fetches run as
//! browser tasks; their reports wait in an inbox until [`WebFetcher::apply`] hands them to the
//! [`Loader`], so the loader itself stays free of I/O. Downloads use the HTTP cache only
//! (`DECISIONS.md`: "Cache: the HTTP cache only").

use crate::loader::{Command, Loader};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

enum Report {
    /// The pack's first bytes, up to the end of its index, once they have arrived.
    Head {
        file: String,
        head: Vec<u8>,
    },
    Progress {
        file: String,
        received: u64,
    },
    Done {
        file: String,
        bytes: Vec<u8>,
    },
    Failed {
        file: String,
        error: String,
    },
}

#[derive(Default)]
struct Inbox {
    reports: Vec<Report>,
    running: usize,
}

pub struct WebFetcher {
    base: String,
    inbox: Rc<RefCell<Inbox>>,
}

/// A JavaScript error's message, or its debug form.
fn describe(error: JsValue) -> String {
    js_sys::Reflect::get(&error, &"message".into())
        .ok()
        .and_then(|m| m.as_string())
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

impl WebFetcher {
    /// Fetches `<base><file>`: `base` is usually the folder the page is in (`""`).
    pub fn new(base: &str) -> WebFetcher {
        WebFetcher {
            base: base.to_string(),
            inbox: Rc::new(RefCell::new(Inbox::default())),
        }
    }

    /// Starts the loader's fetches.
    pub fn run(&mut self, commands: Vec<Command>) {
        for command in commands {
            let Command::Fetch { file } = command;
            let url = format!("{}{file}", self.base);
            let inbox = self.inbox.clone();
            inbox.borrow_mut().running += 1;
            wasm_bindgen_futures::spawn_local(async move {
                let result = fetch(&url, &file, &inbox).await;
                let mut inbox = inbox.borrow_mut();
                inbox.running -= 1;
                inbox.reports.push(match result {
                    Ok(bytes) => Report::Done { file, bytes },
                    Err(error) => Report::Failed { file, error },
                });
            });
        }
    }

    /// True when no fetch is running.
    pub fn idle(&self) -> bool {
        self.inbox.borrow().running == 0
    }

    /// Hands every report since the last call to `loader`, in order.
    pub fn apply(&mut self, loader: &mut Loader, now_ns: u64) {
        let reports = std::mem::take(&mut self.inbox.borrow_mut().reports);
        for report in reports {
            match report {
                Report::Head { file, head } => {
                    loader.fetch_head(&file, &head);
                }
                Report::Progress { file, received } => loader.fetch_progress(&file, received),
                Report::Done { file, bytes } => loader.fetch_done(&file, bytes, now_ns),
                Report::Failed { file, error } => loader.fetch_failed(&file, &error, now_ns),
            }
        }
    }
}

/// Fetches `url` whole, reporting the bytes received after each chunk, and the pack's index
/// once its first bytes hold it, so the loader can learn a size the game wasn't built with.
async fn fetch(url: &str, file: &str, inbox: &Rc<RefCell<Inbox>>) -> Result<Vec<u8>, String> {
    let window = web_sys::window().ok_or("no window")?;
    let response = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(describe)?;
    let response: web_sys::Response = response.dyn_into().map_err(describe)?;
    if !response.ok() {
        return Err(format!("HTTP {}", response.status()));
    }
    let body = response.body().ok_or("the response has no body")?;
    let reader: web_sys::ReadableStreamDefaultReader = body
        .get_reader()
        .dyn_into()
        .map_err(|o: js_sys::Object| describe(o.into()))?;
    let mut bytes = Vec::new();
    let mut head_sent = false;
    loop {
        let chunk = JsFuture::from(reader.read()).await.map_err(describe)?;
        let done = js_sys::Reflect::get(&chunk, &"done".into())
            .map_err(describe)?
            .as_bool()
            .unwrap_or(true);
        if done {
            break;
        }
        let value = js_sys::Reflect::get(&chunk, &"value".into()).map_err(describe)?;
        let value: js_sys::Uint8Array = value.dyn_into().map_err(describe)?;
        bytes.extend(value.to_vec());
        if !head_sent && let Ok(index) = crate::pack::read_index(&bytes) {
            head_sent = true;
            inbox.borrow_mut().reports.push(Report::Head {
                file: file.to_string(),
                head: bytes[..index.data_start as usize].to_vec(),
            });
        }
        inbox.borrow_mut().reports.push(Report::Progress {
            file: file.to_string(),
            received: bytes.len() as u64,
        });
    }
    Ok(bytes)
}
