//! What ComfyUI's HTTP API takes and answers, as text: building a job's request and reading the
//! replies. Nothing here touches the network; xtask's runner sends and fetches.
//!
//! Decided in `DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline" (Q17: ComfyUI's
//! HTTP API behind the `Runner` trait; Q19: completion is found by polling the history route, and
//! the runner checks for outputs, not just an entry).
//!
//! The shapes read here are the ones ComfyUI v0.44.0 gave on the dev box on Nov 10, 2026, kept in
//! `tests/fixtures/comfy/` with the script that recorded them. No failed run was recorded (that
//! needs a model), so how a failed job looks in the history is not confirmed: an entry whose
//! status isn't `success` is read as a failure.

use crate::job::RunError;
use engine_core::json::{self, Json};

/// The body of `POST /prompt` for a filled workflow: `{"prompt": <workflow>}`.
pub fn prompt_request(workflow: &Json) -> String {
    format!("{{\"prompt\":{}}}", workflow.to_text())
}

/// `message`, with `details` after it in brackets when they add anything.
fn with_details(message: &str, details: &str) -> String {
    if details.is_empty() || details == message {
        message.to_string()
    } else {
        format!("{message} ({details})")
    }
}

fn text<'j>(json: &'j Json, key: &str) -> &'j str {
    json.get(key).and_then(Json::as_str).unwrap_or("")
}

/// What an error reply to `POST /prompt` says, in one line: its error, then each node's errors.
fn refusal(reply: &Json) -> String {
    let mut out = match reply.get("error") {
        Some(error) => with_details(text(error, "message"), text(error, "details")),
        None => String::new(),
    };
    let nodes = reply
        .get("node_errors")
        .and_then(Json::as_object)
        .unwrap_or(&[]);
    for (id, node) in nodes {
        let errors = node.get("errors").and_then(Json::as_array).unwrap_or(&[]);
        for error in errors {
            if !out.is_empty() {
                out.push_str("; ");
            }
            out.push_str(&format!(
                "node \"{id}\" ({}): {}",
                text(node, "class_type"),
                with_details(text(error, "message"), text(error, "details"))
            ));
        }
    }
    out
}

/// Reads the reply to `POST /prompt`: the job's `prompt_id` when it was queued.
///
/// A reply with an error or with node errors is [`RunError::Refused`], saying what ComfyUI said.
/// A reply that isn't JSON, or is neither an id nor an error, is [`RunError::Transport`].
pub fn queued(status: u16, body: &str) -> Result<String, RunError> {
    let Ok(reply) = json::parse(body) else {
        let first = body.lines().next().unwrap_or("").trim();
        return Err(RunError::Transport(format!(
            "the reply to /prompt isn't JSON (HTTP {status}: {first})"
        )));
    };
    let refused = refusal(&reply);
    if !refused.is_empty() {
        return Err(RunError::Refused(refused));
    }
    match reply.get("prompt_id").and_then(Json::as_str) {
        Some(id) if status == 200 && !id.is_empty() => Ok(id.to_string()),
        _ => Err(RunError::Transport(format!(
            "the reply to /prompt has no `prompt_id` (HTTP {status})"
        ))),
    }
}

/// A file ComfyUI made, as the history names it: what `GET /view` needs to fetch it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRef {
    pub filename: String,
    pub subfolder: String,
    /// ComfyUI's `type`: `output` for a saved file.
    pub kind: String,
}

/// Where a job stands, from its history.
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    /// The history has no entry for the job yet, or the entry isn't complete.
    Pending,
    /// The job succeeded.
    Done {
        /// The files it saved (ComfyUI's `output` type), in the history's order. Empty when it
        /// saved none, which the runner treats as a failure.
        files: Vec<FileRef>,
        /// From the start message to the success message, when the history has both.
        gpu_seconds: Option<f64>,
    },
}

/// A status message's timestamp in milliseconds, by the message's name.
fn timestamp(messages: &[Json], name: &str) -> Option<u64> {
    messages
        .iter()
        .find_map(|message| match message.as_array()? {
            [Json::Str(kind), data] if kind == name => data.get("timestamp")?.as_u64(),
            _ => None,
        })
}

/// What a failed job's history says: the first error message's text, if there is one.
fn failure(status: &Json, messages: &[Json]) -> String {
    let said = messages
        .iter()
        .find_map(|message| match message.as_array()? {
            [Json::Str(kind), data] if kind.contains("error") => {
                let said = text(data, "exception_message").trim();
                (!said.is_empty()).then(|| said.to_string())
            }
            _ => None,
        });
    let state = text(status, "status_str");
    match said {
        Some(said) => format!("ComfyUI reported `{state}`: {said}"),
        None => format!("ComfyUI reported `{state}`"),
    }
}

