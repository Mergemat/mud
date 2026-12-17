// Local library, bundled just like the three optional Wave libraries.
function workshopPanel(toolbar, form) {
  const history = WaveHistory();
  const compare = WaveCompare({key:'comparison'});
  const presets = WavePresets([
    {name:'Warm', set:{drive:6, mix:0.6, depth:0, route:'Upper', split:600}},
    {name:'Flutter', set:{drive:14, mix:0.85, depth:0.9, route:'Upper', split:1200}},
    {name:'Pulse', set:{drive:2, mix:1, depth:1, route:'Lower', split:250}}
  ]);
  function button(label, run) {
    const el = document.createElement('button');
    el.type = 'button';
    el.textContent = label;
    el.onclick = run;
    toolbar.append(el);
    return el;
  }
  for (const name of presets.names) button(name, () => presets.load(name));
  const a = button('A', () => select('A'));
  const b = button('B', () => select('B'));
  function select(side) {
    compare.select(side);
    a.setAttribute('aria-pressed', String(compare.active === 'A'));
    b.setAttribute('aria-pressed', String(compare.active === 'B'));
  }
  select(compare.active);
  Wave.session.onRestore(() => select(compare.active));
  button('Copy to other', compare.copy);
  button('Undo', history.undo);
  button('Redo', history.redo);
  for (const p of Wave.params) {
    const row = document.createElement('label');
    const field = document.createElement(p.choices ? 'select' : 'input');
    if (p.choices) {
      for (const item of p.choices) field.add(new Option(item.label, item.value));
    } else {
      Object.assign(field, {type:'range', min:p.min, max:p.max, step:'any'});
    }
    field.oninput = () => { Wave.begin(p.id); Wave.set(p.id, Number(field.value)); };
    field.onblur = field.onchange = () => Wave.end(p.id);
    const value = document.createElement('output');
    row.append(p.label || p.id, ' ', field, ' ', value);
    form.append(row, document.createElement('br'));
    Wave.subscribe(({values}) => {
      field.value = values[p.id];
      value.value = p.choices ? '' : Number(values[p.id].toFixed(3)) + (p.unit === 'Float' ? '' : ' ' + p.unit);
    });
  }
}
