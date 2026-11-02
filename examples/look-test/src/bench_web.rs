//! The bench mode of the look test's web build (`DECISIONS.md`, "3b-P step 5" rows): with
//! `?bench` (or `?bench=desktop|deck|phone`; a phone by default) the page times the scenes on
//! the browser's GPU, WebGPU where it has an adapter, else WebGL2, and shows the report with
//! buttons to copy or download it, for the owner to save into `bench/baselines/`. `?device=<key>`
//! names the device; `?frames=<warm-up>,<measured>` and `?runs=<n>` shorten it (for tests). It
//! merges 5 full runs, as a native baseline does.

use crate::bench::{Floor, MEASURED, Report, WARMUP, device_key, merge, run};
use engine_render::gpu::{Gpu, Tier};
use engine_render::wgpu;
use wasm_bindgen::{JsCast, JsValue};

/// What the page's URL query asks of the bench.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub floor: Floor,
    pub device: Option<String>,
    pub frames: (usize, usize),
    pub runs: usize,
}

/// The runs a page merges unless told: as many as a native baseline.
pub const RUNS: usize = 5;

impl Query {
    /// Reads `bench[=<floor>]`, `device=<key>`, `frames=<warm-up>,<measured>` and `runs=<n>`;
    /// none without `bench`.
    pub fn parse(query: &str) -> Result<Option<Query>, String> {
        let pairs: Vec<(&str, &str)> = query
            .trim_start_matches('?')
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| p.split_once('=').unwrap_or((p, "")))
            .collect();
        let Some(&(_, floor)) = pairs.iter().find(|(k, _)| *k == "bench") else {
            return Ok(None);
        };
        let floor = if floor.is_empty() {
            Floor::Phone
        } else {
            Floor::parse(floor)?
        };
        let device = pairs
            .iter()
            .find(|(k, _)| *k == "device")
            .map(|(_, v)| v.to_string());
        let frames = match pairs.iter().find(|(k, _)| *k == "frames") {
            Some((_, v)) => {
                let (w, m) = v
                    .split_once(',')
                    .ok_or_else(|| format!("frames={v}: give <warm-up>,<measured>"))?;
                let n = |s: &str| s.parse::<usize>().map_err(|_| format!("frames={v}"));
                (n(w)?, n(m)?)
            }
            None => (WARMUP, MEASURED),
        };
        let runs = match pairs.iter().find(|(k, _)| *k == "runs") {
            Some((_, v)) => match v.parse::<usize>() {
                Ok(n) if n > 0 => n,
                _ => return Err(format!("runs={v}: give a count of 1 or more")),
            },
            None => RUNS,
        };
        Ok(Some(Query {
            floor,
            device,
            frames,
            runs,
        }))
    }
}

/// The browser's GPU: WebGPU where it has an adapter, else WebGL2 through an offscreen canvas.
pub async fn open_gpu() -> Result<Gpu, String> {
    let mut backends = wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL;
    if !wgpu::util::is_browser_webgpu_supported().await {
        backends.remove(wgpu::Backends::BROWSER_WEBGPU);
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let canvas = web_sys::OffscreenCanvas::new(1, 1).map_err(|e| format!("{e:?}"))?;
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::OffscreenCanvas(canvas))
        .map_err(|e| format!("no surface: {e}"))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(|e| format!("no GPU adapter: {e}"))?;
    Gpu::new(adapter).await
}

/// The device's key and what the browser says of it: on WebGPU the browser's adapter info
/// (wgpu's is empty there), on WebGL2 the renderer's name; and the user agent.
pub async fn device(gpu: &Gpu) -> (String, Vec<(String, String)>) {
    let window = web_sys::window().expect("a window");
    let agent = window.navigator().user_agent().unwrap_or_default();
    let tier = match gpu.tier() {
        Tier::WebGpu => "webgpu",
        Tier::WebGl2 => "webgl2",
        Tier::Native => "native",
    };
    let mut info = vec![("tier".to_string(), tier.to_string())];
    let key = if gpu.tier() == Tier::WebGpu {
        let (vendor, architecture) = adapter_info().await.unwrap_or_default();
        info.push(("vendor".into(), vendor.clone()));
        info.push(("architecture".into(), architecture.clone()));
        device_key(&[&vendor, &architecture, tier])
    } else {
        let name = gpu.adapter.get_info().name;
        info.push(("adapter".into(), name.clone()));
        device_key(&[&name, tier])
    };
    info.push(("browser".into(), agent));
    (key, info)
}

