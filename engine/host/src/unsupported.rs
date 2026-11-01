//! The failure screen (`DECISIONS.md`, "3b-P step 3, the no-GPU failure screen"): when a browser
//! offers neither WebGPU nor WebGL2, or its graphics fail to start, the web host replaces the
//! canvas with a panel naming the game, the reason and what to try. Natively the error goes to
//! the console.

use std::fmt;

/// The failure screen's wording; the engine's by default, a game may give its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsupportedText {
    /// The reason when the browser offers neither WebGPU nor WebGL2.
    pub no_backend: String,
    /// The reason when an adapter's device or surface fails to open.
    pub no_device: String,
    /// What the player can try.
    pub help: String,
}

impl Default for UnsupportedText {
    fn default() -> Self {
        UnsupportedText {
            no_backend:
                "This browser offers neither WebGPU nor WebGL2, which the game needs to draw."
                    .into(),
            no_device: "This browser's graphics failed to start.".into(),
            help: "Try an up-to-date Chrome, Edge, Firefox or Safari, and check that hardware \
                   acceleration is turned on in its settings."
                .into(),
        }
    }
}

/// Why the display didn't start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartError {
    /// No WebGPU adapter, and no WebGL2 context or adapter (natively: no adapter at all).
    NoBackend,
    /// An adapter, but its device or surface failed to open.
    Failed(String),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::NoBackend => write!(f, "no GPU adapter: neither WebGPU nor WebGL2"),
            StartError::Failed(error) => write!(f, "{error}"),
        }
    }
}

/// The panel's heading, reason and help for `title`.
pub fn panel_lines(title: &str, text: &UnsupportedText, error: &StartError) -> [String; 3] {
    let reason = match error {
        StartError::NoBackend => &text.no_backend,
        StartError::Failed(_) => &text.no_device,
    };
    [
        format!("{title} can't run in this browser"),
        reason.clone(),
        text.help.clone(),
    ]
}

/// Replaces `canvas` with the panel (`id="engine-unsupported"`): a heading and two paragraphs.
#[cfg(target_arch = "wasm32")]
pub(crate) fn show_panel(canvas: &web_sys::HtmlCanvasElement, lines: &[String; 3]) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Ok(panel) = document.create_element("div") else {
        return;
    };
    panel.set_id("engine-unsupported");
    let _ = panel.set_attribute(
        "style",
        "font-family: system-ui, sans-serif; max-width: 36em; margin: 3em auto; padding: 1.5em; \
         line-height: 1.5; color: #f2ecdf; background: #1d1a26; border-radius: 8px;",
    );
    for (tag, line) in ["h1", "p", "p"].iter().zip(lines) {
        if let Ok(element) = document.create_element(tag) {
            element.set_text_content(Some(line));
            let _ = panel.append_child(&element);
        }
    }
    let _ = canvas.replace_with_with_node_1(&panel);
}
