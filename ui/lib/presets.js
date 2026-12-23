// Preset banks have the same JSON representation as mud analyze sweep --presets.
window.MUDPresets = function MUDPresets(bank = []) {
  const entries = new Map();
  function put(name, settings) {
    if (typeof name !== 'string' || !name.trim()) throw new TypeError('Expected a preset name');
    entries.set(name, MUD.validate(settings));
  }
  if (!Array.isArray(bank)) throw new TypeError('Expected a preset array');
  for (const {name, set} of bank) {
    if (entries.has(name)) throw new Error('Duplicate preset ' + name);
    put(name, set);
  }
  return Object.freeze({
    get names() { return [...entries.keys()]; },
    save(name, ids) { put(name, MUD.capture(ids)); },
    remove(name) { return entries.delete(name); },
    load(name) {
      if (!entries.has(name)) throw new RangeError('Unknown preset ' + name);
      return MUD.apply(entries.get(name));
    },
    toJSON() { return Array.from(entries, ([name, set]) => ({name, set})); }
  });
};