/// The browser's `GPUAdapterInfo` vendor and architecture.
async fn adapter_info() -> Option<(String, String)> {
    let window = web_sys::window()?;
    let gpu = js_sys::Reflect::get(&window.navigator(), &"gpu".into()).ok()?;
    let request: js_sys::Function = js_sys::Reflect::get(&gpu, &"requestAdapter".into())
        .ok()?
        .dyn_into()
        .ok()?;
    let promise: js_sys::Promise = request.call0(&gpu).ok()?.dyn_into().ok()?;
    let adapter = wasm_bindgen_futures::JsFuture::from(promise).await.ok()?;
    let info = js_sys::Reflect::get(&adapter, &"info".into()).ok()?;
    let field = |name: &str| {
        js_sys::Reflect::get(&info, &name.into())
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_default()
    };
    Some((field("vendor"), field("architecture")))
}

/// Lets the page run its tasks (GPU readbacks among them) before the next frame.
pub async fn pause() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

/// The page's text: a `<pre id="bench">` holding the status, then the report.
fn show(text: &str) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let pre = match document.get_element_by_id("bench") {
        Some(pre) => pre,
        None => {
            let Ok(pre) = document.create_element("pre") else {
                return;
            };
            pre.set_id("bench");
            let _ = pre.set_attribute(
                "style",
                "color: #f2ecdf; background: #1d1a26; padding: 1em; white-space: pre-wrap; \
                 font: 14px ui-monospace, monospace;",
            );
            if let Some(body) = document.body() {
                let _ = body.append_child(&pre);
            }
            pre
        }
    };
    pre.set_text_content(Some(text));
}

/// Copy and Download buttons for `report` under its text, the file named `name`.
fn buttons(report: &str, name: &str) {
    let make = js_sys::Function::new_with_args(
        "report, name",
        "const add = (label, act) => { const b = document.createElement('button'); \
         b.textContent = label; b.style.margin = '0 1em 1em 0'; b.onclick = act; \
         document.body.appendChild(b); }; \
         add('Copy', () => navigator.clipboard.writeText(report)); \
         add('Download', () => { const a = document.createElement('a'); \
         a.href = URL.createObjectURL(new Blob([report], { type: 'text/plain' })); \
         a.download = name; a.click(); });",
    );
    let _ = make.call2(&JsValue::NULL, &report.into(), &name.into());
}

/// Runs the bench the query asks for and shows its report.
pub async fn page(query: Query) {
    show("Benchmarking; keep this tab in front.");
    match bench(&query).await {
        Ok(report) => {
            let text = report.to_text();
            web_sys::console::log_1(&text.as_str().into());
            show(&text);
            let name = format!("{}-{}.txt", report.device, report.floor.name());
            buttons(&text, &name);
        }
        Err(error) => show(&format!("The bench failed: {error}")),
    }
}

async fn bench(query: &Query) -> Result<Report, String> {
    let gpu = open_gpu().await?;
    let (key, info) = device(&gpu).await;
    let size = query.floor.size();
    let mut runs = Vec::new();
    for i in 0..query.runs {
        show(&format!(
            "Benchmarking, run {} of {}; keep this tab in front.",
            i + 1,
            query.runs
        ));
        let measured = run(&gpu, size, query.frames, pause).await?;
        runs.push(Report {
            device: query.device.clone().unwrap_or_else(|| key.clone()),
            info: info.clone(),
            floor: query.floor,
            size,
            frames: query.frames,
            hitches: Some(measured.hitches),
            scenes: measured.scenes,
        });
    }
    merge(&runs).ok_or_else(|| "no runs".to_string())
}
