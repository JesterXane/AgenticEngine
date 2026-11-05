// One ECS worker in a threaded web build (`docs/spec/ecs.md`, "The web"). It joins the main thread's
// module and shared memory, runs until the world's pool stops, then frees its stack and thread locals,
// as wasm-bindgen's threading example does:
// https://wasm-bindgen.github.io/wasm-bindgen/examples/raytrace.html
self.onmessage = async ({ data: { bundle, module, memory, task } }) => {
  let glue;
  try {
    glue = await import(bundle);
    await glue.default({ module_or_path: module, memory });
    glue.ecs_worker_entry(task);
    glue.__wbindgen_thread_destroy?.();
  } catch (error) {
    // Panics abort on this target, so a task may never finish. The main thread is spinning on it and
    // can't take a message, so this stops it through the shared memory.
    glue?.ecs_worker_failed?.();
    self.postMessage(`a worker failed: ${error}`);
  }
  self.close();
};
