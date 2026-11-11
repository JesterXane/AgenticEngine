//! M15 wave 2: reading what ComfyUI's HTTP API answers (`DECISIONS.md`, 2026-11-10, "Track G wave
//! 2, M15 the asset pipeline", Q17 and Q19). The replies in `fixtures/comfy/` were recorded from
//! ComfyUI v0.44.0 on the dev box on Nov 10, 2026 (`fixtures/comfy/README.md`). No test here
//! touches the network.

use engine_agent::comfy::{
    FileRef, Progress, describe, progress, prompt_request, queued, view_path,
};
use engine_agent::job::RunError;
use engine_core::json;

const SYSTEM_STATS: &str = include_str!("fixtures/comfy/system_stats.json");
const BLANK_JOB: &str = include_str!("fixtures/comfy/workflow.blank.api.json");
const PROMPT_OK: &str = include_str!("fixtures/comfy/prompt.ok.json");
const HISTORY_DONE: &str = include_str!("fixtures/comfy/history.done.json");
const HISTORY_UNKNOWN: &str = include_str!("fixtures/comfy/history.unknown-id.json");
const UNKNOWN_CLASS: &str = include_str!("fixtures/comfy/prompt.unknown-class.json");
const MISSING_INPUT: &str = include_str!("fixtures/comfy/prompt.missing-input.json");
const BAD_VALUE: &str = include_str!("fixtures/comfy/prompt.bad-value.json");
const NO_PROMPT: &str = include_str!("fixtures/comfy/prompt.no-prompt.json");
const NOT_JSON: &str = include_str!("fixtures/comfy/prompt.not-json.txt");

/// The id ComfyUI gave the recorded job.
const ID: &str = "1f5e2453-050c-467a-8364-64eda74a9ba4";

fn refused(message: &str) -> Result<String, RunError> {
    Err(RunError::Refused(message.to_owned()))
}

// ---------------------------------------------------------------------------------------------
// Queuing a job
// ---------------------------------------------------------------------------------------------

#[test]
fn a_job_is_sent_as_the_prompt_of_a_request() {
    let job = json::parse(BLANK_JOB).unwrap();
    assert_eq!(prompt_request(&job), format!("{{\"prompt\":{BLANK_JOB}}}"));
    // The request is JSON, and its prompt is the job.
    let request = json::parse(&prompt_request(&job)).unwrap();
    assert_eq!(request.get("prompt"), Some(&job));
}

#[test]
fn a_queued_job_gives_its_id() {
    assert_eq!(queued(200, PROMPT_OK), Ok(ID.to_owned()));
}

#[test]
fn a_refused_job_says_what_comfyui_said() {
    assert_eq!(
        queued(400, UNKNOWN_CLASS),
        refused(
            "Node 'NoSuchNodeClass' not found. The custom node may not be installed. (Node ID '#1')"
        )
    );
    assert_eq!(
        queued(400, MISSING_INPUT),
        refused(
            "Prompt outputs failed validation (Required input is missing: images); node \"2\" (SaveImage): Required input is missing (images)"
        )
    );
    assert_eq!(
        queued(400, BAD_VALUE),
        refused(
            "Prompt outputs failed validation; node \"1\" (EmptyImage): Failed to convert an input value to a INT value (width, wide, invalid literal for int() with base 10: 'wide')"
        )
    );
    assert_eq!(queued(400, NO_PROMPT), refused("No prompt provided"));
}

#[test]
fn node_errors_refuse_a_job_whatever_the_status() {
    // Node errors beside an id: the reply is read as a refusal, not as queued.
    let body = r#"{"prompt_id": "abc", "number": 1, "node_errors": {"7": {"errors": [{"type": "t", "message": "Bad seed", "details": "", "extra_info": {}}], "dependent_outputs": [], "class_type": "Sampler"}}}"#;
    assert_eq!(queued(200, body), refused("node \"7\" (Sampler): Bad seed"));
}

