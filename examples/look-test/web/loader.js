// The page's Wasm download bar (track G, M16; DECISIONS.md, Nov 9: "the page draws the Wasm
// download bar; the engine draws pack loading", and "a loader .js file in itch_files").
//
// It fetches the Wasm, counts the bytes of each chunk as they arrive (MDN, "Using readable
// streams") into the bar's data-progress (0 to 100), and hands wasm-bindgen's init a Response
// of the counted stream, typed application/wasm so WebAssembly.instantiateStreaming still
// compiles while it downloads (MDN, "WebAssembly.instantiateStreaming()"). Whether
// Content-Length is the gzipped or the unpacked size is not confirmed (MDN doesn't say), so the
// bar holds at 99 until the last byte arrives.

/** Shows `percent` (0 to 100) on the bar. */
function show(bar, percent) {
  const value = Math.max(0, Math.min(100, Math.floor(percent)));
  bar.dataset.progress = String(value);
  bar.setAttribute('aria-valuenow', String(value));
  const fill = bar.firstElementChild;
  if (fill) {
    fill.style.width = value + '%';
  }
}

/**
 * Downloads `url` with progress on `bar`, then starts the game with wasm-bindgen's `init`.
 * Throws if the download fails, after showing the failure on the bar.
 */
export async function loadWasm(init, url, bar) {
  show(bar, 0);
  const response = await fetch(url);
  if (!response.ok || !response.body) {
    bar.dataset.failed = 'HTTP ' + response.status;
    throw new Error('downloading ' + url + ' failed: HTTP ' + response.status);
  }
  const total = Number(response.headers.get('Content-Length')) || 0;
  const reader = response.body.getReader();
  let received = 0;
  const counted = new ReadableStream({
    async pull(controller) {
      const { done, value } = await reader.read();
      if (done) {
        show(bar, 100);
        controller.close();
        return;
      }
      received += value.byteLength;
      if (total > 0) {
        show(bar, Math.min(99, (100 * received) / total));
      }
      controller.enqueue(value);
    },
  });
  const wasm = new Response(counted, { headers: { 'Content-Type': 'application/wasm' } });
  return init({ module_or_path: wasm });
}
