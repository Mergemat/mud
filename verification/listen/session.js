// One point per phase, averaged over the observed cycles. Rotate the
// 16 positions to show the work immediately before and after the boundary.
function sessionChart() {
  const rows = release.session.filter(r=>r.kind===$('format').value);
  const pair = rows.filter(r=>r.phase);
  const compact = window.matchMedia('(max-width:650px)').matches;
  const [left,right,width] = compact ? [47,402,425] : [65,950,1000];
  const x = j => left+j*(right-left)/15;
  const y = v => 255-.83*v;
  const budget = 1e6*32/192000;
  let out = metricLabel(22,26,'Mean CPU time per block · µs','start','#e9f2fc',15);
  for(let v=0; v<=250; v+=50) {
    out += metricLabel(left-9,y(v)+5,v,'end') + '<path d="M'+left+' '+y(v)+'H'+right+'" stroke="#233246"/>';
  }
  for(let j=0; j<16; ++j) {
    const offset=(j-5)*32;
    const high=offset===0;
    out += '<path d="M'+x(j)+' 48V255" stroke="'+(high ? '#547290' : '#17293c')+'"/>';
    if(high || (compact ? (j-1)%4===0 : j%2===1))
      out += metricLabel(x(j),279,offset>0?'+'+offset:offset,'middle',high?'#fff':'#abbdd1');
  }
  out += metricLabel(width/2,310,'Block end relative to FFT boundary · samples','middle');
  out += '<path d="M'+left+' '+y(budget)+'H'+right+'" stroke="#ffae8a" stroke-dasharray="5 5"/>';
  out += metricLabel(right,y(budget)-8,'Deadline 166.67 µs','end','#ffae8a');
  pair.forEach(({phase,mode},i)=>{
    const values=Array.from({length:16},(_,j)=>phase[(j+11)%16]);
    const path=values.map((v,j)=>(j?'L':'M')+x(j)+' '+y(v)).join('');
    out += '<path d="'+path+'" stroke="'+colors[i]+'" stroke-width="2" fill="none"/>';
    values.forEach((v,j)=>{
      const dx=(j-5)*32;
      const label=(i?'Spread':'Original')+' · '+dx+' samples · '+fixed(v,3)+' µs';
      const dot=i?'<rect x="'+(x(j)-3.5)+'" y="'+(y(v)-3.5)+'" width="7" height="7"/>':
                  '<circle cx="'+x(j)+'" cy="'+y(v)+'" r="4"/>';
      out+='<g fill="'+colors[i]+'"><title>'+label+'</title>'+dot+'</g>';
      if(v>80 && (!compact || v===Math.max(...values))) out+=metricLabel(x(j),y(v)-12,fixed(v,1),'middle',colors[i],15);
    });
  });
  $('session').innerHTML='<svg aria-hidden="true" viewBox="0 0 '+width+' 326" font-family="inherit">'+out+'</svg>';
  const [stock,split]=pair;
  $('sessionReadout').textContent='The busiest position averaged '+fixed(Math.max(...stock.phase))+
    ' µs of CPU time. Scheduling the spectral work over three blocks reduced it to '+
    fixed(Math.max(...split.phase))+' µs. Missed deadlines fell from '+fmt(stock.times.over)+' to '+
    fmt(split.times.over)+' in '+fmt(stock.calls)+' measured blocks.';
  $('serial').innerHTML=rows.map(r=>
    '<tr><th scope="row">'+(r.rate/1000)+' kHz</th><td>'+r.block+'</td><td>'+
    (r.mode==='stock'?'Original':'Spread')+'</td><td>'+fixed(r.times.mean,3)+'</td><td>'+
    fixed(r.times.p999,3)+'</td><td>'+fixed(1e6*r.block/r.rate)+'</td><td class="'+
    (r.times.over?'warning':'')+'">'+fmt(r.times.over)+' / '+fmt(r.calls)+'</td></tr>'
  ).join('');
}
$('format').onchange=sessionChart;
window.matchMedia('(max-width:650px)').addEventListener('change',()=>{
  if(!$('bench').hidden) sessionChart();
});
