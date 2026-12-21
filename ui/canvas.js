// Bind the same compiled callbacks to browser drawing and input primitives.
window.MUDCanvas = (n, ctx, target, run, invalidate, reading, signal, uniforms) => {
  if (n.state==='local') run=window.MUDProgram();
  const validSlot=i=>Number.isInteger(i) && i>=0 && i<64;
  const unit=x=>Number.isFinite(x)?Math.max(0,Math.min(1,x)):0;
  const rgba=(r,g,b,a)=>`rgba(${255*unit(r)},${255*unit(g)},${255*unit(b)},${unit(a)})`;
  const scale=()=>{const t=ctx.getTransform();return Math.hypot(t.a,t.b);};
  const stack=[];
  let gradient, path, mask, origin, blur=0;
  const hasFilter='filter' in ctx;
  function paint(method,...args) {
    if (blur<=0 || hasFilter) { ctx[method](...args); return; }
    // Some WebKit hosts omit Canvas filters. A white shadow from an
    // off-surface source gives us a blurred coverage mask without readback.
    mask??=document.createElement('canvas');
    const sx=Math.hypot(origin.a,origin.b);
    const step=Math.max(1,n.width*sx/1024,n.height*sx/1024);
    const w=Math.ceil(n.width*sx/step), h=Math.ceil(n.height*sx/step);
    if(mask.width!==w) mask.width=w;
    if(mask.height!==h) mask.height=h;
    const g=mask.getContext('2d');
    const t=ctx.getTransform();
    const transform=dx=>g.setTransform(t.a/step,t.b/step,t.c/step,t.d/step,
                                        dx+(t.e-origin.e)/step,(t.f-origin.f)/step);
    g.clearRect(0,0,w,h);
    g.save();
    transform(2*w);
    g.shadowOffsetX=-2*w;
    g.shadowBlur=2*blur*scale()/step;
    g.shadowColor='white';
    g.font=ctx.font;
    g.lineWidth=ctx.lineWidth;
    g.lineJoin=ctx.lineJoin;
    g.lineCap=ctx.lineCap;
    g[method](...args);
    g.restore();
    g.save();
    g.globalCompositeOperation='source-in';
    g.fillStyle=ctx.fillStyle;
    transform(0);
    const inverse=g.getTransform().inverse();
    const area=new Path2D();
    area.rect(0,0,w,h);
    const panel=new Path2D();
    panel.addPath(area,inverse);
    g.fill(panel);
    g.restore();
    ctx.save();
    ctx.setTransform(step,0,0,step,origin.e,origin.f);
    ctx.drawImage(mask,0,0);
    ctx.restore();
  }
  function applyGradient() {
    const g=gradient.kind==='radial' ? ctx.createRadialGradient(...gradient.args)
                                     : ctx.createLinearGradient(...gradient.args);
    for (const [t,color] of gradient.stops) g.addColorStop(t,color);
    ctx.fillStyle=ctx.strokeStyle=g;
  }
  const touched = new Set();
  const c = {
    width:n.width, height:n.height, x:0, y:0, shift:0, down:0, wheel:0, key:0, time:0, dt:0,
    get clipMs(){return signal().clip?.ms??0;},
    clipMax:x=>clipRead(x,'high'), clipMin:x=>clipRead(x,'low'), clipRms:x=>clipRead(x,'rms'),
    clipPeak:x=>Math.max(clipRead(x,'high'),-clipRead(x,'low')),
    endFrame:0, midiNote:()=>0, rate:0, peak:-144, rms:-144, correlation:0,
    index:(i,size) => i>=0 && i<size ? Math.floor(i) : 0,
    param:MUD.params.findIndex(p=>p.id===n.bind),
    get:i => MUD.values[MUD.params[i].id],
    normalized(i) {
      const p=MUD.params[i], v=c.get(i);
      return p.choices ? p.choices.findIndex(x=>x.value===v)/(p.choices.length-1)
                       : p.logarithmic ? Math.log(v/p.min)/Math.log(p.max/p.min) : (v-p.min)/(p.max-p.min);
    },
    uniform(i,value) { if(validSlot(i)) uniforms[i]=Number.isFinite(Math.fround(value))?value:0; },
    read:i=>validSlot(i)?uniforms[i]:0,
    set(i,x) {
      if (!Number.isFinite(x)) return;
      const p=MUD.params[i];
      if (!touched.has(p.id)) {
        if (MUD.isEditing(p.id)) return;
        MUD.begin(p.id);
        if (c.down) touched.add(p.id);
      }
      try { MUD.set(p.id,x); }
      finally { if (!c.down && !touched.has(p.id)) MUD.end(p.id); }
    },
    useInk(){ gradient=null;ctx.fillStyle=ctx.strokeStyle=n.color; },
    useTrack(){ gradient=null;ctx.fillStyle=ctx.strokeStyle=n.stroke??'#00000000'; },
    useFill(){
      gradient=null;
      if(!n.endColor) {ctx.fillStyle=ctx.strokeStyle=n.fill;return;}
      const g=ctx.createLinearGradient(0,0,0,n.height);
      g.addColorStop(0,n.fill);g.addColorStop(1,n.endColor);
      ctx.fillStyle=ctx.strokeStyle=g;
    },
    color(r,g,b,a) {
      gradient=null;
      ctx.fillStyle=ctx.strokeStyle=rgba(r,g,b,a);
    },
    linearGradient(x0,y0,x1,y1) {
      gradient={kind:'linear',args:[x0,y0,x1,y1],stops:[]};
      applyGradient();
    },
    radialGradient(x,y,r) {
      gradient={kind:'radial',args:[x,y,0,x,y,Math.abs(r)],stops:[]};
      applyGradient();
    },
    stop(offset,r,g,b,a) {
      if(!gradient || gradient.stops.length>=32) return;
      const entry=[unit(offset),rgba(r,g,b,a)];
      gradient={...gradient,stops:[...gradient.stops,entry]};
      // CanvasGradient itself is mutable across save/restore. Leave saved
      // gradients untouched when a layer adds a stop inside a nested scope.
      applyGradient();
    },
    shadow(dx,dy,radius,r,g,b,a) {
      const s=scale();
      ctx.shadowColor=rgba(r,g,b,a);
      ctx.shadowBlur=2*s*Math.min(64,Math.max(0,radius));
      ctx.shadowOffsetX=dx*s; ctx.shadowOffsetY=dy*s;
    },
    glow(radius,r,g,b,a) { c.shadow(0,0,radius,r,g,b,a); },
    blur(radius) {
      blur=Number.isFinite(radius)?Math.min(64,Math.max(0,radius)):0;
      if (hasFilter) ctx.filter=blur>0?`blur(${blur*scale()}px)`:'none';
    },
    beginPath() { path=new Path2D(); },
    clip() { ctx.clip(path); },
    clipEvenOdd() { ctx.clip(path,'evenodd'); },
    fill() { paint('fill',path); },
    fillUnder(left,right,baseline) {
      const area=new Path2D(path);
      area.lineTo(right,baseline);area.lineTo(left,baseline);area.closePath();
      paint('fill',area);
    },
    fillRect(...args) { paint('fillRect',...args); },
    fillEvenOdd() { paint('fill',path,'evenodd'); },
    roundRect(x,y,w,h,r) { path.roundRect(x,y,w,h,Math.abs(r)); },
    ellipse(x,y,rx,ry) {
      path.moveTo(x+Math.abs(rx),y);path.ellipse(x,y,Math.abs(rx),Math.abs(ry),0,0,2*Math.PI);
    },
    stroke(w) { if(painting && w>0){ctx.lineWidth=w;paint('stroke',path);} },
    save() { if (painting && depth++<32) {stack.push({gradient,blur});ctx.save();} },
    restore() { if (painting && depth>0 && --depth<32) {ctx.restore();({gradient,blur}=stack.pop());} },
    alpha(a) { if(painting) ctx.globalAlpha=unit(a); },
    circle(x,y,r) { if(painting) {path.moveTo(x+Math.abs(r),y);path.arc(x,y,Math.abs(r),0,2*Math.PI);} },
    arc(x,y,r,a,b){ if (painting) path.arc(x,y,Math.abs(r),a,b); },
    text(t,x,y,size) { if(painting) {ctx.font=Math.max(1,Math.min(size,1024))+'px sans-serif';paint('fillText',t,x,y);} },
    value(v,x,y,size) { c.text(v.toFixed(2),x,y,size); },
    wave:i=>signal().audio?.output[0][c.index(i,4096)]??0,
  };
  let painting=false, depth=0;
  for (const op of ['translate','rotate','scale']) {
    c[op]=(...args)=>{ if(painting) ctx[op](...args); };
  }
  for (const op of ['moveTo','lineTo','closePath','rect','quadraticCurveTo','bezierCurveTo']) {
    c[op]=(...args)=>{ if(painting) path[op](...args); };
  }
  for (const input of ['input','output','delta']) {
    c[input]=i=>signal().spectrum?.[input][c.index(i,2049)]??(input==='delta'?0:-144);
  }
  function finish() {
    c.down=0;
    for (const id of touched) MUD.end(id);
    touched.clear();
  }
  function send(id) { if(id) run(id,c); invalidate(); }
  if (n.onPointerDown||n.onPointerMove||n.onPointerUp||n.onDoubleClick||n.onWheel||n.onKeyDown) {
    const el=target(n,'div');
    el.tabIndex=0;
    el.setAttribute('role','group');
    el.setAttribute('aria-label',n.label??'Canvas');
    if(n.id) el.dataset.canvas=n.id;
    const point=e=>{
      const r=el.getBoundingClientRect();
      c.x=(e.clientX-r.left)*n.width/r.width; c.y=(e.clientY-r.top)*n.height/r.height;
      c.shift=+e.shiftKey;
    };
    el.onpointerdown=e=>{ if(e.isPrimary) {el.setPointerCapture(e.pointerId);point(e);c.down=1;send(n.onPointerDown);} };
    el.onpointermove=e=>{ if(e.isPrimary){ point(e);send(n.onPointerMove); } };
    el.onpointerup=e=>{ if(e.isPrimary){ point(e);c.down=0;send(n.onPointerUp);finish(); } };
    el.onpointercancel=el.onlostpointercapture=el.onblur=finish;
    el.ondblclick=e=>{point(e);send(n.onDoubleClick);};
    el.onwheel=e=>{point(e);c.wheel=-e.deltaY/100;send(n.onWheel);c.wheel=0;};
    el.onkeydown=e=>{c.shift=+e.shiftKey;c.key=e.keyCode;send(n.onKeyDown);c.key=0;};
    window.addEventListener('pagehide',finish);
  }
  let sourceClip;
  function clipRead(x, field) {
    if (!(x>=0 && x<=1)) return 0;
    sourceClip ??= signal().clip;
    return sourceClip?.[field][Math.min(2047,Math.floor(x*2048))]??0;
  }
  const updateSignals=window.MUDSignals(c,n,ctx,signal,reading);
  function tick(time,dt) {
    c.time=time;
    c.dt=dt;
    const {audio,spectrum}=signal();
    c.endFrame=audio?.endFrame??0;
    c.rate=audio?.rate??spectrum?.rate??0;
    for(const metric of ['peak','rms','correlation']) c[metric]=reading({source:'output',metric})??(metric==='correlation'?0:-144);
    updateSignals();
    if (n.onFrame) run(n.onFrame,c);
  }
  if (n.onClick) {
    const start=performance.now();
    return () => {
      tick((performance.now()-start)/1000,0);
      send(n.onClick);
    };
  }
  function draw() {
    ctx.beginPath();
    ctx.rect(0,0,c.width,c.height);
    ctx.clip();
    ctx.beginPath();
    gradient=null;
    path=new Path2D();
    blur=0;
    if (!hasFilter) origin=ctx.getTransform();
    ctx.lineCap=ctx.lineJoin='round';
    ctx.fillStyle=ctx.strokeStyle='white';
    painting=true;
    try {run(n.onDraw,c);}
    finally {while(depth>0)c.restore();painting=false;}
  }
  return {tick,draw};
};
