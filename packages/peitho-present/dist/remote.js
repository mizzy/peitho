// src/interactiveTarget.ts
var TEXT_ENTRY_INPUT_TYPES = "text search email url tel password number date datetime-local month week time";
var SPACE_ACTIVATABLE_INPUT_TYPES = "checkbox radio button submit reset image color file";
var ENTER_ACTIVATABLE_INPUT_TYPES = "button submit reset image color file";
var ARROW_ACTIVATABLE_INPUT_TYPES = "radio range";
var ARROW_KEYS = "ArrowLeft ArrowRight ArrowUp ArrowDown";
var RANGE_KEYS = "Home End PageUp PageDown";
var textEntryInputTypes = new Set(TEXT_ENTRY_INPUT_TYPES.split(" "));
var spaceActivatableInputTypes = new Set(SPACE_ACTIVATABLE_INPUT_TYPES.split(" "));
var enterActivatableInputTypes = new Set(ENTER_ACTIVATABLE_INPUT_TYPES.split(" "));
var arrowActivatableInputTypes = new Set(ARROW_ACTIVATABLE_INPUT_TYPES.split(" "));
var arrowKeys = new Set(ARROW_KEYS.split(" "));
var rangeKeys = new Set(RANGE_KEYS.split(" "));

// src/keyboard.ts
var navigationKeyMap = /* @__PURE__ */ new Map([
  ["ArrowRight", "next"],
  ["PageDown", "next"],
  ["ArrowLeft", "prev"],
  ["PageUp", "prev"],
  ["Home", "first"],
  ["End", "last"]
]);
var keyMap = new Map([...navigationKeyMap, [" ", "next"]]);
function hasChordModifier(event) {
  return event.metaKey || event.ctrlKey || event.altKey;
}

// src/skipnav.ts
function nextNonSkippedIndex(slides, from, direction) {
  let index = from + direction;
  while (index >= 0 && index < slides.length) {
    if (slides[index].skip !== true) return index;
    index += direction;
  }
  return null;
}
function initialSlideIndex(slides) {
  if (slides.length === 0) return null;
  return nextNonSkippedIndex(slides, -1, 1) ?? 0;
}
function presentedBefore(slides, index) {
  let count = 0;
  for (let i = 0; i < slides.length && i < index; i += 1) {
    if (slides[i].skip !== true) count += 1;
  }
  return count;
}
function presentedCount(slides) {
  return slides.reduce((count, slide) => count + (slide.skip ? 0 : 1), 0);
}
function slideProgress(slides, index) {
  const count = presentedCount(slides);
  if (count === 0) return 0;
  if (count === 1) return 1;
  const position = presentedBefore(slides, index) - (slides[index]?.skip === true ? 1 : 0);
  return Math.min(1, Math.max(0, position / (count - 1)));
}
function indexAtProgress(slides, ratio) {
  const count = presentedCount(slides);
  if (count === 0) return null;
  const clamped = Number.isFinite(ratio) ? Math.min(1, Math.max(0, ratio)) : 0;
  let remaining = Math.round(clamped * (count - 1));
  for (let i = 0; i < slides.length; i += 1) {
    if (slides[i].skip) continue;
    if (remaining === 0) return i;
    remaining -= 1;
  }
  return null;
}

// src/timeTracker.ts
var clamp01 = (ratio) => Math.min(Math.max(ratio, 0), 1);
function isOverrun(elapsedMs, plannedDurationMs) {
  return elapsedMs > plannedDurationMs;
}
function isValidDurationMs(ms) {
  return Number.isSafeInteger(ms) && ms > 0;
}
function formatMinuteSeconds(ms) {
  const totalSeconds = Math.round(ms / 1e3);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = (totalSeconds % 60).toString().padStart(2, "0");
  return `${minutes}:${seconds}`;
}

// src/sections.ts
function sectionIndexForSlide(sections, slideIndex) {
  return sections.findIndex(
    (section) => slideIndex >= section.startIndex && slideIndex <= section.endIndex
  );
}

// src/canvas.ts
function attachSlideShadow(host, doc, css) {
  const shadow = host.attachShadow({ mode: "open" });
  const colorSchemeReset = doc.createElement("style");
  colorSchemeReset.textContent = ":host{color-scheme:light !important}";
  shadow.appendChild(colorSchemeReset);
  const deckStyle = doc.createElement("style");
  deckStyle.textContent = css;
  shadow.appendChild(deckStyle);
  return shadow;
}
function calculateCanvasFit(viewport, canvasWidth, canvasHeight) {
  const scale = Math.min(viewport.width / canvasWidth, viewport.height / canvasHeight);
  const width = canvasWidth * scale;
  const height = canvasHeight * scale;
  return {
    scale,
    width,
    height,
    left: (viewport.width - width) / 2,
    top: (viewport.height - height) / 2
  };
}
function installCanvasScaler(options) {
  const win = options.window ?? window;
  const canvasWidth = options.canvasWidth;
  const canvasHeight = options.canvasHeight;
  const viewport = options.viewport ?? (() => ({
    width: win.innerWidth,
    height: win.innerHeight
  }));
  function apply() {
    const fit = calculateCanvasFit(viewport(), canvasWidth, canvasHeight);
    options.target.style.width = `${canvasWidth}px`;
    options.target.style.height = `${canvasHeight}px`;
    options.target.style.transformOrigin = "top left";
    options.target.style.transform = `translate(${fit.left}px, ${fit.top}px) scale(${fit.scale})`;
  }
  apply();
  win.addEventListener("resize", apply);
  return () => win.removeEventListener("resize", apply);
}

// src/fontscope.ts
var FONT_SCOPE_ATTRIBUTE = "data-peitho-font-scope";
var FONT_SCOPE_SELECTOR = `style[${FONT_SCOPE_ATTRIBUTE}]`;
var fontScopeStates = /* @__PURE__ */ new WeakMap();
function installDocumentFontScope(doc, fontCss) {
  if (fontCss.trim() === "") return () => {
  };
  const tracked = fontScopeStates.get(doc);
  if (tracked) {
    tracked.references += 1;
    return cleanupDocumentFontScope(doc, tracked.style);
  }
  const existing = doc.head.querySelector(FONT_SCOPE_SELECTOR);
  if (existing) return () => {
  };
  const style = doc.createElement("style");
  style.setAttribute(FONT_SCOPE_ATTRIBUTE, "");
  style.textContent = fontCss;
  doc.head.appendChild(style);
  fontScopeStates.set(doc, { style, references: 1 });
  return cleanupDocumentFontScope(doc, style);
}
function cleanupDocumentFontScope(doc, style) {
  let active = true;
  return () => {
    if (!active) return;
    active = false;
    const state = fontScopeStates.get(doc);
    if (!state || state.style !== style) return;
    state.references -= 1;
    if (state.references > 0) return;
    state.style.remove();
    fontScopeStates.delete(doc);
  };
}

// src/fontsReady.ts
function deckText(htmlSources) {
  const characters = /* @__PURE__ */ new Set();
  for (const html of htmlSources) {
    for (const char of html.replace(/<[^>]*>/g, " ")) {
      if (char > " ") characters.add(char);
    }
  }
  return [...characters].join("");
}
var MAX_FONT_READY_PASSES = 5;
async function waitForFontsReady(doc, win, options) {
  const fonts = doc.fonts;
  if (fonts == null) return;
  const timeoutMs = options?.timeoutMs ?? 3e3;
  const deadline = Date.now() + timeoutMs;
  const kicked = /* @__PURE__ */ new Set();
  for (let pass = 0; pass < MAX_FONT_READY_PASSES; pass += 1) {
    const hasNewFace = kickVisibleFontFaces(fonts, kicked, options?.text);
    if (!hasNewFace && pass > 0) return;
    const remainingMs = deadline - Date.now();
    if (remainingMs <= 0 || await raceReadyWithTimeout(fonts, win, remainingMs)) {
      const log = options?.log ?? console;
      log.warn(`document.fonts.ready timed out after ${timeoutMs}ms`);
      return;
    }
  }
}
function kickVisibleFontFaces(fonts, kicked, text) {
  if (text === void 0 || text === "") return false;
  let hasNewFamily = false;
  fonts.forEach((face) => {
    const key = `${face.family}\0${face.weight}\0${face.style}`;
    if (kicked.has(key)) return;
    kicked.add(key);
    hasNewFamily = true;
    try {
      fonts.load(`${face.style} ${face.weight} 1em ${face.family}`, text).catch(() => void 0);
    } catch {
    }
  });
  return hasNewFamily;
}
async function raceReadyWithTimeout(fonts, win, ms) {
  let timeoutId;
  const timeout = new Promise((resolve) => {
    timeoutId = win.setTimeout(() => resolve("timeout"), ms);
  });
  const ready = fonts.ready.then(
    () => "ready",
    () => "ready"
  );
  const result = await Promise.race([ready, timeout]);
  if (timeoutId !== void 0) win.clearTimeout(timeoutId);
  return result === "timeout";
}

// src/scripts.ts
var CLASSIC_JAVASCRIPT_TYPES = /* @__PURE__ */ new Set(["text/javascript", "application/javascript"]);
var HTML_NAMESPACE = "http://www.w3.org/1999/xhtml";
var SHADOW_MOUNTED_EVENT = "peitho:shadow-mounted";
function shadowMountedBacklog(win) {
  const backlogWindow = win;
  if (!("__peithoShadowRoots" in backlogWindow)) {
    const backlog2 = [];
    backlogWindow.__peithoShadowRoots = backlog2;
    return backlog2;
  }
  const backlog = backlogWindow.__peithoShadowRoots;
  if (!Array.isArray(backlog)) {
    throw new TypeError("window.__peithoShadowRoots must be an array");
  }
  return backlog;
}
function announceShadowMounted(target, detail, win) {
  shadowMountedBacklog(win).push(detail);
  target.dispatchEvent(
    new CustomEvent(SHADOW_MOUNTED_EVENT, {
      detail,
      bubbles: true,
      composed: true
    })
  );
}
function isHtmlScriptElement(script) {
  return script.namespaceURI === HTML_NAMESPACE && script.localName === "script";
}
function isClassicType(script) {
  const type = script.getAttribute("type");
  if (type === null || type === "") return true;
  return CLASSIC_JAVASCRIPT_TYPES.has(type.trim().toLowerCase());
}
function needsScopeWrap(script) {
  if (script.hasAttribute("src") || script.hasAttribute("href") || script.hasAttribute("xlink:href")) {
    return false;
  }
  return isClassicType(script);
}
function isParserBlocking(script) {
  return isHtmlScriptElement(script) && script.hasAttribute("src") && isClassicType(script) && !script.hasAttribute("async") && !script.hasAttribute("defer");
}
function executeInlineScripts(root, doc) {
  const scripts = Array.from(
    root.querySelectorAll("script")
  );
  const replaceFrom = (startIndex) => {
    for (let index = startIndex; index < scripts.length; index += 1) {
      const oldScript = scripts[index];
      const newScript = doc.createElementNS(
        oldScript.namespaceURI,
        oldScript.localName
      );
      for (const attr of Array.from(oldScript.attributes)) {
        newScript.setAttributeNode(attr.cloneNode());
      }
      if (isHtmlScriptElement(newScript) && !oldScript.hasAttribute("async")) {
        newScript.async = false;
      }
      if (oldScript.nonce) {
        newScript.nonce = oldScript.nonce;
      }
      const text = oldScript.textContent ?? "";
      newScript.textContent = needsScopeWrap(oldScript) ? `(function () {
${text}
})();` : text;
      const parserBlocking = isParserBlocking(oldScript);
      if (parserBlocking) {
        let resumed = false;
        const resume = () => {
          if (resumed) return;
          resumed = true;
          newScript.removeEventListener("load", resume);
          newScript.removeEventListener("error", resume);
          replaceFrom(index + 1);
        };
        newScript.addEventListener("load", resume, { once: true });
        newScript.addEventListener("error", resume, { once: true });
      }
      oldScript.replaceWith(newScript);
      if (parserBlocking) return;
    }
  };
  replaceFrom(0);
}

