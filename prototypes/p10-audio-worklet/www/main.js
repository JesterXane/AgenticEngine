// Research prototype 10: the page. The context is made at startup (suspended) and resumed from
// the page's own gesture listeners until it runs (M3-Q14 (a)); the session type is set from the
// menu; the worklet gets the wasm module compiled here (or the bytes, with ?mode=bytes).
const $ = (id) => document.getElementById(id);
const mode = new URLSearchParams(location.search).get("mode") === "bytes" ? "bytes" : "module";
let ctx = null;
let node = null;

function log(line) {
  const t = ctx ? ctx.currentTime.toFixed(2) : "-";
  $("log").textContent = `[${t}] ${line}\n` + $("log").textContent;
}

function show() {
  if (!ctx) return;
  $("state").textContent = ctx.state;
  $("rate").textContent = ctx.sampleRate;
  $("base").textContent = ctx.baseLatency === undefined ? "n/a" : (ctx.baseLatency * 1000).toFixed(1) + " ms";
  $("outlat").textContent = ctx.outputLatency === undefined ? "n/a" : (ctx.outputLatency * 1000).toFixed(1) + " ms";
  $("session").textContent = "audioSession" in navigator ? navigator.audioSession.type : "not exposed";
}

function setSession() {
  if (!("audioSession" in navigator)) return log("navigator.audioSession is not exposed");
  try {
    navigator.audioSession.type = $("type").value;
    log("audioSession.type = " + navigator.audioSession.type);
  } catch (e) {
    log("setting audioSession.type threw: " + e);
  }
  show();
}

function resume(why) {
  if (!ctx || ctx.state === "running") return;
  const asked = performance.now();
  let answered = false;
  ctx.resume().then(
    () => { answered = true; log(`resume (${why}) resolved: ${ctx.state}`); show(); },
    (e) => { answered = true; log(`resume (${why}) rejected: ${e}`); show(); },
  );
  setTimeout(() => { if (!answered) log(`resume (${why}) has not answered after 2 s`); }, 2000);
  log(`resume (${why}) asked at ${asked.toFixed(0)} ms`);
}

async function setup() {
  $("mode").textContent = mode;
  setSession();
  try {
    ctx = new AudioContext({ latencyHint: "interactive" });
  } catch (e) {
    $("state").textContent = "Failed: " + e;
    return;
  }
  ctx.onstatechange = () => { log("statechange: " + ctx.state); show(); };
  show();
  try {
    const bytes = await (await fetch("p10_audio_worklet.wasm")).arrayBuffer();
    await ctx.audioWorklet.addModule("worklet.js");
    const processorOptions = mode === "bytes" ? { bytes } : { module: await WebAssembly.compile(bytes) };
    node = new AudioWorkletNode(ctx, "p10", {
      numberOfInputs: 0,
      numberOfOutputs: 1,
      outputChannelCount: [2],
      processorOptions,
    });
    node.onprocessorerror = (e) => log("processor error: " + (e.message || e));
    node.port.onmessage = (e) => {
      const m = e.data;
      if (m.error) log("worklet error: " + m.error);
      if (m.ready !== undefined) log(`worklet ready: ${m.ready} at ${m.sampleRate} Hz via ${m.via}`);
      if (m.blocks) {
        $("blocks").textContent = `${m.blocks} blocks, ${m.time.toFixed(2)} s, odd quanta ${m.badQuantum}`;
        if (m.hashDone) $("hash").textContent = m.hash;
      }
    };
    node.connect(ctx.destination);
    log("worklet node connected; tap anywhere to start");
  } catch (e) {
    log("setup failed: " + e);
  }
}

// The gestures that grant activation (MDN, "User activation"); Escape doesn't.
for (const type of ["keydown", "mousedown", "pointerdown", "pointerup", "touchend"]) {
  window.addEventListener(type, (e) => {
    if (type === "keydown" && e.key === "Escape") return;
    resume(type);
  }, { capture: true });
}

document.addEventListener("visibilitychange", () => {
  log("visibility: " + document.visibilityState);
  if (!ctx) return;
  if (document.visibilityState === "hidden") {
    ctx.suspend().then(() => log("suspended"), (e) => log("suspend failed: " + e));
  } else {
    resume("visible");
  }
});

$("type").addEventListener("change", setSession);
$("stall").addEventListener("click", () => {
  const end = performance.now() + 500;
  while (performance.now() < end) { /* block the main thread */ }
  log("main thread stalled 500 ms");
});
for (const [id, hz] of [["low", 220], ["mid", 440], ["high", 880]]) {
  $(id).addEventListener("click", () => node && node.port.postMessage({ tone: { hz, db: -12 } }));
}
setInterval(show, 500);
setup();
