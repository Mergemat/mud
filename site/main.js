'use strict';
const id = key => document.getElementById(key);
document.addEventListener('click', async event => {
  const button = event.target.closest('[data-copy]');
  if (!button) return;
  const el = id(button.dataset.copy);
  try {
    await navigator.clipboard.writeText(el.textContent);
    button.textContent = 'Copied';
  } catch {
    const selection = window.getSelection();
    selection.selectAllChildren(el);
    button.textContent = document.execCommand('copy') ? 'Copied' : 'Selected';
  }
  setTimeout(() => button.textContent = 'Copy', 1700);
});

if (id('mount')) {
  const data = JSON.parse(id('data').textContent);
  let name, player, frame, unsub, tick, step = 0;
  const start = id('start'), bypass = id('bypass'), mount = id('mount');
  function refresh() {
    const [label, text, link, topic] = data[name].steps[step];
    id('label').textContent = label;
    id('snippet').textContent = text;
    id('learn').href = 'docs.html#' + topic;
    id('learn').firstChild.nodeValue = link + ' ';
    document.querySelectorAll('.steps button').forEach((b,i) => {
      b.setAttribute('aria-expanded', i === step);
      b.querySelector('p').textContent = data[name].notes[i];
    });
  }
  document.querySelectorAll('.steps button').forEach((b,i) => {
    b.onclick = () => { step = i; refresh(); };
  });
  function syncClock() {
    const {time, duration, playing} = player.state;
    id('track').firstElementChild.style.width = (duration ? 100*time/duration : 0) + '%';
    id('clock').textContent = Math.floor(time/60) + ':' + String(Math.floor(time%60)).padStart(2,'0');
    if (playing) tick = requestAnimationFrame(syncClock);
  }
  function state(s) {
    start.disabled = bypass.disabled = id('file').disabled = !s.ready || s.busy;
    start.setAttribute('aria-label',s.playing ? 'Pause demo' : 'Play demo');
    start.querySelector('path').setAttribute('d',s.playing ? 'M5 3H10V19H5Z M14 3H19V19H14Z' : 'M5 2L20 11L5 20Z');
    start.querySelector('span').textContent = s.playing ? 'Pause' : 'Play';
    bypass.setAttribute('aria-pressed',s.bypass);
    id('loading').hidden = s.ready;
    if (!s.ready && s.status) id('loading').textContent = s.status;
    id('tip').textContent = /fail|cannot|error|could not|unsupported/i.test(s.status) ? s.status :
      (s.bypass ? 'Dry signal. Switch off bypass to hear the plugin.' : data[name].tip);
    cancelAnimationFrame(tick);
    syncClock();
  }
  // The shared listening engine and the embedded live plugin have
  // separate clocks. Only one should reach the speakers.
  const hear = id('hear');
  function displayLab() {
    const {playing, busy} = lab.state;
    hear.textContent = busy ? '…' : playing ? 'Ⅱ' : '▶';
    hear.setAttribute('aria-label', playing ? 'Pause comparison' : 'Play comparison');
    hear.disabled = busy;
  }
  lab.select('Parallax','match');
  for (const route of document.querySelectorAll('[data-route]')) {
    route.onclick = () => {
      lab.select('Parallax',route.dataset.route);
      for (const button of document.querySelectorAll('[data-route]'))
        button.setAttribute('aria-pressed',button===route);
    };
  }
  hear.onclick = async () => {
    id('notice').textContent = '';
    if (player?.state.playing) player.toggle();
    if (lab.state.playing) lab.pause();
    else {
      try {
        const loading = lab.play();
        displayLab();
        await loading;
      } catch {
        id('notice').textContent = 'Unable to load the comparison. Press play to retry.';
      }
    }
    displayLab();
  };
  function stopLab() {
    if (!lab.state.playing && !lab.state.busy) return;
    lab.pause();
    displayLab();
  }
  start.onclick = () => { stopLab(); player.toggle(); };
  bypass.onclick = () => player.setBypass(!player.state.bypass);
  id('file').onclick = () => player.open();
  id('expand').onclick = () => { stopLab(); if (player?.state.playing) player.toggle(); };
  function resize() {
    if (!frame) return;
    if (!mount.clientWidth) return;
    const scale = Math.min(1, mount.clientWidth/680);
    frame.style.width = (mount.clientWidth/scale)+'px';
    frame.style.height = (mount.clientHeight/scale)+'px';
    frame.style.transform = 'scale('+scale+')';
  }
  new ResizeObserver(resize).observe(mount);
  function choose(next) {
    if (name === next && player) return;
    if (player?.state.playing) player.toggle();
    unsub?.();
    player = null;
    cancelAnimationFrame(tick);
    name = next;
    id('tip').textContent = data[name].tip;
    id('answer').textContent = data[name].answer;
    id('expand').href = name+'.html';
    id('loading').hidden = false;
    id('loading').textContent = 'Loading '+name+'…';
    id('track').firstElementChild.style.width = '0%';
    id('clock').textContent = '0:00';
    start.disabled = bypass.disabled = id('file').disabled = true;
    document.querySelectorAll('[data-id]').forEach(b => b.setAttribute('aria-pressed',b.dataset.id === name));
    refresh();
    const target = frame = document.createElement('iframe');
    target.title = name+' interactive editor';
    target.allow = 'autoplay';
    target.onload = () => {
      if (target !== frame || !target.contentWindow.MUDPlayer) return;
      player = target.contentWindow.MUDPlayer;
      unsub = player.subscribe(state);
    };
    mount.replaceChildren(target);
    resize();
    const payload = document.createElement('script');
    payload.src = next+'.js';
    payload.onerror = () => { if (frame === target) id('loading').textContent = 'Unable to load. Tap '+next+' to retry.'; };
    payload.onload = () => {
      if (frame === target) target.srcdoc = window.embedded;
      delete window.embedded;
      payload.remove();
    };
    document.head.append(payload);
  }
  document.querySelectorAll('[data-id]').forEach(b => b.onclick = () => choose(b.dataset.id));
  choose('Parallax');

  id('source').onclick = () => {
    const files = data[name].files;
    const bar = document.querySelector('.files');
    bar.replaceChildren();
    id('title').textContent = name+' project';
    for (const [path,source] of Object.entries(files)) {
      const b = document.createElement('button');
      b.textContent = path;
      b.onclick = () => {
        for (const tab of bar.children) tab.setAttribute('aria-pressed', b === tab);
        id('src').textContent = source;
        id('src').parentNode.scrollTo(0,0);
      };
      bar.append(b);
    }
    bar.firstChild.click();
    id('code').showModal();
  };
  id('close').onclick = () => id('code').close();
  id('code').onclick = e => { if (e.target === id('code')) id('code').close(); };
  document.querySelectorAll('[data-plot]').forEach(b => b.onclick = () => {
    for (const choice of document.querySelectorAll('[data-plot]')) choice.setAttribute('aria-pressed', b === choice);
    id('plot').src = id('plotlink').href = b.dataset.plot+'.png';
    id('plot').alt = 'Parallax '+b.textContent+' measurement';
  });
}
