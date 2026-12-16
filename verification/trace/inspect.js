// The public snapshot runner executes this after replaying all the audio.
const check = (condition, why) => { if (!condition) throw Error(why); };
const painted = async () => {
  await new Promise(requestAnimationFrame);
  await new Promise(requestAnimationFrame);
};
const reading = document.querySelector('#reading');
check(reading, 'missing Trace reading');
const initial = {...reading.dataset};
const button = id => {
  const el = document.getElementById(id);
  check(el instanceof HTMLButtonElement && !el.disabled && el.tabIndex >= 0, id + ' unavailable');
  const r = el.getBoundingClientRect();
  check(r.width > 0 && r.height > 0 && r.left >= 0 && r.top >= 0 &&
    r.right <= innerWidth + 1 && r.bottom <= innerHeight + 1, id + ' outside viewport');
  check(el.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)),
    id + ' covered at its center');
  return el;
};
const hold = button('hold'), reset = button('reset');
check(hold.getAttribute('aria-pressed') === 'false', 'unexpected initial hold state');
for (const state of ['true', 'false']) {
  hold.focus();
  check(document.activeElement === hold, 'hold cannot receive focus');
  hold.click();
  await painted();
  check(hold.getAttribute('aria-pressed') === state, 'hold state did not toggle');
  for (const key of ['count', 'end', 'valid', 'db', 'peakL', 'peakR'])
    check(initial[key] === reading.dataset[key], 'hold changed the replayed ' + key);
}
const field = document.querySelector('#field');
field.focus();
check(document.activeElement === field, 'chart cannot receive focus');
const press = async key => {
  field.dispatchEvent(new KeyboardEvent('keydown', {key, bubbles:true, cancelable:true}));
  await painted();
};
await press(' ');
check(hold.getAttribute('aria-pressed') === 'true', 'Space did not hold');
const result = {initial};
if (initial.bin) {
  await press(Number(initial.bin) === 2048 ? 'ArrowDown' : 'ArrowUp');
  const number = id => parseFloat(document.getElementById(id).textContent.replace('−', '-'));
  result.neighbor = {hz:number('hz'), db:number('level')};
}
if (Number(initial.count) > 1) {
  await press('ArrowLeft');
  result.previous = {...reading.dataset};
  await press('ArrowRight');
  check(reading.dataset.end === initial.end, 'cannot return to latest frame');
}
await press('Escape');
check(hold.getAttribute('aria-pressed') === 'false', 'Escape did not resume');
reset.focus();
check(document.activeElement === reset, 'reset cannot receive focus');
reset.click();
await painted();
check(reading.dataset.count === '0', 'reset retained history');
return result;