/// Reads the reply to `GET /history/<prompt_id>`.
///
/// No entry for the job, or an entry that isn't complete, is [`Progress::Pending`]. A complete
/// entry whose status is `success` is [`Progress::Done`] with the files it saved. Any other
/// status is [`RunError::Failed`]. A reply that can't be read is [`RunError::Transport`].
pub fn progress(body: &str, prompt_id: &str) -> Result<Progress, RunError> {
    let reply = json::parse(body)
        .map_err(|error| RunError::Transport(format!("the history reply isn't JSON: {error}")))?;
    if reply.as_object().is_none() {
        return Err(RunError::Transport(format!(
            "the history reply must be an object, not {}",
            reply.kind()
        )));
    }
    let Some(entry) = reply.get(prompt_id) else {
        return Ok(Progress::Pending);
    };
    let status = entry.get("status").unwrap_or(&Json::Null);
    let messages = status
        .get("messages")
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    let state = text(status, "status_str");
    if state != "success" && !state.is_empty() {
        return Err(RunError::Failed(failure(status, messages)));
    }
    if status.get("completed").and_then(Json::as_bool) != Some(true) {
        return Ok(Progress::Pending);
    }
    let mut files = Vec::new();
    let outputs = entry
        .get("outputs")
        .and_then(Json::as_object)
        .unwrap_or(&[]);
    for (_, node) in outputs {
        for (_, list) in node.as_object().unwrap_or(&[]) {
            for item in list.as_array().unwrap_or(&[]) {
                let Some(filename) = item.get("filename").and_then(Json::as_str) else {
                    continue;
                };
                let kind = text(item, "type");
                if kind == "output" {
                    files.push(FileRef {
                        filename: filename.to_string(),
                        subfolder: text(item, "subfolder").to_string(),
                        kind: kind.to_string(),
                    });
                }
            }
        }
    }
    let gpu_seconds = match (
        timestamp(messages, "execution_start"),
        timestamp(messages, "execution_success"),
    ) {
        (Some(start), Some(end)) if end >= start => {
            // Milliseconds as whole numbers, far below 2^53, so the division is the only rounding.
            #[allow(
                clippy::cast_precision_loss,
                reason = "a job's milliseconds are far below 2^53"
            )]
            let seconds = (end - start) as f64 / 1000.0;
            Some(seconds)
        }
        _ => None,
    };
    Ok(Progress::Done { files, gpu_seconds })
}

/// Text as a URL query value: everything but ASCII letters, digits, `-`, `_`, `.` and `~` is
/// percent-encoded, byte by byte.
fn query_value(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The path and query that fetch a file: `GET /view?filename=..&subfolder=..&type=..`.
pub fn view_path(file: &FileRef) -> String {
    format!(
        "/view?filename={}&subfolder={}&type={}",
        query_value(&file.filename),
        query_value(&file.subfolder),
        query_value(&file.kind)
    )
}

/// The content type and body of `POST /upload/image` for one image: `multipart/form-data` with
/// a single field, `image`, carrying the bytes under `name`.
///
/// `name` must be a plain file name of ASCII letters, digits, `.`, `-` and `_`, so it needs no
/// quoting in the form; the runner's names are a SHA-256 and an extension.
pub fn upload_request(name: &str, bytes: &[u8]) -> Result<(String, Vec<u8>), RunError> {
    let plain = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if !plain {
        return Err(RunError::Transport(format!(
            "`{name}` isn't a plain file name to upload an image under"
        )));
    }
    // The boundary mustn't occur in the image; lengthen it until it doesn't.
    let mut boundary = String::from("engine-agent-upload");
    while bytes
        .windows(boundary.len())
        .any(|window| window == boundary.as_bytes())
    {
        boundary.push('x');
    }
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Ok((format!("multipart/form-data; boundary={boundary}"), body))
}

/// Reads the reply to `POST /upload/image`: the name a workflow should load the image by, which
/// is the reply's `name`, under its `subfolder` when it has one.
pub fn uploaded(status: u16, body: &str) -> Result<String, RunError> {
    let reply = json::parse(body).ok();
    let name = reply.as_ref().map_or("", |reply| text(reply, "name"));
    if status != 200 || name.is_empty() {
        let first = body.lines().next().unwrap_or("").trim();
        return Err(RunError::Transport(format!(
            "the image upload wasn't accepted (HTTP {status}: {first})"
        )));
    }
    let subfolder = reply.as_ref().map_or("", |reply| text(reply, "subfolder"));
    Ok(if subfolder.is_empty() {
        name.to_string()
    } else {
        format!("{subfolder}/{name}")
    })
}

/// Reads the reply to `GET /system_stats` into one line for provenance: ComfyUI's version, its
/// Python and PyTorch, and its first device.
pub fn describe(body: &str) -> Result<String, RunError> {
    let reply = json::parse(body).map_err(|error| {
        RunError::Transport(format!("the system_stats reply isn't JSON: {error}"))
    })?;
    let system = reply.get("system").unwrap_or(&Json::Null);
    let version = text(system, "comfyui_version");
    if version.is_empty() {
        return Err(RunError::Transport(
            "the system_stats reply has no `comfyui_version`".to_string(),
        ));
    }
    let python = text(system, "python_version")
        .split_whitespace()
        .next()
        .unwrap_or("");
    let device = reply
        .get("devices")
        .and_then(Json::as_array)
        .and_then(|devices| devices.first())
        .map_or("", |device| text(device, "name"));
    Ok(format!(
        "ComfyUI {version} (Python {python}, PyTorch {}) on {device}",
        text(system, "pytorch_version")
    ))
}
