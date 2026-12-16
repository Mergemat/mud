// The five buffers share a sample clock. Two gain coefficients produce
// dry, loudness-matched wet or the original wet minus dry residual.
const player = (() => {
  let context, master, buffers, clips, loading, selection = 'Lumen', path = 'match';
  const duration = 10, rate = 48000;
  const state = { playing:false, busy:false, volume:-12, offset:0, start:0 };
  const current = () => (state.offset + (state.playing ?
        Math.max(0, context.currentTime - state.start) : 0)) % duration;

  function monitor(db) {
    state.volume = db;
    if (master) master.gain.setTargetAtTime(10 ** (db / 20), context.currentTime, .006);
  }
  function goal(name) {
    const trace = selection === 'Trace';
    if (path === 'dry' || trace) return name === 'Dry' && !(trace && path === 'diff') ? 1 : 0;
    if (name === 'Dry') return path === 'diff' ? -1 : 0;
    if (name !== selection) return 0;
    return path === 'match' ? release.effects[selection].match : 1;
  }
  function select(effect, route) {
    selection = effect;
    path = route;
    if (!clips) return;
    const t = context.currentTime;
    for (const {name, trim} of clips.nodes) trim.gain.setTargetAtTime(goal(name), t, .004);
  }
  function load() {
    if (buffers) return Promise.resolve();
    if (loading) return loading;
    loading = new Promise((resolve, reject) => {
      const script = document.createElement('script');
      script.src = 'Listen.audio.js';
      script.onerror = () => reject(new Error('Keep Listen.audio.js next to Listen.html.'));
      script.onload = () => {
        try {
          const result = {};
          for (const name of ['Dry', ...Object.keys(release.effects).filter(n => n !== 'Trace')]) {
            const encoded = window.waveAudio[name];
            const bytes = typeof Uint8Array.fromBase64 === 'function'
              ? Uint8Array.fromBase64(encoded)
              : Uint8Array.from(atob(encoded), x => x.charCodeAt(0));
            const interleaved = new Float32Array(bytes.buffer, bytes.byteOffset, bytes.byteLength / 4);
            if (interleaved.length !== duration * rate * 2) throw new Error('Unexpected audio length');
            const buffer = context.createBuffer(2, duration * rate, rate);
            for (let c = 0; c < 2; ++c) {
              const dst = buffer.getChannelData(c);
              for (let j = 0; j < dst.length; ++j) dst[j] = interleaved[2*j+c];
            }
            result[name] = buffer;
          }
          buffers = result;
          resolve();
        } catch (e) { reject(e); }
        finally { delete window.waveAudio; script.remove(); }
      };
      document.head.append(script);
    }).finally(() => { loading = null; });
    return loading;
  }
  function stopClips() {
    if (!clips) return;
    const t = context.currentTime;
    const old = clips;
    clips = null;
    old.envelope.gain.cancelScheduledValues(t);
    old.envelope.gain.setTargetAtTime(0, t, .002);
    const first = old.nodes[0].source;
    first.onended = () => {
      old.nodes.forEach(({source, trim}) => { source.disconnect(); trim.disconnect(); });
      old.envelope.disconnect();
    };
    old.nodes.forEach(({source}) => source.stop(t+.015));
  }
  function startAt(offset) {
    stopClips();
    const envelope = context.createGain();
    envelope.connect(master);
    const nodes = Object.entries(buffers).map(([name, buffer]) => {
      const source = context.createBufferSource(), trim = context.createGain();
      source.buffer = buffer;
      source.loop = true;
      trim.gain.value = goal(name);
      source.connect(trim).connect(envelope);
      return { source, trim, name };
    });
    state.offset = offset;
    state.start = context.currentTime + .012;
    envelope.gain.setValueAtTime(0, state.start);
    envelope.gain.linearRampToValueAtTime(1, state.start+.008);
    nodes.forEach(({source}) => source.start(state.start, offset));
    clips = {nodes, envelope};
    state.playing = true;
  }
  let generation = 0;
  async function play() {
    if (state.busy || state.playing) return;
    state.busy = true;
    const token = ++generation;
    try {
      if (!context) {
        context = new AudioContext({sampleRate:rate});
        master = context.createGain();
        master.gain.value = 10 ** (state.volume/20);
        master.connect(context.destination);
      }
      await Promise.all([context.resume(), load()]);
      if (generation === token) startAt(state.offset);
    } finally { if (generation === token) state.busy = false; }
  }
  function pause() {
    ++generation;
    state.offset = current();
    state.busy = state.playing = false;
    stopClips();
  }
  function seek(time) {
    const next = Math.max(0, Math.min(duration - 1/rate, time));
    if (state.playing) startAt(next);
    else state.offset = next;
  }
  return {play, pause, seek, select, monitor, current, state};
})();
