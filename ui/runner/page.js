// Injected before the editor bootstraps. Keep a record of failures even when a
// view or an event listener throws before the native navigation delegate fires.
(() => {
  const errors = [];
  function record(code, reason, details = {}) {
    if (errors.length === 20) return;
    const message = String(reason?.message || reason);
    const file = details.file || reason?.sourceURL;
    const line = details.line || reason?.line, column = details.column || reason?.column;
    if (file && file === window.__waveUITest?.scriptURL) {
      details = { inTest: true, line: line - 1, column };
    } else if (typeof file === "string" && !file.startsWith("user-script:")) {
      details = { file, line, column };
    }
    errors.push({ code, message, ...details, ...(reason?.stack && { stack: String(reason.stack) }) });
  }
  window.addEventListener("error", event => {
    if (event instanceof ErrorEvent) {
      record("UI_PAGE", event.error || event.message, {
        line: event.lineno, column: event.colno, file: event.filename
      });
    } else {
      record("UI_RESOURCE", "Could not load " + (event.target.currentSrc || event.target.src ||
        event.target.href || event.target.localName));
    }
  }, true);
  window.addEventListener("unhandledrejection", event => record("UI_PROMISE", event.reason));
  for (const method of ["error", "assert"]) {
    const original = console[method].bind(console);
    console[method] = (...args) => {
      if (method === "error" || !args[0]) {
        const parts = method === "error" ? args : args.slice(1);
        const reason = parts.length === 1 && parts[0] instanceof Error
          ? parts[0] : new Error(parts.map(String).join(" ") || "console." + method);
        record("UI_CONSOLE", reason, { caller: window.__waveUITest?.scriptURL });
      }
      original(...args);
    };
  }

  const rect = element => {
    const { x, y, width, height } = element.getBoundingClientRect();
    return { x, y, width, height };
  };
  const text = s => (s || "").replace(/\s+/g, " ").trim();

  function label(element, role) {
    const ids = text(element.getAttribute("aria-labelledby")).split(" ").filter(Boolean);
    const root = element.getRootNode();
    const referenced = ids.map(id => root.getElementById(id)?.textContent).join(" ");
    const labels = Array.from(element.labels || [], node => node.textContent).join(" ");
    const content = ["button", "link", "switch", "checkbox", "radio", "tab"].includes(role);
    const button = element.matches("input[type=button],input[type=submit],input[type=reset]");
    return text(referenced) || text(element.getAttribute("aria-label")) || text(labels) ||
      (button && text(element.value)) || (content && text(element.textContent)) ||
      text(element.getAttribute("alt")) || text(element.title);
  }

  function implicitRole(el) {
    if (el.matches("input")) {
      return ({ range: "slider", number: "spinbutton", checkbox: "checkbox", radio: "radio",
        button: "button", reset: "button", submit: "button", image: "button", search: "searchbox"
      })[el.type] || "textbox";
    }
    if (el.matches("select")) return el.multiple || el.size > 1 ? "listbox" : "combobox";
    if (el.isContentEditable || el.matches("textarea")) return "textbox";
    return ({ a: "link", summary: "button" })[el.localName] || el.localName;
  }

  // Custom views can put controls inside open shadow roots. closest() stops
  // at a shadow boundary, so include the host as well.
  function ancestor(el, selector) {
    while (el) {
      const match = el.closest(selector);
      if (match) return match;
      el = el.getRootNode().host;
    }
  }

  function describe(el) {
    const role = el.getAttribute("role") || implicitRole(el);
    const box = rect(el);
    const style = getComputedStyle(el);
    const hidden = !box.width || !box.height || style.visibility !== "visible";
    const disabled = el.matches(":disabled") || !!ancestor(el, '[inert],[aria-disabled="true"]');
    const owner = ancestor(el, "[data-param],[data-wave-param]")?.dataset;
    const byId = el.id && Object.hasOwn(window.Wave?.values || {}, el.id);
    return {
      tag: el.localName, id: el.id, role, label: label(el, role),
      param: owner?.param || owner?.waveParam || (byId && el.id) || el.getAttribute("name") || null,
      value: el.getAttribute("aria-valuenow") ?? el.value ?? null,
      valueText: el.getAttribute("aria-valuetext"),
      min: el.getAttribute("aria-valuemin") ?? el.getAttribute("min"),
      max: el.getAttribute("aria-valuemax") ?? el.getAttribute("max"),
      checked: el.getAttribute("aria-checked") ?? (el.matches('input[type=checkbox],input[type=radio]') ? el.checked : null),
      pressed: el.getAttribute("aria-pressed") ?? undefined,
      expanded: el.getAttribute("aria-expanded") ?? undefined,
      focused: el.getRootNode().activeElement === el,
      tabIndex: el.tabIndex, disabled, hidden, ariaHidden: !!ancestor(el, '[aria-hidden="true"]'),
      rect: box, inViewport: !hidden && box.x >= 0 && box.y >= 0 &&
        box.x + box.width <= innerWidth && box.y + box.height <= innerHeight
    };
  }

  function inspect() {
    const roles = ["button", "checkbox", "combobox", "link", "listbox", "menuitem", "radio",
      "searchbox", "slider", "spinbutton", "switch", "tab", "textbox"];
    const selector = ["button", "input:not([type=hidden])", "select", "textarea", "a[href]",
      "summary", "[tabindex]", '[contenteditable="true"]', ...roles.map(role => `[role="${role}"]`)].join(",");
    const controls = [], canvases = [];
    function walk(root) {
      for (const el of root.querySelectorAll("*")) {
        if (el.matches(selector)) controls.push(describe(el));
        if (el.matches("canvas")) canvases.push({
          id: el.id, label: label(el, "img"), rect: rect(el), pixelWidth: el.width, pixelHeight: el.height
        });
        if (el.shadowRoot) walk(el.shadowRoot);
      }
    }
    walk(document);
    const indexes = predicate => controls.flatMap((c, i) => predicate(c) ? [i] : []);
    const root = document.documentElement;
    const { scrollWidth, scrollHeight } = document.scrollingElement || root;
    return {
      name: window.Wave?.name, values: window.Wave?.values,
      geometry: {
        width: innerWidth, height: innerHeight, devicePixelRatio,
        scrollWidth, scrollHeight, overflowX: scrollWidth > innerWidth, overflowY: scrollHeight > innerHeight,
        body: document.body && rect(document.body), canvases
      },
      controls,
      accessibility: {
        title: document.title, lang: root.lang, controlCount: controls.length,
        visibleCount: controls.filter(c => !c.hidden).length,
        unlabeled: indexes(c => !c.hidden && !c.ariaHidden && !c.label),
        negativeTabIndex: indexes(c => !c.hidden && !c.disabled && !c.ariaHidden && c.tabIndex < 0),
        focusableAriaHidden: indexes(c => !c.hidden && !c.disabled && c.ariaHidden && c.tabIndex >= 0)
      }
    };
  }

  async function paint() {
    await document.fonts.ready;
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  }

  async function run(changes, test, replay) {
    const wave = window.Wave;
    let script;
    if (!Array.isArray(wave?.params) || !wave.values ||
        ["begin", "set", "end", "subscribe"].some(key => typeof wave[key] !== "function")) {
      record("UI_BRIDGE", "Expected window.Wave from ./wave ui");
    } else {
      for (const change of changes) {
        const { id, value } = change;
        const param = wave.params.find(p => p.id === id);
        if (!param) record("UI_SET", `Unknown parameter '${id}'`);
        else if (param.choices) {
          const option = param.choices.find(c => c.label === value ||
            (typeof value === 'number' && Math.fround(c.value) === Math.fround(value)));
          if (option) change.value = option.value;
          else record("UI_SET", "Unknown choice for " + id + ": " + value);
        } else if (!Number.isFinite(value)) record("UI_SET", "Expected a number for " + id);
        // Wave's CLI validates actual values against the declared f32 range.
        else if (Math.fround(value) < Math.fround(param.min) || Math.fround(value) > Math.fround(param.max))
          record("UI_SET", `${id}=${value} is outside [${param.min}, ${param.max}]`);
      }
    }
    if (!errors.length) {
      try {
        for (const { id, value } of changes) {
          wave.begin(id);
          try { wave.set(id, value); }
          finally { wave.end(id); }
        }
        await paint();
        const capture = document.getElementById("wave-snapshot-audio");
        if (capture?.type === "application/json") {
          // Older self-contained editors expose their host transport on Wave.
          const host = window[Symbol.for("wave.host")] ?? wave;
          if (typeof host.receive !== "function") throw new Error("This editor cannot replay host frames");
          for (const packet of JSON.parse(capture.textContent)) {
            host.receive(packet);
            await new Promise(resolve => requestAnimationFrame(resolve));
          }
          await paint();
        }
        if (typeof replay === 'function') {
          await replay();
          await paint();
        }
      } catch (error) { record("UI_BRIDGE", error); }
    }
    if (test && !errors.length) {
      try {
        const result = JSON.stringify(await test(), (_, value) => {
          if (typeof value === "number" && !Number.isFinite(value))
            throw new Error("The test returned a non-finite number");
          return value;
        });
        if (result === undefined) throw new Error("The test must return a JSON value");
        script = JSON.parse(result);
        await paint();
      } catch (error) { record("UI_SCRIPT", error); }
    }
    // A broken page can also leave its DOM or bridge state uninspectable.
    if (errors.length) return JSON.stringify({ errors });
    return JSON.stringify({ ...inspect(), script, errors });
  }
  async function player(changes, seconds, history) {
    const editor = document.getElementById("editor")?.contentWindow;
    const child = editor?.__waveUITest;
    if (!child || !window.Wave || window.Wave !== editor.Wave || document.getElementById("play")?.disabled) {
      record("UI_PLAYER", "Wave player did not initialize its embedded editor and loop");
      return JSON.stringify({ errors });
    }
    let checkpoint;
    const replay = history > 0 ? async () => {
      checkpoint = await window.__waveUITest.replay(seconds, history);
    } : null;
    const report = JSON.parse(await child.run(changes, child.script, replay));
    if (checkpoint) {
      report.audio_time_s = checkpoint.time;
      report.audio_updates = checkpoint.audio_updates;
    }
    report.errors.push(...errors);
    const transport = document.getElementById('transport')?.contentWindow?.__waveUITest;
    const {geometry, accessibility, controls} = inspect();
    report.player = {geometry, accessibility, controls};
    if (transport) {
      report.errors.push(...transport.errors);
      report.player.transport = transport.inspect();
    }
    return JSON.stringify(report);
  }

  async function layout(width, height, isPlayer, resized) {
    const end = performance.now() + 1800;
    while (innerWidth !== width || innerHeight !== height) {
      if (performance.now() > end) throw Error('WebKit did not resize to ' + width + '×' + height);
      await new Promise(requestAnimationFrame);
    }
    if (resized) await paint();
    const surfaces = isPlayer
      ? [['editor', document.getElementById('editor')?.contentWindow], ['player', window],
         ['transport', document.getElementById('transport')?.contentWindow]]
      : [['editor', window]];
    const row = {width, height, checked: 0, unlabeled: 0, issues: [], omitted: 0};
    for (const [surface, view] of surfaces) {
      if (!view) {
        if (surface === 'editor') throw Error('Missing player editor');
        continue;
      }
      if (resized && view !== window) {
        await view.document.fonts.ready;
        if (view.innerWidth && view.innerHeight && view.frameElement.getClientRects().length)
          await new Promise(resolve => view.requestAnimationFrame(resolve));
      }
      const report = view.__waveUITest.inspect();
      const found = window.__waveLayout(view);
      if (isPlayer && surface === 'editor') row.editor = {width: view.innerWidth, height: view.innerHeight};
      row.checked += found.checked;
      row.unlabeled += report.accessibility.unlabeled.length;
      function add(result) {
        row.omitted += result.omitted;
        for (const issue of result.issues) {
          if (row.issues.length < 8) row.issues.push({surface, ...issue});
          else row.omitted++;
        }
      }
      add(found);
      if (view.__waveUITest.canvas) {
        const labels = view.__waveUITest.canvas();
        row.canvas_labels = (row.canvas_labels || 0) + labels.checked;
        add(labels);
      }
      if (report.geometry.overflowX || report.geometry.overflowY) {
        (row.scroll ??= []).push({surface, width:report.geometry.scrollWidth, height:report.geometry.scrollHeight});
      }
    }
    const failures = surfaces.flatMap(([surface,view]) =>
      (view?.__waveUITest?.errors || []).map(error => ({ ...error, surface, width, height })));
    return failures.length ? {errors:failures} : row;
  }
  Object.defineProperty(window, "__waveUITest", { value: { run, player, errors, inspect, layout } });
})();