#[test]
fn a_reply_that_cannot_be_read_is_a_transport_error() {
    assert_eq!(
        queued(500, NOT_JSON),
        Err(RunError::Transport(
            "the reply to /prompt isn't JSON (HTTP 500: 500 Internal Server Error)".to_owned()
        ))
    );
    assert_eq!(
        queued(200, r#"{"number": 0, "node_errors": {}}"#),
        Err(RunError::Transport(
            "the reply to /prompt has no `prompt_id` (HTTP 200)".to_owned()
        ))
    );
    assert_eq!(
        queued(503, PROMPT_OK),
        Err(RunError::Transport(
            "the reply to /prompt has no `prompt_id` (HTTP 503)".to_owned()
        )),
        "an id is only trusted on a 200"
    );
    assert_eq!(
        queued(200, ""),
        Err(RunError::Transport(
            "the reply to /prompt isn't JSON (HTTP 200: )".to_owned()
        ))
    );
}

// ---------------------------------------------------------------------------------------------
// Following a job in the history
// ---------------------------------------------------------------------------------------------

#[test]
fn a_finished_job_lists_the_files_it_saved_and_its_time() {
    assert_eq!(
        progress(HISTORY_DONE, ID),
        Ok(Progress::Done {
            files: vec![FileRef {
                filename: "agentic_fixture_00001_.png".to_owned(),
                subfolder: String::new(),
                kind: "output".to_owned(),
            }],
            // execution_start at ...992773 and execution_success at ...992785, in milliseconds.
            gpu_seconds: Some(0.012),
        })
    );
}

#[test]
fn a_job_with_no_entry_yet_is_pending() {
    assert_eq!(progress(HISTORY_UNKNOWN, ID), Ok(Progress::Pending));
    assert_eq!(
        progress(HISTORY_DONE, "00000000-0000-0000-0000-000000000000"),
        Ok(Progress::Pending),
        "another job's entry isn't this job's"
    );
}

#[test]
fn an_entry_that_is_not_complete_is_pending() {
    let running = HISTORY_DONE.replace("\"completed\": true", "\"completed\": false");
    assert_ne!(running, HISTORY_DONE);
    assert_eq!(progress(&running, ID), Ok(Progress::Pending));
    let no_status = format!("{{\"{ID}\": {{\"outputs\": {{}}}}}}");
    assert_eq!(progress(&no_status, ID), Ok(Progress::Pending));
}

#[test]
fn a_finished_job_with_no_saved_file_lists_none() {
    // The runner checks for outputs, not just an entry: an empty list is its to refuse.
    let empty = format!(
        "{{\"{ID}\": {{\"outputs\": {{}}, \"status\": {{\"status_str\": \"success\", \"completed\": true, \"messages\": []}}}}}}"
    );
    assert_eq!(
        progress(&empty, ID),
        Ok(Progress::Done {
            files: Vec::new(),
            gpu_seconds: None,
        })
    );
    // A preview is ComfyUI's `temp` type, not a saved file.
    let preview = HISTORY_DONE.replace("\"type\": \"output\"", "\"type\": \"temp\"");
    assert_ne!(preview, HISTORY_DONE);
    assert_eq!(
        progress(&preview, ID),
        Ok(Progress::Done {
            files: Vec::new(),
            gpu_seconds: Some(0.012),
        })
    );
}

#[test]
fn a_job_whose_status_is_not_success_failed() {
    // Not recorded from ComfyUI (a failed run needs a model): the shape is the recorded entry
    // with another status, and one with an error message added.
    let failed = HISTORY_DONE.replace("\"status_str\": \"success\"", "\"status_str\": \"error\"");
    assert_ne!(failed, HISTORY_DONE);
    assert_eq!(
        progress(&failed, ID),
        Err(RunError::Failed("ComfyUI reported `error`".to_owned()))
    );
    let said = failed.replace(
        "[\"execution_success\", {",
        "[\"execution_error\", {\"exception_message\": \"out of memory\\n\", ",
    );
    assert_ne!(said, failed);
    assert_eq!(
        progress(&said, ID),
        Err(RunError::Failed(
            "ComfyUI reported `error`: out of memory".to_owned()
        ))
    );
}

#[test]
fn a_history_that_cannot_be_read_is_a_transport_error() {
    let Err(RunError::Transport(message)) = progress("<html>", ID) else {
        panic!("read");
    };
    assert!(
        message.starts_with("the history reply isn't JSON: line 1, column 1"),
        "{message}"
    );
    assert_eq!(
        progress("[]", ID),
        Err(RunError::Transport(
            "the history reply must be an object, not an array".to_owned()
        ))
    );
}

// ---------------------------------------------------------------------------------------------
// Fetching a file, and describing the runner
// ---------------------------------------------------------------------------------------------

#[test]
fn a_file_is_fetched_by_its_name_folder_and_type() {
    let Ok(Progress::Done { files, .. }) = progress(HISTORY_DONE, ID) else {
        panic!("not done");
    };
    assert_eq!(
        view_path(&files[0]),
        "/view?filename=agentic_fixture_00001_.png&subfolder=&type=output"
    );
    let odd = FileRef {
        filename: "a b&c=d/\u{e9}~.png".to_owned(),
        subfolder: "sets/one two".to_owned(),
        kind: "output".to_owned(),
    };
    assert_eq!(
        view_path(&odd),
        "/view?filename=a%20b%26c%3Dd%2F%C3%A9~.png&subfolder=sets%2Fone%20two&type=output"
    );
}

#[test]
fn the_runner_is_described_from_its_system_stats() {
    assert_eq!(
        describe(SYSTEM_STATS),
        Ok(
            "ComfyUI 0.44.0 (Python 3.13.14, PyTorch 2.14.1+cu130) on cuda:0 NVIDIA GeForce RTX 5070 Ti : cudaMallocAsync"
                .to_owned()
        )
    );
    assert_eq!(
        describe("{\"system\": {}}"),
        Err(RunError::Transport(
            "the system_stats reply has no `comfyui_version`".to_owned()
        ))
    );
    assert!(matches!(describe("nope"), Err(RunError::Transport(_))));
}

// ---------------------------------------------------------------------------------------------
// Uploading a reference image, and a sampler's seed
// ---------------------------------------------------------------------------------------------

const UPLOAD_OK: &str = include_str!("fixtures/comfy/upload.ok.json");
const UPLOAD_AGAIN: &str = include_str!("fixtures/comfy/upload.again.json");
const LOAD_JOB: &str = include_str!("fixtures/comfy/workflow.load.api.json");
const HISTORY_LOAD: &str = include_str!("fixtures/comfy/history.load.json");
const MISSING_IMAGE: &str = include_str!("fixtures/comfy/prompt.missing-image.json");
const KSAMPLER: &str = include_str!("fixtures/comfy/object_info.KSampler.json");

#[test]
fn an_image_is_uploaded_as_one_form_field() {
    let (content_type, body) =
        engine_agent::comfy::upload_request("abc123.png", b"\x89PNG bytes").unwrap();
    assert_eq!(
        content_type,
        "multipart/form-data; boundary=engine-agent-upload"
    );
    assert_eq!(
        body,
        b"--engine-agent-upload\r\nContent-Disposition: form-data; name=\"image\"; filename=\"abc123.png\"\r\nContent-Type: application/octet-stream\r\n\r\n\x89PNG bytes\r\n--engine-agent-upload--\r\n"
    );
}

#[test]
fn the_form_boundary_never_occurs_in_the_image() {
    let image = b"..engine-agent-upload..engine-agent-uploadx..";
    let (content_type, body) = engine_agent::comfy::upload_request("a.png", image).unwrap();
    assert_eq!(
        content_type,
        "multipart/form-data; boundary=engine-agent-uploadxx"
    );
    assert!(body.starts_with(b"--engine-agent-uploadxx\r\n"));
    assert!(body.ends_with(b"\r\n--engine-agent-uploadxx--\r\n"));
}

#[test]
fn an_upload_name_must_be_a_plain_file_name() {
    for name in [
        "",
        "a b.png",
        "sets/a.png",
        "a\".png",
        "caf\u{e9}.png",
        "a\r\n.png",
    ] {
        assert_eq!(
            engine_agent::comfy::upload_request(name, b"x"),
            Err(RunError::Transport(format!(
                "`{name}` isn't a plain file name to upload an image under"
            )))
        );
    }
}

#[test]
fn an_accepted_upload_gives_the_name_to_load_it_by() {
    use engine_agent::comfy::uploaded;
    assert_eq!(
        uploaded(200, UPLOAD_OK),
        Ok("agentic_fixture_upload.png".to_owned())
    );
    assert_eq!(
        uploaded(200, UPLOAD_AGAIN),
        Ok("agentic_fixture_upload.png".to_owned()),
        "the same name sent twice came back as the same name"
    );
    // The job recorded after the upload loaded the image by that name, and succeeded.
    assert!(LOAD_JOB.contains("\"image\":\"agentic_fixture_upload.png\""));
    let id = "11fc1595-8ded-46bb-8a3b-b1d9f74f6f92";
    assert!(matches!(
        progress(HISTORY_LOAD, id),
        Ok(Progress::Done { files, gpu_seconds: Some(seconds) }) if files.len() == 1 && seconds == 0.032
    ));
    // Not recorded: an upload into a subfolder. The name is then read as folder and name.
    assert_eq!(
        uploaded(
            200,
            r#"{"name": "a.png", "subfolder": "refs", "type": "input"}"#
        ),
        Ok("refs/a.png".to_owned())
    );
}

#[test]
fn an_upload_that_is_not_accepted_is_a_transport_error() {
    use engine_agent::comfy::uploaded;
    assert_eq!(
        uploaded(400, ""),
        Err(RunError::Transport(
            "the image upload wasn't accepted (HTTP 400: )".to_owned()
        ))
    );
    assert_eq!(
        uploaded(200, "{}"),
        Err(RunError::Transport(
            "the image upload wasn't accepted (HTTP 200: {})".to_owned()
        ))
    );
    assert!(matches!(
        uploaded(500, UPLOAD_OK),
        Err(RunError::Transport(_))
    ));
}

#[test]
fn a_job_that_names_an_image_comfyui_lacks_is_refused() {
    assert_eq!(
        queued(400, MISSING_IMAGE),
        refused(
            "Prompt outputs failed validation; node \"1\" (LoadImage): Custom validation failed for node (image - Invalid image file: agentic-no-such-upload.png)"
        )
    );
}

#[test]
fn the_built_in_sampler_takes_any_seed_a_variant_can_have() {
    // `variant_seed` gives any u64. ComfyUI's own sampler node says its seed runs to u64's end.
    let info = json::parse(KSAMPLER).unwrap();
    let seed = info
        .get("KSampler")
        .and_then(|node| node.get("input"))
        .and_then(|input| input.get("required"))
        .and_then(|required| required.get("seed"))
        .and_then(json::Json::as_array)
        .unwrap();
    assert_eq!(seed[0].as_str(), Some("INT"));
    assert_eq!(seed[1].get("min").and_then(json::Json::as_u64), Some(0));
    assert_eq!(
        seed[1].get("max").and_then(json::Json::as_u64),
        Some(u64::MAX)
    );
}
