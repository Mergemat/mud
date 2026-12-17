// Shared by the AudioWorklet and the compatibility path for restricted file URLs.
// All staging arrays, DSP storage and metering buffers are prepared up front.
const HISTORY = 4096;
class MUDEngine {
  constructor({ module, values, bypass, spectrum = false, bpm = 0 }, rate, publish) {
    const wasm = new WebAssembly.Instance(module, {}).exports;
    wasm._initialize();
    wasm.prepare(rate);
    wasm.setTempo?.(bpm);
    this.wasm = wasm;
    const memory = wasm.memory.buffer;
    this.size = wasm.blockSize();
    this.left = new Float32Array(memory, wasm.left(), this.size);
    this.right = new Float32Array(memory, wasm.right(), this.size);
    this.values = new Float32Array(memory, wasm.parameters(), values.length);
    this.values.set(values);
    this.mix = this.target = bypass ? 0 : 1;
    this.step = 1 / Math.round(rate * 0.008);
    // Keep the dry path clocked while wet, even with no visible analyzer.
    // Otherwise an FFT processor jumps ahead by a window on bypass.
    const latency = wasm.latencySamples?.() || 0;
    this.delay = latency ? { head: 0, left: new Float32Array(latency), right: new Float32Array(latency) } : null;
    this.unpaired = latency;
    this.capture = spectrum;

    // Match the native editor's 256-sample trace at approximately 24 kHz.
    this.publish = publish;
    this.pending = false;
    this.interval = Math.round(rate / (spectrum && rate > 96000 ? 60 : 30));
    this.remaining = this.interval;
    this.stride = Math.max(1, Math.round(rate / 24000));
    this.countdown = this.cursor = 0;
    this.trace = Array(256).fill(0);
    this.history = { rate, head: 0, endFrame: 0, data: new Float32Array(HISTORY * 4) };
    this.frame = { observations: Array(wasm.observationCount?.() || 0).fill(0), peak: [0, 0], scope: Array(256).fill(0), faults: 0, transportId: 0,
      spectrumId: 0, analysis: spectrum && !latency ? this.history : undefined };
  }

  update(message) {
    if (message.values) this.values.set(message.values);
    if (typeof message.bypass === 'boolean') this.target = message.bypass ? 0 : 1;
    if (message.transportId !== undefined) {
      // Resume with fresh display data. The kernel, latency line, bypass
      // fade and meter clock all continue from their previous positions.
      this.frame.transportId = message.transportId;
      this.frame.peak.fill(0);
      this.frame.scope.fill(0);
      this.trace.fill(0);
      this.cursor = this.countdown = 0;
    }
    if (typeof message.spectrum === 'boolean' && message.spectrum !== this.capture) {
      this.capture = message.spectrum;
      if (message.spectrum) {
        this.history.head = 0;
        this.history.endFrame = 0;
        this.history.data.fill(0);
      }
      this.interval = Math.round(this.history.rate / (message.spectrum && this.history.rate > 96000 ? 60 : 30));
      this.remaining = Math.min(this.remaining, this.interval);
      this.frame.analysis = this.capture && !this.unpaired ? this.history : undefined;
      this.frame.spectrumId = message.spectrumId ?? 0;
    }
    if (message.ack) this.pending = false;
  }

  render(inputL, inputR, outL, outR) {
    const { left, right, frame, delay } = this;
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
      // Count only real pairs. Before the latency line fills, a wet sample
      // has no matching dry input. Keep warming even without a subscriber.
      const skip = Math.min(count, this.unpaired);
      this.unpaired -= skip;
      const analysis = this.capture && skip < count ? this.history : undefined;
      frame.analysis = analysis;
      for (let i = 0; i < count; ++i) {
        const j = start + i;
        if (this.mix !== this.target) {
          this.mix = this.target ? Math.min(1, this.mix + this.step) : Math.max(0, this.mix - this.step);
        }
        let dryL = Number.isFinite(inputL[j]) ? inputL[j] : 0;
        let dryR = Number.isFinite(inputR[j]) ? inputR[j] : 0;
        if (delay) {
          const h = delay.head;
          const oldL = delay.left[h], oldR = delay.right[h];
          delay.left[h] = dryL;
          delay.right[h] = dryR;
          delay.head = h + 1 === delay.left.length ? 0 : h + 1;
          dryL = oldL;
          dryR = oldR;
        }
        const dry = 1 - this.mix;
        const l = dry * dryL + this.mix * left[i];
        const r = dry * dryR + this.mix * right[i];
        const wetL = Number.isFinite(l) ? l : 0;
        const wetR = Number.isFinite(r) ? r : 0;
        // This is a full-rate stereo history before listening protection.
        // postMessage clones it only when a subscriber can accept a new frame.
        if (analysis && i >= skip) {
          const h = analysis.head;
          analysis.data[h] = dryL;
          analysis.data[HISTORY + h] = dryR;
          analysis.data[2 * HISTORY + h] = wetL;
          analysis.data[3 * HISTORY + h] = wetR;
          analysis.head = (h + 1) & (HISTORY - 1);
        }
        outL[j] = Math.max(-1, Math.min(1, wetL));
        outR[j] = Math.max(-1, Math.min(1, wetR));
        frame.peak[0] = Math.max(frame.peak[0], Math.abs(wetL));
        frame.peak[1] = Math.max(frame.peak[1], Math.abs(wetR));
        if (this.countdown-- === 0) {
          this.countdown = this.stride - 1;
          this.trace[this.cursor++] = (wetL + wetR) * 0.5;
          if (this.cursor === this.trace.length) {
            const old = frame.scope;
            frame.scope = this.trace;
            this.trace = old;
            this.cursor = 0;
          }
        }
      }
      if (analysis) analysis.endFrame += count - skip;
      this.remaining -= count;
      if (this.remaining <= 0) {
        this.remaining += this.interval;
        // A slow editor can miss visual frames, never queue unlimited work.
        if (!this.pending) {
          this.pending = true;
          frame.faults = this.wasm.faults();
          for (let i = 0; i < frame.observations.length; ++i)
            frame.observations[i] = this.mix ? this.wasm.observation(i) : 0;
          this.publish(frame);
          frame.peak[0] = frame.peak[1] = 0;
        }
      }
    }
  }
}

// The local validator imports this exact implementation from the SDK.
if (typeof module === 'object' && module?.exports) module.exports = MUDEngine;
