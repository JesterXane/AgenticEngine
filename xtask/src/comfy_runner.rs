//! The asset pipeline's ComfyUI runner (track G, M15 wave 2): `engine_agent::job::Runner` over
//! ComfyUI's HTTP API, and starting and stopping ComfyUI itself.
//!
//! Decided in `DECISIONS.md`, 2026-11-10: "Track G wave 2, M15 the asset pipeline" (Q17: ComfyUI
//! behind the `Runner` trait; Q19: our own HTTP client, completion by polling the history, and
//! outputs checked, not just an entry) and "Track G, M15 the runner on the dev box" (`cargo xtask`
//! starts ComfyUI when it isn't running and stops it again only if it started it).
//!
//! The text of every request and reply is `engine_agent::comfy`'s; this file sends and fetches.

use crate::http::{Client, Reply};
use engine_agent::comfy::{self, Progress};
use engine_agent::job::{Finished, Job, Output, RunError, Runner};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Runs jobs on a ComfyUI server.
#[derive(Clone, Debug)]
pub struct ComfyRunner {
    pub client: Client,
    /// How long to wait between looks at a job's history.
    pub poll: Duration,
    /// How long one job may take before the run gives up on it.
    pub job_timeout: Duration,
}

impl ComfyRunner {
    /// A runner for the ComfyUI at `client`, looking at a job's history twice a second and
    /// giving a job up to 30 minutes. Both numbers are the builder's, not measured.
    pub fn new(client: Client) -> ComfyRunner {
        ComfyRunner {
            client,
            poll: Duration::from_millis(500),
            job_timeout: Duration::from_secs(30 * 60),
        }
    }

    fn get(&self, path: &str) -> Result<Reply, RunError> {
        self.client.get(path).map_err(RunError::Transport)
    }

    fn post(&self, path: &str, content_type: &str, body: &[u8]) -> Result<Reply, RunError> {
        self.client
            .post(path, content_type, body)
            .map_err(RunError::Transport)
    }
}

impl Runner for ComfyRunner {
    fn describe(&mut self) -> Result<String, RunError> {
        let reply = self.get("/system_stats")?;
        if reply.status != 200 {
            return Err(RunError::Transport(format!(
                "GET /system_stats answered HTTP {}",
                reply.status
            )));
        }
        comfy::describe(&reply.text())
    }

    fn upload(&mut self, name: &str, bytes: &[u8]) -> Result<String, RunError> {
        let (content_type, body) = comfy::upload_request(name, bytes)?;
        let reply = self.post("/upload/image", &content_type, &body)?;
        comfy::uploaded(reply.status, &reply.text())
    }

    fn run(&mut self, job: &Job) -> Result<Finished, RunError> {
        let started = Instant::now();
        let request = comfy::prompt_request(&job.workflow);
        let reply = self.post("/prompt", "application/json", request.as_bytes())?;
        let id = comfy::queued(reply.status, &reply.text())?;
        let (files, gpu_seconds) = loop {
            let history = self.get(&format!("/history/{id}"))?;
            if history.status != 200 {
                return Err(RunError::Transport(format!(
                    "GET /history/{id} answered HTTP {}",
                    history.status
                )));
            }
            match comfy::progress(&history.text(), &id)? {
                Progress::Done { files, gpu_seconds } => break (files, gpu_seconds),
                Progress::Pending if started.elapsed() >= self.job_timeout => {
                    return Err(RunError::Failed(format!(
                        "no result after {} seconds; the job {id} may still be running in ComfyUI",
                        self.job_timeout.as_secs()
                    )));
                }
                Progress::Pending => std::thread::sleep(self.poll),
            }
        };
        let mut outputs = Vec::new();
        for file in &files {
            let path = comfy::view_path(file);
            let reply = self.get(&path)?;
            if reply.status != 200 {
                return Err(RunError::Failed(format!(
                    "the job's file `{}` couldn't be fetched (GET {path} answered HTTP {})",
                    file.filename, reply.status
                )));
            }
            outputs.push(Output {
                name: file.filename.clone(),
                bytes: reply.body,
            });
        }
        Ok(Finished {
            outputs,
            // ComfyUI's own start and success times when the history has them; else the time
            // from sending the job to reading its result, which includes the wait in the queue.
            gpu_seconds: gpu_seconds.unwrap_or_else(|| started.elapsed().as_secs_f64()),
        })
    }
}

