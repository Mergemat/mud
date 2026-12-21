const $ = id => document.getElementById(id);
const all = selector => [...document.querySelectorAll(selector)];
const fmt = n => n.toLocaleString('en-US');
const fixed = (n,k=2) => n == null ? '−∞' : n.toFixed(k).replace('-', '−');
const descriptions = {
  BandCut: ['Spectral suppression', 'Listen for the edge of the keyboard attacks near 3.2 kHz. Difference isolates what the detector took away.', 'M1 16H6L11 5L17 18L23 4L29 18L34 7L39 15'],
  Parallax: ['Stereo delay', 'Follow the first echo 275 ms after the keys. At the end of the phrase, the repeats keep drifting across the stereo field.', 'M1 11H4M6 3V19M11 5V17M16 7V15M21 8V14M26 9V13M31 10V12M36 11H39'],
  Ember: ['4× saturation', 'A biased waveshaper bends positive and negative peaks differently. Compare the bite of the bass and percussion at matched loudness.', 'M1 19C11 19 13 19 19 11S27 3 39 3'],
  Pulse: ['Tempo delay', 'At 96 BPM the delayed notes fall between beats. Follow the bass as the repeats build a second rhythm.', 'M1 17H4V4H13V17H24V4H33V17H39'],
  Trace: ['Stereo monitor', 'The processor returns its input unchanged. Difference should be silent. Open Trace to inspect the live six-second history.', 'M1 11H8L11 5L15 19L19 2L23 16L26 8L29 11H39']
};
let effect = 'BandCut', route = 'match', plot = 'time', frameRequest = 0;
const svg = (d,w=40,h=22) => `<svg aria-hidden="true" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" viewBox="0 0 ${w} ${h}"><path d="${d}"/></svg>`;
const names = Object.keys(release.effects);
$('version').textContent = `v${release.version}   /   macOS arm64`;
$('effects').innerHTML = names.map(name =>
  `<button data-effect="${name}">${svg(descriptions[name][2])}${name}</button>`).join('');
const mark = (key, current) => all('[data-'+key+']').forEach(button =>
  button.setAttribute('aria-pressed', String(button.dataset[key] === current)));
function chooseRoute(mode) {
  route = mode;
  player.select(effect, route);
  mark('path', route);
  const d = release.effects[effect];
  const choices = {
    dry: 'Original stereo input at unity gain.',
    match: `Wet signal ${d.adjustment > 0 ? '+' : ''}${fixed(d.adjustment)} dB to match integrated LUFS.`,
    diff: `Wet minus dry at original levels. ${d.difference == null ? 'Exact silence.' : 'RMS ' + fixed(d.difference) + ' dBFS.'}`
  };
  $('listening').textContent = choices[route];
}
function choosePlot(which) {
  plot = which;
  mark('plot', plot);
  $('timeScale').hidden = which !== 'time';
  const kind = {time:'spectrogram and waveform', levels:'level history and stereo correlation',
                spectrum:'spectrum and coherence', change:'spectral change and residual'}[which];
  $('plot').alt = effect + ' ' + kind;
  $('large').setAttribute('aria-label', 'Open full ' + kind + ' in a new tab');
  $('plot').src = $('large').href = effect + '-Audition/' + which + '.png';
  paintTime();
}
function chooseEffect(name) {
  effect = name;
  mark('effect', name);
  const d = release.effects[name];
  $('title').textContent = name;
  $('subtitle').textContent = descriptions[name][0];
  $('detail').textContent = descriptions[name][1];
  $('open').href = name + '.html';
  $('open').textContent = 'Open ' + name + ' player';
  const metrics = [
    ['lufs','Integrated · LUFS'], ['true_peak_dbtp','True peak · dBTP'],
    ['rms_dbfs','RMS · dBFS'], ['crest_db','Crest · dB'], ['correlation','L/R correlation']
  ];
  $('levels').innerHTML = metrics.map(([key, label]) => {
    const precision = key === 'correlation' ? 4 : 2;
    return `<tr><th scope="row">${label}</th><td>${fixed(d.paths.a[key],precision)}</td><td>${fixed(d.paths.b[key],precision)}</td></tr>`;
  }).join('');
  $('phase').textContent = d.latency ?
    `Aligned by ${fmt(d.latency)} samples (${fixed(d.latency/48)} ms).` : 'No processor latency.';
  chooseRoute(route);
  choosePlot(plot);
}
function paintTime() {
  const t = player.current();
  $('elapsed').textContent = fixed(t,3) + ' s';
  $('seek').value = t;
  $('playhead').style.left = (10*t) + '%';
  if (player.state.playing && !frameRequest) {
    frameRequest = requestAnimationFrame(() => {frameRequest=0;paintTime()});
  }
}
function refreshPlay() {
  const {busy,playing} = player.state;
  $('play').disabled = busy;
  $('play').setAttribute('aria-label', busy ? 'Loading recordings' : playing ? 'Pause' : 'Play');
  $('play').querySelector('path').setAttribute('d', busy ? 'M2 8H16V10H2Z' :
    playing ? 'M3 2H7V16H3ZM11 2H15V16H11Z' : 'M3 2L16 9L3 16Z');
  paintTime();
}
$('play').onclick = async () => {
  $('error').textContent = '';
  if (player.state.playing) player.pause();
  else {
    try {
      const pending = player.play();
      refreshPlay();
      await pending;
    } catch(e) { $('error').textContent = e.message; }
  }
  refreshPlay();
};
$('seek').oninput = e => { player.seek(+e.target.value); paintTime(); };
$('timeScale').onclick = e => {
  const area = e.currentTarget.getBoundingClientRect();
  player.seek(10 * (e.clientX - area.left) / area.width);
  paintTime();
};
$('volume').oninput = e => { player.monitor(+e.target.value); $('vol').textContent = fixed(+e.target.value,0) + ' dB'; };
all('[data-effect]').forEach(button => button.onclick = () => chooseEffect(button.dataset.effect));
all('[data-path]').forEach(button => button.onclick = () => chooseRoute(button.dataset.path));
all('[data-plot]').forEach(button => button.onclick = () => choosePlot(button.dataset.plot));
window.addEventListener('pagehide', () => {player.pause(); refreshPlay()});
document.addEventListener('visibilitychange', () => { if (document.hidden) {player.pause();refreshPlay()} });
window.addEventListener('keydown', e => {
  if (e.code === 'Space' && !e.repeat && !$('listen').hidden && e.target === document.body) {
    e.preventDefault();
    $('play').click();
  }
});
$('open').onclick = () => {player.pause(); refreshPlay()};
chooseEffect(effect);
refreshPlay();

