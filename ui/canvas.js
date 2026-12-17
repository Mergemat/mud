// Bind the same compiled callbacks to browser drawing and input primitives.
window.MUDCanvas = (n, ctx, target, run, invalidate, reading, signal) => {
  const touched = new Set();
  const c = {
    width:n.width, height:n.height, x:0, y:0, shift:0, down:0, wheel:0, key:0, time:0, dt:0,
    rate:0, peak:-144, rms:-144, correlation:0,
    index:(i,size) => i>=0 && i<size ? Math.floor(i) : 0,
    get:i => MUD.values[MUD.params[i].id],
    set(i,x) {
      if (!Number.isFinite(x)) return;
      const p=MUD.params[i];
      if(c.down && !touched.has(p.id)) { MUD.begin(p.id); touched.add(p.id); }
      MUD.set(p.id,Math.max(p.min,Math.min(p.max,x)));
    },
    color(r,g,b,a) {
      if (painting) ctx.fillStyle=ctx.strokeStyle=`rgba(${255*r},${255*g},${255*b},${a})`;
    },
    stroke(w) { if(painting && w>0){ctx.lineWidth=w;ctx.stroke();} },
    save() { if (painting && depth++<32) ctx.save(); },
    restore() { if (painting && depth>0 && --depth<32) ctx.restore(); },
    alpha(a) { if(painting) ctx.globalAlpha=a; },
    circle(x,y,r) { if(painting) {ctx.moveTo(x+Math.abs(r),y);ctx.arc(x,y,Math.abs(r),0,2*Math.PI);} },
    arc(x,y,r,a,b){ if (painting) ctx.arc(x,y,Math.abs(r),a,b); },
    text(t,x,y,size) { if(painting) {ctx.font=size+'px sans-serif';ctx.fillText(t,x,y);} },
    value(v,x,y,size) { c.text(v.toFixed(2),x,y,size); },
    wave:i=>signal().audio?.output[0][c.index(i,4096)]??0,
  };
  let painting=false, depth=0;
  for (const op of ['translate','rotate','scale','beginPath','moveTo','lineTo','closePath',
      'fill','rect','fillRect','quadraticCurveTo','bezierCurveTo']) {
    c[op]=(...args)=>{ if(painting) ctx[op](...args); };
  }
  for (const input of ['input','output','delta']) {
    c[input]=i=>signal().spectrum?.[input][c.index(i,2049)]??(input==='delta'?0:-144);
  }
  function finish() {
    c.down=0;
    for (const id of touched) MUD.end(id);
    touched.clear();
  }
  function send(id) { if(id) {run(id,c);invalidate();} }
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
  let last;
  function tick(t) {
    c.dt=last===undefined?0:Math.min(0.1,Math.max(0,(t-last)/1000));
    c.time+=c.dt;
    last=t;
    c.rate=signal().audio?.rate??signal().spectrum?.rate??0;
    for(const metric of ['peak','rms','correlation']) c[metric]=reading({source:'output',metric})??(metric==='correlation'?0:-144);
    run(n.onFrame,c);
    invalidate();
    requestAnimationFrame(tick);
  }
  requestAnimationFrame(tick);
  return ()=>{
    ctx.beginPath();
    ctx.rect(0,0,c.width,c.height);
    ctx.clip();
    ctx.beginPath();
    ctx.fillStyle=ctx.strokeStyle='white';
    painting=true;
    try {run(n.onDraw,c);}
    finally {while(depth>0)c.restore();painting=false;}
  };
};