// src/stepnav.ts
function revealStepCount(slide) {
  const value = slide?.revealSteps;
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) return 0;
  return Math.floor(value);
}
function clampStep(step, stepCount) {
  if (!Number.isFinite(step)) return 0;
  return Math.max(0, Math.min(Math.floor(step), stepCount));
}
function resolveStepTarget(slides, position, direction) {
  if (direction === 1) {
    const stepCount = revealStepCount(slides[position.index]);
    if (position.step < stepCount) {
      return { index: position.index, step: position.step + 1 };
    }
    const index2 = nextNonSkippedIndex(slides, position.index, 1);
    return index2 === null ? null : { index: index2, step: 0 };
  }
  if (position.step > 0) {
    return { index: position.index, step: position.step - 1 };
  }
  const index = nextNonSkippedIndex(slides, position.index, -1);
  return index === null ? null : { index, step: revealStepCount(slides[index]) };
}

// src/stepState.ts
var REVEAL_HIDDEN_CSS = "[data-reveal-hidden]{visibility:hidden}";
var EMPHASIS_ACTIVE_CSS = [
  ".code-line{display:inline-block;width:100%}",
  ".code-line[data-emphasis-active],.code-range[data-emphasis-active]{",
  "background:var(--peitho-emphasis-background,rgba(217,163,0,0.18));",
  "}",
  ".code-line[data-emphasis-active]{",
  "box-shadow:inset 3px 0 0 var(--peitho-emphasis-marker,#d9a300)",
  "}",
  ".code-range[data-emphasis-active]{border-radius:.15em}",
  "pre:has([data-emphasis-active]) .code-line:not([data-emphasis-active]):not(:has([data-emphasis-active])){",
  "opacity:var(--peitho-emphasis-dim,0.45)",
  "}"
].join("");
function createStepStateStyle(doc) {
  const style = doc.createElement("style");
  style.textContent = REVEAL_HIDDEN_CSS + EMPHASIS_ACTIVE_CSS;
  return style;
}
function applyEmphasisState(root, step) {
  for (const marker of root.querySelectorAll("[data-emphasis-step]")) {
    const steps = (marker.dataset.emphasisStep ?? "").trim().split(/\s+/).filter(Boolean).map(Number);
    marker.toggleAttribute("data-emphasis-active", steps.includes(step));
  }
}
function applyStepState(root, step) {
  for (const marker of root.querySelectorAll("[data-reveal-step]")) {
    const revealStep = Number(marker.dataset.revealStep);
    marker.toggleAttribute(
      "data-reveal-hidden",
      Number.isFinite(revealStep) && revealStep > step
    );
  }
  applyEmphasisState(root, step);
}

