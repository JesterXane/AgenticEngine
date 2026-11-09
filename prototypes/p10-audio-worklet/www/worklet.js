// Research prototype 10: the AudioWorklet processor. It instantiates the prototype's wasm
// module (posted compiled, or as bytes with ?mode=bytes) with no imports and copies each
// rendered 128-frame block out. No wasm-bindgen, no TextDecoder, no shared memory.
class P10Processor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const o = options.processorOptions;
    this.blocks = 0;
    this.badQuantum = 0;
    try {
      const module = o.module || new WebAssembly.Module(o.bytes);
      this.wasm = new WebAssembly.Instance(module, {}).exports;
      this.ok = this.wasm.p10_init(sampleRate) === 1;
    } catch (e) {
      this.ok = false;
      this.port.postMessage({ error: String(e) });
    }
    this.port.onmessage = (e) => {
      const m = e.data;
      if (this.ok && m.tone) this.wasm.p10_tone(m.tone.hz, m.tone.db);
    };
    this.port.postMessage({ ready: this.ok, sampleRate, via: o.module ? "module" : "bytes" });
  }

  process(inputs, outputs) {
    const out = outputs[0];
    if (!this.ok || !out || out.length === 0) return true;
    const left = out[0];
    const right = out[1] || out[0];
    if (left.length !== 128) {
      this.badQuantum++;
      return true;
    }
    const ptr = this.wasm.p10_render();
    // Made fresh each block: a memory.grow detaches the old buffer.
    const block = new Float32Array(this.wasm.memory.buffer, ptr, 256);
    for (let i = 0; i < 128; i++) {
      left[i] = block[2 * i];
      right[i] = block[2 * i + 1];
    }
    this.blocks++;
    if (this.blocks % 375 === 0) {
      this.port.postMessage({
        blocks: this.blocks,
        time: currentTime,
        badQuantum: this.badQuantum,
        hashDone: this.wasm.p10_hash_done() === 1,
        hash:
          (this.wasm.p10_hash_hi() >>> 0).toString(16).padStart(8, "0") +
          (this.wasm.p10_hash_lo() >>> 0).toString(16).padStart(8, "0"),
      });
    }
    return true;
  }
}

registerProcessor("p10", P10Processor);
