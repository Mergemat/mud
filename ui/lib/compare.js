// The live side always comes from the processor, including host automation.
// Only the inactive side needs storing. Optional keys isolate multiple groups.
window.MUDCompare = function MUDCompare({ ids, key } = {}) {
  const group = Object.keys(MUD.capture(ids));
  const capture = () => MUD.capture(group);
  let active, other;
  function restore() {
    const saved = key ? MUD.session.get(key) : null;
    active = 'A';
    other = capture();
    if (saved && ['A','B'].includes(saved.active)) {
      try {
        const patch = MUD.validate(saved.other);
        if (group.length === Object.keys(patch).length && group.every(id => Object.hasOwn(patch,id))) {
          active = saved.active;
          other = patch;
        }
      } catch { /* A changed parameter schema invalidates the inactive side. */ }
    }
  }
  restore();
  const dispose = MUD.session.onRestore(restore);
  function remember(side, settings) {
    if (key) MUD.session.set(key, {active:side, other:settings});
    active = side;
    other = settings;
  }
  function select(side) {
    if (!['A','B'].includes(side)) throw new RangeError('Expected A or B');
    if (side === active) return false;
    const oldSide = active, entering = other;
    active = side;
    other = capture();
    try {
      MUD.apply(entering, key ? {session:{[key]:{active,other}}} : {});
    } catch (error) {
      active = oldSide;
      other = entering;
      throw error;
    }
    return true;
  }
  return Object.freeze({
    get active() { return active; },
    copy() { remember(active, capture()); },
    select, swap() { return select(active === 'A' ? 'B' : 'A'); }, dispose
  });
};