const colors = ['#63d9fb','#b098fa','#ffd178','#ff8c74'];
const metricLabel = (x,y,text,anchor='start',fill='#a3b6cb',size=14) =>
  `<text x="${x}" y="${y}" text-anchor="${anchor}" fill="${fill}" font-size="${size}">${text}</text>`;
function scatter(id, rows, axis) {
  const w = 1000, h = rows.length*44+82, left=145, right=946;
  const px = value => left+(right-left)*axis.map(value);
  let chart = metricLabel(left,26,axis.label,'start','#e9f2fc',15);
  axis.ticks.forEach((tick, i) => {
    const x = px(tick);
    const color = axis.alert && tick===100 ? '#e79679' : '#314257';
    chart += `<path d="M${x} 40V${h-32}" stroke="${color}"/>` + metricLabel(x,h-11,axis.format(tick),'middle',color === '#314257' ? '#bac6d6' : color);
  });
  rows.forEach((row, i) => {
    const y=61+i*44;
    const coords=row.values.map(px);
    chart += metricLabel(20,y+5,row.label,'start','#edf2fa',16);
    chart += `<path d="M${left} ${y}H${right}" stroke="#1c2d41"/>`;
    chart += `<path d="M${Math.min(...coords)} ${y}H${Math.max(...coords)}" stroke="#506781" stroke-width="2"/>`;
    coords.forEach((x,j) => {
      const dy = (j-(coords.length-1)/2)*7.5;
      chart += `<circle cx="${x}" cy="${y+dy}" r="5" fill="${colors[j]}" stroke="#0c141f"><title>${row.label} · ${axis.titles[j]} · ${axis.detail(row.values[j])}</title></circle>`;
    });
  });
  $(id).innerHTML = `<svg aria-hidden="true" viewBox="0 0 ${w} ${h}" font-family="inherit">${chart}</svg>`;
}
function options(id,values,format,selected) {
  $(id).innerHTML=values.map(n => `<option value="${n}">${format(n)}</option>`).join('');
  $(id).value=selected;
  $(id).onchange=performanceChart;
}
options('block',release.config.blocks,fmt,128);
options('rate',release.config.rates,n => (n/1000)+' kHz',48000);
$('auto').onchange=performanceChart;
function performanceChart() {
  const rate=+$('rate').value, block=+$('block').value, auto=!!+$('auto').value;
  const deadline=1e6*block/rate;
  const cases=release.cells.filter(d => d.rate===rate && d.block===block && d.auto===auto)
                            .sort((a,b) => b.mean-a.mean);
  const metrics=['mean','p99','p999','worst'];
  const series=cases.map(d => ({label:d.name, values: metrics.map(key=>100*d[key]/deadline)}));
  const maximum=Math.max(200,...series.flatMap(r=>r.values));
  const minimum=Math.min(.001,...series.flatMap(r=>r.values.filter(v=>v>0)));
  const expo=Math.floor(Math.log10(minimum));
  const ticks=Array.from({length:3-expo},(_,i)=> 10**(expo+i));
  const map=v=>(Math.log10(Math.max(v,10**expo))-expo)/(Math.log10(maximum*1.05)-expo);
  scatter('graph',series,{label:'Share of the audio deadline · log scale',alert:true,
    titles:['Mean','p99','p99.9','Maximum'],map,ticks,
    format:v=>v+'%',detail:v=>fixed(v,4)+'%'});
  $('deadline').textContent='Deadline ' + fixed(deadline/1000,4) + ' ms';
  $('durations').innerHTML = cases.map(d =>
    `<tr><th scope="row">${d.name}</th>${metrics.map(k=>`<td>${fixed(d[k],3)}</td>`).join('')}<td>${fixed(100*d.mean/deadline,4)}%</td><td class="${d.misses?'warning':''}">${d.misses}</td></tr>`
  ).join('');
}
const {summary,config}=release;
$('machine').textContent=`${release.cpu}, stereo DSP only. ${fmt(summary.timed_callbacks)} timed calls across ${release.cells.length} settings. ${summary.deadline_misses} past deadline. ${summary.faults} invalid samples.`;
const missed = release.cells.filter(x=>x.misses).map(x=>`${x.name} at ${x.rate/1000} kHz, ${x.block} frames with ${x.auto?'moving':'fixed'} controls`);
$('method').textContent=`Each setting used ${config.repeat} runs of ${fmt(config.iterations)} blocks. Times are medians of the per-run statistics. Max is the slowest individual call. ${missed.length?'Misses occurred in '+missed.join(', ')+'. ':''}All eight effects were measured at 48 kHz and 128 frames with fixed controls. Trace has no automatable controls. The full rate and block matrix covers Lumen, Parallax and Ember. Actual hosts also spend time on routing, scheduling and editors.`;
const roundNames=['Directory','Standalone','Guided','Release','Indexed','Measured','Final','Skill','Types','Recipe'];
function agentChart() {
  const total=Math.ceil(Math.max(...release.trials.flatMap(t=>t.totals))/50000)*50000;
  const ticks=Array.from({length:total/50000+1},(_,i)=>50000*i);
  scatter('rounds',release.trials.map((t,i)=>({label:(i+1)+' '+roundNames[i],values:t.totals})),
    {label:'Recorded shell output · tokens',titles:['Saturation','Delay','Highs'],map:v=>v/total,ticks,
     format:v=>v?v/1000+'k':'0',detail:v=>fmt(v)+' tokens'});
  $('trials').innerHTML=release.trials.map(({totals,calls},i) => {
    const mid=[...totals].sort((a,b)=>a-b)[1];
    return `<tr><th scope="row">${i+1} ${roundNames[i]}</th>${totals.map(n=>`<td>${fmt(n)}</td>`).join('')}<td>${fmt(mid)}</td><td>${calls}</td></tr>`;
  }).join('');
  for (const prompt of release.prompts) {
    const p=document.createElement('p'); p.textContent='“'+prompt+'”'; $('prompts').append(p);
  }
  $('counting').textContent=`Shell output includes auxiliary tools and excludes media and model messages. The o200k_base estimate cannot establish billed usage. Authors used a README through round seven and a standalone skill after that. The CLI also changed across rounds. Each group has just three runs. In a separate audit, the current CLI returned a median of ${release.median} tokens across ${release.bounded} bounded queries.`;
}
function navigate() {
  const section=location.hash === '#agents' ? 'agents' : location.hash === '#bench' ? 'bench' : 'listen';
  if(section!=='listen'){ player.pause();refreshPlay(); }
  all('main>section').forEach(el => el.hidden=el.id!==section);
  all('nav a').forEach(a => {
    if(a.hash==='#'+section) a.setAttribute('aria-current','page');
    else a.removeAttribute('aria-current');
  });
  if(section==='bench') { performanceChart(); sessionChart(); }
  if(section==='agents') agentChart();
  window.scrollTo(0,0);
}
all('nav a, #home').forEach(a => a.addEventListener('click',e=>{
  e.preventDefault();
  if(a.hash!==location.hash) history.pushState(null,'',a.hash);
  navigate();
}));
window.addEventListener('hashchange',navigate);
window.addEventListener('popstate',navigate);
navigate();