/// A ComfyUI server this process may have started. Dropping it stops the server if, and only
/// if, this process started it.
#[derive(Debug)]
pub struct Server {
    child: Option<Child>,
}

/// The command that starts the Windows portable build in `root` without opening a browser tab:
/// the program, its arguments and its working folder. The arguments are the ones ComfyUI itself
/// reported in `/system_stats` when it was started this way on the dev box
/// (`engine/agent/tests/fixtures/comfy/system_stats.json`, `argv`), after Python's own `-s`.
pub fn start_command(root: &Path) -> (PathBuf, [&'static str; 4], PathBuf) {
    (
        root.join("python_embeded").join("python.exe"),
        [
            "-s",
            "ComfyUI\\main.py",
            "--windows-standalone-build",
            "--disable-auto-launch",
        ],
        root.to_path_buf(),
    )
}

impl Server {
    /// Makes sure a ComfyUI answers at `client`. If one already does, it is used and left
    /// running. Otherwise the portable build in `root` is started, its output going to `log`,
    /// and this waits up to `wait` for `/system_stats` to answer.
    pub fn ensure(
        client: &Client,
        root: Option<&Path>,
        log: &Path,
        wait: Duration,
    ) -> Result<Server, String> {
        if client.is_up() {
            return Ok(Server { child: None });
        }
        let Some(root) = root else {
            return Err(format!(
                "nothing answers at {}, and no ComfyUI folder was given to start it from",
                client.base()
            ));
        };
        let (program, args, folder) = start_command(root);
        if !program.is_file() {
            return Err(format!(
                "`{}` isn't ComfyUI's Windows portable folder: it has no python_embeded\\python.exe",
                root.display()
            ));
        }
        let out = std::fs::File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
        let err = out
            .try_clone()
            .map_err(|e| format!("{}: {e}", log.display()))?;
        let child = Command::new(&program)
            .args(args)
            .current_dir(&folder)
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .spawn()
            .map_err(|e| format!("{}: {e}", program.display()))?;
        // From here the server is stopped on any way out, by `Drop`.
        let mut server = Server { child: Some(child) };
        let started = Instant::now();
        loop {
            if client.is_up() && client.get("/system_stats").is_ok_and(|r| r.status == 200) {
                return Ok(server);
            }
            if let Some(child) = &mut server.child
                && let Ok(Some(status)) = child.try_wait()
            {
                return Err(format!(
                    "ComfyUI stopped while starting ({status}); its output is in {}",
                    log.display()
                ));
            }
            if started.elapsed() >= wait {
                return Err(format!(
                    "ComfyUI didn't answer at {} within {} seconds; its output is in {}",
                    client.base(),
                    wait.as_secs(),
                    log.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Whether this process started the server (and so will stop it).
    pub fn started_here(&self) -> bool {
        self.child.is_some()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use engine_core::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    // ComfyUI's own replies, recorded on the dev box (engine/agent/tests/fixtures/comfy/README.md).
    pub(crate) const SYSTEM_STATS: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/comfy/system_stats.json");
    const BLANK_JOB: &str =
        include_str!("../../engine/agent/tests/fixtures/comfy/workflow.blank.api.json");
    pub(crate) const PROMPT_OK: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/comfy/prompt.ok.json");
    const MISSING_INPUT: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/comfy/prompt.missing-input.json");
    pub(crate) const HISTORY_DONE: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/comfy/history.done.json");
    pub(crate) const VIEW_PNG: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/comfy/view.png");
    pub(crate) const UPLOAD_OK: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/comfy/upload.ok.json");
    pub(crate) const ID: &str = "1f5e2453-050c-467a-8364-64eda74a9ba4";

    /// What the stand-in server answers a request with: a status line's code and words, and a
    /// body.
    pub(crate) type Answer = (&'static str, Vec<u8>);

    /// Every request the stand-in server got, in order: its line and its body.
    pub(crate) type Log = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

    /// A stand-in ComfyUI on a free local port. `answer` gets each request's line (such as
    /// `GET /history/abc`) and how many requests came before it. Every request line and body is
    /// kept in the log.
    pub(crate) fn stand_in(
        answer: impl Fn(&str, usize) -> Answer + Send + 'static,
    ) -> (Client, Log) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&log);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                if reader.read_line(&mut first).unwrap_or(0) == 0 {
                    continue;
                }
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let line = first.trim_end().trim_end_matches(" HTTP/1.1").to_string();
                let before = {
                    let mut seen = seen.lock().unwrap();
                    seen.push((line.clone(), body));
                    seen.len() - 1
                };
                let (status, body) = answer(&line, before);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        let mut client = Client::new(&format!("http://127.0.0.1:{port}")).unwrap();
        client.timeout = Duration::from_secs(10);
        (client, log)
    }

    fn runner(client: Client) -> ComfyRunner {
        let mut runner = ComfyRunner::new(client);
        runner.poll = Duration::from_millis(1);
        runner
    }

    fn blank_job() -> Job {
        Job {
            recipe: "test-blank".into(),
            variant: 0,
            seed: 1,
            workflow: json::parse(BLANK_JOB).unwrap(),
        }
    }

    /// The stand-in's answers for a job that is pending for two looks, then done.
    pub(crate) fn a_good_run(line: &str, before: usize) -> Answer {
        let view = "GET /view?filename=agentic_fixture_00001_.png&subfolder=&type=output";
        match line {
            "GET /system_stats" => ("200 OK", SYSTEM_STATS.to_vec()),
            "POST /prompt" => ("200 OK", PROMPT_OK.to_vec()),
            "POST /upload/image" => ("200 OK", UPLOAD_OK.to_vec()),
            l if l == format!("GET /history/{ID}") && before < 3 => ("200 OK", b"{}".to_vec()),
            l if l == format!("GET /history/{ID}") => ("200 OK", HISTORY_DONE.to_vec()),
            l if l == view => ("200 OK", VIEW_PNG.to_vec()),
            _ => ("404 Not Found", Vec::new()),
        }
    }

    #[test]
    fn the_runner_describes_the_server_it_reached() {
        let (client, _) = stand_in(a_good_run);
        assert_eq!(
            runner(client).describe(),
            Ok(
                "ComfyUI 0.44.0 (Python 3.13.14, PyTorch 2.14.1+cu130) on cuda:0 NVIDIA GeForce RTX 5070 Ti : cudaMallocAsync"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_job_is_queued_followed_and_its_file_fetched() {
        let (client, log) = stand_in(a_good_run);
        let job = blank_job();
        let finished = runner(client).run(&job).unwrap();
        assert_eq!(
            finished,
            Finished {
                outputs: vec![Output {
                    name: "agentic_fixture_00001_.png".into(),
                    bytes: VIEW_PNG.to_vec(),
                }],
                gpu_seconds: 0.012,
            }
        );
        let log = log.lock().unwrap();
        let lines: Vec<&str> = log.iter().map(|(line, _)| line.as_str()).collect();
        let history = format!("GET /history/{ID}");
        assert_eq!(
            lines,
            [
                "POST /prompt",
                history.as_str(),
                history.as_str(),
                history.as_str(),
                "GET /view?filename=agentic_fixture_00001_.png&subfolder=&type=output",
            ],
            "the history is looked at until the job is done"
        );
        assert_eq!(
            log[0].1,
            comfy::prompt_request(&job.workflow).into_bytes(),
            "the job is sent as the request's prompt"
        );
    }

    #[test]
    fn a_reference_is_uploaded_and_named_as_comfyui_names_it() {
        let (client, log) = stand_in(a_good_run);
        let name = runner(client).upload("abc123.png", b"image bytes").unwrap();
        assert_eq!(name, "agentic_fixture_upload.png");
        let log = log.lock().unwrap();
        assert_eq!(log[0].0, "POST /upload/image");
        assert_eq!(
            log[0].1,
            comfy::upload_request("abc123.png", b"image bytes")
                .unwrap()
                .1
        );
    }

    #[test]
    fn a_job_comfyui_refuses_is_not_followed() {
        let (client, log) = stand_in(|line, _| match line {
            "POST /prompt" => ("400 Bad Request", MISSING_INPUT.to_vec()),
            _ => ("404 Not Found", Vec::new()),
        });
        let error = runner(client).run(&blank_job()).unwrap_err();
        assert_eq!(
            error,
            RunError::Refused(
                "Prompt outputs failed validation (Required input is missing: images); node \"2\" (SaveImage): Required input is missing (images)"
                    .into()
            )
        );
        assert_eq!(log.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_job_that_never_finishes_is_given_up_on() {
        let (client, _) = stand_in(|line, _| match line {
            "POST /prompt" => ("200 OK", PROMPT_OK.to_vec()),
            _ => ("200 OK", b"{}".to_vec()),
        });
        let mut runner = runner(client);
        runner.job_timeout = Duration::from_millis(50);
        assert_eq!(
            runner.run(&blank_job()),
            Err(RunError::Failed(format!(
                "no result after 0 seconds; the job {ID} may still be running in ComfyUI"
            )))
        );
    }

    #[test]
    fn a_file_that_cannot_be_fetched_fails_the_job() {
        let (client, _) = stand_in(|line, before| match a_good_run(line, before) {
            _ if line.starts_with("GET /view") => ("404 Not Found", Vec::new()),
            other => other,
        });
        let error = runner(client).run(&blank_job()).unwrap_err();
        assert_eq!(
            error,
            RunError::Failed(
                "the job's file `agentic_fixture_00001_.png` couldn't be fetched (GET /view?filename=agentic_fixture_00001_.png&subfolder=&type=output answered HTTP 404)"
                    .into()
            )
        );
    }

    #[test]
    fn a_history_that_answers_an_error_is_a_transport_error() {
        let (client, _) = stand_in(|line, _| match line {
            "POST /prompt" => ("200 OK", PROMPT_OK.to_vec()),
            _ => ("500 Internal Server Error", Vec::new()),
        });
        assert_eq!(
            runner(client).run(&blank_job()),
            Err(RunError::Transport(format!(
                "GET /history/{ID} answered HTTP 500"
            )))
        );
    }

    #[test]
    fn a_server_that_is_not_there_is_a_transport_error() {
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let mut client = Client::new(&format!("http://127.0.0.1:{port}")).unwrap();
        client.timeout = Duration::from_secs(2);
        let Err(RunError::Transport(message)) = runner(client).describe() else {
            panic!("described");
        };
        assert!(message.contains("couldn't connect"), "{message}");
    }

    #[test]
    fn a_server_already_running_is_used_and_left_running() {
        let (client, log) = stand_in(a_good_run);
        let server = Server::ensure(
            &client,
            None,
            Path::new("unused.log"),
            Duration::from_secs(1),
        )
        .unwrap();
        assert!(!server.started_here());
        drop(server);
        assert!(client.is_up(), "dropping it stops nothing it didn't start");
        assert!(
            log.lock().unwrap().is_empty(),
            "looking for a server sends no request"
        );
    }

    #[test]
    fn with_no_server_and_no_folder_nothing_is_started() {
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let mut client = Client::new(&format!("http://127.0.0.1:{port}")).unwrap();
        client.timeout = Duration::from_secs(2);
        let error = Server::ensure(
            &client,
            None,
            Path::new("unused.log"),
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert_eq!(
            error,
            format!(
                "nothing answers at http://127.0.0.1:{port}, and no ComfyUI folder was given to start it from"
            )
        );

        // A folder that isn't the portable build is refused before anything is run.
        let not_comfy = std::env::temp_dir();
        let error = Server::ensure(
            &client,
            Some(&not_comfy),
            Path::new("unused.log"),
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert!(
            error.ends_with(
                "isn't ComfyUI's Windows portable folder: it has no python_embeded\\python.exe"
            ),
            "{error}"
        );
    }

    #[test]
    fn the_portable_build_is_started_without_a_browser_tab() {
        let (program, args, folder) = start_command(Path::new("C:/tools/ComfyUI_windows_portable"));
        assert_eq!(
            program,
            Path::new("C:/tools/ComfyUI_windows_portable")
                .join("python_embeded")
                .join("python.exe")
        );
        assert_eq!(folder, Path::new("C:/tools/ComfyUI_windows_portable"));
        // After Python's `-s`, these are the arguments the recorded server reported.
        let stats = json::parse(std::str::from_utf8(SYSTEM_STATS).unwrap()).unwrap();
        let argv: Vec<&str> = stats
            .get("system")
            .and_then(|system| system.get("argv"))
            .and_then(json::Json::as_array)
            .unwrap()
            .iter()
            .filter_map(json::Json::as_str)
            .collect();
        assert_eq!(args[0], "-s");
        assert_eq!(args[1..], argv[..]);
    }
}
