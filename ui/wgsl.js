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
  function uniforms() {
    const data = new Float32Array(11 + 256 + 3 * 2049);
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
                                     : (v - p.min) / (p.max - p.min);
      });
      if (spectrum) {
        data.set(spectrum.input, 267);
        data.set(spectrum.output, 2316);
        data.set(spectrum.delta, 4365);
      } else {
        data.fill(-144, 267, 4365);
        data.fill(0, 4365);
      }
      return data;
    };
  }

  return (node, ctx, invalidate, spectrum, reading) => {
    const {width, height, fill, wgsl} = node;
    const layer = {status: 'loading'};
    layers.push(layer);
    const status = ctx.canvas.dataset;
    status.wgsl = 'loading';
    const target = document.createElement('canvas');
    const cache = document.createElement('canvas');
    const copy = cache.getContext('2d');
    const values = uniforms();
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
      const pipeline = await device.createRenderPipelineAsync({
        layout: 'auto',
        vertex: {module, entryPoint: 'mudVertex'},
        fragment: {module, entryPoint: 'mudFragment', targets: [{format}]}
      });
      const buffer = device.createBuffer({
        size: 25656, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST
      });
      const bindings = device.createBindGroup({
        layout: pipeline.getBindGroupLayout(0), entries: [{binding: 0, resource: {buffer}}]
      });
      if (layer.status === 'fallback') return;
      render = now => {
        // Cap the backing texture in physical pixels, independent of zoom.
        const transform = ctx.getTransform();
        const w = Math.max(1, width * transform.a), h = Math.max(1, height * transform.d);
        const scale = Math.min(1, 2048 / Math.max(w, h), Math.sqrt(524288 / (w * h)));
        const x = Math.max(1, Math.floor(w * scale)), y = Math.max(1, Math.floor(h * scale));
        if (target.width !== x || target.height !== y) {
          target.width = cache.width = x;
          target.height = cache.height = y;
        }
        first ??= now;
        device.queue.writeBuffer(buffer, 0, values(x, y, (now - first) / 1000, spectrum(), reading));
        const encoder = device.createCommandEncoder();
        const pass = encoder.beginRenderPass({colorAttachments: [{
          view: gpu.getCurrentTexture().createView(), loadOp: 'clear',
          clearValue: [0, 0, 0, 0], storeOp: 'store'
        }]});
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, bindings);
        pass.draw(3);
        pass.end();
        device.queue.submit([encoder.finish()]);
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
        next = now + 1000 / 30;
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
        if (now >= next && pending < 3) render(now);
        ctx.drawImage(cache, 0, 0, width, height);
        clearTimeout(timer);
        timer = setTimeout(invalidate, Math.max(0, next - now - 8));
      } catch (error) {
        fallback(error);
      }
    };
  };
})();
