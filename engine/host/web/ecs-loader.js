// Picks a web build (`DECISIONS.md`, "ECS on the web, step 8"). The threaded build needs a cross-origin
// isolated page, since memory can't be shared with workers otherwise:
// https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/SharedArrayBuffer
// Anything going wrong while loading it, such as a device refusing its shared memory's maximum, falls back
// to the single-thread build, so that costs threads, not the game.
//
// `name` is the crate's library name. `threadedUrl` overrides where the threaded build is, for testing.
export async function loadEngine(name, { threadedUrl } = {}) {
  let reason = 'the page is not cross-origin isolated';
  if (self.crossOriginIsolated) {
    const bundle = new URL(threadedUrl ?? `./threaded/${name}.js`, document.baseURI).href;
    try {
      globalThis.__ecsBundle = bundle;
      const glue = await import(bundle);
      await glue.default();
      return { glue, build: 'threaded', reason: '' };
    } catch (error) {
      reason = `the threaded build failed: ${error}`;
    }
  }
  const glue = await import(new URL(`./single/${name}.js`, document.baseURI).href);
  await glue.default();
  return { glue, build: 'single', reason };
}