// src/shell.ts
var DEFAULT_POINTER_BASE_COLOR = "#38bdf8";
var DEFAULT_POINTER_CORE_COLOR = "#e0f2fe";
var POINTER_TRAIL_DURATION_MS = 500;
var POINTER_TRAIL_CAP = 64;
var POINTER_CORE_MIX_TO_WHITE = 0.65;
var CSS_NAMED_COLORS = {
  aliceblue: "#f0f8ff",
  antiquewhite: "#faebd7",
  aqua: "#00ffff",
  aquamarine: "#7fffd4",
  azure: "#f0ffff",
  beige: "#f5f5dc",
  bisque: "#ffe4c4",
  black: "#000000",
  blanchedalmond: "#ffebcd",
  blue: "#0000ff",
  blueviolet: "#8a2be2",
  brown: "#a52a2a",
  burlywood: "#deb887",
  cadetblue: "#5f9ea0",
  chartreuse: "#7fff00",
  chocolate: "#d2691e",
  coral: "#ff7f50",
  cornflowerblue: "#6495ed",
  cornsilk: "#fff8dc",
  crimson: "#dc143c",
  cyan: "#00ffff",
  darkblue: "#00008b",
  darkcyan: "#008b8b",
  darkgoldenrod: "#b8860b",
  darkgray: "#a9a9a9",
  darkgreen: "#006400",
  darkgrey: "#a9a9a9",
  darkkhaki: "#bdb76b",
  darkmagenta: "#8b008b",
  darkolivegreen: "#556b2f",
  darkorange: "#ff8c00",
  darkorchid: "#9932cc",
  darkred: "#8b0000",
  darksalmon: "#e9967a",
  darkseagreen: "#8fbc8f",
  darkslateblue: "#483d8b",
  darkslategray: "#2f4f4f",
  darkslategrey: "#2f4f4f",
  darkturquoise: "#00ced1",
  darkviolet: "#9400d3",
  deeppink: "#ff1493",
  deepskyblue: "#00bfff",
  dimgray: "#696969",
  dimgrey: "#696969",
  dodgerblue: "#1e90ff",
  firebrick: "#b22222",
  floralwhite: "#fffaf0",
  forestgreen: "#228b22",
  fuchsia: "#ff00ff",
  gainsboro: "#dcdcdc",
  ghostwhite: "#f8f8ff",
  gold: "#ffd700",
  goldenrod: "#daa520",
  gray: "#808080",
  green: "#008000",
  greenyellow: "#adff2f",
  grey: "#808080",
  honeydew: "#f0fff0",
  hotpink: "#ff69b4",
  indianred: "#cd5c5c",
  indigo: "#4b0082",
  ivory: "#fffff0",
  khaki: "#f0e68c",
  lavender: "#e6e6fa",
  lavenderblush: "#fff0f5",
  lawngreen: "#7cfc00",
  lemonchiffon: "#fffacd",
  lightblue: "#add8e6",
  lightcoral: "#f08080",
  lightcyan: "#e0ffff",
  lightgoldenrodyellow: "#fafad2",
  lightgray: "#d3d3d3",
  lightgreen: "#90ee90",
  lightgrey: "#d3d3d3",
  lightpink: "#ffb6c1",
  lightsalmon: "#ffa07a",
  lightseagreen: "#20b2aa",
  lightskyblue: "#87cefa",
  lightslategray: "#778899",
  lightslategrey: "#778899",
  lightsteelblue: "#b0c4de",
  lightyellow: "#ffffe0",
  lime: "#00ff00",
  limegreen: "#32cd32",
  linen: "#faf0e6",
  magenta: "#ff00ff",
  maroon: "#800000",
  mediumaquamarine: "#66cdaa",
  mediumblue: "#0000cd",
  mediumorchid: "#ba55d3",
  mediumpurple: "#9370db",
  mediumseagreen: "#3cb371",
  mediumslateblue: "#7b68ee",
  mediumspringgreen: "#00fa9a",
  mediumturquoise: "#48d1cc",
  mediumvioletred: "#c71585",
  midnightblue: "#191970",
  mintcream: "#f5fffa",
  mistyrose: "#ffe4e1",
  moccasin: "#ffe4b5",
  navajowhite: "#ffdead",
  navy: "#000080",
  oldlace: "#fdf5e6",
  olive: "#808000",
  olivedrab: "#6b8e23",
  orange: "#ffa500",
  orangered: "#ff4500",
  orchid: "#da70d6",
  palegoldenrod: "#eee8aa",
  palegreen: "#98fb98",
  paleturquoise: "#afeeee",
  palevioletred: "#db7093",
  papayawhip: "#ffefd5",
  peachpuff: "#ffdab9",
  peru: "#cd853f",
  pink: "#ffc0cb",
  plum: "#dda0dd",
  powderblue: "#b0e0e6",
  purple: "#800080",
  rebeccapurple: "#663399",
  red: "#ff0000",
  rosybrown: "#bc8f8f",
  royalblue: "#4169e1",
  saddlebrown: "#8b4513",
  salmon: "#fa8072",
  sandybrown: "#f4a460",
  seagreen: "#2e8b57",
  seashell: "#fff5ee",
  sienna: "#a0522d",
  silver: "#c0c0c0",
  skyblue: "#87ceeb",
  slateblue: "#6a5acd",
  slategray: "#708090",
  slategrey: "#708090",
  snow: "#fffafa",
  springgreen: "#00ff7f",
  steelblue: "#4682b4",
  tan: "#d2b48c",
  teal: "#008080",
  thistle: "#d8bfd8",
  tomato: "#ff6347",
  turquoise: "#40e0d0",
  violet: "#ee82ee",
  wheat: "#f5deb3",
  white: "#ffffff",
  whitesmoke: "#f5f5f5",
  yellow: "#ffff00",
  yellowgreen: "#9acd32"
};
async function mountPresentShell(options) {
  const shell = new PresentShellController(options);
  await shell.load();
  return shell;
}
function installPointerOverlay(options) {
  const win = options.window ?? window;
  const bus = options.bus ?? win;
  const fetcher = options.fetcher ?? fetch.bind(globalThis);
  const now = options.now ?? Date.now;
  const log = options.console ?? console;
  const canvas = options.canvas;
  const ctx = canvas2dContext(canvas);
  const palette = pointerPalette(options.pointerColor);
  const state = { x: 0, y: 0, visible: false };
  const trail = [];
  let closed = false;
  let seq = 0;
  let session = null;
  let frame = null;
  let retryTimer = null;
  const requestFrame = (callback) => {
    if (typeof win.requestAnimationFrame === "function") {
      return win.requestAnimationFrame(callback);
    }
    return win.setTimeout(() => callback(now()), 16);
  };
  const cancelFrame = (handle) => {
    if (typeof win.cancelAnimationFrame === "function") {
      win.cancelAnimationFrame(handle);
      return;
    }
    win.clearTimeout(handle);
  };
  const resizeCanvas = () => {
    const rect = canvas.getBoundingClientRect();
    const fallbackWidth = win.innerWidth || 1;
    const fallbackHeight = win.innerHeight || 1;
    const cssWidth = rect.width > 0 ? rect.width : fallbackWidth;
    const cssHeight = rect.height > 0 ? rect.height : fallbackHeight;
    const scale = win.devicePixelRatio || 1;
    canvas.width = Math.max(1, Math.round(cssWidth * scale));
    canvas.height = Math.max(1, Math.round(cssHeight * scale));
    draw();
  };
  const clearCanvas = () => {
    if (ctx == null) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
  };
  const requestDraw = () => {
    if (frame !== null) return;
    frame = requestFrame(() => {
      frame = null;
      draw();
      if (!closed && (state.visible || trail.length > 0)) {
        requestDraw();
      }
    });
  };
  const resetState = () => {
    state.visible = false;
    trail.length = 0;
    clearCanvas();
  };
  const setSession = (nextSession) => {
    if (session !== null && session !== nextSession) {
      resetState();
      session = nextSession;
      return true;
    }
    session = nextSession;
    return false;
  };
  const applyEvent = (event, options2 = {}) => {
    if (event.kind === "move") {
      state.x = event.x;
      state.y = event.y;
      state.visible = true;
      pushTrailPoint({ x: event.x, y: event.y, timestamp: now() });
      requestDraw();
      return;
    }
    if (options2.fadeUp === false) {
      resetState();
      return;
    }
    state.visible = false;
    requestDraw();
  };
  const delay = () => new Promise((resolve) => {
    retryTimer = win.setTimeout(() => {
      retryTimer = null;
      resolve();
    }, 1e3);
  });
  const handshake = async () => {
    try {
      const response = await fetcher("/pointer");
      if (closed) return false;
      if (!response.ok) {
        log.error(`Failed to start pointer polling: ${response.status}`);
        await delay();
        return false;
      }
      const body = await response.json();
      if (!isPointerHandshakeResponse(body)) {
        log.error("Invalid peitho pointer handshake");
        await delay();
        return false;
      }
      seq = body.seq;
      setSession(body.session);
      return true;
    } catch (error) {
      if (!closed) {
        log.error(`Failed to start pointer polling: ${String(error)}`);
        await delay();
      }
      return false;
    }
  };
  const poll = async () => {
    let needsHandshake = true;
    while (!closed) {
      while (!closed && needsHandshake && !await handshake()) {
        continue;
      }
      if (closed) return;
      needsHandshake = false;
      try {
        const response = await fetcher(`/pointer?seq=${seq}`);
        if (closed) return;
        if (response.status === 204) continue;
        if (!response.ok) {
          log.error(`Failed to poll pointer message: ${response.status}`);
          await delay();
          continue;
        }
        const body = pointerPollResponse(await response.json());
        if (body == null) {
          log.error("Invalid peitho pointer message");
          await delay();
          continue;
        }
        seq = body.seq;
        const sessionChanged = setSession(body.session);
        applyEvent(body.event, { fadeUp: !(sessionChanged && body.event.kind === "up") });
      } catch (error) {
        if (!closed) {
          log.error(`Failed to poll pointer message: ${String(error)}`);
          needsHandshake = true;
          await delay();
        }
      }
    }
  };
  const onNavigate = () => resetState();
  if (ctx != null) {
    resizeCanvas();
    win.addEventListener("resize", resizeCanvas);
    bus.addEventListener("peitho:navigate", onNavigate);
    void poll();
  }
  return () => {
    closed = true;
    bus.removeEventListener("peitho:navigate", onNavigate);
    win.removeEventListener("resize", resizeCanvas);
    if (frame !== null) {
      cancelFrame(frame);
      frame = null;
    }
    if (retryTimer !== null) {
      win.clearTimeout(retryTimer);
      retryTimer = null;
    }
    clearCanvas();
  };
  function draw() {
    if (ctx == null) return;
    const context = ctx;
    clearCanvas();
    const nowMs = now();
    const radius = 0.012 * Math.min(canvas.width, canvas.height);
    pruneTrail(nowMs);
    const headIndex = state.visible ? trail.length - 1 : -1;
    for (let index = trail.length - 1; index >= 0; index -= 1) {
      if (index === headIndex) continue;
      const point = trail[index];
      const alpha = trailOpacity(point, nowMs);
      if (alpha <= 0) continue;
      drawPointerPoint(context, point, alpha, radius * (0.6 + 0.4 * alpha));
    }
    if (state.visible) {
      drawPointerPoint(context, { x: state.x, y: state.y, timestamp: nowMs }, 1, radius);
    }
  }
  function pushTrailPoint(point) {
    trail.push(point);
    if (trail.length > POINTER_TRAIL_CAP) {
      trail.splice(0, trail.length - POINTER_TRAIL_CAP);
    }
  }
  function pruneTrail(nowMs) {
    while (trail.length > 0 && trailOpacity(trail[0], nowMs) <= 0) {
      trail.shift();
    }
  }
  function drawPointerPoint(context, point, alpha, radius) {
    const x = point.x * canvas.width;
    const y = point.y * canvas.height;
    const gradient = context.createRadialGradient(x, y, 0, x, y, radius);
    gradient.addColorStop(0, palette.coreColor);
    gradient.addColorStop(0.25, palette.baseColor);
    gradient.addColorStop(1, palette.transparentBase);
    context.save();
    context.globalAlpha = alpha;
    context.fillStyle = gradient;
    context.beginPath();
    context.arc(x, y, radius, 0, Math.PI * 2);
    context.fill();
    context.restore();
  }
}
var PresentShellController = class {
  manifest = null;
  currentIndex = -1;
  currentStep = 0;
  slides = [];
  root;
  fetcher;
  injectedManifest;
  win;
  doc;
  log;
  bus;
  now;
  viewport;
  inertSlides;
  canvasCleanups = [];
  fontScopeCleanup = null;
  pointerCleanup = null;
  startedAtValue = null;
  pausedAtValue = null;
  pausedTotalMs = 0;
  ended = false;
  onNavigate = (event) => {
    const detail = event.detail;
    if (!detail || !("to" in detail)) {
      this.log.error("Invalid peitho:navigate event");
      return;
    }
    this.navigate(detail.to);
  };
  onTimerControl = (event) => {
    const action = event.detail?.action;
    if (action === "start") this.startPresentation();
    else if (action === "pause") this.pauseTimer();
    else if (action === "resume") this.resumeTimer();
    else if (action === "reset") this.resetTimer();
    else this.log.error("Invalid peitho:timercontrol event");
  };
  onPageHide = () => this.endPresentation();
  constructor(options) {
    this.root = options.root;
    this.injectedManifest = options.manifest;
    this.fetcher = options.fetcher ?? fetch.bind(globalThis);
    this.win = options.window ?? window;
    this.doc = options.document ?? document;
    const log = options.console ?? console;
    this.log = { error: log.error, warn: log.warn ?? console.warn.bind(console) };
    this.bus = options.bus ?? this.win;
    this.now = options.now ?? Date.now;
    this.viewport = options.viewport;
    this.inertSlides = options.inertSlides ?? false;
    this.root.classList.add("peitho-shell-viewport");
    const rootPosition = this.win.getComputedStyle(this.root).position;
    if (rootPosition === "static" || rootPosition === "") {
      this.root.style.position = "relative";
    }
    this.root.style.overflow = "hidden";
    this.root.style.background = "#000";
    this.bus.addEventListener("peitho:navigate", this.onNavigate);
    this.bus.addEventListener("peitho:timercontrol", this.onTimerControl);
    this.win.addEventListener("pagehide", this.onPageHide);
  }
  async load() {
    try {
      const manifest = this.injectedManifest ?? await this.fetchJson("manifest.json");
      const dimensions = {
        width: manifest.canvasWidth,
        height: manifest.canvasHeight
      };
      const cssAspect = manifest.aspectRatio.replace(":", " / ");
      this.setCanvasRootProperties(dimensions, cssAspect);
      const [css, fontCss] = await Promise.all([
        this.fetchText("peitho.css"),
        this.fetchText("fontscope.css")
      ]);
      this.fontScopeCleanup = installDocumentFontScope(this.doc, fontCss);
      const sources = await Promise.all(
        manifest.slides.map(async (slide) => ({ slide, html: await this.fetchText(slide.src) }))
      );
      await waitForFontsReady(this.doc, this.win, {
        log: this.log,
        text: deckText(sources.map((source) => source.html))
      });
      shadowMountedBacklog(this.win);
      const pending = sources.map(({ slide, html }) => {
        const { host, shadow } = this.createSlideHost(slide, html, css, dimensions);
        return { meta: slide, host, shadow };
      });
      this.manifest = manifest;
      for (const view of pending) {
        this.root.appendChild(view.host);
        this.slides.push(view);
      }
      this.show(initialSlideIndex(pending.map((view) => view.meta)) ?? 0, 0);
      this.mountPointerOverlay();
      for (const view of pending) {
        announceShadowMounted(
          view.host,
          {
            root: view.shadow,
            key: view.meta.key,
            index: view.meta.index
          },
          this.win
        );
      }
    } catch (error) {
      this.clearCanvasRootProperties();
      this.root.replaceChildren();
      this.root.textContent = error instanceof Error ? error.message : String(error);
    }
  }
  navigate(to) {
    const target = this.resolveTarget(to);
    if (target === null) return;
    this.show(target.index, target.step);
  }
  elapsedMs() {
    if (this.startedAtValue === null) return 0;
    const current = this.now();
    const pausedNow = this.pausedAtValue === null ? 0 : current - this.pausedAtValue;
    return Math.max(0, current - this.startedAtValue - this.pausedTotalMs - pausedNow);
  }
  isPaused() {
    return this.pausedAtValue !== null;
  }
  startedAt() {
    return this.startedAtValue;
  }
  adoptTimerState(state) {
    const elapsedMs = Math.max(0, state.elapsedMs);
    const previousElapsedMs = this.elapsedMs();
    if (!state.running && elapsedMs === 0) {
      this.startedAtValue = null;
      this.pausedAtValue = null;
      this.pausedTotalMs = 0;
      this.ended = false;
      this.dispatchTimerAdopt(elapsedMs, state.running, previousElapsedMs);
      return;
    }
    const now = this.now();
    this.startedAtValue = now - elapsedMs;
    this.pausedAtValue = state.running ? null : now;
    this.pausedTotalMs = 0;
    this.ended = false;
    this.dispatchTimerAdopt(elapsedMs, state.running, previousElapsedMs);
  }
  destroy() {
    this.endPresentation();
    this.pointerCleanup?.();
    this.pointerCleanup = null;
    this.fontScopeCleanup?.();
    this.fontScopeCleanup = null;
    while (this.canvasCleanups.length > 0) this.canvasCleanups.pop()?.();
    this.clearCanvasRootProperties();
    this.bus.removeEventListener("peitho:navigate", this.onNavigate);
    this.bus.removeEventListener("peitho:timercontrol", this.onTimerControl);
    this.win.removeEventListener("pagehide", this.onPageHide);
  }
  async fetchJson(url) {
    const response = await this.fetchOk(url);
    return response.json();
  }
  async fetchText(url) {
    const response = await this.fetchOk(url);
    return response.text();
  }
  async fetchOk(url) {
    const response = await this.fetcher(url);
    if (!response.ok) throw new Error(`Failed to load ${url}: ${response.status}`);
    return response;
  }
  setCanvasRootProperties(dimensions, cssAspect) {
    this.root.style.setProperty("--peitho-canvas-width", `${dimensions.width}px`);
    this.root.style.setProperty("--peitho-canvas-height", `${dimensions.height}px`);
    this.root.style.setProperty("--peitho-canvas-aspect", cssAspect);
  }
  clearCanvasRootProperties() {
    this.root.style.removeProperty("--peitho-canvas-width");
    this.root.style.removeProperty("--peitho-canvas-height");
    this.root.style.removeProperty("--peitho-canvas-aspect");
  }
  createSlideHost(slide, html, css, dimensions) {
    const host = this.doc.createElement("section");
    host.classList.add("peitho-slide");
    host.dataset.slideKey = slide.key;
    host.dataset.slideIndex = String(slide.index);
    host.dataset.peithoCanvas = "slide";
    if (this.inertSlides) {
      host.setAttribute("inert", "");
    }
    host.style.position = "absolute";
    host.style.left = "0";
    host.style.top = "0";
    this.canvasCleanups.push(
      installCanvasScaler({
        window: this.win,
        target: host,
        viewport: this.viewport,
        canvasWidth: dimensions.width,
        canvasHeight: dimensions.height
      })
    );
    const shadow = attachSlideShadow(host, this.doc, css);
    shadow.appendChild(createStepStateStyle(this.doc));
    const template = this.doc.createElement("template");
    template.innerHTML = html;
    const fragment = template.content.cloneNode(true);
    executeInlineScripts(fragment, this.doc);
    shadow.appendChild(fragment);
    return { host, shadow };
  }
  mountPointerOverlay() {
    if (this.viewport != null) return;
    const canvas = this.doc.createElement("canvas");
    canvas.dataset.peithoPointerOverlay = "true";
    canvas.style.position = "absolute";
    canvas.style.inset = "0";
    canvas.style.zIndex = "4";
    canvas.style.pointerEvents = "none";
    canvas.style.width = "100%";
    canvas.style.height = "100%";
    this.root.appendChild(canvas);
    this.pointerCleanup = installPointerOverlay({
      canvas,
      fetcher: this.fetcher,
      bus: this.bus,
      window: this.win,
      now: this.now,
      console: this.log,
      pointerColor: this.manifest?.pointerColor ?? null
    });
  }
  resolveTarget(to) {
    if (to === "first") return this.resolveDirectIndex(0);
    if (to === "last") return this.resolveDirectIndex(this.slides.length - 1);
    if (to === "next") return this.resolveSequentialTarget(1);
    if (to === "prev") return this.resolveSequentialTarget(-1);
    if ("index" in to) {
      if (to.index < 0 || to.index >= this.slides.length) {
        this.log.error(`Unknown slide index: ${to.index}`);
        return null;
      }
      return this.resolveDirectIndex(to.index, to.step);
    }
    const index = this.slides.findIndex((slide) => slide.meta.key === to.key);
    if (index < 0) {
      this.log.error(`Unknown slide key: ${to.key}`);
      return null;
    }
    return this.resolveDirectIndex(index);
  }
  resolveDirectIndex(index, step) {
    if (index < 0 || index >= this.slides.length) return null;
    const stepCount = this.stepCountFor(index);
    return {
      index,
      step: step === void 0 ? stepCount : clampStep(step, stepCount)
    };
  }
  resolveSequentialTarget(direction) {
    return resolveStepTarget(
      this.slides.map((slide) => slide.meta),
      { index: this.currentIndex, step: this.currentStep },
      direction
    );
  }
  stepCountFor(index) {
    return revealStepCount(this.slides[index]?.meta);
  }
  show(index, step) {
    if (index < 0 || index >= this.slides.length) {
      this.log.error(`Unknown slide target: ${index}`);
      return;
    }
    const stepCount = this.stepCountFor(index);
    const nextStep = clampStep(step, stepCount);
    const indexChanged = index !== this.currentIndex;
    const stepChanged = nextStep !== this.currentStep;
    if (!indexChanged && !stepChanged) return;
    this.slides.forEach((slide2, slideIndex) => {
      slide2.host.hidden = slideIndex !== index;
    });
    const previousIndex = this.currentIndex < 0 ? null : this.currentIndex;
    this.currentIndex = index;
    this.currentStep = nextStep;
    const slide = this.slides[index];
    applyStepState(slide.shadow, nextStep);
    if (indexChanged) {
      this.bus.dispatchEvent(
        new CustomEvent("peitho:slidechange", {
          detail: {
            key: slide.meta.key,
            index: slide.meta.index,
            total: this.slides.length,
            previousIndex,
            step: nextStep,
            stepCount
          }
        })
      );
      return;
    }
    this.bus.dispatchEvent(
      new CustomEvent("peitho:stepchange", {
        detail: {
          index: slide.meta.index,
          step: nextStep,
          stepCount
        }
      })
    );
  }
  startPresentation() {
    if (this.startedAtValue !== null) return;
    this.startedAtValue = this.now();
    this.pausedAtValue = null;
    this.pausedTotalMs = 0;
    this.ended = false;
    this.bus.dispatchEvent(
      new CustomEvent("peitho:presentationstart", {
        detail: { total: this.slides.length, startedAt: this.startedAtValue }
      })
    );
    this.dispatchTimerChange();
  }
  endPresentation() {
    if (this.ended || this.startedAtValue === null) return;
    const endedAt = this.now();
    const elapsedMs = this.elapsedMs();
    this.ended = true;
    this.bus.dispatchEvent(
      new CustomEvent("peitho:presentationend", {
        detail: { endedAt, elapsedMs }
      })
    );
  }
  pauseTimer() {
    if (this.startedAtValue === null || this.pausedAtValue !== null) return;
    this.pausedAtValue = this.now();
    this.dispatchTimerChange();
  }
  resumeTimer() {
    if (this.pausedAtValue === null) return;
    this.pausedTotalMs += this.now() - this.pausedAtValue;
    this.pausedAtValue = null;
    this.dispatchTimerChange();
  }
  resetTimer() {
    this.startedAtValue = null;
    this.pausedAtValue = null;
    this.pausedTotalMs = 0;
    this.ended = false;
    this.dispatchTimerChange();
  }
  dispatchTimerChange() {
    this.bus.dispatchEvent(
      new CustomEvent("peitho:timerchange", {
        detail: {
          running: this.startedAtValue !== null && this.pausedAtValue === null,
          elapsedMs: this.elapsedMs()
        }
      })
    );
  }
  dispatchTimerAdopt(elapsedMs, running, previousElapsedMs) {
    this.bus.dispatchEvent(
      new CustomEvent("peitho:timeradopt", {
        detail: { running, elapsedMs, previousElapsedMs }
      })
    );
  }
};
function trailOpacity(point, nowMs) {
  return Math.max(0, Math.min(1, 1 - (nowMs - point.timestamp) / POINTER_TRAIL_DURATION_MS));
}
function pointerPalette(pointerColor) {
  const requestedColor = pointerColor?.trim() || DEFAULT_POINTER_BASE_COLOR;
  const parsed = parsePointerColor(requestedColor);
  const baseColor = parsed == null ? DEFAULT_POINTER_BASE_COLOR : requestedColor;
  const rgb = parsed ?? parsePointerColor(DEFAULT_POINTER_BASE_COLOR);
  const coreColor = baseColor.toLowerCase() === DEFAULT_POINTER_BASE_COLOR ? DEFAULT_POINTER_CORE_COLOR : mixToWhite(baseColor, POINTER_CORE_MIX_TO_WHITE);
  return {
    baseColor,
    coreColor,
    transparentBase: transparentRgb(rgb)
  };
}
function mixToWhite(color, amount) {
  const rgb = parsePointerColor(color);
  if (rgb == null) {
    throw new Error(`Unsupported pointer color: ${color}`);
  }
  const mix = Math.max(0, Math.min(1, amount));
  return rgbToHex({
    r: Math.round(rgb.r * (1 - mix) + 255 * mix),
    g: Math.round(rgb.g * (1 - mix) + 255 * mix),
    b: Math.round(rgb.b * (1 - mix) + 255 * mix)
  });
}
function transparentRgb(color) {
  return `rgba(${color.r}, ${color.g}, ${color.b}, 0)`;
}
function rgbToHex(color) {
  const channel = (value) => value.toString(16).padStart(2, "0");
  return `#${channel(color.r)}${channel(color.g)}${channel(color.b)}`;
}
function parsePointerColor(color) {
  const value = color.trim().toLowerCase();
  const hex = value.startsWith("#") ? value : CSS_NAMED_COLORS[value];
  if (hex == null) return null;
  return parseHexPointerColor(hex);
}
function parseHexPointerColor(color) {
  const hex = color.slice(1);
  if (![3, 4, 6, 8].includes(hex.length) || !/^[0-9a-f]+$/i.test(hex)) return null;
  if (hex.length === 3 || hex.length === 4) {
    return {
      r: Number.parseInt(`${hex[0]}${hex[0]}`, 16),
      g: Number.parseInt(`${hex[1]}${hex[1]}`, 16),
      b: Number.parseInt(`${hex[2]}${hex[2]}`, 16)
    };
  }
  return {
    r: Number.parseInt(hex.slice(0, 2), 16),
    g: Number.parseInt(hex.slice(2, 4), 16),
    b: Number.parseInt(hex.slice(4, 6), 16)
  };
}
function canvas2dContext(canvas) {
  try {
    return canvas.getContext("2d");
  } catch (_error) {
    return null;
  }
}
function isPointerHandshakeResponse(value) {
  return hasExactKeys(value, ["seq", "session"]) && typeof value.seq === "number" && Number.isFinite(value.seq) && typeof value.session === "string";
}
function pointerPollResponse(value) {
  if (!hasExactKeys(value, ["seq", "event", "session"]) || typeof value.seq !== "number" || !Number.isFinite(value.seq) || typeof value.session !== "string") {
    return null;
  }
  const event = pointerOverlayEvent(value.event);
  if (event == null) return null;
  return { seq: value.seq, event, session: value.session };
}
function pointerOverlayEvent(value) {
  if (!isRecord(value)) return null;
  if (hasExactKeys(value, ["up"])) {
    return value.up === true ? { kind: "up" } : null;
  }
  const keys = Object.keys(value);
  if (keys.length !== 1 || !Object.hasOwn(value, "move")) {
    return null;
  }
  const move = value.move;
  if (!hasExactKeys(move, ["x", "y"])) {
    return null;
  }
  if (!isUnitCoordinate(move.x) || !isUnitCoordinate(move.y)) {
    return null;
  }
  return { kind: "move", x: move.x, y: move.y };
}
function hasExactKeys(value, keys) {
  if (!isRecord(value)) return false;
  const actual = Object.keys(value);
  return actual.length === keys.length && keys.every((key) => Object.hasOwn(value, key));
}
function isRecord(value) {
  return typeof value === "object" && value !== null;
}
function isUnitCoordinate(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0 && value <= 1;
}

