// One completed gesture or patch = one entry. Never rewind unrelated automation.
window.WaveHistory = function WaveHistory(limit = 100) {
  if (!Number.isSafeInteger(limit) || limit < 1 || limit > 4096) throw new RangeError('Expected 1–4096 steps');
  const undo = [], redo = [];
  let moving = false;
  const off = Wave.onEdit(edit => {
    if (moving) return;
    redo.length = 0;
    undo.push(edit);
    if (undo.length > limit) undo.shift();
  });
  function clear() { undo.length = redo.length = 0; }
  const close = Wave.session.onRestore(clear);
  function move(from, to, field) {
    if (!from.length || moving) return false;
    moving = true;
    try {
      Wave.apply(from[from.length-1][field]);
      to.push(from.pop());
      return true;
    } finally { moving = false; }
  }
  return Object.freeze({
    get canUndo() { return !!undo.length; },
    get canRedo() { return !!redo.length; },
    undo() { return move(undo, redo, 'before'); },
    redo() { return move(redo, undo, 'after'); },
    clear, dispose() { off(); close(); clear(); }
  });
};
