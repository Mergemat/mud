// Snapshot-only inspection. Coordinates and hit tests belong to the editor
// window, which may be a same-origin frame in a larger player.
window.__waveLayout = function (rootWindow) {
  const doc = rootWindow.document, w = rootWindow.innerWidth, h = rootWindow.innerHeight;
  const viewport = {left: 0, top: 0, right: w, bottom: h};
  const roles = 'button checkbox combobox link listbox menuitem menuitemcheckbox menuitemradio radio searchbox slider spinbutton switch tab textbox';
  const selector = 'button,input:not([type=hidden]),select,textarea,a[href],summary,[tabindex],[contenteditable=true],' +
    roles.split(' ').map(role => '[role="' + role + '"]').join(',');
  const parent = el => el.assignedSlot || el.parentElement || el.getRootNode().host;
  const closest = (el, match) => {
    for (; el; el = parent(el)) if (match(el)) return el;
  };
  const styles = new Map(), controls = new Map(), issues = [];
  function style(el) {
    if (!styles.has(el)) styles.set(el, rootWindow.getComputedStyle(el));
    return styles.get(el);
  }
  const id = el => (el.id || el.getAttribute('data-param') || el.getAttribute('data-wave-param') ||
    el.getAttribute('aria-label') || el.getAttribute('name') || controls.get(el)?.fallback ||
    el.localName).trim().slice(0, 48).replace(/[\x00-\x1f\x7f]/g," ");
  function hidden(el) {
    const s = style(el);
    return el.matches('[inert],[aria-hidden=true]') || Number(s.opacity) <= 0.01 ||
      s.contentVisibility === 'hidden' || s.clipPath === 'inset(50%)' ||
      /^rect\(0px,? 0px,? 0px,? 0px\)$/.test(s.clip);
  }
  function collect(root) {
    for (const el of root.querySelectorAll('*')) {
      if (el.shadowRoot) collect(el.shadowRoot);
      if (!el.matches(selector)) continue;
      const r = el.getBoundingClientRect();
      if (r.width < 2 || r.height < 2 || style(el).visibility !== 'visible' || closest(el, hidden)) continue;
      controls.set(el, {rect: r, fallback: el.localName + '[' + controls.size + ']'});
    }
  }
  collect(doc);

  // Allow subpixel rounding. Report the largest overrun once per control.
  function crossing(box, bounds, x, y) {
    let amount = 1.5, edge;
    for (const side of ['left','right','top','bottom']) {
      if (!(side === 'left' || side === 'right' ? x : y)) continue;
      const px = (box[side] - bounds[side]) * (side === 'left' || side === 'top' ? -1 : 1);
      if (px > amount) { amount = px; edge = side; }
    }
    if (edge) return {edge, px: Math.round(amount)};
  }
  function stack(el, x, y) {
    const root = el.getRootNode();
    return (root.elementsFromPoint ? root : doc).elementsFromPoint(x, y);
  }
  function clipBox(a) {
    // The padding edge clips children. Convert layout pixels (including
    // border insets) to viewport pixels under editor scaling.
    const b = a.getBoundingClientRect();
    if (!a.offsetWidth || !a.offsetHeight) return b;
    const sx = b.width / a.offsetWidth, sy = b.height / a.offsetHeight;
    const left = b.left + sx*a.clientLeft, top = b.top + sy*a.clientTop;
    return {left, top, right:left + sx*a.clientWidth, bottom:top + sy*a.clientHeight};
  }
  function bounds(el, r) {
    let x = true, y = true;
    for (let a = parent(el); a && a !== doc.body && a !== doc.documentElement; a = parent(a)) {
      const s = style(a);
      // Scrollable content can be reached by the user. Continue inspecting
      // the other axis, which may be clipped by a different ancestor.
      if (/auto|scroll/.test(s.overflowX) && a.scrollWidth > a.clientWidth) x = false;
      if (/auto|scroll/.test(s.overflowY) && a.scrollHeight > a.clientHeight) y = false;
      const cx = x && /hidden|clip/.test(s.overflowX), cy = y && /hidden|clip/.test(s.overflowY);
      if (!cx && !cy) continue;
      const over = crossing(r, clipBox(a), cx, cy);
      if (!over) continue;
      // Absolutely positioned controls sometimes escape an overflow box.
      // A real hit inside the apparently clipped strip disproves clipping.
      const p = dir => r[dir] + (dir === 'left' || dir === 'top' ? 1 : -1);
      const u = /left|right/.test(over.edge) ? p(over.edge) : (r.left + r.right) / 2;
      const v = /top|bottom/.test(over.edge) ? p(over.edge) : (r.top + r.bottom) / 2;
      if (!stack(el, u, v).includes(el)) return {kind:'clipped', by:id(a), ...over};
    }
    const over = crossing(r, viewport, x, y);
    if (over) return {kind:'viewport', ...over};
  }

  // Skip browser hit tests on separated controls, e.g. a large pad grid.
  const boxes = Array.from(controls.values(), c => c.rect);
  function overlap(el, r) {
    if (style(el).pointerEvents === 'none') return;
    if (!boxes.some(b => b !== r && b.left < r.right && b.right > r.left &&
        b.top < r.bottom && b.bottom > r.top)) return;
    const votes = new Map();
    // Require both hit regions in the actual painted stack. This handles
    // rotated sliders, rounded buttons and pointer-transparent overlays.
    for (const dx of [.16,.5,.84]) for (const dy of [.16,.5,.84]) {
      const hits = stack(el, r.left + dx*r.width, r.top + dy*r.height);
      if (!hits.includes(el)) continue;
      const other = closest(hits[0], node => controls.has(node));
      if (!other || closest(other, a => a === el) || closest(el, a => a === other)) continue;
      const popup = closest(other, a => a.matches('dialog,[popover],[aria-modal=true],[role=menu],[role=listbox]'));
      if (popup && !closest(el, a => a === popup)) continue;
      votes.set(other, (votes.get(other) || 0) + 1);
    }
    const [best] = [...votes].sort((a,b) => b[1]-a[1]);
    if (best && best[1] >= 3) return {kind:'overlap', by:id(best[0]), hits:best[1]};
  }
  function textOverflow(el, r) {
    // Editable text can scroll. Ellipses and custom slider labels can be
    // deliberate. Check only actual text runs in button-like controls.
    if (!el.matches('button,summary,[role=button],[role=tab],a[href]') ||
        style(el).textOverflow === 'ellipsis') return;
    const range = doc.createRange();
    for (const node of el.childNodes) {
      if (node.nodeType !== 3 || !node.data.trim()) continue;
      range.selectNodeContents(node);
      const b = range.getBoundingClientRect();
      if (!b.width || !b.height) continue;
      const over = crossing(b, r, true, true);
      if (over) return {kind:'text_overflow', ...over};
    }
  }

  let omitted = 0;
  for (const [el, {rect}] of controls) {
    const issue = bounds(el, rect) || overlap(el, rect) || textOverflow(el, rect);
    if (!issue) continue;
    if (issues.length < 8) issues.push({id:id(el), ...issue});
    else ++omitted;
  }
  return {checked:controls.size, issues, omitted};
};