// src/swap.ts
var SWAP_ROUTES = Object.freeze({
  "/present.html": Object.freeze({ swapped: false, counterpart: "presenter-swapped" }),
  "/": Object.freeze({ swapped: false, counterpart: "presenter-swapped" }),
  "/presenter": Object.freeze({ swapped: false, counterpart: "present-swapped" }),
  "/presenter.html": Object.freeze({ swapped: false, counterpart: "present-swapped" }),
  "/present-swapped": Object.freeze({ swapped: true, counterpart: "presenter" }),
  "/presenter-swapped": Object.freeze({ swapped: true, counterpart: "present.html" })
});

// src/diagnostics.ts
function reportDiagnostic(event, fields = {}) {
  try {
    window.__peithoDiagnostic?.(event, fields);
  } catch (_) {
  }
}

// src/sync.ts
function syncError(message) {
  console.error(message);
  reportDiagnostic("sync-error", { message });
}
function isRecord2(value) {
  return typeof value === "object" && value !== null;
}
function isCloseSyncMessage(value) {
  return isRecord2(value) && value.close === true;
}
function isFiniteNumber(value) {
  return typeof value === "number" && Number.isFinite(value);
}
function isIndexSyncMessage(value) {
  return isRecord2(value) && isFiniteNumber(value.index) && isFiniteNumber(value.step);
}
function isSwappedSyncMessage(value) {
  return isRecord2(value) && typeof value.swapped === "boolean";
}
function isSyncedSyncMessage(value) {
  return isRecord2(value) && value.synced === true;
}
function isSessionChangedSyncMessage(value) {
  return isRecord2(value) && value.sessionChanged === true;
}
function isNonNegativeFiniteNumber(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0;
}
function isTimerSyncMessage(value) {
  return isRecord2(value) && isRecord2(value.timer) && typeof value.timer.running === "boolean" && isNonNegativeFiniteNumber(value.timer.elapsedMs);
}
function isTimerReplaySyncMessage(value) {
  return isRecord2(value) && isRecord2(value.timer) && typeof value.timer.running === "boolean" && isNonNegativeFiniteNumber(value.timer.elapsedMs) && isNonNegativeFiniteNumber(value.timer.atMs) && isNonNegativeFiniteNumber(value.nowMs);
}
function isGenerationSyncMessage(value) {
  return isRecord2(value) && typeof value.generation === "number" && Number.isFinite(value.generation);
}
function isPreviewViewSyncMessage(value) {
  return isGenerationSyncMessage(value) && "session" in value && typeof value.session === "string";
}
function isBuildErrorSyncMessage(value) {
  return isRecord2(value) && (typeof value.buildError === "string" || value.buildError === null);
}
function serverIndexReplayMessage(value) {
  if (!isFiniteNumber(value.index)) return null;
  return {
    index: value.index,
    step: isFiniteNumber(value.step) ? value.step : 0
  };
}
function serverSyncChannelFactory(options = {}) {
  const url = options.url ?? "/sync";
  const fetcher = options.fetcher ?? fetch.bind(globalThis);
  const retryMs = options.retryMs ?? 1e3;
  const setTimeoutFn = options.setTimeoutFn ?? window.setTimeout.bind(window);
  const clearTimeoutFn = options.clearTimeoutFn ?? window.clearTimeout.bind(window);
  const AbortControllerCtor = options.AbortControllerCtor ?? AbortController;
  return () => {
    let onmessage = null;
    let closed = false;
    let seq = 0;
    let synced = false;
    let session = null;
    let highestAckedPostSeq = 0;
    let pendingTimerPosts = 0;
    let bufferedTimerReplay = null;
    let abortController = null;
    let retryTimer = null;
    const flushBufferedTimerReplay = () => {
      if (closed || pendingTimerPosts > 0 || bufferedTimerReplay == null) return;
      const replay = bufferedTimerReplay;
      bufferedTimerReplay = null;
      if (replay.seq >= highestAckedPostSeq) {
        onmessage?.({ data: replay.data });
      }
    };
    const deliverReplayState = (body, options2 = {}) => {
      const skipAbsoluteState = options2.skipAbsoluteState === true;
      const responseSeq = typeof body.seq === "number" && Number.isFinite(body.seq) ? body.seq : 0;
      if (isBuildErrorSyncMessage(body)) {
        onmessage?.({ data: { buildError: body.buildError } });
      }
      if (isTimerReplaySyncMessage(body)) {
        if (skipAbsoluteState) {
          bufferedTimerReplay = null;
        } else if (options2.deferTimerReplay === true) {
          bufferedTimerReplay = {
            seq: responseSeq,
            data: { timer: body.timer, nowMs: body.nowMs }
          };
        } else {
          onmessage?.({ data: { timer: body.timer, nowMs: body.nowMs } });
        }
      }
      const indexReplay = serverIndexReplayMessage(body);
      if (!skipAbsoluteState && indexReplay !== null) {
        onmessage?.({ data: indexReplay });
      }
      if (!skipAbsoluteState && isSwappedSyncMessage(body)) {
        onmessage?.({ data: { swapped: body.swapped }, diagnosticCause: options2.diagnosticCause ?? "replay" });
      }
      if (isPreviewViewSyncMessage(body)) {
        onmessage?.({
          data: { generation: body.generation, session: body.session }
        });
      }
    };
    const delay = () => new Promise((resolve) => {
      retryTimer = setTimeoutFn(() => {
        retryTimer = null;
        resolve();
      }, retryMs);
    });
    const handshake = async () => {
      try {
        const response = await fetcher(url);
        if (closed) return false;
        if (!response.ok) {
          syncError(`Failed to start sync polling: ${response.status}`);
          await delay();
          return false;
        }
        const body = await response.json();
        if (typeof body.seq !== "number") {
          syncError("Invalid peitho sync handshake");
          await delay();
          return false;
        }
        if (typeof body.session === "string") {
          if (session === null) {
            session = body.session;
          } else if (body.session !== session) {
            session = body.session;
            onmessage?.({ data: { sessionChanged: true } });
          }
        }
        reportDiagnostic("sync-handshake", { seq: body.seq, index: body.index, swapped: body.swapped });
        seq = body.seq;
        deliverReplayState(body, {
          diagnosticCause: "handshake",
          skipAbsoluteState: body.seq < highestAckedPostSeq,
          deferTimerReplay: pendingTimerPosts > 0
        });
        if (!synced) {
          synced = true;
          onmessage?.({ data: { synced: true } });
        }
        return true;
      } catch (error) {
        if (!closed) {
          syncError(`Failed to start sync polling: ${String(error)}`);
          await delay();
        }
        return false;
      }
    };
    const poll = async () => {
      let needsHandshake = true;
      while (!closed) {
        while (!closed && needsHandshake && !await handshake()) {
          continue;
        }
        if (closed) return;
        needsHandshake = false;
        abortController = new AbortControllerCtor();
        try {
          const response = await fetcher(`${url}?seq=${seq}`, {
            signal: abortController.signal
          });
          if (closed) return;
          if (response.status === 204) continue;
          if (!response.ok) {
            syncError(`Failed to poll sync message: ${response.status}`);
            await delay();
            continue;
          }
          const body = await response.json();
          if (typeof body.seq !== "number" || !("message" in body)) {
            syncError("Invalid peitho server sync message");
            await delay();
            continue;
          }
          seq = body.seq;
          const skipAbsoluteState = body.seq < highestAckedPostSeq;
          if (body.message != null && !(skipAbsoluteState && isIndexSyncMessage(body.message))) {
            onmessage?.({ data: body.message });
          }
          deliverReplayState(body, {
            skipAbsoluteState,
            deferTimerReplay: pendingTimerPosts > 0
          });
        } catch (error) {
          if (!closed) {
            syncError(`Failed to poll sync message: ${String(error)}`);
            needsHandshake = true;
            await delay();
          }
        }
      }
    };
    void poll();
    return {
      get onmessage() {
        return onmessage;
      },
      set onmessage(next) {
        onmessage = next;
      },
      postMessage(message) {
        const postError = (error) => {
          if (isSwappedSyncMessage(message)) {
            console.error(error);
            reportDiagnostic("swap-post", { ok: false, message: error });
          } else {
            syncError(error);
          }
        };
        const isTimerPost = isTimerSyncMessage(message);
        if (isTimerPost) pendingTimerPosts += 1;
        const completeTimerPost = () => {
          if (!isTimerPost) return;
          pendingTimerPosts = Math.max(0, pendingTimerPosts - 1);
          flushBufferedTimerReplay();
        };
        let request;
        try {
          request = fetcher(url, {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify(message),
            keepalive: true
          });
        } catch (error) {
          completeTimerPost();
          postError(`Failed to post sync message: ${String(error)}`);
          return;
        }
        void request.then(async (response) => {
          if (!response.ok) {
            postError(`Failed to post sync message: ${response.status}`);
            return;
          }
          if (isSwappedSyncMessage(message)) reportDiagnostic("swap-post", { ok: true });
          try {
            const body = await response.json();
            if (typeof body.seq === "number" && Number.isFinite(body.seq)) {
              highestAckedPostSeq = Math.max(highestAckedPostSeq, body.seq);
            }
          } catch (_error) {
          }
        }).catch((error) => {
          postError(`Failed to post sync message: ${String(error)}`);
        }).finally(() => {
          completeTimerPost();
        });
      },
      close() {
        closed = true;
        abortController?.abort();
        if (retryTimer !== null) {
          clearTimeoutFn(retryTimer);
          retryTimer = null;
        }
      }
    };
  };
}

