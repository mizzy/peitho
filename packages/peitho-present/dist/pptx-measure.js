"use strict";
var PeithoPptxMeasure = (() => {
  var __defProp = Object.defineProperty;
  var __getOwnPropDesc = Object.getOwnPropertyDescriptor;
  var __getOwnPropNames = Object.getOwnPropertyNames;
  var __hasOwnProp = Object.prototype.hasOwnProperty;
  var __export = (target, all) => {
    for (var name in all)
      __defProp(target, name, { get: all[name], enumerable: true });
  };
  var __copyProps = (to, from, except, desc) => {
    if (from && typeof from === "object" || typeof from === "function") {
      for (let key of __getOwnPropNames(from))
        if (!__hasOwnProp.call(to, key) && key !== except)
          __defProp(to, key, { get: () => from[key], enumerable: !(desc = __getOwnPropDesc(from, key)) || desc.enumerable });
    }
    return to;
  };
  var __toCommonJS = (mod) => __copyProps(__defProp({}, "__esModule", { value: true }), mod);

  // src/pptxMeasure.ts
  var pptxMeasure_exports = {};
  __export(pptxMeasure_exports, {
    measurePptx: () => measurePptx
  });

  // src/imagesReady.ts
  function waitForImages(root, cleanups, options) {
    return Promise.all(Array.from(root.querySelectorAll("img"), (image) => new Promise((resolve, reject) => {
      if (!image.hasAttribute("src") && !image.currentSrc) {
        resolve();
        return;
      }
      let settled = false;
      let timer;
      const cleanup = () => {
        clearTimeout(timer);
        image.removeEventListener("load", loaded);
        image.removeEventListener("error", failed);
      };
      const finish = (error) => {
        if (settled) return;
        settled = true;
        cleanup();
        if (error) reject(error);
        else resolve();
      };
      const loaded = () => finish();
      const failed = () => finish(new Error(options.errorMessage(image.currentSrc || image.src)));
      const checkComplete = () => {
        if (!image.complete) return;
        if (image.naturalWidth > 0) loaded();
        else failed();
      };
      if (image.complete) {
        checkComplete();
        return;
      }
      image.addEventListener("load", loaded);
      image.addEventListener("error", failed);
      cleanups.push(cleanup);
      const timeout = options.timeout;
      if (timeout) {
        timer = setTimeout(() => {
          finish(new Error(timeout.errorMessage(image.currentSrc || image.src)));
        }, timeout.ms);
      }
      checkComplete();
    })));
  }

  // src/pptxLineBoxes.ts
  function outerLineBoxAncestor(element, source, context, includeAlignment = false) {
    const block = context.blockContainer(element);
    const boundary = source.range || !source.element.contains(block) ? source.element : block;
    let outside;
    for (let parent = element; parent && parent !== boundary; parent = parent.parentElement) {
      const style = context.style(parent);
      if (style.position !== "static" || style.display !== "inline" || [style.transform, style.translate, style.rotate, style.scale].some((value) => value && value !== "none") || includeAlignment && style.verticalAlign !== "baseline") outside = parent;
    }
    return outside;
  }
  function lineCount(rects) {
    const lines = [];
    for (const rect of rects.filter((rect2) => rect2.height > 0).sort((a, b) => a.top - b.top)) {
      const previous = lines.at(-1);
      const midpoint = rect.top + rect.height / 2;
      if (!previous || midpoint < previous.top || midpoint >= previous.bottom) lines.push(rect);
    }
    return lines.length;
  }
  var LineBoxes = class {
    constructor(context) {
      this.context = context;
    }
    context;
    cleanups = [];
    atInlineEnd(node, source) {
      const { doc, blockContainer, style, isBlock } = this.context;
      const walker = doc.createTreeWalker(blockContainer(source.element), NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
        acceptNode: (child) => child.nodeType === Node.ELEMENT_NODE && (child.closest("[data-reveal-hidden]") || style(child).display === "none") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT
      });
      let after = false;
      for (let next = walker.nextNode(); next; next = walker.nextNode()) {
        if (next === node) {
          after = true;
          continue;
        }
        if (!after) continue;
        if (next.nodeType === Node.ELEMENT_NODE) {
          if (isBlock(next)) return true;
          if (next.matches("br,img,svg,canvas,video")) return false;
        } else if (next.nodeValue && (source.code || style(next.parentElement).whiteSpaceCollapse !== "collapse" || /\S/.test(next.nodeValue))) return false;
      }
      return true;
    }
    escape(point, source, end) {
      const outside = outerLineBoxAncestor(point.node.parentElement, source, this.context);
      return outside ? { node: outside, after: end } : point;
    }
    contentPoints({ source, texts, brs }) {
      const bounds = texts.map((node) => {
        const collapse = this.context.style(node.parentElement).whiteSpaceCollapse;
        const preserveSpaces = source.code || ["preserve", "break-spaces", "preserve-spaces"].includes(collapse);
        const preserveBreaks = source.code || ["preserve", "break-spaces", "preserve-breaks"].includes(collapse);
        return {
          node,
          start: 0,
          end: node.length,
          preserveBreaks,
          whitespace: preserveSpaces ? /$^/ : preserveBreaks ? /[\t\f ]/ : /[\t\n\r\f ]/
        };
      });
      while (bounds.length) {
        const first2 = bounds[0];
        while (first2.start < first2.end && first2.whitespace.test(first2.node.data[first2.start])) first2.start += 1;
        if (first2.start < first2.end) break;
        bounds.shift();
      }
      const trimEnd = () => {
        while (bounds.length) {
          const last2 = bounds.at(-1);
          while (last2.end > last2.start && last2.whitespace.test(last2.node.data[last2.end - 1])) last2.end -= 1;
          if (last2.end > last2.start) break;
          bounds.pop();
        }
      };
      trimEnd();
      const terminal = bounds.at(-1);
      let terminalEnd;
      if (terminal?.preserveBreaks && this.atInlineEnd(terminal.node, source)) {
        const newline = terminal.node.data.slice(0, terminal.end).match(/\r\n$|[\r\n]$/)?.[0];
        if (newline) {
          terminal.end -= newline.length;
          terminalEnd = { node: terminal.node, offset: terminal.end };
          trimEnd();
        }
      }
      if (!bounds.length) return void 0;
      const first = bounds[0];
      const last = bounds.at(-1);
      const leading = brs.find((br) => !!(br.compareDocumentPosition(first.node) & Node.DOCUMENT_POSITION_FOLLOWING));
      const trailing = brs.filter((br) => !!(last.node.compareDocumentPosition(br) & Node.DOCUMENT_POSITION_FOLLOWING));
      const start = leading ? { node: leading, after: false } : { node: first.node, offset: first.start };
      const end = !terminalEnd && trailing.length > 1 ? { node: trailing.at(-1), after: false } : terminalEnd ?? { node: last.node, offset: last.end };
      return { start: this.escape(start, source, false), end: this.escape(end, source, true) };
    }
    insert(point, probe) {
      const { node } = point;
      let next = node;
      if ("after" in point) next = point.after ? node.nextSibling : node;
      else if (point.offset === point.node.length) next = node.nextSibling;
      else if (point.offset > 0) {
        const text = point.node;
        const original = text.data;
        const tail = text.splitText(point.offset);
        this.cleanups.push(() => {
          text.data = original;
          tail.remove();
        });
        next = tail;
      }
      node.parentNode.insertBefore(probe, next);
      const display = this.context.style(probe.parentElement).display;
      if (["flex", "inline-flex", "grid", "inline-grid"].includes(display)) {
        throw new Error("text directly inside a flex or grid container is not supported by pptx export; wrap it in an element");
      }
    }
    probe(display) {
      const element = this.context.doc.createElement("span");
      element.style.setProperty("all", "initial", "important");
      for (const [property, value] of Object.entries({
        position: "absolute",
        display,
        width: "0px",
        height: "0px",
        margin: "0px",
        padding: "0px",
        border: "0px",
        visibility: "hidden",
        overflow: "hidden"
      })) element.style.setProperty(property, value, "important");
      this.cleanups.push(() => element.remove());
      return element;
    }
    contentRange({ source }) {
      if (source.range) return source.range.cloneRange();
      const range = this.context.doc.createRange();
      range.setStartBefore(source.nodes[0]);
      range.setEndAfter(source.nodes.at(-1));
      return range;
    }
    measure(pending, guards) {
      const values = (rect) => [rect.left, rect.top, rect.width, rect.height];
      const points = pending.map((entry) => this.contentPoints(entry));
      const empty = pending.map(({ source, noLine }, index) => points[index] ? void 0 : this.context.emptyBox(source, noLine));
      const ranges = pending.map((entry, index) => points[index] ? this.contentRange(entry) : void 0);
      const rangeRects = ranges.map((range) => range && values(range.getBoundingClientRect()));
      const rootRects = guards.map((element) => values(element.getBoundingClientRect()));
      const scrollHeight = this.context.slide.scrollHeight;
      try {
        const pairs = points.map((boundary) => {
          if (!boundary) return void 0;
          const top = this.probe("inline");
          const bottom = this.probe("block");
          this.insert(boundary.end, bottom);
          this.insert(boundary.start, top);
          return { top, bottom };
        });
        if (guards.some((element, index) => values(element.getBoundingClientRect()).some((value, side) => value !== rootRects[index][side])) || ranges.some((range, index) => range && values(range.getBoundingClientRect()).some((value, side) => value !== rangeRects[index][side])) || this.context.slide.scrollHeight !== scrollHeight) {
          throw new Error("PPTX measurement probe changed layout");
        }
        return pending.map(({ rects }, index) => {
          const pair = pairs[index];
          if (!pair) return empty[index];
          if (!pair.top.getClientRects().length || !pair.bottom.getClientRects().length) {
            throw new Error("PPTX measurement probe is not rendered");
          }
          const top = pair.top.getBoundingClientRect().top - this.context.originTop;
          const bottom = pair.bottom.getBoundingClientRect().top - this.context.originTop;
          if (bottom < top) throw new Error("PPTX measurement probe end precedes start");
          const count = lineCount(rects);
          if (!count) throw new Error("PPTX measurement probe found no glyph lines");
          return { top, bottom, linePitchPx: (bottom - top) / count };
        });
      } finally {
        for (const cleanup of this.cleanups.reverse()) cleanup();
      }
    }
  };
  function measureLineBoxes(pending, guards, context) {
    return new LineBoxes(context).measure(pending, guards);
  }

  // src/pptxMeasure.ts
  var MEASURED = "data-peitho-pptx-measured";
  var ERROR = "data-peitho-pptx-measure-error";
  var REVEAL_HIDDEN = "[data-reveal-hidden]";
  var PARAGRAPH = "p,h1,h2,h3,h4,h5,h6,pre,figcaption,td,th";
  var BLOCK = `${PARAGRAPH},ul,ol,li,blockquote,table,thead,tbody,tfoot,tr,div,figure`;
  var CELL_PADDING_ROUNDING_PX = 1 / 32;
  var SIDES = ["Left", "Top", "Right", "Bottom"];
  var MeasurementError = class extends Error {
  };
  function message(error) {
    return error instanceof Error ? error.message : String(error);
  }
  function terminalError(doc) {
    return doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-pptx-error");
  }
  async function measurePptx(doc = document, { timeoutMs = 3e4 } = {}) {
    const cleanups = [];
    doc.documentElement.removeAttribute(MEASURED);
    try {
      const prior = terminalError(doc);
      if (prior !== null) throw new Error(prior);
      if (!Number.isFinite(timeoutMs) || timeoutMs <= 0) {
        throw new Error("Invalid PPTX timeoutMs: expected a finite number greater than 0");
      }
      const win = doc.defaultView;
      if (!win) throw new Error("PPTX measurement requires a document with a defaultView");
      const slides = Array.from(doc.querySelectorAll("section.peitho-slide"));
      for (const slide of slides) {
        for (const image of slide.querySelectorAll("img")) image.setAttribute("loading", "eager");
      }
      doc.documentElement.getBoundingClientRect();
      await Promise.all([
        waitForPptxFonts(doc, win, timeoutMs, cleanups),
        ...slides.map((slide) => waitForImages(slide, cleanups, {
          errorMessage: (src) => `Unable to load image ${src}`,
          timeout: { ms: timeoutMs, errorMessage: (src) => `Image ${src} timed out after ${timeoutMs}ms` }
        }))
      ]);
      const measurement = new Measurement(doc, win).read();
      const error = terminalError(doc);
      if (error !== null) throw new Error(error);
      const json = JSON.stringify(measurement);
      doc.documentElement.setAttribute(MEASURED, "true");
      return json;
    } catch (error) {
      if (!doc.documentElement.hasAttribute(ERROR)) doc.documentElement.setAttribute(ERROR, message(error));
      throw error;
    } finally {
      for (const cleanup of cleanups) cleanup();
    }
  }
  async function waitForPptxFonts(doc, win, timeoutMs, cleanups) {
    if (!doc.fonts) throw new Error("PPTX measurement requires document.fonts");
    let timer;
    const cleanup = () => win.clearTimeout(timer);
    cleanups.push(cleanup);
    try {
      await Promise.race([
        doc.fonts.ready,
        new Promise((_, reject) => {
          timer = win.setTimeout(() => {
            reject(new Error(`document.fonts.ready timed out after ${timeoutMs}ms`));
          }, timeoutMs);
        })
      ]);
    } finally {
      cleanup();
    }
  }
  function fragmentMarker(comment) {
    const marker = comment.data.match(/^peitho-frag(?: (\S+))?$/);
    if (!marker && comment.data.startsWith("peitho-frag")) {
      throw new Error(`Malformed PPTX fragment comment: ${JSON.stringify(comment.data)}`);
    }
    return marker;
  }
  function px(raw, property) {
    if (!/^-?(?:\d+(?:\.\d*)?|\.\d+)(?:px)?$/.test(raw.trim())) {
      throw new Error(`Unable to measure ${property}: expected CSS pixels, got ${JSON.stringify(raw)}`);
    }
    const value = Number.parseFloat(raw);
    if (!Number.isFinite(value)) throw new Error(`Non-finite ${property}: ${raw}`);
    return value;
  }
  function union(rects) {
    if (!rects.length) return { x: 0, y: 0, w: 0, h: 0 };
    const x = Math.min(...rects.map((rect) => rect.x));
    const y = Math.min(...rects.map((rect) => rect.y));
    return {
      x,
      y,
      w: Math.max(...rects.map((rect) => rect.x + rect.w)) - x,
      h: Math.max(...rects.map((rect) => rect.y + rect.h)) - y
    };
  }
  var Measurement = class {
    constructor(doc, win) {
      this.doc = doc;
      this.win = win;
    }
    doc;
    win;
    styles = /* @__PURE__ */ new Map();
    colors = /* @__PURE__ */ new Map();
    normalLineHeights = /* @__PURE__ */ new Map();
    collectedFragments = /* @__PURE__ */ new Set();
    colorContext;
    slide;
    origin;
    context = "PPTX";
    within(label, read) {
      const parent = this.context;
      this.context += ` ${label}`;
      try {
        return read();
      } catch (error) {
        if (error instanceof MeasurementError) throw error;
        throw new MeasurementError(`${this.context}: ${message(error)}`);
      } finally {
        this.context = parent;
      }
    }
    style(element) {
      let style = this.styles.get(element);
      if (!style) {
        style = this.win.getComputedStyle(element);
        this.styles.set(element, style);
      }
      return style;
    }
    read() {
      const node = this.doc.getElementById("peitho-pptx-pages");
      if (!node) throw new Error("Missing Rust page records: script#peitho-pptx-pages");
      let records;
      try {
        records = JSON.parse(node.textContent ?? "");
      } catch (error) {
        throw new Error(`Unable to parse Rust PPTX page records: ${message(error)}`);
      }
      if (!Array.isArray(records) || records.some((record) => !record || typeof record !== "object" || typeof record.key !== "string" || !record.key.trim() || !Number.isSafeInteger(record.step) || record.step < 0)) {
        throw new Error("Invalid Rust PPTX page records: expected an array of {key: string, step: non-negative safe integer}");
      }
      const sections = Array.from(this.doc.querySelectorAll("section.peitho-slide"));
      if (sections.length !== records.length) {
        throw new Error(`PPTX slide section count: expected ${records.length}, found ${sections.length}`);
      }
      for (const section of sections) {
        if (!records.some((record) => this.matchesPage(section, record))) {
          throw new Error(`PPTX slide section ${JSON.stringify(section.getAttribute("data-slide-key"))} step ${section.getAttribute("data-peitho-step")} matches no Rust page record`);
        }
      }
      const root = this.style(this.doc.documentElement);
      return {
        canvas: {
          w: px(root.getPropertyValue("--peitho-canvas-width"), "logical canvas width"),
          h: px(root.getPropertyValue("--peitho-canvas-height"), "logical canvas height")
        },
        pages: records.map((record) => this.page(record))
      };
    }
    matchesPage(section, record) {
      return section.getAttribute("data-slide-key") === record.key && section.getAttribute("data-peitho-step") === String(record.step);
    }
    page(record) {
      return this.within(`page ${record.key} step ${record.step}`, () => {
        const matches = Array.from(this.doc.querySelectorAll("section.peitho-slide")).filter((section) => this.matchesPage(section, record));
        if (matches.length !== 1) {
          throw new Error(`expected one slide section, found ${matches.length}`);
        }
        this.slide = matches[0];
        this.origin = this.slide.getBoundingClientRect();
        this.collectedFragments.clear();
        const slots = /* @__PURE__ */ new Map();
        for (const element of this.slide.querySelectorAll("[data-peitho-slot]")) {
          const name = element.getAttribute("data-peitho-slot");
          const roots = slots.get(name) ?? [];
          roots.push(element);
          slots.set(name, roots);
        }
        const measuredSlots = Array.from(slots, ([name, roots]) => this.slot(name, roots));
        this.checkFragmentsCollected();
        return { key: record.key, step: record.step, slots: measuredSlots, pageNumber: this.pageNumber() };
      });
    }
    checkFragmentsCollected() {
      const walker = this.doc.createTreeWalker(this.slide, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
      let current = this.slide;
      while (current) {
        const element = current.nodeType === Node.ELEMENT_NODE ? current : current.parentElement;
        const annotation = current.nodeType === Node.COMMENT_NODE ? fragmentMarker(current) !== null : element?.hasAttribute("data-peitho-frag");
        if (annotation && !element?.closest(REVEAL_HIDDEN) && !this.collectedFragments.has(current)) {
          throw new Error(`Uncollected PPTX fragment: ${current.nodeType === Node.COMMENT_NODE ? current.data : element?.getAttribute("data-peitho-frag")}`);
        }
        current = walker.nextNode();
      }
    }
    slot(name, roots) {
      return this.within(`slot ${name}`, () => {
        const accepts = roots[0].getAttribute("data-peitho-accepts");
        if (!accepts || roots.some((root) => root.getAttribute("data-peitho-accepts") !== accepts)) {
          throw new Error("missing or inconsistent data-peitho-accepts");
        }
        if (!["inline", "blocks", "text", "list", "code", "image"].includes(accepts)) {
          throw new Error(`unsupported data-peitho-accepts ${JSON.stringify(accepts)}`);
        }
        const sources = /* @__PURE__ */ new Map();
        const source = (id) => {
          let value = sources.get(id);
          if (!value) {
            value = { id, roots: [], ranges: [] };
            sources.set(id, value);
          }
          return value;
        };
        for (const root of roots) {
          const walker = this.doc.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
          let current = root;
          let boundary = null;
          let id = null;
          const endRange = (end) => {
            if (!boundary || id === null || boundary.parentElement?.closest(REVEAL_HIDDEN)) return;
            const range = this.doc.createRange();
            range.setStartAfter(boundary);
            if (end) range.setEndBefore(end);
            else range.setEnd(root, root.childNodes.length);
            source(id).ranges.push(range);
          };
          while (current) {
            if (current.nodeType === Node.ELEMENT_NODE) {
              const element = current;
              const fragmentId = element.getAttribute("data-peitho-frag");
              if (fragmentId !== null && !element.closest(REVEAL_HIDDEN)) {
                this.collectedFragments.add(element);
                const ancestors = source(fragmentId).roots;
                if (!ancestors.some((ancestor) => ancestor.contains(element))) ancestors.push(element);
              }
            } else {
              const marker = fragmentMarker(current);
              if (marker) {
                this.collectedFragments.add(current);
                endRange(current);
                boundary = current;
                id = marker[1] ?? null;
              }
            }
            current = walker.nextNode();
          }
          endRange();
        }
        return {
          name,
          frame: union(roots.flatMap((root) => {
            if (!root.getClientRects().length) return [];
            const rect = accepts === "inline" ? this.inlineFrame(root) : this.rect(root);
            return rect.w === 0 || rect.h === 0 ? [] : [rect];
          })),
          fragments: Array.from(sources.values(), (fragment) => this.fragment(fragment))
        };
      });
    }
    rect(element) {
      return this.relative(element.getBoundingClientRect());
    }
    relative(rect) {
      const values = [rect.left, rect.top, rect.width, rect.height];
      if (values.some((value) => !Number.isFinite(value))) throw new Error("Non-finite PPTX DOM rectangle");
      return { x: rect.left - this.origin.left, y: rect.top - this.origin.top, w: rect.width, h: rect.height };
    }
    inlineFrame(element) {
      let block = element.parentElement;
      while (block && block !== this.slide && (this.style(block).display.startsWith("inline") || this.style(block).display === "contents")) {
        block = block.parentElement;
      }
      if (!block || !this.slide.contains(block)) {
        throw new Error("Inline PPTX slot has no block ancestor inside its slide");
      }
      return this.contentBox(block);
    }
    contentBox(element) {
      const rect = this.rect(element);
      const style = this.style(element);
      const inset = SIDES.map((side) => px(style[`border${side}Width`], `border-${side} width`) + px(style[`padding${side}`], `padding-${side}`));
      return {
        x: rect.x + inset[0],
        y: rect.y + inset[1],
        w: Math.max(0, rect.w - inset[0] - inset[2]),
        h: Math.max(0, rect.h - inset[1] - inset[3])
      };
    }
    fragment(source) {
      return this.within(`fragment ${source.id}`, () => {
        const guards = source.roots.length ? source.roots : Array.from(new Set(source.ranges.map((range) => {
          const node = range.commonAncestorContainer;
          const element2 = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
          return element2.closest("[data-peitho-slot]");
        })));
        const walker = new TextMeasurement(this, guards);
        const first = source.roots[0] ?? source.ranges[0]?.startContainer;
        const element = first.nodeType === Node.ELEMENT_NODE ? first : first.parentElement;
        const raster = source.roots.some((root) => root.hasAttribute("data-peitho-pptx-raster"));
        let content;
        if (raster) content = { kind: "raster" };
        else if (source.roots.length === 1 && element.matches("table")) {
          content = this.table(element, walker);
        } else if (source.roots.length && source.roots.every((root) => root.matches("img") || root.querySelector("img"))) {
          const images = source.roots.flatMap((root) => root.matches("img") ? [root] : Array.from(root.querySelectorAll("img")));
          if (images.length !== 1) {
            throw new Error(`expected exactly one picture img, found ${images.length}`);
          }
          const src = images[0].getAttribute("src");
          if (src === null) throw new Error("picture img is missing src");
          content = { kind: "picture", src };
        } else {
          content = { kind: "text", paragraphs: walker.read(source) };
        }
        const rects = source.roots.map((root) => this.rect(root));
        for (const range of source.ranges) {
          const geometry = walker.rangeGeometry.get(range);
          const boxes = geometry.rects;
          const bounds = union(boxes.map((rect2) => this.relative(rect2)));
          rects.push(boxes.some((rect2) => rect2.height > 0) ? { ...bounds, y: geometry.top, h: geometry.bottom - geometry.top } : bounds);
        }
        const rect = union(rects);
        if (content.kind === "text") walker.place(rect);
        const hidden = walker.unpainted || source.roots.some((root) => !this.painted(root));
        return {
          id: source.id,
          rect: hidden ? { x: 0, y: 0, w: 0, h: 0 } : rect,
          box: source.ranges.length || source.roots.length !== 1 ? this.emptyBox() : this.box(element),
          content,
          decorations: raster ? [] : this.decorations(source)
        };
      });
    }
    emptyBox() {
      return { fill: null, border: null, radiusPx: 0, ownership: "shape" };
    }
    table(table, walker) {
      const rows = Array.from(table.rows);
      const content = {
        kind: "table",
        columns: Array.from(rows[0]?.cells ?? [], (cell) => cell.getBoundingClientRect().width),
        rows: rows.map((row) => ({
          heightPx: row.getBoundingClientRect().height,
          cells: Array.from(row.cells, (cell) => {
            const style = this.style(cell);
            return {
              rect: this.rect(cell),
              padding: {
                l: px(style.paddingLeft, "cell padding-left"),
                t: px(style.paddingTop, "cell padding-top"),
                r: px(style.paddingRight, "cell padding-right"),
                b: px(style.paddingBottom, "cell padding-bottom")
              },
              fill: this.fill(cell),
              borders: this.borders(cell),
              paragraphs: walker.cell(cell)
            };
          })
        }))
      };
      walker.finish();
      return content;
    }
    opacity(element) {
      let opacity = 1;
      for (let current = element; current; current = current.parentElement) {
        opacity *= Number(this.style(current).opacity);
      }
      if (!Number.isFinite(opacity)) throw new Error("Unable to measure effective CSS opacity");
      return opacity;
    }
    painted(element) {
      for (let current = element; current; current = current.parentElement) {
        const style = this.style(current);
        if (style.display === "none" || style.contentVisibility === "hidden") return false;
      }
      return !["hidden", "collapse"].includes(this.style(element).visibility) && this.opacity(element) > 0;
    }
    /** The only CSS color conversion seam: rasterize into the default sRGB canvas. */
    color(raw, opacity = 1) {
      let color = this.colors.get(raw);
      if (!color) {
        if (!this.colorContext) {
          const canvas = this.doc.createElement("canvas");
          canvas.width = canvas.height = 1;
          this.colorContext = canvas.getContext("2d", { willReadFrequently: true }) ?? void 0;
          if (!this.colorContext) throw new Error("PPTX color normalization requires a 2d canvas context");
        }
        const context = this.colorContext;
        const paint = (value) => {
          context.fillStyle = "#010203";
          context.fillStyle = value;
          const first = context.fillStyle;
          context.fillStyle = "#030201";
          context.fillStyle = value;
          if (!value.trim() || first !== context.fillStyle) {
            throw new Error(`Unable to normalize PPTX color ${JSON.stringify(raw)}`);
          }
          context.clearRect(0, 0, 1, 1);
          context.fillRect(0, 0, 1, 1);
        };
        paint(raw);
        const a = context.getImageData(0, 0, 1, 1).data[3];
        paint(`rgb(from ${raw} r g b / 1)`);
        const [r, g, b] = context.getImageData(0, 0, 1, 1).data;
        color = { r, g, b, a: a / 255 };
        this.colors.set(raw, color);
      }
      return { ...color, a: color.a * opacity };
    }
    fill(element) {
      const style = this.style(element);
      if (style.backgroundImage !== "none") return null;
      const color = this.color(style.backgroundColor, this.opacity(element));
      return color.a > 0 ? color : null;
    }
    borders(element) {
      const style = this.style(element);
      return SIDES.map((side) => {
        const width = px(style[`border${side}Width`], `border-${side} width`);
        if (width <= 0 || style[`border${side}Style`] !== "solid") return null;
        return { widthPx: width, color: this.color(style[`border${side}Color`], this.opacity(element)) };
      });
    }
    box(element) {
      const style = this.style(element);
      const borders = this.borders(element);
      const uniform = borders.every((border) => JSON.stringify(border) === JSON.stringify(borders[0]));
      const radii = [
        style.borderTopLeftRadius,
        style.borderTopRightRadius,
        style.borderBottomRightRadius,
        style.borderBottomLeftRadius
      ];
      const radius = /^\d+(?:\.\d+)?px$/.test(radii[0]) ? px(radii[0], "box radius") : null;
      const solidSides = SIDES.every((side) => px(style[`border${side}Width`], "box border width") === 0 || style[`border${side}Style`] === "solid");
      return {
        fill: this.fill(element),
        border: uniform ? borders[0] : null,
        radiusPx: radius ?? 0,
        ownership: style.backgroundImage === "none" && style.boxShadow === "none" && radius !== null && radii.every((value) => value === radii[0]) && solidSides && (uniform || radius === 0) ? "shape" : "background"
      };
    }
    /** stepState's zero-blur inset emphasis marker is itself a solid rectangle. */
    codeMarker(element) {
      if (!element.matches(".code-line")) return null;
      const style = this.style(element);
      if (style.backgroundImage !== "none" || [
        style.borderTopLeftRadius,
        style.borderTopRightRadius,
        style.borderBottomLeftRadius,
        style.borderBottomRightRadius
      ].some((radius) => radius !== "0px")) return null;
      const shadow = style.boxShadow.replace(/^inset\s+/, "").replace(/\s+inset$/, "");
      if (shadow === style.boxShadow) return null;
      const match = shadow.match(/^(.*?) (-?[\d.]+)px (-?[\d.]+)px ([\d.]+)px (-?[\d.]+)px$/);
      if (!match || Number(match[3]) !== 0 || Number(match[4]) !== 0 || Number(match[5]) !== 0) return null;
      const width = Number(match[2]);
      if (!Number.isFinite(width) || width === 0) return null;
      const rect = this.rect(element);
      return {
        rect: { ...rect, x: rect.x + (width < 0 ? rect.w + width : 0), w: Math.min(Math.abs(width), rect.w) },
        fill: this.color(match[1], this.opacity(element)),
        border: null
      };
    }
    decorations(source) {
      const decorations = [];
      const push = (decoration) => {
        if (decoration.rect.w <= 0 || decoration.rect.h <= 0) return;
        decorations.push(decoration);
      };
      const seen = /* @__PURE__ */ new Set();
      const ownRoot = source.roots.length === 1 ? source.roots[0] : null;
      const visit = (element) => {
        if (seen.has(element) || element.closest(REVEAL_HIDDEN) || !this.painted(element)) return;
        seen.add(element);
        const style = this.style(element);
        const box = this.box(element);
        const marker = this.codeMarker(element);
        const rect = this.rect(element);
        const inline = style.display === "inline" || style.display === "inline-block" && !element.matches(".code-line");
        if (!inline && !element.matches("td,th") && (box.ownership === "shape" && box.radiusPx === 0 || marker !== null)) {
          if (element !== ownRoot && (box.fill || box.border)) push({ rect, fill: box.fill, border: box.border });
          if (marker) push(marker);
          const borders = this.borders(element);
          if (!box.border) borders.forEach((border, index) => {
            if (!border) return;
            const vertical = index === 0 || index === 2;
            push({
              rect: {
                x: rect.x + (index === 2 ? rect.w - border.widthPx : 0),
                y: rect.y + (index === 3 ? rect.h - border.widthPx : 0),
                w: vertical ? border.widthPx : rect.w,
                h: vertical ? rect.h : border.widthPx
              },
              fill: border.color,
              border: null
            });
          });
        }
        for (const child of element.children) visit(child);
      };
      source.roots.forEach(visit);
      return decorations;
    }
    runStyle(element, override, paragraph) {
      const style = override ?? this.style(element);
      let underline = false;
      let strike = false;
      let baselineShift = "none";
      let highlight = null;
      for (let current = element; current; current = current.parentElement) {
        const inherited = current === element ? style : this.style(current);
        underline ||= inherited.textDecorationLine.includes("underline");
        strike ||= inherited.textDecorationLine.includes("line-through");
        if (baselineShift === "none" && ["super", "sub"].includes(inherited.verticalAlign)) {
          baselineShift = inherited.verticalAlign;
        }
        if (!highlight && paragraph && current !== paragraph && paragraph.contains(current) && ["inline", "inline-block"].includes(inherited.display) && !current.matches(".code-line")) {
          highlight = this.fill(current);
        }
        if (current === this.slide) break;
      }
      return {
        fontFamily: style.fontFamily,
        sizePx: px(style.fontSize, "run font-size"),
        color: this.color(style.color, this.opacity(element)),
        bold: style.fontWeight === "bold" || Number.parseFloat(style.fontWeight) >= 600,
        italic: /^(italic|oblique)/.test(style.fontStyle),
        underline,
        strike,
        letterSpacingPx: style.letterSpacing === "normal" ? 0 : px(style.letterSpacing, "letter-spacing"),
        baselineShift,
        highlight
      };
    }
    lineHeight(element) {
      const style = this.style(element);
      if (style.lineHeight !== "normal") return px(style.lineHeight, "paragraph line-height");
      const font = {
        fontFamily: style.fontFamily,
        fontSize: style.fontSize,
        fontWeight: style.fontWeight,
        fontStyle: style.fontStyle,
        fontStretch: style.fontStretch,
        fontVariant: style.fontVariant,
        fontFeatureSettings: style.fontFeatureSettings,
        fontVariationSettings: style.fontVariationSettings,
        fontOpticalSizing: style.fontOpticalSizing,
        fontSizeAdjust: style.fontSizeAdjust
      };
      const key = JSON.stringify(font);
      const cached = this.normalLineHeights.get(key);
      if (cached !== void 0) return cached;
      const probe = this.doc.createElement("div");
      Object.assign(probe.style, font, {
        position: "absolute",
        visibility: "hidden",
        width: "max-content",
        margin: "0",
        padding: "0",
        border: "0",
        lineHeight: "normal"
      });
      probe.textContent = "\u200B";
      this.doc.body.append(probe);
      try {
        const height = probe.getBoundingClientRect().height;
        this.normalLineHeights.set(key, height);
        return height;
      } finally {
        probe.remove();
      }
    }
    isBlock(element) {
      const display = this.style(element).display;
      return !display.startsWith("inline") && /^(block|flow-root|list-item|table|flex|grid)(?:$|[ -])/.test(display);
    }
    blockContainer(element) {
      for (let current = element; current; current = current.parentElement) {
        if (this.isBlock(current) || current === this.slide) return current;
      }
      throw new Error("PPTX paragraph has no block container");
    }
    measureLines(pending, guards) {
      return measureLineBoxes(pending.map((entry, index) => ({
        ...entry,
        noLine: !entry.paragraph.runs.length && entry.paragraph.list !== null && !entry.paragraph.list.continuation && pending[index + 1]?.paragraph.level > entry.paragraph.level
      })), guards, {
        doc: this.doc,
        slide: this.slide,
        originTop: this.origin.top,
        style: (element) => this.style(element),
        isBlock: (element) => this.isBlock(element),
        blockContainer: (element) => this.blockContainer(element),
        emptyBox: (source, noLine) => {
          const content = this.contentBox(source.element);
          return { top: content.y, bottom: content.y + (noLine ? 0 : content.h), linePitchPx: this.lineHeight(source.element) };
        }
      });
    }
    paragraph(source, runs, rects) {
      const style = this.style(source.element);
      const align = style.textAlign === "start" ? "left" : style.textAlign === "end" ? "right" : style.textAlign;
      if (!["left", "right", "center", "justify"].includes(align)) {
        throw new Error(`Unsupported computed PPTX text-align: ${JSON.stringify(style.textAlign)}`);
      }
      const left = source.range && rects.length ? Math.min(...rects.map((rect) => rect.left)) - this.origin.left : this.contentBox(source.element).x;
      return {
        align,
        level: 0,
        list: null,
        marginLeftPx: left,
        spaceBeforePx: 0,
        linePitchPx: 0,
        runs
      };
    }
    pageNumber() {
      const number = this.slide.getAttribute("data-peitho-page-number");
      if (number === null || !number.trim()) return null;
      const total = this.slide.getAttribute("data-peitho-page-total");
      const candidates = [];
      for (const pseudo of ["::before", "::after"]) {
        const style = this.win.getComputedStyle(this.slide, pseudo);
        if (style.position !== "absolute" || !this.painted(this.slide) || style.display === "none" || ["hidden", "collapse"].includes(style.visibility) || Number(style.opacity) === 0) continue;
        if (this.style(this.slide).position === "static") continue;
        if ([style.transform, style.translate, style.rotate, style.scale].some((value) => value && value !== "none")) continue;
        const values = [style.left, style.top, style.width, style.height];
        if (values.some((value) => !/^-?(?:\d+(?:\.\d*)?|\.\d+)px$/.test(value))) continue;
        const text = quotedContent(style.content);
        if (text === null || !hasNumericToken(text, number) || total !== null && !hasNumericToken(text, total)) continue;
        const [left, top, width, height] = values.map((value) => px(value, "page number geometry"));
        const extras = SIDES.map((side) => px(style[`padding${side}`], "page number padding") + px(style[`border${side}Width`], "page number border"));
        const run = this.runStyle(this.slide, style);
        run.color = this.color(style.color, this.opacity(this.slide) * Number(style.opacity));
        candidates.push({
          text,
          rect: {
            x: px(this.style(this.slide).borderLeftWidth, "slide border-left") + left + px(style.marginLeft, "page number margin-left"),
            y: px(this.style(this.slide).borderTopWidth, "slide border-top") + top + px(style.marginTop, "page number margin-top"),
            w: width + (style.boxSizing === "border-box" ? 0 : extras[0] + extras[2]),
            h: height + (style.boxSizing === "border-box" ? 0 : extras[1] + extras[3])
          },
          style: run
        });
      }
      return candidates.length === 1 ? candidates[0] : null;
    }
  };
  function hasNumericToken(text, value) {
    return /^\d+$/.test(value) && (text.match(/\d+/g)?.includes(value) ?? false);
  }
  function quotedContent(content) {
    let rest = content.trim();
    let result = "";
    if (!rest) return null;
    while (rest) {
      const match = rest.match(/^(["'])((?:\\[\s\S]|(?!\1)[^\\])*)\1/);
      if (!match) return null;
      result += match[2].replace(
        /\\([\da-f]{1,6})(?:\r\n|[\t\n\f\r ])?|\\(?:\r\n|[\n\r\f])|\\([\s\S])/gi,
        (_, hex, escaped) => hex ? String.fromCodePoint(Math.min(Number.parseInt(hex, 16) || 65533, 1114111)) : escaped ?? ""
      );
      rest = rest.slice(match[0].length).trimStart();
    }
    return result;
  }
  var RunBuilder = class {
    runs = [];
    breaks = 0;
    terminal = null;
    space = null;
    push(text, style, href) {
      if (!text) return;
      if (this.space && this.runs.length && !this.breaks) this.runs.push({ ...this.space, text: " ", breakBefore: 0 });
      this.space = null;
      this.runs.push({ text, style, href, breakBefore: this.breaks });
      this.breaks = 0;
      this.terminal = null;
    }
    collapse(text, style, href) {
      const collapsed = text.replace(/[\t\n\r\f ]+/g, " ");
      if (collapsed.startsWith(" ") && this.runs.length && !this.breaks) this.space = { style, href };
      this.push(collapsed.replace(/^ | $/g, ""), style, href);
      if (collapsed.endsWith(" ")) this.space = { style, href };
    }
    lineBreak(kind) {
      this.breaks += 1;
      this.space = null;
      this.terminal = kind;
    }
    text(text, style, href, collapse, code) {
      if (code || ["preserve", "break-spaces", "preserve-breaks"].includes(collapse)) {
        text.split(/\r\n|[\n\r]/).forEach((part, index) => {
          if (index) this.lineBreak("text");
          if (collapse === "preserve-breaks" && !code) this.collapse(part, style, href);
          else this.push(part, style, href);
        });
      } else if (collapse === "preserve-spaces") this.push(text.replace(/\r\n|[\t\n\r\f]/g, " "), style, href);
      else this.collapse(text, style, href);
    }
    finish(style, code) {
      if (this.breaks && (this.terminal === "br" || code && this.terminal === "text")) this.breaks -= 1;
      if (this.breaks) this.runs.push({ text: "", style: style(), href: null, breakBefore: this.breaks });
      const merged = [];
      for (const run of this.runs) {
        const previous = merged.at(-1);
        if (previous && run.breakBefore === 0 && run.href === previous.href && JSON.stringify(run.style) === JSON.stringify(previous.style)) previous.text += run.text;
        else merged.push(run);
      }
      return merged;
    }
  };
  var TextMeasurement = class {
    constructor(measurement, guards) {
      this.measurement = measurement;
      this.guards = guards;
    }
    measurement;
    guards;
    unpainted = false;
    rangeGeometry = /* @__PURE__ */ new Map();
    paragraphs = [];
    itemCounts = /* @__PURE__ */ new Map();
    startedLists = /* @__PURE__ */ new Set();
    pending = [];
    root;
    read(source) {
      for (const root of source.roots) {
        this.root = root;
        this.block(root);
      }
      for (const range of source.ranges) {
        const container = range.commonAncestorContainer;
        const element = container.nodeType === Node.ELEMENT_NODE ? container : container.parentElement;
        this.root = element;
        const nodes = Array.from(element.childNodes).filter((node) => range.intersectsNode(node));
        this.add({ element, nodes, range, code: false });
      }
      this.finish();
      return this.paragraphs;
    }
    cell(element) {
      this.add({ element, nodes: Array.from(element.childNodes), code: false }, false);
      const rect = this.measurement.rect(element);
      const style = this.measurement.style(element);
      this.pending.at(-1).origin = {
        x: rect.x + px(style.paddingLeft, "cell padding-left"),
        y: rect.y + px(style.paddingTop, "cell padding-top")
      };
      return [this.paragraphs.at(-1)];
    }
    finish() {
      const boxes = this.measurement.measureLines(this.pending, this.guards);
      let previous;
      for (const [index, entry] of this.pending.entries()) {
        const { paragraph, origin, source } = entry;
        const { top, bottom, linePitchPx } = boxes[index];
        paragraph.linePitchPx = linePitchPx;
        const gap = top - (origin?.y ?? previous ?? 0);
        paragraph.spaceBeforePx = origin && gap < 0 && gap > -CELL_PADDING_ROUNDING_PX ? 0 : gap;
        if (origin) paragraph.marginLeftPx -= origin.x;
        previous = origin ? void 0 : bottom;
        if (source.range) Object.assign(this.rangeGeometry.get(source.range), { top, bottom });
      }
    }
    /** Apply the final fragment union after every probe has been removed. */
    place(origin) {
      for (const [index, paragraph] of this.paragraphs.entries()) {
        paragraph.marginLeftPx -= origin.x;
        if (index === 0) paragraph.spaceBeforePx -= origin.y;
      }
    }
    block(element) {
      if (element.closest(REVEAL_HIDDEN)) return;
      if (!this.measurement.painted(element)) this.unpainted = true;
      if (element.matches(PARAGRAPH)) {
        this.add({ element, nodes: Array.from(element.childNodes), code: element.matches("pre") });
        return;
      }
      const inline = [];
      const flush = () => {
        if (!inline.length) return;
        if (inline.some((node) => node.nodeType === Node.ELEMENT_NODE || /\S/.test(node.nodeValue ?? ""))) {
          this.add({ element, nodes: inline.splice(0), code: false });
        } else inline.length = 0;
      };
      for (const node of element.childNodes) {
        if (node.nodeType === Node.COMMENT_NODE) continue;
        if (node.nodeType === Node.ELEMENT_NODE && (node.matches(BLOCK) || this.measurement.isBlock(node))) {
          flush();
          if (node.matches("ol,ul") && element.matches("li") && !this.itemCounts.has(element)) {
            this.add({ element, nodes: [], code: false });
          }
          this.block(node);
        } else inline.push(node);
      }
      flush();
      if (element.matches("li") && !this.itemCounts.has(element)) this.add({ element, nodes: [], code: false });
      else if (!element.matches(BLOCK) && element.childNodes.length === 0) this.add({ element, nodes: [], code: false });
    }
    readRuns(source) {
      const builder = new RunBuilder();
      const rects = [];
      const excluded = [];
      const breakRects = [];
      const texts = [];
      const brs = [];
      let revealSkipped = false;
      const boundary = this.measurement.blockContainer(source.element);
      const style = (element) => this.measurement.runStyle(element, void 0, boundary);
      const visit = (node) => {
        if (source.range && !source.range.intersectsNode(node)) return;
        const element = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
        if (element.closest(REVEAL_HIDDEN)) {
          revealSkipped = true;
          return;
        }
        if (node.nodeType === Node.ELEMENT_NODE) {
          if (element.matches("br")) {
            brs.push(element);
            builder.lineBreak("br");
            const range = element.ownerDocument.createRange();
            range.selectNode(element);
            breakRects.push(...Array.from(range.getClientRects()));
          }
          for (const child of element.childNodes) visit(child);
        } else if (node.nodeType === Node.TEXT_NODE) {
          if (!this.measurement.painted(element)) {
            this.unpainted = true;
            return;
          }
          if (node.nodeValue) texts.push(node);
          const range = node.ownerDocument.createRange();
          range.selectNodeContents(node);
          const runStyle = style(element);
          const target = outerLineBoxAncestor(element, source, this.measurement, true) ? excluded : rects;
          target.push(...Array.from(range.getClientRects()));
          builder.text(
            node.nodeValue ?? "",
            runStyle,
            element.closest("a[href]")?.getAttribute("href") ?? null,
            this.measurement.style(element).whiteSpaceCollapse,
            source.code
          );
        }
      };
      source.nodes.forEach(visit);
      if (!rects.some((rect) => rect.width > 0 && rect.height > 0)) rects.push(...excluded);
      rects.push(...breakRects);
      return { runs: builder.finish(() => style(source.element), source.code), rects, texts, brs, revealSkipped };
    }
    add(source, listOwnership = true) {
      if (this.measurement.style(source.element).direction === "rtl") {
        throw new Error("right-to-left text is not supported by pptx export yet");
      }
      const { runs, rects, texts, brs, revealSkipped } = this.readRuns(source);
      const paragraph = this.measurement.paragraph(source, runs, rects);
      if (source.range) this.rangeGeometry.set(source.range, {
        rects: revealSkipped ? rects : Array.from(source.range.getClientRects()),
        top: 0,
        bottom: 0
      });
      this.pending.push({ source, paragraph, rects, texts, brs });
      if (listOwnership) this.assignList(paragraph, source.element);
      this.paragraphs.push(paragraph);
    }
    assignList(paragraph, element) {
      const item = this.closestWithinFragment(element, "li");
      const list = item?.parentElement;
      if (!item || !list?.matches("ol,ul") || !this.root.contains(list) && item !== this.root) return;
      const count = this.itemCounts.get(item) ?? 0;
      const ordered = list.matches("ol");
      const start = ordered && !this.startedLists.has(list) ? ordinal(item, list) : null;
      this.startedLists.add(list);
      let level = 0;
      for (let parent = item === this.root ? null : item.parentElement; parent && this.root.contains(parent); parent = parent.parentElement) {
        if (parent.matches("li")) level += 1;
        if (parent === this.root) break;
      }
      paragraph.level = level;
      paragraph.list = {
        ordered,
        start,
        continuation: count > 0,
        hangingPx: px(this.measurement.style(list).paddingInlineStart, "list padding-inline-start")
      };
      this.itemCounts.set(item, count + 1);
    }
    closestWithinFragment(element, selector) {
      for (let current = element; current && this.root.contains(current); current = current.parentElement) {
        if (current.matches(selector)) return current;
        if (current === this.root) break;
      }
      return null;
    }
  };
  function ordinal(item, list) {
    const items = Array.from(list.children).filter((element) => element.matches("li"));
    const increment = list.reversed ? -1 : 1;
    let value = list.hasAttribute("start") ? list.start : list.reversed ? items.length : 1;
    for (const sibling of items) {
      if (sibling.hasAttribute("value")) value = sibling.value;
      if (sibling === item) return value;
      value += increment;
    }
    throw new Error("Unable to measure list ordinal: item is absent from its list");
  }
  return __toCommonJS(pptxMeasure_exports);
})();
