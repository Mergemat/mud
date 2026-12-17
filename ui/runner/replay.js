// Installed after page.js only for timed snapshots of a self-contained player.
// Use the existing decoded buffer and a fresh copy of the player's own engine.
// This never starts the transport, creates an audio context or taps a device.
(() => {
  'use strict';
  if (window !== top) return;
  const harness = window.__mudUITest;
  harness.replay = async (seconds = null, history = 0.2) => {
    const editor = document.getElementById('editor')?.contentWindow;
    const host = editor?.[Symbol.for('mud.host')];
    const state = window.MUDPlayer?.state;
    if (!harness.playerSource || !host?.receive || !state?.ready)
      throw Error('This player cannot replay audio. Rebuild it with mud web.');
    if (state.playing || state.busy) throw Error('Timed snapshots need an idle player.');
    if (!Number.isFinite(history) || history <= 0 || history > 6)
      throw Error('History must be greater than zero and at most 6 seconds.');
    if (seconds === null) seconds = Math.min(state.duration, Math.max(1, history));
    if (!Number.isFinite(seconds) || seconds <= 0 || seconds > 30)
      throw Error('Snapshot time must be greater than zero and at most 30 seconds.');
    if (seconds > state.duration) throw Error('Snapshot time lies past the end of the selected loop.');

    const { buffer, rate, engine, seek } = await harness.playerSource();
    const ring = engine.history, n = 4096;
    const latency = engine.unpaired;
    if (!Number.isInteger(rate) || rate < 8000 || rate > 192000 ||
        !Number.isInteger(latency) || latency < 0 || latency > 135247 ||
        buffer.numberOfChannels > 2 || ring?.data?.length !== 4 * n)
      throw Error('Unsupported snapshot audio format. Rebuild the player with mud web.');

    // Match audio::nearest_frame, including a time exactly on the midpoint.
    const lower = Math.floor(seconds * rate);
    const end = lower + Number(seconds >= (lower + .5) / rate);
    if (!end) throw Error('Snapshot time must include at least one sample.');
    const left = buffer.getChannelData(0), right = buffer.getChannelData(buffer.numberOfChannels - 1);
    const zero = new Float32Array(2048), outL = new Float32Array(2048), outR = new Float32Array(2048);
    const fps = rate > 96000 ? 60 : 30;
    const ago = i => Math.max(0, end - Math.round(i * rate / fps));
    const stride = Math.max(1, Math.round(rate / 24000));
    let input = 0, updates = 0;
    for (let i = Math.ceil(history * fps) - 1; i >= 0; --i) {
      const stop = ago(i);
      if (!stop) continue;
      // Process from the beginning for feedback/state. Look ahead by the real
      // latency and drain with zeros only at EOF, exactly as a source snapshot.
      while (input < stop + latency) {
        const live = input < buffer.length;
        const count = Math.min(zero.length, stop + latency - input, live ? buffer.length - input : Infinity);
        engine.render(live ? left.subarray(input, input + count) : zero,
          live ? right.subarray(input, input + count) : zero,
          outL.subarray(0, count), outR.subarray(0, count));
        input += count;
      }
      if (engine.wasm.faults()) throw Error('Processor recovered non-finite samples during replay.');
      if (ring.endFrame !== stop) throw Error('The player produced an incomplete analysis window.');

      // Read the aligned, unclipped samples, before monitor gain and limiting.
      // Even at 192 kHz a meter interval fits in the 4096-sample history.
      const peak = [0, 0], scope = Array(256);
      const interval = stop - ago(i + 1);
      for (let j = 0; j < interval; ++j) {
        const k = (ring.head - j - 1 + n) % n;
        peak[0] = Math.max(peak[0], Math.abs(ring.data[2 * n + k]));
        peak[1] = Math.max(peak[1], Math.abs(ring.data[3 * n + k]));
      }
      for (let j = 0; j < scope.length; ++j) {
        const k = (ring.head - j * stride - 1 + n) % n;
        scope[255 - j] = Math.fround((ring.data[2 * n + k] + ring.data[3 * n + k]) * .5);
      }
      seek(stop / rate);
      const observations = Array.from({length: engine.wasm.observationCount?.() ?? 0},
        (_, slot) => engine.wasm.observation(slot));
      host.receive({ peak, scope, observations, analysis: { ...ring, discontinuity: updates === 0 } });
      ++updates;
      await new Promise(resolve => editor.requestAnimationFrame(resolve));
    }
    return { time: end / rate, audio_updates: updates };
  };
})();
