// Included only for scenes with portable shaders. All layers in one view
// share a WebGPU device. The stage remains a normal ordered 2D scene.
window.MUDWGSL = (() => {
  'use strict';
  let shared;
  const layers = [];
  async function requestDevice() {
    if (!navigator.gpu) throw Error('WebGPU unavailable in this browser or context');
    const adapter = await navigator.gpu.requestAdapter();
    if (!adapter) throw Error('No WebGPU adapter available');
    return adapter.requestDevice();
  }

  // Same buffer as ShaderData.hpp, including the two u32 fields at 4 and 5.
  function uniforms(custom) {
    const data = new Float32Array(11 + 256 + 3 * 2049 + 64);
    const words = new Uint32Array(data.buffer);
    words[4] = MUD.params.length;
    return (width, height, seconds, spectrum, reading) => {
      const value = metric => reading({source: 'output', metric});
      data[0] = width;
      data[1] = height;
      data[2] = seconds;
      data[3] = spectrum?.rate ?? 0;
      words[5] = spectrum ? 1 : 0;
      data[6] = value('rms') ?? -144;
      data[7] = value('peak') ?? -144;
      data[8] = value('correlation') ?? 0;
      data[9] = Math.min(144, value('monoLoss') ?? 0);
      data[10] = value('peakHz') ?? 0;
      MUD.params.forEach((p, index) => {
        const v = MUD.values[p.id];
        data[11 + index] = p.choices ? p.choices.findIndex(c => c.value === v) / (p.choices.length - 1)
                                     : p.logarithmic ? Math.log(v/p.min)/Math.log(p.max/p.min) : (v - p.min) / (p.max - p.min);
      });
      if (spectrum) {
        data.set(spectrum.input, 267);
        data.set(spectrum.output, 2316);
        data.set(spectrum.delta, 4365);
      } else {
        data.fill(-144, 267, 4365);
        data.fill(0, 4365, 6414);
      }
      if (custom) data.set(custom, 6414);
      return data;
    };
  }

  // Decode once. Match the native straight-alpha RGBA8 input texture.
  async function assetTexture(device, url) {
    const asset = new Image();
    asset.src = url;
    await asset.decode();
    const canvas = document.createElement('canvas');
    const width = canvas.width = asset.naturalWidth;
    const height = canvas.height = asset.naturalHeight;
    const ctx = canvas.getContext('2d');
    ctx.drawImage(asset, 0, 0);
    const texture = device.createTexture({
      size: [width, height], format: 'rgba8unorm',
      usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST
    });
    device.queue.writeTexture({texture}, ctx.getImageData(0, 0, width, height).data,
                              {bytesPerRow: width * 4}, [width, height]);
    return texture.createView();
  }

  return (node, ctx, invalidate, spectrum, reading, custom) => {
    const {width, height, fill, wgsl, image, fps = 30, scale = 1, passes = 1} = node;
    const period = 1000 / fps;
    const layer = {status: 'loading'};
    layers.push(layer);
    const status = ctx.canvas.dataset;
    status.wgsl = 'loading';
    const target = document.createElement('canvas');
    const cache = document.createElement('canvas');
    const copy = cache.getContext('2d');
    const values = uniforms(custom);
    let render, first, next = 0, timer, pending = 0;

    function fallback(reason) {
      if (layer.status === 'fallback') return;
      layer.status = status.wgsl = 'fallback';
      status.wgslReason = String(reason?.message || reason).slice(0, 240);
      console.warn('MUD shader fallback', status.wgslReason);
      clearTimeout(timer);
      render = null;
      invalidate();
    }

    async function prepare() {
      const device = await (shared ??= requestDevice());
      device.lost.then(info => fallback(info.message || 'WebGPU device lost'));
      device.addEventListener('uncapturederror', event => fallback(event.error));
      const gpu = target.getContext('webgpu');
      if (!gpu) throw Error('WebGPU canvas unavailable');
      const format = navigator.gpu.getPreferredCanvasFormat();
      gpu.configure({device, format, alphaMode: 'premultiplied'});
      const module = device.createShaderModule({code: wgsl});
      // Use the compiler's exact layout even if a pass doesn't sample every
      // declared resource. Automatic reflection can omit unused bindings.
      const entries = [{binding: 0, buffer: {type: 'read-only-storage'}}];
      const feedback = passes > 1;
      if (feedback) entries.push({binding: 1, buffer: {type: 'uniform'}},
                                 {binding: 2, texture: {}}, {binding: 3, texture: {}});
      if (feedback || image) entries.push({binding: 4, sampler: {}});
      if (image) entries.push({binding: 5, texture: {}});
      const bindings = device.createBindGroupLayout({
        entries: entries.map(entry => ({...entry, visibility: GPUShaderStage.FRAGMENT}))
      });
      const layout = device.createPipelineLayout({bindGroupLayouts: [bindings]});
      const makePipeline = format => device.createRenderPipelineAsync({
        layout, vertex: {module, entryPoint: 'mudVertex'},
        fragment: {module, entryPoint: 'mudFragment', targets: [{format}]}
      });
      const pipeline = await makePipeline(format);
      const intermediate = feedback && await makePipeline('rgba16float');
      const buffer = device.createBuffer({
        size: 25912, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST
      });
      const common = [{binding: 0, resource: {buffer}}];
      if (feedback || image) common.push({binding: 4, resource: device.createSampler({
        minFilter: 'linear', magFilter: 'linear'
      })});
      if (image) common.push({binding: 5, resource: await assetTexture(device, image)});
      const meta = Array.from({length: feedback ? passes : 0}, (_, index) => {
        const words = new Uint32Array([index, passes, 0, 0]);
        return {words, floats: new Float32Array(words.buffer),
                buffer: device.createBuffer({size: 16, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST})};
      });
      let textures = [], frame = 0, last, stages;
      function resize(x, y) {
        target.width = cache.width = x;
        target.height = cache.height = y;
        frame = 0;
        for (const t of textures) t.destroy();
        // WebGPU clears new textures before their first sample. Textures 0
        // and 1 alternate as history. Higher indices hold transient passes.
        textures = Array.from({length: feedback ? passes : 0}, () => device.createTexture({
          size: [x, y], format: 'rgba16float',
          usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.RENDER_ATTACHMENT
        }));
        const views = textures.map(t => t.createView());
        stages = [0, 1].map(parity => {
          const previous = views[1 - parity];
          let source = previous;
          return Array.from({length: passes}, (_, index) => {
            const entries = [...common];
            if (feedback) entries.push({binding: 1, resource: {buffer: meta[index].buffer}},
                                       {binding: 2, resource: previous}, {binding: 3, resource: source});
            const group = device.createBindGroup({layout: bindings, entries});
            const final = index + 1 === passes;
            source = final ? null : views[index ? index + 1 : parity];
            return {group, view: source, state: final ? pipeline : intermediate};
          });
        });
      }
      if (layer.status === 'fallback') return;
      render = now => {
        const transform = ctx.getTransform();
        const w = Math.max(1, width * transform.a * scale), h = Math.max(1, height * transform.d * scale);
        const fit = Math.min(1, 4096 / Math.max(w, h), Math.sqrt(2359296 / (w * h)));
        const x = Math.max(1, Math.floor(w * fit)), y = Math.max(1, Math.floor(h * fit));
        if (!stages || target.width !== x || target.height !== y) resize(x, y);
        first ??= now;
        device.queue.writeBuffer(buffer, 0, values(x, y, (now - first) / 1000, spectrum(), reading));
        for (const m of meta) {
          m.words[2] = frame;
          m.floats[3] = frame ? Math.min(.1, Math.max(0, (now - last) / 1000)) : 0;
          device.queue.writeBuffer(m.buffer, 0, m.words);
        }
        const encoder = device.createCommandEncoder();
        for (const stage of stages[frame & 1]) {
          const pass = encoder.beginRenderPass({colorAttachments: [{
            view: stage.view ?? gpu.getCurrentTexture().createView(), loadOp: 'clear',
            clearValue: [0, 0, 0, 0], storeOp: 'store'
          }]});
          pass.setPipeline(stage.state);
          pass.setBindGroup(0, stage.group);
          pass.draw(3);
          pass.end();
        }
        device.queue.submit([encoder.finish()]);
        ++frame;
        last = now;
        ++pending;
        device.queue.onSubmittedWorkDone().then(() => {
          --pending;
          if (layer.status !== 'loading') return;
          layer.status = 'ready';
          if (layers.every(item => item.status === 'ready')) status.wgsl = 'ready';
        }, fallback);
        // WebGPU invalidates the current texture at presentation. Keep a
        // copy so an unrelated control repaint never clears a shader layer.
        copy.globalCompositeOperation = 'copy';
        copy.drawImage(target, 0, 0);
        next = (now - next >= period ? now : next) + period;
      };
      invalidate();
    }

    document.addEventListener('visibilitychange', () => {
      clearTimeout(timer);
      if (!document.hidden) invalidate();
    });
    prepare().catch(fallback);
    return () => {
      ctx.fillStyle = fill;
      ctx.fillRect(0, 0, width, height);
      if (!render || document.hidden) return;
      const now = performance.now();
      try {
        if (now + 1 >= next && pending < 3) render(now);
        ctx.drawImage(cache, 0, 0, width, height);
        clearTimeout(timer);
        if (period <= 1000 / 60) invalidate();
        else timer = setTimeout(invalidate, Math.max(0, next - now - 8));
      } catch (error) {
        fallback(error);
      }
    };
  };
})();