// src/remote.ts
var isReadOnly = (state) => state.kind === "ended";
var canInteract = (state) => state.kind === "active";
async function mountRemoteView(options) {
  const view = new RemoteController(options);
  await view.load();
  return view;
}
function installRemoteControls(options) {
  const doc = options.document ?? document;
  const bus = options.bus ?? window;
  const root = options.root;
  root.classList.remove("peitho-remote-error");
  root.replaceChildren();
  const container = doc.createElement("section");
  container.className = "peitho-remote";
  container.dataset.peithoEnded = "false";
  const preview = createDimmableRow(doc, "div", "peitho-remote-preview");
  preview.dataset.peithoRemote = "preview";
  const titlebar = createDimmableRow(doc, "div", "peitho-remote-titlebar");
  const title = doc.createElement("div");
  title.className = "peitho-remote-title";
  title.dataset.peithoRemote = "title";
  title.textContent = "Loading";
  const counter = doc.createElement("div");
  counter.className = "peitho-remote-counter";
  counter.dataset.peithoRemote = "counter";
  counter.textContent = "\u2013 / \u2013";
  titlebar.append(title, counter);
  const chase = createDimmableRow(doc, "div", "peitho-remote-chase");
  chase.dataset.peithoRemote = "chase";
  chase.dataset.peithoChase = "slide";
  const chaseTrack = doc.createElement("div");
  chaseTrack.className = "peitho-remote-chase-track";
  chaseTrack.dataset.peithoRemote = "chase-track";
  const chaseFill = doc.createElement("div");
  chaseFill.className = "peitho-remote-chase-fill";
  chaseFill.dataset.peithoRemote = "chase-fill";
  chaseTrack.append(chaseFill);
  const rabbit = doc.createElement("span");
  rabbit.className = "peitho-remote-chase-marker";
  rabbit.dataset.peithoRemote = "marker-rabbit";
  rabbit.setAttribute("aria-label", "slide progress");
  rabbit.textContent = "\u{1F430}";
  const turtle = doc.createElement("span");
  turtle.className = "peitho-remote-chase-marker";
  turtle.dataset.peithoRemote = "marker-turtle";
  turtle.setAttribute("aria-label", "time progress");
  turtle.textContent = "\u{1F422}";
  chase.append(chaseTrack, rabbit, turtle);
  const pace = createDimmableRow(doc, "div", "peitho-remote-pace");
  const timerButton = doc.createElement("button");
  timerButton.type = "button";
  timerButton.className = "peitho-remote-timer-button";
  timerButton.dataset.peithoAction = "timer";
  timerButton.dataset.peithoRunning = "false";
  timerButton.dataset.peithoTimerAction = "start";
  timerButton.disabled = true;
  timerButton.setAttribute("aria-label", "Start timer");
  const timerIcon = doc.createElement("span");
  timerIcon.className = "peitho-remote-timer-icon";
  timerIcon.dataset.peithoIcon = "play";
  timerButton.append(timerIcon);
  const resetButton = doc.createElement("button");
  resetButton.type = "button";
  resetButton.className = "peitho-remote-reset-button";
  resetButton.dataset.peithoAction = "timer-reset";
  resetButton.disabled = true;
  resetButton.setAttribute("aria-label", "Reset timer");
  resetButton.textContent = "\u21BA";
  const elapsedRow = doc.createElement("div");
  elapsedRow.className = "peitho-remote-elapsed-row";
  elapsedRow.dataset.peithoRemote = "elapsed-row";
  const elapsed = doc.createElement("span");
  elapsed.className = "peitho-remote-elapsed";
  elapsed.dataset.peithoRemote = "elapsed";
  elapsed.textContent = "0:00";
  const separator = doc.createElement("span");
  separator.className = "peitho-remote-time-separator";
  separator.dataset.peithoRemote = "time-separator";
  separator.textContent = "/";
  separator.hidden = true;
  const planned = doc.createElement("span");
  planned.className = "peitho-remote-planned";
  planned.dataset.peithoRemote = "planned";
  planned.hidden = true;
  elapsedRow.append(elapsed, separator, planned);
  const delta = doc.createElement("span");
  delta.className = "peitho-remote-pace-delta";
  delta.dataset.peithoRemote = "pace-delta";
  delta.hidden = true;
  pace.append(timerButton, resetButton, elapsedRow, delta);
  const notesPanel = createDimmableRow(doc, "section", "peitho-remote-notes");
  const notesCaption = doc.createElement("div");
  notesCaption.className = "peitho-remote-notes-caption";
  notesCaption.textContent = "NOTES";
  const notesBody = doc.createElement("div");
  notesBody.className = "peitho-remote-notes-body";
  notesBody.dataset.peithoRemote = "notes";
  notesPanel.append(notesCaption, notesBody);
  const pointerMode = createDimmableRow(doc, "div", "peitho-remote-pointer-mode");
  pointerMode.dataset.peithoRemote = "pointer-mode";
  pointerMode.setAttribute("role", "group");
  pointerMode.setAttribute("aria-label", "Pointer mode");
  const pointerOff = remotePointerModeButton(doc, "off", "Off");
  const pointerOn = remotePointerModeButton(doc, "pointer", "Pointer");
  pointerMode.append(pointerOff, pointerOn);
  const actions = doc.createElement("div");
  actions.className = "peitho-remote-actions";
  const prev = remoteButton(doc, "prev", "Previous");
  const next = remoteButton(doc, "next", "Next");
  actions.append(prev, next);
  let currentPointerMode = "off";
  const setPointerMode = (mode) => {
    if (mode === currentPointerMode) return;
    currentPointerMode = mode;
    pointerOff.setAttribute("aria-pressed", mode === "off" ? "true" : "false");
    pointerOn.setAttribute("aria-pressed", mode === "pointer" ? "true" : "false");
    dispatchPointerModeChange(bus, mode);
  };
  const onPrev = () => dispatchNavigate(bus, "prev");
  const onNext = () => dispatchNavigate(bus, "next");
  const onPointerOff = () => setPointerMode("off");
  const onPointerOn = () => setPointerMode("pointer");
  const onTimer = () => {
    const action = timerButton.dataset.peithoTimerAction;
    if (action === "start" || action === "pause" || action === "resume") {
      dispatchTimerControl(bus, action);
    }
  };
  const onReset = () => dispatchTimerControl(bus, "reset");
  let scrubPointerId = null;
  const scrubRatio = (event) => {
    const rect = chase.getBoundingClientRect();
    if (!(rect.width > 0)) return 0;
    return clamp01((event.clientX - rect.left) / rect.width);
  };
  const onScrubDown = (event) => {
    if (scrubPointerId !== null || hasChordModifier(event) || event.button !== 0) return;
    scrubPointerId = event.pointerId;
    if (typeof chase.setPointerCapture === "function") {
      try {
        chase.setPointerCapture(event.pointerId);
      } catch {
      }
    }
    event.preventDefault();
    dispatchScrub(bus, { phase: "move", ratio: scrubRatio(event) });
  };
  const onScrubMove = (event) => {
    if (scrubPointerId !== event.pointerId) return;
    dispatchScrub(bus, { phase: "move", ratio: scrubRatio(event) });
  };
  const onScrubUp = (event) => {
    if (scrubPointerId !== event.pointerId) return;
    scrubPointerId = null;
    dispatchScrub(bus, { phase: "commit", ratio: scrubRatio(event) });
  };
  const onScrubCancel = (event) => {
    if (scrubPointerId !== event.pointerId) return;
    scrubPointerId = null;
    dispatchScrub(bus, { phase: "cancel" });
  };
  prev.addEventListener("click", onPrev);
  next.addEventListener("click", onNext);
  pointerOff.addEventListener("click", onPointerOff);
  pointerOn.addEventListener("click", onPointerOn);
  timerButton.addEventListener("click", onTimer);
  resetButton.addEventListener("click", onReset);
  chase.addEventListener("pointerdown", onScrubDown);
  chase.addEventListener("pointermove", onScrubMove);
  chase.addEventListener("pointerup", onScrubUp);
  chase.addEventListener("pointercancel", onScrubCancel);
  const rows = [
    { kind: "dimmable", element: preview },
    { kind: "dimmable", element: titlebar },
    { kind: "dimmable", element: chase },
    { kind: "dimmable", element: pace },
    { kind: "dimmable", element: notesPanel },
    { kind: "dimmable", element: pointerMode },
    { kind: "actions", element: actions }
  ];
  container.append(...rows.map((row) => row.element));
  root.append(container);
  return () => {
    prev.removeEventListener("click", onPrev);
    next.removeEventListener("click", onNext);
    pointerOff.removeEventListener("click", onPointerOff);
    pointerOn.removeEventListener("click", onPointerOn);
    timerButton.removeEventListener("click", onTimer);
    resetButton.removeEventListener("click", onReset);
    chase.removeEventListener("pointerdown", onScrubDown);
    chase.removeEventListener("pointermove", onScrubMove);
    chase.removeEventListener("pointerup", onScrubUp);
    chase.removeEventListener("pointercancel", onScrubCancel);
    container.remove();
  };
}
function createDimmableRow(doc, tag, ...classNames) {
  const el = doc.createElement(tag);
  el.classList.add("peitho-remote-dim-on-end", ...classNames);
  return el;
}
function remotePointerModeButton(doc, mode, label) {
  const button = doc.createElement("button");
  button.type = "button";
  button.dataset.peithoPointerMode = mode;
  button.setAttribute("aria-pressed", mode === "off" ? "true" : "false");
  button.textContent = label;
  return button;
}
function installRemotePointerBridge(options) {
  const win = options.window ?? window;
  const bus = options.bus ?? win;
  const fetcher = options.fetcher ?? fetch.bind(globalThis);
  const log = options.console ?? console;
  const now = options.now ?? Date.now;
  const previewRoot = options.previewRoot;
  let mode = "off";
  let activePointerId = null;
  let listenersInstalled = false;
  let pendingMove = null;
  let frame = null;
  let previousTouchAction = null;
  const requestFrame = (callback) => {
    if (typeof win.requestAnimationFrame === "function") {
      return win.requestAnimationFrame(callback);
    }
    return win.setTimeout(() => callback(now()), 16);
  };
  const cancelFrame = (handle) => {
    if (typeof win.cancelAnimationFrame === "function") {
      win.cancelAnimationFrame(handle);
      return;
    }
    win.clearTimeout(handle);
  };
  const postPointer = (message) => {
    let request;
    try {
      request = fetcher("/pointer", {
        method: "POST",
        body: JSON.stringify(message),
        keepalive: true,
        headers: { "Content-Type": "application/json" }
      });
    } catch (error) {
      log.error(`Failed to post pointer message: ${String(error)}`);
      return;
    }
    void request.then((response) => {
      if (!response.ok) {
        log.error(`Failed to post pointer message: ${response.status}`);
      }
    }).catch((error) => {
      log.error(`Failed to post pointer message: ${String(error)}`);
    });
  };
  const cancelPendingMove = () => {
    pendingMove = null;
    if (frame === null) return;
    cancelFrame(frame);
    frame = null;
  };
  const flushMove = () => {
    frame = null;
    const move = pendingMove;
    pendingMove = null;
    if (mode !== "pointer" || move == null) return;
    postPointer({ move });
  };
  const queueMove = (move) => {
    pendingMove = move;
    if (frame !== null) return;
    frame = requestFrame(flushMove);
  };
  const pointForEvent = (event) => {
    const rect = previewRoot.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return {
      x: clamp01((event.clientX - rect.left) / rect.width),
      y: clamp01((event.clientY - rect.top) / rect.height)
    };
  };
  const onPointerDown = (event) => {
    if (mode !== "pointer" || hasChordModifier(event) || event.button !== 0) return;
    const point = pointForEvent(event);
    if (point == null) return;
    activePointerId = event.pointerId;
    event.preventDefault();
    dispatchPointerMove(bus, point);
  };
  const onPointerMove = (event) => {
    if (mode !== "pointer" || activePointerId !== event.pointerId || hasChordModifier(event)) {
      return;
    }
    const point = pointForEvent(event);
    if (point == null) return;
    event.preventDefault();
    dispatchPointerMove(bus, point);
  };
  const onPointerEnd = (event) => {
    if (mode !== "pointer" || activePointerId !== event.pointerId) return;
    activePointerId = null;
    event.preventDefault();
    dispatchPointerUp(bus);
  };
  const installPointerListeners = () => {
    if (listenersInstalled) return;
    listenersInstalled = true;
    previousTouchAction = previewRoot.style.touchAction;
    previewRoot.style.touchAction = "none";
    previewRoot.dataset.peithoPointerMode = "pointer";
    previewRoot.addEventListener("pointerdown", onPointerDown);
    previewRoot.addEventListener("pointermove", onPointerMove);
    previewRoot.addEventListener("pointerup", onPointerEnd);
    previewRoot.addEventListener("pointercancel", onPointerEnd);
    previewRoot.addEventListener("pointerleave", onPointerEnd);
  };
  const removePointerListeners = (sendFinalUp) => {
    if (listenersInstalled) {
      previewRoot.removeEventListener("pointerdown", onPointerDown);
      previewRoot.removeEventListener("pointermove", onPointerMove);
      previewRoot.removeEventListener("pointerup", onPointerEnd);
      previewRoot.removeEventListener("pointercancel", onPointerEnd);
      previewRoot.removeEventListener("pointerleave", onPointerEnd);
      listenersInstalled = false;
    }
    activePointerId = null;
    cancelPendingMove();
    if (previousTouchAction !== null) {
      previewRoot.style.touchAction = previousTouchAction;
      previousTouchAction = null;
    }
    delete previewRoot.dataset.peithoPointerMode;
    if (sendFinalUp) postPointer({ up: true });
  };
  const onModeChange = (event) => {
    const next = event.detail?.mode;
    if (next !== "off" && next !== "pointer") {
      log.error("Invalid peitho:pointermodechange event");
      return;
    }
    if (next === mode) return;
    mode = next;
    if (mode === "pointer") {
      installPointerListeners();
    } else {
      removePointerListeners(true);
    }
  };
  const onPointerMoveRequest = (event) => {
    if (mode !== "pointer") return;
    const detail = event.detail;
    if (!isPointerMoveDetail(detail)) {
      log.error("Invalid peitho:pointermove event");
      return;
    }
    queueMove(detail);
  };
  const onPointerUpRequest = () => {
    if (mode !== "pointer") return;
    activePointerId = null;
    cancelPendingMove();
    postPointer({ up: true });
  };
  bus.addEventListener("peitho:pointermodechange", onModeChange);
  bus.addEventListener("peitho:pointermove", onPointerMoveRequest);
  bus.addEventListener("peitho:pointerup", onPointerUpRequest);
  return () => {
    bus.removeEventListener("peitho:pointermodechange", onModeChange);
    bus.removeEventListener("peitho:pointermove", onPointerMoveRequest);
    bus.removeEventListener("peitho:pointerup", onPointerUpRequest);
    removePointerListeners(mode === "pointer");
    mode = "off";
  };
}
function installRemoteSyncBridge(options) {
  const bus = options.bus ?? window;
  const log = options.console ?? console;
  const now = options.now ?? Date.now;
  const channel = (options.channelFactory ?? serverSyncChannelFactory())("peitho-sync");
  let synced = false;
  const onNavigate = (event) => {
    if (!synced) return;
    const to = event.detail?.to;
    const target = to === "next" || to === "prev" ? resolveRemoteTarget(options.slides, options.getCurrentPosition(), to) : isRemotePosition(to) ? clampRemotePosition(to, options.slides) : null;
    if (target === null) return;
    channel.postMessage(target);
    options.setCurrentPosition(target);
  };
  const onTimerControl = (event) => {
    if (!synced) return;
    const action = event.detail?.action;
    if (action !== "start" && action !== "pause" && action !== "resume" && action !== "reset") {
      log.error("Invalid peitho:timercontrol event");
      return;
    }
    const next = nextTimerStateForAction(action, options.getTimerState(), now());
    if (next === null) return;
    channel.postMessage({
      timer: { running: next.running, elapsedMs: Math.round(next.elapsedMs) }
    });
    options.setTimerState(next);
  };
  channel.onmessage = (event) => {
    const data = event.data;
    if (isSyncedSyncMessage(data)) {
      synced = true;
      options.setSynced();
      return;
    }
    if (isCloseSyncMessage(data)) {
      options.setEnded();
      return;
    }
    if (isIndexSyncMessage(data)) {
      options.setCurrentPosition({ index: data.index, step: data.step });
      return;
    }
    if (isTimerReplaySyncMessage(data)) {
      const serverAdvance = data.timer.running ? Math.max(0, data.nowMs - data.timer.atMs) : 0;
      options.setTimerState({
        running: data.timer.running,
        elapsedMs: data.timer.elapsedMs + serverAdvance,
        receivedAtMs: now()
      });
      return;
    }
    if (isSessionChangedSyncMessage(data)) {
      options.onSessionChange();
      return;
    }
    if (isSwappedSyncMessage(data) || isPreviewViewSyncMessage(data) || isBuildErrorSyncMessage(data) || isTimerSyncMessage(data)) {
      return;
    }
    log.error("Invalid peitho remote sync message");
  };
  bus.addEventListener("peitho:navigate", onNavigate);
  bus.addEventListener("peitho:timercontrol", onTimerControl);
  return () => {
    bus.removeEventListener("peitho:navigate", onNavigate);
    bus.removeEventListener("peitho:timercontrol", onTimerControl);
    channel.onmessage = null;
    channel.close();
  };
}
var RemoteController = class {
  manifest = null;
  root;
  manifestUrl;
  notesUrl;
  fetcher;
  channelFactory;
  mountPresentShell;
  win;
  doc;
  bus;
  previewBus = new EventTarget();
  log;
  now;
  reload;
  state = { kind: "loading" };
  notes = { version: 1, notes: {} };
  renderedNotesValue = null;
  slides = [];
  currentPosition = null;
  /** Candidate shown only on this remote while a finger is on the chase bar. */
  scrubPosition = null;
  timerState = null;
  controlsCleanup = null;
  syncCleanup = null;
  pointerCleanup = null;
  previewShell = null;
  destroyed = false;
  timerInterval = null;
  constructor(options) {
    this.root = options.root;
    this.manifestUrl = options.manifestUrl ?? "manifest.json";
    this.notesUrl = options.notesUrl ?? "notes.json";
    this.fetcher = options.fetcher ?? fetch.bind(globalThis);
    this.channelFactory = options.syncChannelFactory ?? options.channelFactory;
    this.mountPresentShell = options.mountPresentShell ?? mountPresentShell;
    this.win = options.window ?? window;
    this.doc = options.document ?? document;
    this.bus = options.bus ?? this.win;
    this.log = options.console ?? console;
    this.now = options.now ?? Date.now;
    this.reload = options.reload ?? (() => this.win.location.reload());
  }
  get currentIndex() {
    return this.currentPosition?.index ?? null;
  }
  get displayedPosition() {
    return this.scrubPosition ?? this.currentPosition;
  }
  onScrub = (event) => {
    const detail = event.detail;
    if (!isScrubDetail(detail)) {
      this.log.error("Invalid peitho:scrub event");
      return;
    }
    if (detail.phase === "cancel" || !canInteract(this.state)) {
      this.setScrubPosition(null);
      return;
    }
    const index = indexAtProgress(this.slides, detail.ratio);
    if (index === null) {
      this.setScrubPosition(null);
      return;
    }
    if (detail.phase === "move") {
      this.setScrubPosition({ index, step: 0 });
      return;
    }
    this.setScrubPosition(null);
    if (index === this.currentPosition?.index) return;
    this.bus.dispatchEvent(
      new CustomEvent("peitho:navigate", { detail: { to: { index, step: 0 } } })
    );
  };
  setScrubPosition(position) {
    const previous = this.scrubPosition;
    if (previous?.index === position?.index && previous?.step === position?.step) return;
    this.scrubPosition = position;
    this.render();
  }
  async load() {
    try {
      const manifest = await this.fetchJson(this.manifestUrl);
      this.manifest = manifest;
      this.notes = await this.fetchNotes();
      this.slides = manifest.slides.map((slide) => ({
        key: slide.key,
        skip: slide.skip === true,
        title: slide.text.title,
        revealSteps: revealStepCount(slide)
      }));
      this.currentPosition = initialRemotePosition(this.slides);
      this.controlsCleanup = installRemoteControls({
        root: this.root,
        document: this.doc,
        bus: this.bus
      });
      this.bus.addEventListener("peitho:scrub", this.onScrub);
      const previewRoot = this.root.querySelector('[data-peitho-remote="preview"]');
      if (previewRoot != null) {
        this.pointerCleanup = installRemotePointerBridge({
          bus: this.bus,
          previewRoot,
          fetcher: this.fetcher,
          window: this.win,
          now: this.now,
          console: this.log
        });
      }
      this.render();
      this.syncCleanup = installRemoteSyncBridge({
        slides: this.slides,
        channelFactory: this.channelFactory,
        bus: this.bus,
        now: this.now,
        getCurrentPosition: () => this.currentPosition,
        setCurrentPosition: (position) => this.setCurrentPosition(position),
        getTimerState: () => this.timerState,
        setTimerState: (state) => this.setTimerState(state),
        setSynced: () => this.setSynced(),
        setEnded: () => this.setEnded(),
        onSessionChange: () => this.reload(),
        console: this.log
      });
      if (previewRoot != null) void this.mountPreview(previewRoot, manifest);
    } catch (error) {
      this.showError(error instanceof Error ? error.message : String(error));
    }
  }
  destroy() {
    this.destroyed = true;
    this.bus.removeEventListener("peitho:scrub", this.onScrub);
    this.clearTimerInterval();
    this.pointerCleanup?.();
    this.pointerCleanup = null;
    this.syncCleanup?.();
    this.syncCleanup = null;
    this.previewShell?.destroy();
    this.previewShell = null;
    this.controlsCleanup?.();
    this.controlsCleanup = null;
  }
  async mountPreview(previewRoot, manifest) {
    try {
      const shell = await this.mountPresentShell({
        root: previewRoot,
        fetcher: this.fetcher,
        window: this.win,
        document: this.doc,
        bus: this.previewBus,
        manifest,
        now: this.now,
        inertSlides: true,
        viewport: paneViewport(previewRoot)
      });
      if (this.destroyed) {
        shell.destroy();
        return;
      }
      this.previewShell = shell;
      this.syncPreview(this.displayedPosition);
    } catch (error) {
      const message = `Failed to load preview: ${error instanceof Error ? error.message : String(error)}`;
      this.log.error(message);
    }
  }
  async fetchJson(url) {
    const response = await this.fetcher(url);
    if (!response.ok) throw new Error(`Failed to load ${url}: ${response.status}`);
    return response.json();
  }
  async fetchNotes() {
    try {
      return await this.fetchJson(this.notesUrl);
    } catch (error) {
      this.log.error(
        `Failed to load ${this.notesUrl}: ${error instanceof Error ? error.message : String(error)}`
      );
      return { version: 1, notes: {} };
    }
  }
  setCurrentPosition(position) {
    this.currentPosition = clampRemotePosition(position, this.slides);
    this.render();
  }
  setTimerState(state) {
    this.timerState = {
      running: state.running,
      elapsedMs: Math.max(0, state.elapsedMs),
      receivedAtMs: state.receivedAtMs
    };
    this.render();
  }
  setSynced() {
    if (this.state.kind !== "loading") return;
    this.state = { kind: "active", synced: true };
    this.render();
  }
  setEnded() {
    this.state = { kind: "ended" };
    this.scrubPosition = null;
    this.clearTimerInterval();
    this.render();
  }
  render() {
    const manifest = this.manifest;
    if (manifest == null) return;
    const container = this.root.querySelector(".peitho-remote");
    if (container == null) return;
    container.dataset.peithoEnded = isReadOnly(this.state) ? "true" : "false";
    container.dataset.peithoScrubbing = this.scrubPosition == null ? "false" : "true";
    const currentPosition = this.currentPosition;
    const currentIndex = currentPosition?.index ?? null;
    const slide = currentIndex == null ? null : manifest.slides[currentIndex];
    const displayedPosition = this.displayedPosition;
    const displayedIndex = displayedPosition?.index ?? null;
    const displayedSlide = displayedIndex == null ? null : manifest.slides[displayedIndex];
    const total = this.slides.length;
    setText(this.root, "title", slideTitle(displayedSlide?.text.title));
    setText(
      this.root,
      "counter",
      displayedIndex == null ? `\u2013 / ${total}` : `${displayedIndex + 1} / ${total}`
    );
    this.renderChase(manifest, displayedIndex);
    this.renderPaceStatic(manifest);
    this.renderTimeDependentChrome(manifest, currentIndex);
    this.renderSection(manifest, currentIndex);
    this.renderNotes(slide?.key);
    this.renderButtons(currentPosition);
    this.syncPreview(displayedPosition);
    this.updateTimerInterval();
  }
  renderChase(manifest, currentIndex) {
    const rabbit = this.root.querySelector('[data-peitho-remote="marker-rabbit"]');
    if (rabbit == null) return;
    const plannedDurationMs = validPlannedDurationMs(manifest);
    const planned = plannedDurationMs != null;
    rabbit.hidden = !planned;
    if (planned) setChaseMarker(rabbit, slideFraction(manifest, currentIndex));
  }
  renderPaceStatic(manifest) {
    const elapsedRow = this.root.querySelector('[data-peitho-remote="elapsed-row"]');
    if (elapsedRow == null) return;
    const separator = elapsedRow.querySelector('[data-peitho-remote="time-separator"]');
    const planned = elapsedRow.querySelector('[data-peitho-remote="planned"]');
    const plannedDurationMs = validPlannedDurationMs(manifest);
    if (separator != null) separator.hidden = plannedDurationMs == null;
    if (planned != null) {
      planned.hidden = plannedDurationMs == null;
      planned.textContent = plannedDurationMs == null ? "" : formatMinuteSeconds(plannedDurationMs);
    }
  }
  renderTimeDependentChrome(manifest, currentIndex) {
    const timerButton = this.root.querySelector('[data-peitho-action="timer"]');
    const resetButton = this.root.querySelector(
      '[data-peitho-action="timer-reset"]'
    );
    const elapsed = this.root.querySelector('[data-peitho-remote="elapsed"]');
    if (timerButton == null || resetButton == null || elapsed == null) return;
    const elapsedMs = this.currentElapsedMs();
    const state = timerVisualState(this.timerState, elapsedMs);
    timerButton.disabled = !canInteract(this.state);
    resetButton.disabled = !canInteract(this.state) || state === "stopped";
    timerButton.dataset.peithoRunning = state === "running" ? "true" : "false";
    timerButton.dataset.peithoTimerAction = playpauseActionFor(state);
    timerButton.setAttribute("aria-label", timerAriaLabel(state));
    const icon = timerButton.querySelector(".peitho-remote-timer-icon");
    if (icon != null) icon.dataset.peithoIcon = state === "running" ? "pause" : "play";
    elapsed.textContent = formatMinuteSeconds(elapsedMs);
    this.updateChaseTime(manifest, currentIndex, elapsedMs, state);
  }
  updateChaseTime(manifest, currentIndex, elapsedMs, state) {
    const chase = this.root.querySelector('[data-peitho-remote="chase"]');
    const fill = this.root.querySelector('[data-peitho-remote="chase-fill"]');
    const rabbit = this.root.querySelector('[data-peitho-remote="marker-rabbit"]');
    const turtle = this.root.querySelector('[data-peitho-remote="marker-turtle"]');
    const delta = this.root.querySelector('[data-peitho-remote="pace-delta"]');
    if (chase == null || fill == null || rabbit == null || turtle == null || delta == null) return;
    const plannedDurationMs = validPlannedDurationMs(manifest);
    if (plannedDurationMs == null) {
      chase.dataset.peithoChase = "slide";
      chase.classList.remove("peitho-remote-chase-overrun");
      rabbit.hidden = true;
      turtle.hidden = true;
      delta.hidden = true;
      delta.textContent = "";
      delete delta.dataset.peithoPace;
      setChaseFill(fill, slideFraction(manifest, this.displayedPosition?.index ?? null));
      return;
    }
    chase.dataset.peithoChase = "time";
    rabbit.hidden = false;
    turtle.hidden = false;
    const overrun = isOverrun(elapsedMs, plannedDurationMs);
    chase.classList.toggle("peitho-remote-chase-overrun", overrun);
    const turtleFraction = clamp01(elapsedMs / plannedDurationMs);
    setChaseMarker(turtle, turtleFraction);
    setChaseFill(fill, turtleFraction);
    if (currentIndex == null) {
      delta.hidden = true;
      delta.textContent = "";
      delete delta.dataset.peithoPace;
      return;
    }
    const paceState = remotePaceState(manifest, currentIndex, elapsedMs, state === "running");
    if (paceState == null) {
      delta.hidden = true;
      delta.textContent = "";
      delete delta.dataset.peithoPace;
      return;
    }
    delta.hidden = false;
    delta.dataset.peithoPace = paceState.kind;
    delta.textContent = paceState.label;
  }
  renderSection(manifest, currentIndex) {
    const existing = this.root.querySelector('[data-peitho-remote="section"]');
    if (currentIndex == null || manifest.sections.length === 0) {
      existing?.remove();
      return;
    }
    const sectionIndex = sectionIndexForSlide(manifest.sections, currentIndex);
    if (sectionIndex < 0) {
      existing?.remove();
      return;
    }
    const section = manifest.sections[sectionIndex];
    const sectionSlideCount = section.endIndex - section.startIndex + 1;
    const sectionOffset = currentIndex - section.startIndex + 1;
    const sectionLine = existing ?? createDimmableRow(this.doc, "div", "peitho-remote-section");
    sectionLine.dataset.peithoRemote = "section";
    const name = this.doc.createElement("b");
    name.textContent = section.name;
    sectionLine.replaceChildren(
      name,
      this.doc.createTextNode(` \xB7 slide ${sectionOffset} / ${sectionSlideCount} in section`)
    );
    if (existing == null) {
      const notes = this.root.querySelector(".peitho-remote-notes");
      notes?.before(sectionLine);
    }
  }
  renderNotes(slideKey) {
    const notes = this.root.querySelector('[data-peitho-remote="notes"]');
    if (notes == null) return;
    const value = slideKey == null ? null : this.notes.notes[slideKey];
    if (value == null || value.length === 0) {
      this.setNotesText(notes, "No notes for this slide");
      notes.dataset.peithoEmpty = "true";
      return;
    }
    this.setNotesText(notes, value);
    notes.dataset.peithoEmpty = "false";
  }
  setNotesText(notes, value) {
    if (this.renderedNotesValue === value) return;
    notes.textContent = value;
    this.renderedNotesValue = value;
  }
  renderButtons(currentPosition) {
    const prev = this.root.querySelector('[data-peitho-action="prev"]');
    const next = this.root.querySelector('[data-peitho-action="next"]');
    if (prev == null || next == null) return;
    prev.disabled = !canInteract(this.state) || resolveRemoteTarget(this.slides, currentPosition, "prev") === null;
    next.disabled = !canInteract(this.state) || resolveRemoteTarget(this.slides, currentPosition, "next") === null;
  }
  syncPreview(position) {
    if (this.previewShell?.manifest == null || position == null) return;
    this.previewBus.dispatchEvent(
      new CustomEvent("peitho:navigate", {
        detail: { to: { index: position.index, step: position.step } }
      })
    );
  }
  currentElapsedMs() {
    return currentTimerElapsedMs(this.timerState, this.now());
  }
  updateTimerInterval() {
    if (isReadOnly(this.state) || this.timerState?.running !== true) {
      this.clearTimerInterval();
      return;
    }
    if (this.timerInterval != null) return;
    this.timerInterval = this.win.setInterval(() => {
      const manifest = this.manifest;
      if (manifest == null) return;
      this.renderTimeDependentChrome(manifest, this.currentIndex);
    }, 1e3);
  }
  clearTimerInterval() {
    if (this.timerInterval == null) return;
    this.win.clearInterval(this.timerInterval);
    this.timerInterval = null;
  }
  showError(message) {
    this.destroy();
    this.root.replaceChildren();
    this.root.className = "peitho-remote-error";
    this.root.textContent = message;
  }
};
function remoteButton(doc, action, label) {
  const button = doc.createElement("button");
  button.type = "button";
  button.disabled = true;
  button.dataset.peithoAction = action;
  button.dataset.peithoDirection = action;
  const arrow = doc.createElement("span");
  arrow.className = "peitho-remote-action-arrow";
  arrow.setAttribute("aria-hidden", "true");
  arrow.textContent = action === "prev" ? "\u2039" : "\u203A";
  const labelSpan = doc.createElement("span");
  labelSpan.className = "peitho-remote-action-label";
  labelSpan.textContent = label;
  if (action === "prev") {
    button.append(arrow, labelSpan);
  } else {
    button.append(labelSpan, arrow);
  }
  return button;
}
function dispatchScrub(bus, detail) {
  bus.dispatchEvent(new CustomEvent("peitho:scrub", { detail }));
}
function isScrubDetail(value) {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value;
  if (candidate.phase === "cancel") return true;
  return (candidate.phase === "move" || candidate.phase === "commit") && isUnitCoordinate2(candidate.ratio);
}
function isRemotePosition(value) {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value;
  return Number.isInteger(candidate.index) && candidate.index >= 0 && Number.isInteger(candidate.step) && candidate.step >= 0;
}
function dispatchNavigate(bus, to) {
  bus.dispatchEvent(new CustomEvent("peitho:navigate", { detail: { to } }));
}
function dispatchTimerControl(bus, action) {
  bus.dispatchEvent(new CustomEvent("peitho:timercontrol", { detail: { action } }));
}
function dispatchPointerModeChange(bus, mode) {
  bus.dispatchEvent(
    new CustomEvent("peitho:pointermodechange", { detail: { mode } })
  );
}
function dispatchPointerMove(bus, detail) {
  bus.dispatchEvent(new CustomEvent("peitho:pointermove", { detail }));
}
function dispatchPointerUp(bus) {
  bus.dispatchEvent(new CustomEvent("peitho:pointerup"));
}
function isPointerMoveDetail(value) {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value;
  return isUnitCoordinate2(candidate.x) && isUnitCoordinate2(candidate.y);
}
function isUnitCoordinate2(value) {
  return typeof value === "number" && Number.isFinite(value) && value >= 0 && value <= 1;
}
function resolveRemoteTarget(slides, currentPosition, to) {
  const current = clampRemotePosition(currentPosition ?? initialRemotePosition(slides), slides);
  if (current === null) return null;
  return resolveStepTarget(slides, current, to === "next" ? 1 : -1);
}
function initialRemotePosition(slides) {
  const index = initialSlideIndex(slides);
  return index === null ? null : { index, step: 0 };
}
function clampRemotePosition(position, slides) {
  if (position === null) return null;
  const index = clampIndex(position.index, slides.length);
  if (index === null) return null;
  return { index, step: clampStep(position.step, revealStepCount(slides[index])) };
}
function clampIndex(index, total) {
  if (total === 0) return null;
  return Math.max(0, Math.min(Math.trunc(index), total - 1));
}
function slideFraction(manifest, currentIndex) {
  if (currentIndex == null) return 0;
  return slideProgress(manifest.slides, currentIndex);
}
function chasePercent(ratio) {
  return Math.round(clamp01(ratio) * 1e4) / 100;
}
function setChaseMarker(element, ratio) {
  const percent = chasePercent(ratio);
  element.style.left = `${percent}%`;
  element.style.transform = `translateX(${-percent}%)`;
}
function setChaseFill(element, ratio) {
  element.style.width = `${chasePercent(ratio)}%`;
}
function setText(root, key, value) {
  const element = root.querySelector(`[data-peitho-remote="${key}"]`);
  if (element != null) element.textContent = value;
}
function slideTitle(title) {
  return title == null || title.length === 0 ? "Untitled slide" : title;
}
function validPlannedDurationMs(manifest) {
  const plannedDurationMs = manifest.plannedDurationMs;
  return plannedDurationMs != null && isValidDurationMs(plannedDurationMs) ? plannedDurationMs : null;
}
function expectedElapsedAtSlide(manifest, index) {
  const plannedDurationMs = validPlannedDurationMs(manifest);
  if (plannedDurationMs == null) return null;
  const requestedIndex = Number.isFinite(index) ? Math.trunc(index) : 0;
  if (requestedIndex <= 0) return 0;
  if (requestedIndex >= manifest.slides.length) return plannedDurationMs;
  const sectionIndex = sectionIndexForSlide(manifest.sections, requestedIndex);
  if (sectionIndex < 0) {
    const count2 = Math.max(1, presentedCount(manifest.slides));
    return plannedDurationMs * presentedBefore(manifest.slides, requestedIndex) / count2;
  }
  let elapsed = 0;
  for (let i = 0; i < sectionIndex; i += 1) {
    elapsed += manifest.sections[i].plannedDurationMs;
  }
  const section = manifest.sections[sectionIndex];
  const slides = manifest.slides.slice(section.startIndex, section.endIndex + 1);
  const count = presentedCount(slides);
  const fraction = count === 0 ? 0 : presentedBefore(slides, requestedIndex - section.startIndex) / count;
  return elapsed + section.plannedDurationMs * fraction;
}
function remotePaceState(manifest, index, elapsedMs, running) {
  const expectedStart = expectedElapsedAtSlide(manifest, index);
  const expectedEnd = expectedElapsedAtSlide(manifest, index + 1);
  if (expectedStart == null || expectedEnd == null) return null;
  if (!running) {
    return elapsedMs > 0 ? { kind: "paused", label: "Paused" } : null;
  }
  const plannedDurationMs = validPlannedDurationMs(manifest);
  if (plannedDurationMs != null && isOverrun(elapsedMs, plannedDurationMs)) {
    return {
      kind: "overrun",
      label: `+${formatMinuteSeconds(elapsedMs - plannedDurationMs)} over`
    };
  }
  if (elapsedMs < expectedStart) {
    return {
      kind: "ahead",
      label: `${formatMinuteSeconds(expectedStart - elapsedMs)} ahead`
    };
  }
  if (elapsedMs <= expectedEnd) {
    return { kind: "onpace", label: "on pace" };
  }
  return {
    kind: "behind",
    label: `${formatMinuteSeconds(elapsedMs - expectedEnd)} behind`
  };
}
function currentTimerElapsedMs(timer, now) {
  if (timer == null) return 0;
  return Math.max(0, timer.elapsedMs + (timer.running ? now - timer.receivedAtMs : 0));
}
function timerVisualState(timer, elapsedMs) {
  if (timer == null || !timer.running && elapsedMs === 0) return "stopped";
  return timer.running ? "running" : "paused";
}
function playpauseActionFor(state) {
  if (state === "running") return "pause";
  if (state === "paused") return "resume";
  return "start";
}
function timerAriaLabel(state) {
  if (state === "running") return "Pause timer";
  if (state === "paused") return "Resume timer";
  return "Start timer";
}
function nextTimerStateForAction(action, current, now) {
  const elapsedMs = currentTimerElapsedMs(current, now);
  const state = timerVisualState(current, elapsedMs);
  if (action === "start") {
    if (state !== "stopped") return null;
    return { running: true, elapsedMs: 0, receivedAtMs: now };
  }
  if (action === "pause") {
    if (state !== "running") return null;
    return { running: false, elapsedMs, receivedAtMs: now };
  }
  if (action === "resume") {
    if (state !== "paused") return null;
    return { running: true, elapsedMs, receivedAtMs: now };
  }
  return { running: false, elapsedMs: 0, receivedAtMs: now };
}
function paneViewport(pane) {
  return () => ({
    width: pane.clientWidth,
    height: pane.clientHeight
  });
}
export {
  createDimmableRow,
  expectedElapsedAtSlide,
  installRemoteControls,
  installRemotePointerBridge,
  installRemoteSyncBridge,
  mountPresentShell,
  mountRemoteView,
  remotePaceState,
  serverSyncChannelFactory
};
//# sourceMappingURL=remote.js.map
