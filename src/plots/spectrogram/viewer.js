'use strict';
const $ = id => document.getElementById(id);
const data = JSON.parse($('data').textContent);
const {width:W, height:H, start, duration, band, knee, colors} = data;
const clamp = (x,min=0,max=1) => Math.min(max,Math.max(min,x));
const fmt = (x,n=3) => Number(x.toFixed(n)).toString();
const logSpan = Math.log1p((band[1]-band[0])/(knee+band[0]));
const hz = y => band[0]+(band[0]+knee)*Math.expm1(logSpan*(1-y));
const yAt = f => 1-Math.log1p((f-band[0])/(band[0]+knee))/logSpan;
const sec = x => start+x*duration;
const full = [0,1,0,1]; // normalized left, right, top and bottom
const plots = [], historyStack = [];
let view = full, db = data.db.slice(), cursor, drag;

async function unpack(panel, index) {
    const img = new Image();
    img.src = 'data:image/png;base64,'+panel.pixels;
    await img.decode();
    const raster = document.createElement('canvas');
    raster.width=W; raster.height=H;
    const ctx=raster.getContext('2d');
    ctx.drawImage(img,0,0);
    const pixels=ctx.getImageData(0,0,W,H);
    const levels=new Int16Array(W*H);
    const rise=panel.delta?new Uint8Array(W*H):null;
    for(let i=0;i<levels.length;i++){
        levels[i]=pixels.data[i*4]*256+pixels.data[i*4+1]-32768;
        if(rise)rise[i]=pixels.data[i*4+2]?128:0;
    }
    const fig=document.createElement('figure'), title=document.createElement('figcaption');
    const readout=document.createElement('output'), canvas=document.createElement('canvas');
    title.textContent=panel.delta||data.panels.length===1?panel.name:
        (index?'B · ':'A · ')+panel.name+' · '+panel.rate/1000+' kHz';
    if(rise){
        const key=document.createElement('span');
        key.innerHTML='<span style="color:#49c9ff">Less in B</span> · <span style="color:#ff951f">More in B</span>';
        title.append(key);
    }
    title.append(readout); fig.append(title,canvas);
    canvas.setAttribute('aria-label',panel.name+' spectrogram');
    return {fig,levels,rise,covered:panel.covered,readout,canvas,raster,ctx,pixels};
}

function recolor(p) {
    const dst=p.pixels.data, limit=p.rise?127:255, scale=limit/(db[1]-db[0]);
    for(let i=0;i<p.levels.length;i++) {
        const k=Math.round(clamp((p.levels[i]/8-db[0])*scale,0,limit));
        const c=p.covered[i%W] ? (p.rise?data.difference[p.rise[i]+k]:colors[k]) : ((i%W+Math.floor(i/W))%12<2?[143,122,105]:[45,42,50]);
        dst[4*i]=c[0]; dst[4*i+1]=c[1]; dst[4*i+2]=c[2];
    }
    p.ctx.putImageData(p.pixels,0,0);
}

