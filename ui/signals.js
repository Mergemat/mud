// The engine owns analysis. Each canvas keeps its own smoothing and peak memory.
window.MUDSignals = (c, n, ctx, signal, reading) => {
  const source = n.source ?? 'output';
  const clamp = x => Math.max(0, Math.min(1, x));
  const envelopes = [], holds = [];
  const slot = k => k >= 0 && k < 2049 && Number.isFinite(k);
  let raster, g, data, colors, previous;
  Object.assign(c, {
    minHz:n.minHz, maxHz:n.maxHz, minDb:n.minDb, maxDb:n.maxDb, strokeWidth:n.strokeWidth,
    attackMs:n.attackMs??0, releaseMs:n.releaseMs??0, smoothOctaves:n.smoothOctaves??0,
    live:0, signal:0,
    frequency:t => n.minHz * Math.pow(n.maxHz/n.minHz, clamp(t)),
    binHz:i => i*c.rate/4096,
    intensity:db => clamp((db-n.minDb)/(n.maxDb-n.minDb)),
    sample:i => signal().audio?.[source]?.[n.channel === 'right'?1:0]?.[c.index(i,4096)] ?? 0,
    history:(x,hz) => signal().history(x,hz),
    band(lo,hi) {
      const bins = signal().spectrum?.[source], rate = c.rate;
      if (!bins || !(rate>0 && lo>=0 && hi>=lo && lo<=rate*.5)) return source==='delta'?0:-144;
      const a=Math.min(2048,lo*4096/rate), b=Math.min(2048,hi*4096/rate);
      const at=k=>{
        const i=Math.floor(k);
        return bins[i]+(k-i)*((bins[i+1]??bins[i])-bins[i]);
      };
      let peak=at(a);
      const take=v=>{if(source==='delta'?Math.abs(v)>Math.abs(peak):v>peak)peak=v;};
      take(at(b));
      for(let i=Math.floor(a)+1;i<b;i++)take(bins[i]);
      return peak;
    },
    envelope(k,v,attack,release) {
      if(!slot(k)||!Number.isFinite(v))return 0;
      k=Math.floor(k);
      const old=envelopes[k]??v, ms=v>old?attack:release;
      return envelopes[k]=old+(v-old)*(ms>0?-Math.expm1(-c.dt*1000/ms):1);
    },
    hold(k,v,ms,decay) {
      if(!slot(k)||!Number.isFinite(v))return 0;
      k=Math.floor(k);
      const h=holds[k]??={v,expiry:0};
      if(v>=h.v){h.v=v; h.expiry=c.time+Math.max(0,ms)*.001;}
      else if(c.time>h.expiry)h.v=Math.max(v,h.v-Math.min(c.dt,c.time-h.expiry)*Math.max(0,decay));
      return h.v;
    },
    raster(w,h) {
      data=null;
      if(!(w>=1 && h>=1 && w*h<=65536))return;
      w=Math.floor(w); h=Math.floor(h);
      if(!colors) {
        const p=document.createElement('canvas'); p.width=256;p.height=1;
        const a=p.getContext('2d'),r=a.createLinearGradient(.5,0,255.5,0);
        r.addColorStop(0,n.fill); if(n.endColor)r.addColorStop(.5,n.endColor);r.addColorStop(1,n.color);
        a.fillStyle=r;a.fillRect(0,0,256,1);
        colors=new Uint32Array(a.getImageData(0,0,256,1).data.buffer);
      }
      if(!raster || raster.width!==w || raster.height!==h) {
        raster=document.createElement('canvas'); raster.width=w;raster.height=h;
        g=raster.getContext('2d');
        raster.buffer=g.createImageData(w,h);
      }
      data=new Uint32Array(raster.buffer.data.buffer);data.fill(0);
    },
    pixel(x,y,v) {
      if(data && x>=0 && y>=0 && x<raster.width && y<raster.height)
        data[Math.floor(y)*raster.width+Math.floor(x)] = colors[Math.round(clamp(v)*255)];
    },
    blitNearest() {
      ctx.save();
      ctx.imageSmoothingEnabled=false;
      c.blit();
      ctx.restore();
    },
    blit() {
      if(!data)return;
      g.putImageData(raster.buffer,0,0);ctx.drawImage(raster,0,0,n.width,n.height);data=null;
    }
  });
  return () => {
    const {audio,spectrum} = signal(), frame=spectrum??audio;
    if(n.usesAudio && previous!==frame && (!frame || frame.discontinuity)) envelopes.length=holds.length=0;
    previous=frame;
    c.live=+!!frame;
    c.signal=(n.metric||source==='tap'?reading(n):reading({source:source==='input'?'input':'output',metric:'rms',channel:n.channel}))??0;
  };
};
