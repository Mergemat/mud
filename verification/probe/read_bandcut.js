// Exercise the same pointer path used by a person inspecting a trace.
const plot = document.querySelector('#plot');
const tip = document.querySelector('#tip');
const rect = plot.getBoundingClientRect();
const unit = parseFloat(getComputedStyle(document.documentElement).fontSize);
const x0 = rect.left + Math.max(46, 3.55 * unit);
const x1 = rect.right - Math.max(36, 2.95 * unit);
const readouts = [];
for (const hz of [600, 16000, 3200]) {
  const x = x0 + (x1 - x0) * Math.log(hz / 20) / Math.log(1000);
  plot.dispatchEvent(new PointerEvent('pointermove', {
    pointerType: 'mouse', clientX: x, clientY: rect.top + rect.height / 2
  }));
  await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
  const values = [tip.firstElementChild, ...tip.querySelectorAll('em')];
  if (tip.hidden || values.some(el => !el.getClientRects().length)) throw Error('Missing spectral readout');
  readouts.push(values.map(el => parseFloat(el.textContent.replace(/−/g, '-'))));
}
return {readouts, peak: Number(document.getElementById('amount').textContent)};
