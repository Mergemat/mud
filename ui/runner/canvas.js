// Opt-in snapshot instrumentation for ordinary source-over 2D text runs.
// This estimates ink rectangles. It cannot account for shadows, filters,
// images painted over text, arbitrary CSS transforms or text inside WebGL.
(() => {
  const records = new WeakMap(), proto = CanvasRenderingContext2D.prototype;
  const maxRuns = 512, slack = 1.5; // CSS pixels
  const clean = s => Array.from(s.slice(0,128).replace(/[\p{Cc}\p{Cf}\p{Cs}]/gu,' ')).slice(0,32).join('').trim();
  function state(c) {
    let s = records.get(c);
    if (!s || s.w !== c.width || s.h !== c.height) {
      s = {w:c.width, h:c.height, runs:[], skipped:0, depth:0, clip:Infinity};
      records.set(c,s);
    }
    return s;
  }
  function observe(key, after) {
    const original = proto[key];
    if (original) proto[key] = function (...args) {
      const result = original.apply(this,args);
      // Preserve native return values and exceptions, even with unusual styles.
      try { after(this, state(this.canvas), ...args); } catch {}
      return result;
    };
  }
  // Assigning even the same bitmap dimensions clears a canvas and its stack.
  for (const key of ['width','height']) {
    const p = HTMLCanvasElement.prototype, d = Object.getOwnPropertyDescriptor(p,key);
    if (d?.configurable && d.set) Object.defineProperty(p,key,{...d, set(v) {
      d.set.call(this,v); records.delete(this);
    }});
  }
  observe('reset', ctx => records.delete(ctx.canvas));
  observe('save', (_,s) => ++s.depth);
  observe('restore', (_,s) => {
    if (!s.depth) return;
    if (s.clip === s.depth) s.clip = Infinity;
    --s.depth;
  });
  // The browser cannot return the current clip path. Leave intentionally
  // masked text alone until restore(), including nested save/restore pairs.
  observe('clip', (_,s) => { s.clip = Math.min(s.depth,s.clip); });
  function erase(ctx,s,x,y,w,h) {
    if (!(s.runs.length || s.skipped) || s.clip !== Infinity || !w || !h) return;
    const m = ctx.getTransform().inverse();
    const inside = ([u,v]) => {
      const i = m.a*u+m.c*v+m.e-x, j = m.b*u+m.d*v+m.f-y;
      return i>=Math.min(0,w)-.01 && i<=Math.max(0,w)+.01 &&
             j>=Math.min(0,h)-.01 && j<=Math.max(0,h)+.01;
    };
    if ([[0,0],[s.w,0],[s.w,s.h],[0,s.h]].every(inside)) {
      s.runs.length = s.skipped = 0;
    } else s.runs = s.runs.filter(run => !run.p.every(inside));
  }
  observe('clearRect', erase);
  observe('fillRect', (ctx,s,...args) => {
    if ((s.runs.length || s.skipped) && ctx.globalAlpha===1 && ctx.globalCompositeOperation==='source-over' &&
        /^#[0-9a-f]{6}$/i.test(ctx.fillStyle)) erase(ctx,s,...args);
  });

  for (const method of ['fillText','strokeText']) observe(method, (ctx,s,value,x,y,limit) => {
    if (s.clip !== Infinity || ctx.globalAlpha <= .01 || ctx.globalCompositeOperation !== 'source-over') return;
    const style = method === 'fillText' ? ctx.fillStyle : ctx.strokeStyle;
    if (typeof style === 'string' && /^rgba\(.*,[ ]*0\)$/.test(style)) return;
    if (s.runs.length >= maxRuns) { ++s.skipped; return; }
    if (!['number','string'].includes(typeof value)) return;
    const text = String(value), box = ctx.measureText(text);
    const scale = limit === undefined ? 1 : Math.min(1,limit/box.width);
    const l = x-box.actualBoundingBoxLeft*scale, r = +x+box.actualBoundingBoxRight*scale;
    const t = y-box.actualBoundingBoxAscent, b = +y+box.actualBoundingBoxDescent;
    const m = ctx.getTransform();
    if (!(l<r && t<b && m.a*m.d !== m.b*m.c && Number.isFinite(l+r+t+b))) return;
    const p = [[l,t],[r,t],[r,b],[l,b]].map(([u,v]) => [m.a*u+m.c*v+m.e,m.b*u+m.d*v+m.f]);
    const label = clean(text), prev = s.runs[s.runs.length-1];
    // A common halo is strokeText followed by fillText at the same anchor.
    if (label && (prev?.label !== label || p.some(([x,y],i) => x!==prev.p[i][0] || y!==prev.p[i][1])))
      s.runs.push({p,label});
  });

  // Separating axes for both transformed rectangles. Intersecting bounding
  // boxes alone would report adjacent rotated or sheared labels.
  function overlap(a,b) {
    let depth = Infinity;
    for (const p of [a,b]) for (const i of [1,3]) {
      const u = p[i][1]-p[0][1], v = p[0][0]-p[i][0];
      const project = ([x,y]) => x*u+y*v;
      const x = a.map(project), y = b.map(project);
      const span = Math.min(Math.max(...x),Math.max(...y))-Math.max(Math.min(...x),Math.min(...y));
      depth = Math.min(depth,span/Math.hypot(u,v));
      if (!(depth > slack)) return 0;
    }
    return Math.round(depth);
  }
  window.__waveUITest.canvas = () => {
    const issues = [];
    let checked = 0, omitted = 0, budget = 16384;
    function add(issue) {
      if (issues.length < 8) issues.push(issue);
      else ++omitted;
    }
    function inspect(c) {
      if (!records.has(c)) return;
      const s = state(c), {width:w,height:h,x,y} = c.getBoundingClientRect();
      if (!w || !h || !s.w || !s.h || x>=innerWidth || y>=innerHeight || x+w<=0 || y+h<=0 ||
          getComputedStyle(c).visibility !== 'visible') return;
      for (let a=c; a; a=a.parentElement || a.getRootNode().host)
        if (Number(getComputedStyle(a).opacity)<=.01) return;
      const id = clean(c.id || c.getAttribute('aria-label') || 'canvas');
      const runs = [];
      omitted += s.skipped;
      for (const run of s.runs) {
        if (checked >= 2048) { ++omitted; continue; }
        const p = run.p.map(([u,v]) => [u*w/s.w,v*h/s.h]);
        const xs = p.map(a=>a[0]), ys = p.map(a=>a[1]);
        const l = Math.min(...xs), r = Math.max(...xs), t = Math.min(...ys), b = Math.max(...ys);
        if (r<=0 || l>=w || b<=0 || t>=h || !Number.isFinite(l+r+t+b)) continue;
        const label = run.label;
        ++checked;
        const px = Math.max(-l,r-w,-t,b-h);
        if (px>slack) {
          const edge = px===-l?'left':px===r-w?'right':px===-t?'top':'bottom';
          add({kind:'label-outside',id,label,edge,px:Math.round(px)});
        } else runs.push({p,label,l,r,t,b,order:runs.length});
      }
      // Sweep along the less crowded axis. Bound comparison work even for
      // thousands of identical labels. Omitted includes unexamined runs.
      const crowd = runs.reduce((n,a)=>n+(a.r-a.l)/w-(a.b-a.t)/h,0);
      const lo = crowd>0 ? 't' : 'l', hi = crowd>0 ? 'b' : 'r';
      runs.sort((a,b) => a[lo]-b[lo]);
      for (let i=0; i<runs.length; ++i) {
        const a = runs[i];
        for (let j=i+1; j<runs.length && runs[j][lo]<a[hi]-slack; ++j) {
          if (--budget<0) { omitted+=runs.length-i; return; }
          const b = runs[j];
          if (b.t>=a.b-slack || b.b<=a.t+slack || b.l>=a.r-slack || b.r<=a.l+slack) continue;
          if (a.label===b.label && Math.abs(b.l-a.l)<=slack && Math.abs(a.t-b.t)<=slack) continue;
          const px = overlap(a.p,b.p);
          if (px) {
            const [first,second] = a.order<b.order ? [a,b] : [b,a];
            add({kind:'label-overlap',id,label:first.label,other:second.label,px});
            break;
          }
        }
      }
    }
    function walk(root) {
      for (const el of root.querySelectorAll('*')) {
        if (el instanceof HTMLCanvasElement) inspect(el);
        if (el.shadowRoot) walk(el.shadowRoot);
      }
    }
    walk(document);
    return {checked,issues,omitted};
  };
})();
