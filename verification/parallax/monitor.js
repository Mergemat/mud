// Run in the real editor using wave snapshot --script. The Python runner sets
// the desired final view. No frame injection or private host hooks.
const q = s => document.querySelector(s);
const tick = () => new Promise(requestAnimationFrame);
const painted = async () => { await tick(); await tick(); };
const box = s => q(s).getBoundingClientRect();
const expect = (pass, message) => { if (!pass) throw new Error(message); };
const key = (el, key) => el.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles:true, cancelable:true }));
const scope = q('.meters'), toggle = q('#expand'), trace = q('#trace');
const stats = () => [...scope.querySelectorAll('[role=meter]')].map(m => ({
  db: m.querySelector('strong').textContent, maximum: m.querySelector('small span').textContent,
  hit: m.classList.contains('over'), accessible: m.getAttribute('aria-valuetext')
}));
const initial = stats();
for (const m of scope.querySelectorAll('[role=meter]')) {
  const value = m.querySelector('strong').textContent;
  const actual = Number(m.getAttribute('aria-valuenow'));
  expect(Number(m.getAttribute('aria-valuemin')) <= actual && Number(m.getAttribute('aria-valuemax')) >= actual,
    'accessible peak outside its bounds');
  if (value !== '−∞') expect(Number(value.replace('−', '-')) === actual, 'accessible peak differs from visible peak');
}
const controls = JSON.stringify(Wave.values);
let last;
const unsubscribe = Wave.subscribe(({peak}) => { last = [...peak]; });
unsubscribe();
const within = (outer, inner) => inner.x >= outer.x - 1 && inner.y >= outer.y - 1 &&
    inner.right <= outer.right + 1 && inner.bottom <= outer.bottom + 1;
function layout(large) {
  const field = box('#field'), panel = box('.meters'), plot = box('#trace');
  expect(within(field, panel) && within(panel, plot), 'plot escapes display');
  const a = box('.meter'), b = box('.meter + .meter');
  for (const item of scope.querySelectorAll('.meter, .meter strong, .meter small, .db, button, #reading')) {
    const r = item.getBoundingClientRect();
    if (r.width && r.height) expect(within(panel, r), 'overflowing readout ' + item.outerHTML);
  }
  if (large) {
    expect(a.bottom <= b.top && a.right <= plot.left && b.right <= plot.left, 'lane collision');
    expect(box('#clear').bottom <= plot.top && box('#reading').right < box('#clear').left, 'header collision');
    expect(toggle.getAttribute('aria-expanded') === 'true' && trace.tabIndex === 0, 'expanded focus');
  } else {
    expect(a.right <= b.left && b.right <= box('.db').left && a.bottom <= plot.top + 1, 'compact collision');
    const hit = document.elementFromPoint(plot.x + plot.width/2, plot.y + plot.height/2);
    expect(hit?.closest('#expand'), 'cannot click chart');
  }
}
layout(false);
expect(document.querySelectorAll('.dial[role=slider]').length === 6, 'lost dials');
expect([...document.querySelectorAll('.dial')].every(d => within(box('#panel'), d.getBoundingClientRect())), 'dial off screen');
toggle.dispatchEvent(new MouseEvent('dblclick', { bubbles:true }));
toggle.click();
await painted();
layout(true);
const count = q('#reading').textContent;
const read = () => [...scope.querySelectorAll('.meter strong')].map(el => el.textContent);
const walk = [];
trace.focus();
key(trace, 'Home'); await tick();
const readings = Number(trace.getAttribute('aria-valuemax')) + 1;
for (let i = 0; i < readings; ++i) {
  walk.push(read());
  key(trace, 'ArrowRight'); await tick();
}
key(trace, 'ArrowLeft'); await tick();
const prior = read();
key(trace, 'End'); await tick();
const plot = box('#trace');
trace.dispatchEvent(new MouseEvent('pointermove', { clientX:plot.left + 1, clientY:plot.top + 6 }));
await tick();
expect(JSON.stringify(read()) === JSON.stringify(walk[0]), 'cursor failed to select oldest peak');
trace.dispatchEvent(new MouseEvent('pointerleave')); await tick();
expect(JSON.stringify(stats()) === JSON.stringify(initial), 'inspecting history changed peaks');
expect(JSON.stringify(Wave.values) === controls, 'meter changed parameter');
key(trace, 'Escape'); await painted();
expect(toggle.getAttribute('aria-expanded') === 'false' && document.activeElement === toggle, 'Escape lost focus');
layout(false);
let writes = 0;
const observer = new MutationObserver(records => { writes += records.length; });
observer.observe(scope, { subtree:true, characterData:true, attributes:true, childList:true });
await painted();
const t = Wave.values.time;
Wave.begin('time'); Wave.set('time', t + 1); Wave.set('time', t); Wave.end('time');
await painted();
observer.disconnect();
expect(writes === 0, 'unexpected idle or parameter-only meter mutations ' + writes);
expect(JSON.stringify(Wave.values) === controls, 'failed parameter round trip');
toggle.click(); await painted();
expect(q('#reading').textContent === count, 'parameter edits advanced peak history');
const beforeClear = stats();
const result = { initial, last, count, prior, walk, writes };
if (mode === 'clear') {
  q('#clear').click(); await painted();
  result.cleared = stats();
  expect(JSON.stringify(read()) === JSON.stringify(beforeClear.map(m => m.db)), 'clear changed live values');
} else if (mode === 'compact') {
  toggle.click(); await painted(); layout(false);
} else if (mode === 'inspect') {
  trace.focus();
  key(trace, 'Home'); key(trace, 'ArrowRight'); key(trace, 'ArrowRight');
  await painted();
  result.inspected = read();
}
return result;
