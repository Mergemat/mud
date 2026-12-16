// Shared by the AudioWorklet and the compatibility path for restricted file URLs.
// All staging arrays, DSP storage and metering buffers are prepared up front.
class WaveEngine {
  constructor({ module, values, bypass }, rate, publish) {
    const wasm = new WebAssembly.Instance(module, {}).exports;
    wasm._initialize();
    wasm.prepare(rate);
    this.wasm = wasm;
    const memory = wasm.memory.buffer;
    this.size = wasm.blockSize();
    this.left = new Float32Array(memory, wasm.left(), this.size);
    this.right = new Float32Array(memory, wasm.right(), this.size);
    this.values = new Float32Array(memory, wasm.parameters(), values.length);
    this.values.set(values);
    this.mix = this.target = bypass ? 0 : 1;
    this.step = 1 / Math.round(rate * 0.008);

    // Match the native editor's 256-sample trace at approximately 24 kHz.
    this.publish = publish;
    this.pending = false;
    this.interval = Math.round(rate / 30);
    this.remaining = this.interval;
    this.stride = Math.max(1, Math.round(rate / 24000));
    this.countdown = this.cursor = 0;
    this.trace = Array(256).fill(0);
    this.frame = { peak: [0, 0], scope: Array(256).fill(0), faults: 0 };
  }

  update(message) {
    if (message.values) this.values.set(message.values);
    if (typeof message.bypass === 'boolean') this.target = message.bypass ? 0 : 1;
    if (message.ack) this.pending = false;
  }

  render(inputL, inputR, outL, outR) {
    const { left, right, frame } = this;
    // Use the actual render quantum, including larger future sizes. Keeping the
    // kernel running during bypass preserves both its clock and feedback tails.
    for (let start = 0; start < outL.length; start += this.size) {
      const count = Math.min(this.size, outL.length - start);
      for (let i = 0; i < count; ++i) {
        const l = inputL[start + i], r = inputR[start + i];
        left[i] = Number.isFinite(l) ? l : 0;
        right[i] = Number.isFinite(r) ? r : 0;
      }
      this.wasm.process(count);
      for (let i = 0; i < count; ++i) {
        const j = start + i;
        if (this.mix !== this.target) {
          this.mix = this.target ? Math.min(1, this.mix + this.step) : Math.max(0, this.mix - this.step);
        }
        const dry = 1 - this.mix;
        const l = dry * inputL[j] + this.mix * left[i];
        const r = dry * inputR[j] + this.mix * right[i];
        // Bound the listening signal *before* user attenuation, including dry.
        const a = outL[j] = Number.isFinite(l) ? Math.max(-1, Math.min(1, l)) : 0;
        const b = outR[j] = Number.isFinite(r) ? Math.max(-1, Math.min(1, r)) : 0;
        frame.peak[0] = Math.max(frame.peak[0], Math.abs(a));
        frame.peak[1] = Math.max(frame.peak[1], Math.abs(b));
        if (this.countdown-- === 0) {
          this.countdown = this.stride - 1;
          this.trace[this.cursor++] = (a + b) * 0.5;
          if (this.cursor === this.trace.length) {
            const old = frame.scope;
            frame.scope = this.trace;
            this.trace = old;
            this.cursor = 0;
          }
        }
      }
      this.remaining -= count;
      if (this.remaining <= 0) {
        this.remaining += this.interval;
        // A slow editor can miss visual frames, never queue unlimited work.
        if (!this.pending) {
          this.pending = true;
          frame.faults = this.wasm.faults();
          this.publish(frame);
          frame.peak[0] = frame.peak[1] = 0;
        }
      }
    }
  }
}