function paint(p) {
    const {canvas,readout}=p;
    const ctx=canvas.getContext('2d'), ratio=window.devicePixelRatio||1;
    const width=canvas.clientWidth, height=canvas.clientHeight;
    if(!width || !height) return;
    if(canvas.width!==Math.round(width*ratio)||canvas.height!==Math.round(height*ratio)) {
        canvas.width=Math.round(width*ratio); canvas.height=Math.round(height*ratio);
    }
    ctx.setTransform(ratio,0,0,ratio,0,0);
    ctx.clearRect(0,0,width,height);
    const [x0,x1,y0,y1]=view;
    const left=52,top=10,w=width-left-18,h=height-top-26;
    p.box={left,top,w,h};
    ctx.imageSmoothingEnabled=!data.fixed || (w<(x1-x0)*W && h<(y1-y0)*H);
    ctx.imageSmoothingQuality='high';
    ctx.drawImage(p.raster,x0*W,y0*H,(x1-x0)*W,(y1-y0)*H,left,top,w,h);
    ctx.fillStyle='#acbbcd'; ctx.font='11px system-ui'; ctx.textAlign='right';
    const cols=Math.max(2,Math.min(12,Math.floor(w/83)));
    const f0=hz(y1),f1=hz(y0),step=(f1-f0)/Math.max(5,h/27);
    const unit=10**Math.floor(Math.log10(step));
    const tick=unit*([1,2,2.5,5,10].find(n=>n>=step/unit)||10);
    const mark=(f,y)=>ctx.fillText(fmt(f,Math.max(0,Math.ceil(-Math.log10(tick))+1)),left-6,y+4,46);
    mark(f1,top);mark(f0,top+h);
    let last=top+h;
    const wide=(f1-f0)/(f0+knee)>5;
    const ticks=wide?[50,100,200,300,500,1000,1500,2000,3000,5000,7000,10000,15000,20000,30000,45000,60000,80000]:
        Array.from({length:Math.ceil((f1-f0)/tick)+1},(_,i)=>(Math.ceil(f0/tick)+i)*tick);
    for(const f of ticks) {
        if(f<=f0||f>=f1)continue;
        const y=top+h*(yAt(f)-y0)/(y1-y0);
        if(last-y<23||y-top<23)continue;
        mark(f,y);last=y;
    }
    for(let i=0;i<=cols;i++) {
        ctx.textAlign=i===cols?'right':i===0?'left':'center';
        ctx.fillText(fmt(sec(x0+(x1-x0)*i/cols),duration*(x1-x0)<1?5:3)+'s',left+w*i/cols,top+h+17);
    }
    readout.textContent='';
    if(!cursor)return;
    const x=left+w*cursor[0], y=top+h*cursor[1];
    const u=x0+cursor[0]*(x1-x0), v=y0+cursor[1]*(y1-y0);
    const col=Math.min(W-1,Math.floor(u*W)), row=Math.min(H-1,Math.floor(v*H));
    const level=p.levels[row*W+col];
    const direction=p.rise?(p.rise[row*W+col]?'more · ':'less · '):'';
    const text=!p.covered[col]?'gap':level===-32768?(p.rise?'no change':'−∞ dBFS'):direction+fmt(level/8,1)+' dBFS';
    readout.textContent=fmt(sec(u),5)+' s · '+fmt(hz(v),2)+' Hz · '+text;
    ctx.strokeStyle='#ffffffae'; ctx.lineWidth=1;
    ctx.beginPath();ctx.moveTo(left,y);ctx.lineTo(left+w,y);ctx.moveTo(x,top);ctx.lineTo(x,top+h);ctx.stroke();
    if(drag&&!drag.pan) {
        const [a,b,c,d]=selection();
        ctx.fillStyle='#9ddcff30';
        const rect=[left+w*a,top+h*c,w*(b-a),h*(d-c)];
        ctx.fillRect(...rect);ctx.strokeRect(...rect);
    }
}
const redraw=()=>plots.forEach(paint);
function sync() {
    const [x0,x1,y0,y1]=view;
    const values=[fmt(sec(x0),8),fmt(sec(x1),8),fmt(hz(y1),5),fmt(hz(y0),5)];
    ['t0','t1','f0','f1'].forEach((id,i)=>$(id).value=values[i]);
    ['floor','ceiling'].forEach((id,i)=>{
        $(id).value=$(id+'Value').value=fmt(db[i],3);
    });
    $('min').textContent=fmt(db[0]); $('max').textContent=fmt(db[1]);
    $('undo').disabled=!historyStack.length;
    $('flags').textContent='--window '+values[0]+'..'+values[1]+' --band '+values[2]+'..'+values[3]+
        ' --db='+fmt(db[0])+'..'+fmt(db[1])+' --channel '+data.channel+
        (data.fixed?' --fft '+data.fixed[0]+(data.fixed[1]?' --hop '+data.fixed[1]:''):'')+(data.difference?' --diff':'');
    redraw();
}
function setView(next,remember=true) {
    if(next.every(Number.isFinite)&&next[1]-next[0]>=1/W-1e-12&&next[3]-next[2]>=1/H-1e-12){
        if(remember&&view.some((n,i)=>n!==next[i]))historyStack.push(view);
        view=next;
    }
    sync();
}
function adjust(axis,scale,offset=0,base=view) {
    const a=axis*2, span=base[a+1]-base[a];
    const size=clamp(span*scale,axis?1/H:1/W,1);
    const from=clamp(base[a]+(span-size)/2+offset*span,0,1-size);
    const next=base.slice(); next[a]=from; next[a+1]=from+size;
    return next;
}
function selection(){
    return [0,1].flatMap(i=>Math.abs(cursor[i]-drag.from[i])<0.022?[0,1]:
        [Math.min(cursor[i],drag.from[i]), Math.max(cursor[i],drag.from[i])]);
}
function bind(p) {
    const {canvas}=p;
    function locate(e){
        const r=canvas.getBoundingClientRect(),{left,top,w,h}=p.box;
        return [clamp((e.clientX-r.left-left)/w),clamp((e.clientY-r.top-top)/h)];
    }
    canvas.onpointerdown=e=>{
        if(!e.isPrimary||e.button!==0)return;
        cursor=locate(e); drag={from:cursor,pan:e.shiftKey,base:view};
        canvas.setPointerCapture(e.pointerId);redraw();
    };
    canvas.onpointermove=e=>{
        if(!e.isPrimary)return;
        cursor=locate(e);
        if(drag?.pan){
            const moved=adjust(0,1,drag.from[0]-cursor[0],drag.base);
            view=adjust(1,1,drag.from[1]-cursor[1],moved);
        }
        redraw();
    };
    canvas.onpointerup=e=>{
        if(!drag||!e.isPrimary)return;
        cursor=locate(e);
        const [x0,x1,y0,y1]=view, region=selection(), prev=drag;
        drag=null;
        if(prev.pan){historyStack.push(prev.base);sync();return}
        if(region[1]-region[0]===1&&region[3]-region[2]===1){redraw();return}
        cursor=null;
        setView(region.map((n,i)=>i<2?x0+(x1-x0)*n:y0+(y1-y0)*n));
    };
    canvas.onpointercancel=()=>{if(drag)view=drag.base;drag=null;cursor=null;sync()};
    canvas.onpointerleave=()=>{if(!drag){cursor=null;redraw()}};
    canvas.ondblclick=()=>setView(full);
}
let frame;
function refreshLevels(){
    cancelAnimationFrame(frame);
    frame=requestAnimationFrame(()=>{plots.forEach(recolor);sync()});
}
for(const [i,id] of ['floor','ceiling'].entries()){
    const slider=$(id), box=$(id+'Value');
    slider.min=Math.min(-180,Math.floor(data.db[0])); slider.max=Math.max(60,Math.ceil(data.db[1]));
    const change=el=>{
        let v=el.valueAsNumber;
        if(!Number.isFinite(v))return sync();
        v=clamp(v,-400,400);
        db[i]=i===0?Math.min(db[1]-1,v):Math.max(db[0]+1,v);
        slider.min=Math.min(+slider.min,Math.floor(db[i]));slider.max=Math.max(+slider.max,Math.ceil(db[i]));
        refreshLevels();
    };
    slider.oninput=()=>change(slider);box.onchange=()=>change(box);
}
for(const id of ['t0','t1','f0','f1']){
    $(id).onchange=()=>{
        const next=view.slice(),v=$(id).valueAsNumber;
        const index={t0:0,t1:1,f0:3,f1:2}[id];
        next[index]=index<2?clamp((v-start)/duration):clamp(yAt(clamp(v,...band)));
        setView(next);
    };
}
document.querySelectorAll('[data-axis]').forEach(b=>b.onclick=()=>setView(adjust(+b.dataset.axis,+b.dataset.step)));
$('reset').onclick=()=>{historyStack.length=0;view=full;db=data.db.slice();cursor=null;refreshLevels()};
$('undo').onclick=()=>setView(historyStack.pop()||full,false);
$('info').textContent=(data.panels.length===1?data.rate/1000+' kHz · ':'')+data.channel+' · '+(data.fixed?data.fixed[0]+' point FFT':'Adaptive');
$('palette').style.background='linear-gradient(to right,'+colors.map(c=>'rgb('+c.join(',')+')').join(',')+')';
const scale=$('palette');
let shift;
scale.onpointerdown=e=>{
    scale.setPointerCapture(e.pointerId);
    shift={x:e.clientX,db:db.slice()};
};
scale.onpointermove=e=>{
    if(!scale.hasPointerCapture(e.pointerId))return;
    const [lo,hi]=shift.db;
    const delta=clamp(Math.round((e.clientX-shift.x)/scale.clientWidth*(hi-lo)),
        +$('floor').min-lo,+$('ceiling').max-hi);
    db=[lo+delta,hi+delta];
    refreshLevels();
};
$('note').textContent='Zoom inspects the saved map. Replot the selection for more detail. Cursor values are display levels.'+
    (data.panels[0].covered.includes(false)?' Hatching marks unmeasured time.':'');
Promise.all(data.panels.map(unpack)).then(all=>{
    for(const p of all){plots.push(p);$('graphs').append(p.fig);bind(p);recolor(p)}
    sync();window.addEventListener('resize',redraw);
}).catch(()=>{$('help').textContent='Could not decode the embedded maps.'});
