"use strict";
var PeithoExportMeasure = (() => {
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

  // src/exportMeasure.ts
  var exportMeasure_exports = {};
  __export(exportMeasure_exports, {
    isolateExportRaster: () => isolateExportRaster,
    measureExport: () => measureExport,
    prepareExportBackground: () => prepareExportBackground,
    restoreExportRaster: () => restoreExportRaster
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

  // src/exportLineBoxes.ts
  var NON_TEXT = "svg,canvas,video,audio,iframe,object,embed,input,select,textarea,button,progress,meter,img,picture";
  function hasDisplacedInlineAncestor(element, source, context) {
    for (let parent = element; parent && parent !== source.element; parent = parent.parentElement) {
      const style = context.style(parent);
      const transformed = [style.transform, style.translate, style.rotate, style.scale].some((value) => value && value !== "none");
      if (style.position !== "static" || style.display !== "inline" || style.verticalAlign !== "baseline" || transformed) return true;
    }
    return false;
  }
  function containsGlyphMidpoint(anchor, glyph) {
    const midpoint = glyph.top + glyph.height / 2;
    return midpoint >= anchor.top && midpoint <= anchor.bottom;
  }
  function lineGroups(rects) {
    const lines = [];
    for (const rect of rects.filter((rect2) => rect2.height > 0).sort((a, b) => a.top - b.top)) {
      const previous = lines.at(-1);
      if (!previous || rect.top + rect.height / 2 === previous.bottom || !containsGlyphMidpoint(previous, rect)) lines.push(rect);
    }
    return lines;
  }
  function textLineGeometry(rects, excludedRects) {
    const ordinary = lineGroups(rects);
    const separate = excludedRects.filter((rect) => !ordinary.some((line) => containsGlyphMidpoint(line, rect)));
    const glyphs = [...rects, ...excludedRects].filter((rect) => rect.height > 0);
    const ambiguous = glyphs.some((rect, index) => glyphs.some((other, otherIndex) => otherIndex > index && (containsGlyphMidpoint(rect, other) && other.top + other.height / 2 !== rect.bottom) !== (containsGlyphMidpoint(other, rect) && rect.top + rect.height / 2 !== other.bottom)));
    return { count: ordinary.length + lineGroups(separate).length, ambiguous, ordinaryAnchors: ordinary };
  }
  function probe(context, probes, role) {
    const element = context.doc.createElement("span");
    element.setAttribute("data-peitho-measure-probe", role);
    element.style.setProperty("all", "initial", "important");
    for (const [property, value] of Object.entries({
      position: "absolute",
      display: role === "start-top" ? "inline" : "block",
      width: "0px",
      height: "0px",
      margin: "0px",
      padding: "0px",
      border: "0px",
      visibility: "hidden",
      overflow: "hidden"
    })) element.style.setProperty(property, value, "important");
    probes.push(element);
    return element;
  }
  var InlineProbeRewrap = class extends Error {
  };
  function segment({ source }, context) {
    const { element, nodes } = source;
    if (["flex", "inline-flex", "grid", "inline-grid"].includes(context.style(element).display)) {
      return { kind: "raster", reason: { kind: "flexOrGrid" } };
    }
    for (let ancestor = element; ancestor && ancestor !== context.slide; ancestor = ancestor.parentElement) {
      const style = context.style(ancestor);
      if (style.columnCount !== "auto" || style.columnWidth !== "auto") {
        return { kind: "raster", reason: { kind: "multiColumn" } };
      }
    }
    if (source.range) {
      const range2 = source.range.cloneRange();
      return { kind: "native", segment: {
        start: element.childNodes[range2.startOffset] ?? null,
        end: element.childNodes[range2.endOffset] ?? null,
        range: range2
      } };
    }
    const range = context.doc.createRange();
    range.setStartBefore(nodes[0]);
    range.setEndAfter(nodes.at(-1));
    return { kind: "native", segment: { start: nodes[0], end: nodes.at(-1).nextSibling, range } };
  }
  function isInlineContainer(element) {
    const view = element.ownerDocument.defaultView;
    return element instanceof view.HTMLElement && !element.matches(NON_TEXT) && element.hasChildNodes() && view.getComputedStyle(element).display === "inline";
  }
  function rangeContentRects(range, isInlineContainer2) {
    const root = range.commonAncestorContainer;
    const doc = root.ownerDocument ?? root;
    const walker = doc.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
    const selected = doc.createRange();
    const rects = [];
    let boxedElement = null;
    for (let node = root; node; node = walker.nextNode()) {
      if (!range.intersectsNode(node)) continue;
      if (node.nodeType === Node.TEXT_NODE) {
        selected.selectNodeContents(node);
        if (node === range.startContainer) selected.setStart(node, range.startOffset);
        if (node === range.endContainer) selected.setEnd(node, range.endOffset);
        rects.push(...Array.from(selected.getClientRects()));
      } else if (node instanceof Element && node.parentNode && !boxedElement?.contains(node)) {
        selected.selectNode(node);
        if (range.compareBoundaryPoints(Range.START_TO_START, selected) <= 0 && range.compareBoundaryPoints(Range.END_TO_END, selected) >= 0) {
          if (!isInlineContainer2(node)) rects.push(...Array.from(node.getClientRects()));
          boxedElement = node;
        }
      }
    }
    return rects;
  }
  function guardMeasurementProbes(ranges, guards, context, read) {
    const vertical = (rect) => [rect.top, rect.height];
    const contentRects = (range) => rangeContentRects(range, isInlineContainer).filter((rect) => rect.width !== 0 || rect.height !== 0).map(vertical);
    const changed = (current, before) => current.length !== before.length || current.some((rect, index) => rect.some((value, side) => !Number.isFinite(value) || value !== before[index][side]));
    const rangeRects = ranges.map(contentRects);
    const rootRects = guards.map((element) => vertical(element.getBoundingClientRect()));
    const scrollHeight = context.slide.scrollHeight;
    const result = read();
    if (guards.some((element, index) => vertical(element.getBoundingClientRect()).some((value, side) => !Number.isFinite(value) || value !== rootRects[index][side])) || ranges.some((range, index) => changed(contentRects(range), rangeRects[index])) || context.slide.scrollHeight !== scrollHeight) {
      if (context.inlineSlot) throw new InlineProbeRewrap("measurement probe changed layout at an inline-slot fragment edge");
      throw new Error("measurement probe changed layout");
    }
    return result;
  }
  function measureLineBoxes(inspected) {
    if (inspected.kind === "raster") throw new Error(`native text classifier invariant: ${inspected.reason.kind}`);
    return inspected.boxes;
  }
  function inspectLineBoxes(pending, guards, context) {
    const segments = [];
    for (const entry of pending) {
      if (!entry.hasText) {
        segments.push(void 0);
        continue;
      }
      const inspected = segment(entry, context);
      if (inspected.kind === "raster") return inspected;
      segments.push(inspected.segment);
    }
    const empty = pending.map(({ source, noLine }, index) => segments[index] ? void 0 : context.emptyBox(source, noLine));
    const probes = [];
    try {
      const pairs = guardMeasurementProbes(
        segments.flatMap((entry) => entry ? [entry.range] : []),
        guards,
        { slide: context.slide, inlineSlot: pending.some(({ source }) => source.range) },
        () => {
          return segments.map((edge, index) => {
            if (!edge) return void 0;
            const top = probe(context, probes, "start-top");
            const startBottom = probe(context, probes, "start-bottom");
            const bottom = probe(context, probes, "end");
            const container = pending[index].source.element;
            container.insertBefore(top, edge.start);
            container.insertBefore(startBottom, edge.start);
            container.insertBefore(bottom, edge.end);
            return { top, startBottom, bottom };
          });
        }
      );
      const boxes = [];
      for (const [index, { source, rects, excludedRects, glyphs, allowFirstLineOffset }] of pending.entries()) {
        const pair = pairs[index];
        if (!pair) {
          boxes.push(empty[index]);
          continue;
        }
        if (Object.values(pair).some((element) => !element.getClientRects().length)) {
          throw new Error("measurement probe is not rendered");
        }
        const { count } = textLineGeometry(rects, excludedRects);
        const ordinary = rects.find((rect) => rect.height > 0);
        const domFirst = glyphs.find((rect) => rect.height > 0);
        if (!count || !domFirst) return { kind: "raster", reason: { kind: "noGlyphInk" } };
        const first = ordinary ?? domFirst;
        const T = pair.top.getBoundingClientRect().top;
        const B = pair.startBottom.getBoundingClientRect().top;
        const midpoint = first.top + first.height / 2;
        const domOnProbeLine = domFirst.top + domFirst.height / 2 < B;
        if (source.range && B - T > 0.5 && excludedRects.includes(domFirst) && (!ordinary || domOnProbeLine !== midpoint < B)) {
          return { kind: "raster", reason: { kind: "ambiguousInlineStart" } };
        }
        const midLine = B - T > 0.5 && midpoint < B;
        if (source.range && count > 1 && midLine && !allowFirstLineOffset) {
          return { kind: "raster", reason: { kind: "inlineMidLineWrap" } };
        }
        const top = (midpoint < B || B - T <= 0.5 ? T : B) - context.originTop;
        const bottom = pair.bottom.getBoundingClientRect().top - context.originTop;
        if (bottom < top) throw new Error("measurement probe end precedes start");
        if (bottom === top) return { kind: "raster", reason: { kind: "zeroLineExtent" } };
        boxes.push({ top, bottom, linePitchPx: (bottom - top) / count });
      }
      return { kind: "native", boxes };
    } catch (error) {
      if (error instanceof InlineProbeRewrap) return { kind: "raster", reason: { kind: "inlineProbeRewrap" } };
      throw error;
    } finally {
      for (const element of probes) element.remove();
    }
  }

  // src/exportCapture.ts
  var ERROR = "data-peitho-export-measure-error";
  var REVEAL_HIDDEN = "[data-reveal-hidden]";
  var CAPTURE_KEEP = "data-peitho-export-keep";
  var BOX_PAINT = [
    "background-color",
    "background-image",
    "box-shadow",
    "outline-color",
    "border-image-source",
    "border-left-color",
    "border-top-color",
    "border-right-color",
    "border-bottom-color"
  ];
  var HIDDEN_TEXT_PAINT = {
    "-webkit-text-fill-color": "transparent",
    "text-shadow": "none",
    "-webkit-text-stroke-width": "0px",
    "-webkit-text-stroke-color": "transparent",
    "text-decoration-color": "transparent",
    "text-emphasis-color": "transparent",
    "-webkit-text-emphasis-color": "transparent"
  };
  var states = /* @__PURE__ */ new WeakMap();
  function fail(name, detail) {
    const error = new Error(`${name}: ${detail}`);
    error.name = name;
    throw error;
  }
  function stateError(detail) {
    return fail("ExportCaptureStateError", detail);
  }
  function pageLabel(page) {
    return `page ${page.key} step ${page.step}`;
  }
  function fragmentLabel(page, fragment) {
    return `${pageLabel(page)} slot ${fragment.slot}` + (fragment.target === "slot" ? "" : ` fragment ${fragment.measured.id}`);
  }
  function beginExportMeasurement(doc) {
    const prior = states.get(doc);
    if (prior?.backgroundStarted) stateError("background preparation is terminal; discard this document");
    if (prior?.raster) stateError("restore raster isolation before measurement");
    if (prior?.phase === "measuring") stateError("measurement is already running");
    if (prior?.phase === "failed" && !doc.documentElement.hasAttribute(ERROR)) stateError("this measurement document failed");
    const sheet = prior?.sheet ?? new CaptureSheet(doc);
    if (!sheet.check()) {
      fail("ExportCaptureDomError", "static capture stylesheet changed before measurement");
    }
    const state = { sheet, phase: "measuring", backgroundStarted: false, pages: [] };
    states.set(doc, state);
    return state.pages;
  }
  function checkExportMeasurementDocument(doc) {
    if (!states.get(doc).sheet.check()) fail("ExportCaptureDomError", "static capture stylesheet changed during measurement");
  }
  function completeExportMeasurement(doc) {
    checkExportMeasurementDocument(doc);
    const state = states.get(doc);
    state.phase = "measured";
    for (const page of state.pages) allowAttribute(page, doc.documentElement, "data-peitho-export-measured");
  }
  function failExportMeasurement(doc) {
    const state = states.get(doc);
    if (state) state.phase = "failed";
  }
  function ready(doc, allowBackground = false) {
    const state = states.get(doc);
    if (state?.backgroundStarted && !allowBackground) {
      stateError("background preparation is terminal; discard this document");
    }
    if (!state || state.phase !== "measured") stateError("a successful measurement must run on this document first");
    const error = doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-export-error");
    if (error !== null) {
      try {
        state.raster?.restore();
      } finally {
        state.raster = void 0;
      }
      stateError(`document failed: ${error}`);
    }
    return state;
  }
  function findPage(state, identity) {
    const page = state.pages.find((candidate) => candidate.key === identity.key && candidate.step === identity.step);
    if (!page) fail("ExportCaptureDomError", `${pageLabel(identity)}: no measured page`);
    return page;
  }
  function rectValues(rect) {
    return [rect.left, rect.top, rect.width, rect.height];
  }
  function recordCaptureGuard(page, label, source, shallow = false, nativeFrame) {
    const element = source instanceof Element ? source : null;
    const range = element ? element.ownerDocument.createRange() : source;
    if (element) range.selectNodeContents(element);
    const parent = element ?? range.commonAncestorContainer;
    const walker = parent.ownerDocument.createTreeWalker(parent, NodeFilter.SHOW_ALL);
    const nodes = element ? [element] : [];
    if (!element) {
      for (const boundary of [
        range.startContainer.childNodes[range.startOffset - 1],
        range.endContainer.childNodes[range.endOffset]
      ]) {
        if (boundary?.nodeType === Node.COMMENT_NODE && boundary.nodeValue?.startsWith("peitho-frag")) nodes.push(boundary);
      }
    }
    for (let node = shallow ? null : walker.nextNode(); node; node = walker.nextNode()) {
      if (element || range.intersectsNode(node)) nodes.push(node);
    }
    const expected = nodes.map((node) => ({
      node,
      parent: node.parentNode,
      data: node.nodeType === Node.TEXT_NODE || node.nodeType === Node.COMMENT_NODE ? node.nodeValue : null,
      annotations: node instanceof Element ? new Map(Array.from(node.attributes, ({ name, value }) => [name, value])) : null
    }));
    const inlineContainers = /* @__PURE__ */ new Set();
    const read = (isInline) => {
      let frame;
      try {
        frame = nativeFrame?.();
      } catch (error) {
        fail("ExportCaptureLayoutError", `${label}: capture changed measured layout; native frame is invalid: ${String(error)}`);
      }
      return [
        // Native tables use the same cell-grid geometry as the wire. Keep the DOM
        // border-box snapshot too: capture owns paint beyond the grid's outer edges.
        ...frame ? [[frame.x, frame.y, frame.w, frame.h]] : [],
        ...element ? [rectValues(element.getBoundingClientRect())] : [],
        ...element === page.slide ? [[page.slide.scrollWidth, page.slide.scrollHeight]] : [],
        ...shallow ? [] : Array.from(rangeContentRects(range, isInline), rectValues)
      ];
    };
    const before = read((element2) => {
      const inline = isInlineContainer(element2);
      if (inline) inlineContainers.add(element2);
      return inline;
    });
    page.guards.push({ label, read: () => read((element2) => inlineContainers.has(element2)), before, checkNodes() {
      for (const { node, parent: expectedParent, data, annotations } of expected) {
        if (!node.isConnected || node.parentNode !== expectedParent || !shallow && !page.slide.contains(node) || data !== null && node.nodeValue !== data) {
          fail("ExportCaptureDomError", `${label}: measured node is missing, replaced, or changed`);
        }
        if (annotations) {
          const allowed = page.mutations.get(node);
          for (const name of /* @__PURE__ */ new Set([...annotations.keys(), ...Array.from(node.attributes, (attr) => attr.name)])) {
            const value = allowed?.has(name) ? allowed.get(name) : annotations.get(name) ?? null;
            if (node.getAttribute(name) !== value) {
              fail("ExportCaptureDomError", `${label}: unrecorded attribute mutation ${name}`);
            }
          }
        }
      }
    } });
  }
  function checkCaptureGeometry(page) {
    const root = page.slide.ownerDocument.documentElement;
    const error = root.getAttribute(ERROR) ?? root.getAttribute("data-peitho-export-error");
    if (error !== null) stateError(`document failed: ${error}`);
    if (states.get(page.slide.ownerDocument)?.sheet.check() === false) {
      fail("ExportCaptureDomError", `${pageLabel(page)}: injected capture stylesheet changed`);
    }
    for (const guard of page.guards) {
      guard.checkNodes();
      const now = guard.read();
      const lateError = root.getAttribute(ERROR) ?? root.getAttribute("data-peitho-export-error");
      if (lateError !== null) stateError(`document failed: ${lateError}`);
      if (now.length !== guard.before.length || now.some((rect, index) => rect.some((value, side) => !Number.isFinite(value) || value !== guard.before[index][side]))) {
        fail("ExportCaptureLayoutError", `${guard.label}: capture changed measured layout; recorded=${JSON.stringify(guard.before)} current=${JSON.stringify(now)}`);
      }
    }
  }
  function mutation(doc, state, run) {
    try {
      const result = run();
      const error = doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-export-error");
      if (error !== null) stateError(`document failed: ${error}`);
      return result;
    } catch (error) {
      try {
        state.raster?.restore();
      } finally {
        state.raster = void 0;
      }
      state.phase = "failed";
      if (!doc.documentElement.hasAttribute(ERROR)) {
        doc.documentElement.setAttribute(ERROR, error instanceof Error ? error.message : String(error));
      }
      throw error;
    }
  }
  function allowAttribute(page, element, name) {
    let allowed = page.mutations.get(element);
    if (!allowed) page.mutations.set(element, allowed = /* @__PURE__ */ new Map());
    allowed.set(name, element.getAttribute(name));
  }
  function disableTransitions(style) {
    style.setProperty("transition", "none", "important");
  }
  function set(page, element, property, value) {
    const style = element.style;
    if (!style) fail("ExportCaptureDomError", `cannot style measured ${element.tagName}`);
    disableTransitions(style);
    style.setProperty(property, value, "important");
    allowAttribute(page, element, "style");
  }
  function cleared(property) {
    if (property === "mix-blend-mode") return "normal";
    return ["background-image", "border-image-source", "box-shadow", "filter", "backdrop-filter"].includes(property) ? "none" : "transparent";
  }
  function paintsColor(value) {
    const color = value.trim().toLowerCase();
    if (!color || color === "transparent") return false;
    const alpha = color.match(/\/\s*([^()]*)\)$/)?.[1] ?? (color.startsWith("rgba(") ? color.match(/,\s*([^,()]*)\)$/)?.[1] : void 0);
    return alpha === void 0 || Number.parseFloat(alpha) !== 0;
  }
  function hideText(page, element, retainedMarker = false) {
    for (const [property, value] of Object.entries(HIDDEN_TEXT_PAINT)) {
      set(page, element, property, retainedMarker && property === "-webkit-text-fill-color" ? "currentcolor" : value);
    }
    if (retainedMarker) set(page, element, "color", "transparent");
  }
  function hideTextPseudos(page, element) {
    const inline = element.style;
    const originalColor = inline.getPropertyValue("color");
    const originalPriority = inline.getPropertyPriority("color");
    const probes = [];
    set(page, element, "color", "transparent");
    try {
      for (const selector of ["::first-letter", "::first-line"]) {
        const style = element.ownerDocument.defaultView.getComputedStyle(element, selector);
        probes.push({ selector, style, ownColor: paintsColor(style.color) });
      }
    } finally {
      if (originalColor) inline.setProperty("color", originalColor, originalPriority);
      else inline.removeProperty("color");
      allowAttribute(page, element, "style");
    }
    const rules = [];
    for (const { selector, style, ownColor } of probes) {
      const color = (property) => {
        const value = style.getPropertyValue(property).trim();
        return paintsColor(value.toLowerCase() === "currentcolor" ? style.color : value);
      };
      const stroke = Number.parseFloat(style.getPropertyValue("-webkit-text-stroke-width")) > 0 && color("-webkit-text-stroke-color");
      const decoration = !!style.textDecorationLine && style.textDecorationLine !== "none" && color("text-decoration-color");
      const emphasis = ["text-emphasis", "-webkit-text-emphasis"].some((property) => {
        const value = style.getPropertyValue(`${property}-style`);
        return !!value && value !== "none" && color(`${property}-color`);
      });
      if (!ownColor && !color("-webkit-text-fill-color") && (!style.textShadow || style.textShadow === "none") && !stroke && !decoration && !emphasis) continue;
      rules.push(`${mark(page, element)}${selector} { transition: none !important; ` + Object.entries({ color: "transparent", ...HIDDEN_TEXT_PAINT }).map(([property, value]) => `${property}: ${value} !important;`).join(" ") + " }");
    }
    return rules;
  }
  function hideElement(page, record, label) {
    const { element, paint } = record;
    for (const { property, value, owner } of paint) {
      switch (owner) {
        case "shape":
        case "raster":
          set(page, element, property, cleared(property));
          break;
        case "background":
          set(page, element, property, value);
          break;
        default:
          fail("ExportCaptureOwnershipError", `${label}: unknown decoration ownership ${String(owner)}`);
      }
    }
    if (record.pinColor) set(page, element, "color", record.color);
    hideText(page, element, record.marker?.retainedGlyph && !record.rasterContent);
    set(page, element, "visibility", record.visibility === "collapse" ? "collapse" : record.rasterContent ? "hidden" : record.visibility);
    if (record.image) set(page, element, "object-position", "1000000000px 1000000000px");
  }
  function mark(page, element) {
    let key = page.keeps.get(element);
    if (!key) page.keeps.set(element, key = `${page.tag}-${page.keeps.size}`);
    set(page, element, "transition", "none");
    element.setAttribute(CAPTURE_KEEP, key);
    allowAttribute(page, element, CAPTURE_KEEP);
    return `[${CAPTURE_KEEP}="${key}"]`;
  }
  function pseudoRule(page, element, pseudo, mode) {
    if (pseudo.selector === "::marker") {
      return `${mark(page, element)}::marker { transition: none !important; color: ${mode === "keep" ? pseudo.textPaint["-webkit-text-fill-color"] : "transparent"} !important; text-shadow: ${mode === "keep" ? pseudo.textPaint["text-shadow"] : "none"} !important; }`;
    }
    const values = mode === "keep" ? { color: pseudo.color, ...pseudo.boxPaint, ...pseudo.textPaint } : HIDDEN_TEXT_PAINT;
    const visibility = pseudo.visibility === "collapse" ? "collapse" : mode === "hide" ? "hidden" : pseudo.visibility;
    return `${mark(page, element)}${pseudo.selector} { transition: none !important; visibility: ${visibility} !important; ` + Object.entries(values).map(([property, value]) => `${property}: ${value} !important;`).join(" ") + " }";
  }
  var CAPTURE_RULE_COUNT_ERROR = "capture stylesheet rule count differs; a rule did not parse or was blocked";
  var CaptureSheet = class {
    constructor(doc) {
      this.doc = doc;
      const nodes = doc.querySelectorAll("[data-peitho-export-capture]");
      const node = nodes[0];
      if (nodes.length !== 1 || node.tagName !== "STYLE" || node.parentNode !== doc.head || node.attributes.length !== 1 || node.getAttribute("data-peitho-export-capture") !== "") {
        fail("ExportCaptureSheetError", "expected one static capture stylesheet in head with data-peitho-export-capture");
      }
      this.node = node;
      this.parent = doc.head;
      this.next = this.node.nextSibling;
      this.text = this.node.textContent;
      try {
        const sheet = this.node.sheet;
        const layer = sheet?.cssRules[0];
        if (!sheet || sheet.disabled || sheet.cssRules.length !== 1 || layer?.name !== "peitho-export-capture" || layer.cssRules.length !== 0) throw new Error("invalid static capture layer");
        this.sheet = sheet;
        this.layer = layer;
      } catch {
        fail("ExportCaptureSheetError", "malformed static capture stylesheet: expected an empty peitho-export-capture layer");
      }
    }
    doc;
    node;
    parent;
    next;
    text;
    sheet;
    layer;
    expected = [];
    insert(rules) {
      const group = { sheet: this, rules: [] };
      const layer = this.layer;
      const before = new Set(Array.from(layer.cssRules));
      try {
        rules.forEach((text, index) => {
          const rule = layer.cssRules[layer.insertRule(text, index)];
          group.rules.push({ rule, text: rule.cssText });
        });
        if (layer.cssRules.length === before.size + rules.length) {
          this.expected.unshift(...group.rules);
          return group;
        }
      } catch {
      }
      for (let index = layer.cssRules.length - 1; index >= 0; index--) {
        if (!before.has(layer.cssRules[index])) layer.deleteRule(index);
      }
      throw new Error(CAPTURE_RULE_COUNT_ERROR);
    }
    remove(group) {
      const rules = new Set(group.rules.map(({ rule }) => rule));
      const layer = this.layer;
      for (let index = layer.cssRules.length - 1; index >= 0; index--) {
        if (rules.has(layer.cssRules[index])) layer.deleteRule(index);
      }
      this.expected = this.expected.filter(({ rule }) => !rules.has(rule));
    }
    check() {
      try {
        const sheet = this.node.sheet;
        if (!this.node.isConnected || this.node.parentNode !== this.parent || this.node.nextSibling !== this.next || this.node.textContent !== this.text || this.node.attributes.length !== 1 || this.node.getAttribute("data-peitho-export-capture") !== "" || sheet !== this.sheet || sheet.disabled || sheet.cssRules.length !== 1 || sheet.cssRules[0] !== this.layer) return false;
        const rules = this.layer.cssRules;
        if (rules.length !== this.expected.length || !this.expected.every(({ rule, text }, index) => rules[index] === rule && rules[index].cssText === text)) return false;
      } catch {
        return false;
      }
      const CSSAnimation = this.doc.defaultView?.CSSAnimation;
      if (CSSAnimation) {
        for (const animation of this.doc.getAnimations()) {
          if (animation instanceof CSSAnimation && animation.timeline === this.doc.timeline && animation.effect?.getComputedTiming().iterations === Infinity && animation.currentTime !== null && (animation.playState !== "paused" || animation.currentTime !== 0 || animation.pending)) {
            animation.pause();
            animation.currentTime = 0;
          }
        }
      }
      return true;
    }
  };
  function insertCaptureRules(page, rules) {
    const state = states.get(page.slide.ownerDocument);
    if (!state) stateError("measurement must adopt the static capture stylesheet first");
    const sheet = state.sheet;
    if (!sheet.check()) {
      fail("ExportCaptureDomError", `${pageLabel(page)}: injected capture stylesheet changed`);
    }
    let group;
    try {
      group = sheet.insert(rules);
    } catch {
      fail("ExportCaptureDomError", `${pageLabel(page)}: ${CAPTURE_RULE_COUNT_ERROR}`);
    }
    if (!sheet.check()) fail("ExportCaptureDomError", `${pageLabel(page)}: injected capture stylesheet changed`);
    return group;
  }
  function withoutExportTransitions(page, run, rules = []) {
    const doc = page.slide.ownerDocument;
    const declaration = doc.createElement("span").style;
    disableTransitions(declaration);
    const injected = insertCaptureRules(page, [`*, ::before, ::after, ::marker { ${declaration.cssText} }`]);
    const originals = /* @__PURE__ */ new Map();
    const flush = () => {
      checkExportMeasurementDocument(doc);
      doc.documentElement.getBoundingClientRect();
    };
    try {
      for (const element of doc.querySelectorAll("[style]")) {
        const style = element.style;
        if (!style || !Array.from(style).some((property) => (property === "transition" || property.startsWith("transition-")) && style.getPropertyPriority(property) === "important")) continue;
        originals.set(element, element.getAttribute("style"));
        disableTransitions(style);
      }
      flush();
      const probe2 = rules.length ? insertCaptureRules(page, rules) : null;
      try {
        return run();
      } finally {
        if (probe2) {
          probe2.sheet.remove(probe2);
        }
      }
    } finally {
      try {
        flush();
      } finally {
        for (const [element, original] of originals) element.setAttribute("style", original);
        injected.sheet.remove(injected);
      }
      flush();
    }
  }
  function prepareExportBackground(doc, identity) {
    const state = ready(doc, true);
    if (state.raster) stateError("restore raster isolation before background preparation");
    const page = findPage(state, identity);
    if (page.backgroundPrepared) stateError(`${pageLabel(page)}: background is already prepared`);
    const pending = page.fragments.find((fragment) => fragment.measured.content.kind === "raster" && !fragment.rasterReady);
    if (pending) stateError(`${fragmentLabel(identity, pending)}: complete raster isolation/capture/restore before background preparation`);
    state.backgroundStarted = true;
    return mutation(doc, state, () => {
      page.backgroundPrepared = true;
      checkCaptureGeometry(page);
      const rules = [];
      for (const fragment of page.fragments) {
        const label = fragmentLabel(page, fragment);
        switch (fragment.measured.box.ownership) {
          case "shape":
          case "background":
            break;
          default:
            fail("ExportCaptureOwnershipError", `${label}: unknown box decoration ownership`);
        }
        for (const record of fragment.elements) {
          hideElement(page, record, label);
          for (const pseudo of record.pseudos) rules.push(pseudoRule(
            page,
            record.element,
            pseudo,
            pseudo.owner === "background" ? "keep" : "hide"
          ));
          if (!record.rasterContent) rules.push(...hideTextPseudos(page, record.element));
          if (record.marker) {
            if (record.marker.owner === "background") rules.push(pseudoRule(page, record.element, record.marker.pseudo, "keep"));
            else {
              rules.push(pseudoRule(page, record.element, record.marker.pseudo, "text"));
            }
          }
        }
      }
      for (const element of page.textDecorators) {
        set(page, element, "text-decoration-color", "transparent");
        for (const pseudo of page.isolation.find((entry) => entry.element === element)?.pseudos ?? []) {
          rules.push(pseudoRule(page, element, pseudo, "keep"));
        }
      }
      if (page.pageNumber) rules.push(pseudoRule(
        page,
        page.slide,
        page.pageNumber,
        page.pageNumber.decoration ? "text" : "hide"
      ));
      if (rules.length) insertCaptureRules(page, rules);
      checkCaptureGeometry(page);
      const result = {
        key: page.key,
        step: page.step,
        clip: page.clip,
        diagnostics: [...page.diagnostics, ...page.fragments.flatMap((fragment) => fragment.diagnostics)]
      };
      return JSON.stringify(result);
    });
  }
  function captureClip(element) {
    return documentRect(element.getBoundingClientRect(), element.ownerDocument.defaultView);
  }
  function documentRect(rect, win) {
    return { x: rect.left + win.scrollX, y: rect.top + win.scrollY, width: rect.width, height: rect.height };
  }
  function unionClips(rects, label) {
    if (rects.some(({ x: x2, y: y2, width, height }) => width < 0 || height < 0 || [x2, y2, width, height, x2 + width, y2 + height].some((value) => !Number.isFinite(value)))) {
      fail("ExportCaptureClipError", `${label}: non-finite or negative raster bounds`);
    }
    const boxes = rects.filter(({ width, height }) => width > 0 && height > 0);
    if (!boxes.length) return null;
    const x = Math.min(...boxes.map((rect) => rect.x));
    const y = Math.min(...boxes.map((rect) => rect.y));
    return {
      x,
      y,
      width: Math.max(...boxes.map((rect) => rect.x + rect.width)) - x,
      height: Math.max(...boxes.map((rect) => rect.y + rect.height)) - y
    };
  }
  function overflow(element, paint, label) {
    const rects = Array.from(element.querySelectorAll("*")).filter((node) => paint.get(node)?.boxPainted).map(captureClip);
    const doc = element.ownerDocument;
    const walker = doc.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (!paint.get(node.parentElement)?.contentPainted) continue;
      const range = doc.createRange();
      range.selectNodeContents(node);
      rects.push(...Array.from(range.getClientRects(), (rect) => documentRect(rect, doc.defaultView)));
    }
    return {
      rect: captureClip(element),
      scrollWidth: element.scrollWidth,
      scrollHeight: element.scrollHeight,
      clientWidth: element.clientWidth,
      clientHeight: element.clientHeight,
      descendantsRect: unionClips(rects, label)
    };
  }
  function rasterClip(page, rect, overflow2, markerPitch, label) {
    const bounds = unionClips([rect, ...overflow2.flatMap((entry) => [entry.rect, ...entry.descendantsRect ? [entry.descendantsRect] : []])], label);
    if (!bounds) fail("ExportCaptureClipError", `${label}: raster has no capture area`);
    const x = markerPitch === null ? Math.max(Math.floor(bounds.x), page.clip.x) : page.clip.x;
    const y = Math.max(Math.floor(bounds.y - (markerPitch ?? 0)), page.clip.y);
    const right = markerPitch === null ? Math.min(Math.ceil(bounds.x + bounds.width), page.clip.x + page.clip.width) : page.clip.x + page.clip.width;
    const bottom = Math.min(Math.ceil(bounds.y + bounds.height + (markerPitch ?? 0)), page.clip.y + page.clip.height);
    if (right <= x || bottom <= y) fail("ExportCaptureClipError", `${label}: raster bounds lie outside the measured slide`);
    return { x, y, width: right - x, height: bottom - y };
  }
  function isolateExportRaster(doc, identity) {
    const state = ready(doc);
    if (state.raster) stateError("a raster is already isolated; restore it first");
    const page = findPage(state, identity);
    const fragment = page.fragments.find((entry) => entry.measured.id === identity.fragment);
    if (!fragment) fail("ExportCaptureDomError", `${pageLabel(page)} fragment ${identity.fragment}: no measured fragment`);
    if (fragment.measured.content.kind !== "raster") {
      stateError(`${fragmentLabel(page, fragment)}: not a measured raster`);
    }
    const measured = fragment.measured.rect;
    if (measured === null) stateError(`${fragmentLabel(page, fragment)}: no measured box`);
    return mutation(doc, state, () => {
      checkCaptureGeometry(page);
      const label = fragmentLabel(page, fragment);
      const { roots, elements } = fragment;
      const paint = new Map(page.isolation.map((record) => [record.element, record]));
      const originalOverflow = roots.map((root) => overflow(root, paint, label));
      const originals = /* @__PURE__ */ new Map();
      const remember = (element) => {
        if (!originals.has(element)) originals.set(element, { style: element.getAttribute("style"), keep: element.getAttribute(CAPTURE_KEEP) });
      };
      const rules = [];
      let injected;
      const rect = { x: page.clip.x + measured.x, y: page.clip.y + measured.y, width: measured.w, height: measured.h };
      const pitches = elements.flatMap((record) => record.marker?.owner === "raster" && record.marker.capturePitch !== null ? [record.marker.capturePitch] : []);
      const trim = pitches.length > 0;
      const clip = rasterClip(page, rect, originalOverflow, trim ? Math.max(...pitches) : null, label);
      const outside = page.outside.filter(({ element }) => {
        const bounds = captureClip(element);
        return bounds.x < clip.x + clip.width && bounds.x + bounds.width > clip.x && bounds.y < clip.y + clip.height && bounds.y + bounds.height > clip.y;
      });
      state.raster = { fragment, restore() {
        if (injected) {
          injected.sheet.remove(injected);
        }
        for (const [element, original] of originals) {
          if (original.style === null) element.removeAttribute("style");
          else element.setAttribute("style", original.style);
          if (original.keep === null) element.removeAttribute(CAPTURE_KEEP);
          else element.setAttribute(CAPTURE_KEEP, original.keep);
          allowAttribute(page, element, CAPTURE_KEEP);
          set(page, element, "transition", "none");
        }
      } };
      for (const record of [...page.isolation, ...outside]) {
        remember(record.element);
        set(page, record.element, "visibility", record.visibility === "collapse" ? "collapse" : "hidden");
        for (const pseudo of record.pseudos) rules.push(pseudoRule(page, record.element, pseudo, "hide"));
      }
      for (const element of page.ancestors) {
        remember(element);
        for (const property of BOX_PAINT) {
          set(page, element, property, cleared(property));
        }
      }
      for (const element of fragment.clipTextAncestors) {
        remember(element);
        set(page, element, "visibility", page.isolation.find((record) => record.element === element).visibility);
      }
      for (const record of elements) {
        remember(record.element);
        set(page, record.element, "visibility", record.visibility);
        for (const pseudo of record.pseudos) rules.push(pseudoRule(
          page,
          record.element,
          pseudo,
          pseudo.owner === "raster" ? "keep" : "hide"
        ));
      }
      for (const root of roots.length === 1 ? roots : []) {
        const record = elements.find(({ element }) => element === root);
        if (!record) fail("ExportCaptureDomError", `${label}: missing raster root`);
        if (record.rasterContent) continue;
        for (const { property, owner } of record.paint) {
          if (!BOX_PAINT.includes(property)) continue;
          if (owner !== "shape" && owner !== "background") {
            fail("ExportCaptureOwnershipError", `${label}: unknown raster box ownership`);
          }
          set(page, root, property, cleared(property));
        }
      }
      if (rules.length) injected = insertCaptureRules(page, rules);
      checkCaptureGeometry(page);
      const result = { ...identity, clip, rect, overflow: originalOverflow, ...trim ? { trim: true } : {} };
      return JSON.stringify(result);
    });
  }
  function restoreExportRaster(doc) {
    const state = ready(doc);
    if (!state.raster) stateError("no raster isolation to restore");
    mutation(doc, state, () => {
      const raster = state.raster;
      const page = state.pages.find((entry) => entry.fragments.includes(raster.fragment));
      try {
        checkCaptureGeometry(page);
      } finally {
        raster.restore();
        state.raster = void 0;
      }
      checkCaptureGeometry(page);
      raster.fragment.rasterReady = true;
      state.raster = void 0;
    });
    return null;
  }

  // ../../bindings/ExportTextGeometry.ts
  var EMU_PER_CSS_PX = 9525;
  var CELL_PADDING_ROUNDING_PX = 0.03125;

  // src/exportMeasure.ts
  var MEASURED = "data-peitho-export-measured";
  var PARAGRAPH = "p,h1,h2,h3,h4,h5,h6,pre,figcaption,td,th";
  var BLOCK = `${PARAGRAPH},ul,ol,li,blockquote,table,thead,tbody,tfoot,tr,div,figure`;
  function cellFirstLineGap(top, bodyTop) {
    const gap = top - bodyTop;
    return gap < 0 && gap > -CELL_PADDING_ROUNDING_PX ? 0 : gap;
  }
  var GEOMETRY_TOLERANCE_PX = 1 / 64;
  var SIDES = ["Left", "Top", "Right", "Bottom"];
  var overlapsLineInk = (rect, ink) => ink.some((glyph) => Math.min(rect.bottom, glyph.bottom) > Math.max(rect.top, glyph.top));
  var PICTURE_ROOT = "img";
  function isContentSized(container, actual, probeWidth, contentBox, cache) {
    let contentSized = cache.get(container);
    if (contentSized === void 0) {
      const probe2 = container.ownerDocument.createElement("span");
      probe2.setAttribute("data-peitho-measure-probe", "slot-frame");
      probe2.style.setProperty("all", "initial", "important");
      for (const [property, value] of Object.entries({
        position: "static",
        display: "block",
        width: `${probeWidth}px`,
        height: "0px",
        margin: "0px",
        padding: "0px",
        border: "0px",
        visibility: "hidden",
        overflow: "hidden"
      })) probe2.style.setProperty(property, value, "important");
      container.append(probe2);
      try {
        contentSized = contentBox(container).w > actual.w;
        cache.set(container, contentSized);
      } finally {
        probe2.remove();
      }
    }
    return contentSized;
  }
  var MeasurementError = class extends Error {
  };
  var ExportUnsupportedContentError = class extends MeasurementError {
    constructor(context, tag) {
      super(`ExportUnsupportedContentError: ${context}: non-text ${tag} inside editable text`);
      this.name = "ExportUnsupportedContentError";
    }
  };
  var ExportPageUnsettledError = class extends MeasurementError {
    constructor(timeoutMs, quietPeriodMs, changes, observedMs, lastChangeMs, lastChange) {
      super(`ExportPageUnsettledError: page was still changing when the ${timeoutMs / 1e3} second readiness budget plus ${quietPeriodMs}ms quiet period ended; observed ${changes} DOM change${changes === 1 ? "" : "s"} during the last ${observedMs}ms; last change ${lastChangeMs}ms ago${lastChange}`);
      this.name = "ExportPageUnsettledError";
    }
  };
  function message(error) {
    return error instanceof Error ? error.message : String(error);
  }
  function terminalError(doc) {
    return doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-export-error");
  }
  async function measureExport(doc = document, { timeoutMs = 3e4, quietPeriodMs }) {
    const cleanups = [];
    doc.documentElement.removeAttribute(MEASURED);
    try {
      const capturePages = beginExportMeasurement(doc);
      const prior = terminalError(doc);
      if (prior !== null) throw new Error(prior);
      if (!Number.isFinite(timeoutMs) || timeoutMs <= 0) {
        throw new Error("Invalid export measurement timeoutMs: expected a finite number greater than 0");
      }
      if (!Number.isFinite(quietPeriodMs) || quietPeriodMs <= 0) {
        throw new Error("Invalid export measurement quietPeriodMs: expected a finite number greater than 0");
      }
      const win = doc.defaultView;
      if (!win) throw new Error("export measurement requires a document with a defaultView");
      const slides = Array.from(doc.querySelectorAll("section.peitho-slide"));
      for (const slide of slides) {
        for (const image of slide.querySelectorAll("img")) image.setAttribute("loading", "eager");
      }
      if (doc.readyState !== "complete") await waitForExportDocument(doc, win, timeoutMs, cleanups);
      const readinessDeadline = Date.now() + timeoutMs;
      await waitForExportSettle(doc, win, timeoutMs, quietPeriodMs, readinessDeadline, cleanups);
      const measurement = new Measurement(doc, win, capturePages).read();
      const error = terminalError(doc);
      if (error !== null) throw new Error(error);
      const json = JSON.stringify(measurement);
      doc.documentElement.setAttribute(MEASURED, "true");
      completeExportMeasurement(doc);
      return json;
    } catch (error) {
      doc.documentElement.removeAttribute(MEASURED);
      failExportMeasurement(doc);
      if (!doc.documentElement.hasAttribute(ERROR)) doc.documentElement.setAttribute(ERROR, message(error));
      throw error;
    } finally {
      for (const cleanup of cleanups) cleanup();
    }
  }
  async function waitForExportSettle(doc, win, timeoutMs, quietPeriodMs, resourceDeadline, cleanups) {
    let quietTimer;
    let timeoutTimer;
    const settleDeadline = resourceDeadline + quietPeriodMs;
    let observing = false;
    let observationStarted = 0;
    let lastChangeAt = 0;
    let quietSince = 0;
    let quiet;
    let changes = 0;
    let lastChange = "";
    const changed = (records) => {
      if (records.length === 0) return;
      changes += records.length;
      lastChangeAt = quietSince = Date.now();
      const target = records.at(-1)?.target;
      const element = target instanceof Element ? target : target?.parentElement;
      const key = element?.closest("[data-slide-key]")?.getAttribute("data-slide-key");
      lastChange = element ? ` at ${key ? `slide '${key}' ` : ""}<${element.tagName.toLowerCase()}>` : "";
      if (quiet) {
        win.clearTimeout(quietTimer);
        quietTimer = win.setTimeout(quiet, quietPeriodMs);
      }
    };
    const observer = new MutationObserver(changed);
    try {
      for (; ; ) {
        const slides = Array.from(doc.querySelectorAll("section.peitho-slide"));
        const images = slides.flatMap((slide) => Array.from(slide.querySelectorAll("img")));
        changed(observer.takeRecords());
        for (const image of images) {
          if (image.getAttribute("loading") !== "eager") image.setAttribute("loading", "eager");
        }
        observer.takeRecords();
        checkExportMeasurementDocument(doc);
        doc.documentElement.getBoundingClientRect();
        const version = changes;
        const newWork = doc.fonts?.status === "loading" || images.some((image) => !image.complete && (image.hasAttribute("src") || image.currentSrc));
        const remaining = Math.max(0, resourceDeadline - Date.now());
        await Promise.all([
          waitForExportFonts(doc, win, remaining, timeoutMs, cleanups),
          ...slides.map((slide) => waitForImages(slide, cleanups, {
            errorMessage: (src) => `Unable to load image ${src}`,
            timeout: { ms: remaining, errorMessage: (src) => `Image ${src} timed out after ${timeoutMs}ms` }
          }))
        ]);
        if (!observing) {
          observer.observe(doc, { childList: true, attributes: true, characterData: true, subtree: true });
          observing = true;
          observationStarted = quietSince = Date.now();
        } else if (newWork || changes !== version) {
          quietSince = Date.now();
        }
        const quietRemaining = Math.max(0, quietPeriodMs - (Date.now() - quietSince));
        if (quietRemaining === 0) return;
        if (Date.now() >= settleDeadline) {
          if (changes > 0) throw new ExportPageUnsettledError(
            timeoutMs,
            quietPeriodMs,
            changes,
            Date.now() - observationStarted,
            Date.now() - lastChangeAt,
            lastChange
          );
          return;
        }
        await new Promise((resolve) => {
          quiet = resolve;
          quietTimer = win.setTimeout(resolve, quietRemaining);
          const wakeDeadline = Date.now() < resourceDeadline ? resourceDeadline : settleDeadline;
          timeoutTimer = win.setTimeout(resolve, Math.max(0, wakeDeadline - Date.now()));
        });
        quiet = void 0;
        win.clearTimeout(quietTimer);
        win.clearTimeout(timeoutTimer);
      }
    } finally {
      observer.disconnect();
      win.clearTimeout(quietTimer);
      win.clearTimeout(timeoutTimer);
    }
  }
  function waitForExportDocument(doc, win, timeoutMs, cleanups) {
    return new Promise((resolve, reject) => {
      let timer;
      const cleanup = () => {
        win.clearTimeout(timer);
        win.removeEventListener("load", loaded);
      };
      const loaded = () => {
        if (doc.readyState !== "complete") return;
        cleanup();
        resolve();
      };
      cleanups.push(cleanup);
      timer = win.setTimeout(() => {
        cleanup();
        reject(new Error("export measurement timed out waiting for the document to finish loading"));
      }, timeoutMs);
      win.addEventListener("load", loaded);
      loaded();
    });
  }
  async function waitForExportFonts(doc, win, remainingMs, configuredTimeoutMs, cleanups) {
    if (!doc.fonts) throw new Error("export measurement requires document.fonts");
    let timer;
    const cleanup = () => win.clearTimeout(timer);
    cleanups.push(cleanup);
    try {
      await Promise.race([
        doc.fonts.ready,
        new Promise((_, reject) => {
          timer = win.setTimeout(() => {
            reject(new Error(`document.fonts.ready timed out after ${configuredTimeoutMs}ms`));
          }, remainingMs);
        })
      ]);
    } finally {
      cleanup();
    }
  }
  function fragmentMarker(comment) {
    const marker = comment.data.match(/^peitho-frag(?: (\S+))?$/);
    if (!marker && comment.data.startsWith("peitho-frag")) {
      throw new Error(`Malformed fragment comment: ${JSON.stringify(comment.data)}`);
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
  function computedPx(raw) {
    return /^[+-]?(?:\d*\.)?\d+px$/.test(raw) ? Number.parseFloat(raw) : NaN;
  }
  function union(rects) {
    if (!rects.length) return null;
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
    constructor(doc, win, capturePages) {
      this.doc = doc;
      this.win = win;
      this.capturePages = capturePages;
    }
    doc;
    win;
    capturePages;
    slotContentSized = /* @__PURE__ */ new WeakMap();
    styles = /* @__PURE__ */ new Map();
    // Like styles, these values are read only during this measurement. Capture
    // uses recorded paint actions; remeasurement creates fresh caches.
    clipSurvival = /* @__PURE__ */ new Map();
    runRects = /* @__PURE__ */ new WeakMap();
    colors = /* @__PURE__ */ new Map();
    normalLineHeights = /* @__PURE__ */ new Map();
    collectedFragments = /* @__PURE__ */ new Set();
    boxes = /* @__PURE__ */ new Map();
    pseudoStyles = /* @__PURE__ */ new Map();
    listMarkers = /* @__PURE__ */ new Map();
    defaultCounterStyles = /* @__PURE__ */ new Map();
    transfers = /* @__PURE__ */ new Map();
    capturePage;
    captureSlot = "";
    textDecorators = /* @__PURE__ */ new Set();
    runPaint = /* @__PURE__ */ new WeakMap();
    clipTextFragments = /* @__PURE__ */ new WeakSet();
    fragmentClipsText = false;
    pendingCaptures = [];
    colorContext;
    slide;
    origin;
    context = "export measurement";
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
    /** One collector supplies paint inspection, paragraph planning and native
     * line geometry, including br rects and skipped hidden whitespace. */
    glyphRects(node) {
      let boxes = this.runRects.get(node);
      if (!boxes) {
        const range = this.doc.createRange();
        if (node.nodeType === Node.TEXT_NODE) range.selectNodeContents(node);
        else range.selectNode(node);
        boxes = Array.from(range.getClientRects());
        this.runRects.set(node, boxes);
      }
      return boxes;
    }
    read() {
      checkExportMeasurementDocument(this.doc);
      const node = this.doc.getElementById("peitho-export-pages");
      if (!node) throw new Error("Missing Rust page records: script#peitho-export-pages");
      let records;
      try {
        records = JSON.parse(node.textContent ?? "");
      } catch (error) {
        throw new Error(`Unable to parse Rust export measurement page records: ${message(error)}`);
      }
      if (!Array.isArray(records) || records.some((record) => !record || typeof record !== "object" || typeof record.key !== "string" || !record.key.trim() || !Number.isSafeInteger(record.step) || record.step < 0 || !Array.isArray(record.slots) || record.slots.some((slot) => {
        if (!slot || typeof slot !== "object") return true;
        const declaration = slot;
        return typeof declaration.name !== "string" || !declaration.name.trim() || typeof declaration.empty !== "boolean" || declaration.tables !== void 0 && (!Array.isArray(declaration.tables) || declaration.tables.some((id) => typeof id !== "string" || !id.startsWith(`${declaration.name}:`)));
      }))) {
        throw new Error("Invalid Rust export measurement page records: expected an array of {key: string, step: non-negative safe integer, slots: [{name: string, empty: boolean}]}");
      }
      const sections = Array.from(this.doc.querySelectorAll("section.peitho-slide"));
      if (sections.length !== records.length) {
        throw new Error(`export measurement slide section count: expected ${records.length}, found ${sections.length}`);
      }
      for (const section of sections) {
        if (!records.some((record) => this.matchesPage(section, record))) {
          throw new Error(`export measurement slide section ${JSON.stringify(section.getAttribute("data-slide-key"))} step ${section.getAttribute("data-peitho-step")} matches no Rust page record`);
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
        this.capturePage = {
          key: record.key,
          step: record.step,
          slide: this.slide,
          fragments: [],
          guards: [],
          textDecorators: [],
          pageNumber: null,
          diagnostics: [],
          isolation: [],
          outside: [],
          ancestors: [],
          mutations: this.capturePages[0]?.mutations ?? /* @__PURE__ */ new Map(),
          keeps: /* @__PURE__ */ new Map(),
          tag: `p${this.capturePages.length}`,
          backgroundPrepared: false,
          clip: {
            x: this.origin.left + this.win.scrollX,
            y: this.origin.top + this.win.scrollY,
            width: this.origin.width,
            height: this.origin.height
          }
        };
        this.capturePages.push(this.capturePage);
        this.transfers = /* @__PURE__ */ new Map();
        this.textDecorators = /* @__PURE__ */ new Set();
        this.pendingCaptures = [];
        this.collectedFragments.clear();
        const slots = /* @__PURE__ */ new Map();
        for (const element of this.slide.querySelectorAll("[data-peitho-slot]")) {
          const name = element.getAttribute("data-peitho-slot");
          const roots = slots.get(name) ?? [];
          roots.push(element);
          slots.set(name, roots);
        }
        const declared = /* @__PURE__ */ new Set();
        const measuredSlots = record.slots.map(({ name, empty }) => this.within(`slot ${name}`, () => {
          if (declared.has(name)) throw new Error("duplicate Rust slot declaration");
          declared.add(name);
          const roots = slots.get(name) ?? [];
          if (empty) {
            if (roots.length) throw new Error("empty slot must have no DOM element");
            return { name, frame: null, fragments: [] };
          }
          if (!roots.length) throw new Error("missing DOM element for nonempty slot");
          return roots;
        }));
        for (const name of slots.keys()) {
          if (!declared.has(name)) this.within(`slot ${name}`, () => {
            throw new Error("undeclared slot DOM element");
          });
        }
        const orderedSlots = measuredSlots.map((slot, index) => Array.isArray(slot) ? this.slot(record.slots[index].name, slot, record.slots[index].tables) : slot);
        this.checkFragmentsCollected();
        for (const { source, measured, slot } of this.pendingCaptures) {
          this.captureSlot = slot;
          this.recordFragmentCapture(source, measured);
        }
        this.recordTextDecorators();
        const pageNumber = this.pageNumber();
        const rootStyle = {
          style: this.runStyle(this.slide),
          linePitchPx: this.lineHeight(this.slide),
          align: this.textAlign(this.style(this.slide), true)
        };
        for (const [index, slot] of measuredSlots.entries()) {
          if (Array.isArray(slot)) for (const root of slot) recordCaptureGuard(
            this.capturePage,
            `export measurement page ${record.key} step ${record.step} slot ${record.slots[index].name}`,
            root
          );
        }
        recordCaptureGuard(this.capturePage, `export measurement page ${record.key} step ${record.step}`, this.slide);
        this.recordIsolation();
        return { key: record.key, step: record.step, slots: orderedSlots, pageNumber, rootStyle };
      });
    }
    checkFragmentsCollected() {
      const walker = this.doc.createTreeWalker(this.slide, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
      let current = this.slide;
      while (current) {
        const element = current.nodeType === Node.ELEMENT_NODE ? current : current.parentElement;
        const annotation = current.nodeType === Node.COMMENT_NODE ? fragmentMarker(current) !== null : element?.hasAttribute("data-peitho-frag");
        if (current.nodeType === Node.ELEMENT_NODE && !element?.closest(REVEAL_HIDDEN) && element?.hasAttribute("data-peitho-export-raster") && !element.hasAttribute("data-peitho-frag")) {
          const fail2 = () => {
            throw new Error("data-peitho-export-raster must be on the element carrying data-peitho-frag");
          };
          const fragment = element.closest("[data-peitho-frag]")?.getAttribute("data-peitho-frag");
          const slot = element.closest("[data-peitho-slot]")?.getAttribute("data-peitho-slot");
          const check = () => {
            if (fragment == null) fail2();
            else this.within(`fragment ${fragment}`, fail2);
          };
          if (slot == null) check();
          else this.within(`slot ${slot}`, check);
        }
        if (annotation && !element?.closest(REVEAL_HIDDEN) && !this.collectedFragments.has(current)) {
          throw new Error(`Uncollected fragment: ${current.nodeType === Node.COMMENT_NODE ? current.data : element?.getAttribute("data-peitho-frag")}`);
        }
        current = walker.nextNode();
      }
    }
    slot(name, roots, tables = []) {
      return this.within(`slot ${name}`, () => {
        this.captureSlot = name;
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
            value = { id, roots: [], ranges: [], table: tables.includes(id) };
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
            this.within(`fragment ${id}`, () => {
              if (boundary.parentNode !== root || end && end.parentNode !== root) {
                throw new Error("Range fragment boundaries must be direct children of the slot element");
              }
              const range = this.doc.createRange();
              range.setStartAfter(boundary);
              if (end) range.setEndBefore(end);
              else range.setEnd(root, root.childNodes.length);
              source(id).ranges.push(range);
            });
          };
          while (current) {
            if (current.nodeType === Node.ELEMENT_NODE) {
              const element = current;
              const fragmentId = element.getAttribute("data-peitho-frag");
              if (!element.closest(REVEAL_HIDDEN)) {
                const collect = () => {
                  if (fragmentId === null) return;
                  if (accepts === "inline") {
                    throw new Error("inline slots require boundary comments instead of data-peitho-frag");
                  }
                  this.collectedFragments.add(element);
                  const ancestors = source(fragmentId).roots;
                  if (!ancestors.some((ancestor) => ancestor.contains(element))) ancestors.push(element);
                };
                const owner = element.closest("[data-peitho-frag]")?.getAttribute("data-peitho-frag");
                if (owner != null) this.within(`fragment ${owner}`, collect);
                else collect();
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
          if (accepts === "inline" && boundary === null && root.textContent?.trim() && !root.closest(REVEAL_HIDDEN)) {
            throw new Error("inline slots require boundary comments for fragment content");
          }
        }
        const imageSlot = accepts === "image";
        const frame = union(roots.map((root) => this.slotFrame(root, accepts === "inline", imageSlot)));
        if (frame === null) throw new Error("Slot has no DOM frame roots");
        const pendingStart = this.pendingCaptures.length;
        const transfersBefore = new Map([...this.transfers].map(([element, properties]) => [element, new Set(properties)]));
        const decoratorsBefore = new Set(this.textDecorators);
        if (accepts === "inline") {
          const inlineRanges = [...sources.values()].flatMap((source2) => source2.ranges);
          const inlineParagraphs = /* @__PURE__ */ new Map();
          for (const source2 of sources.values()) Object.assign(source2, {
            inlineRanges,
            inlineParagraphs,
            multiFragment: sources.size > 1 || inlineRanges.length > 1
          });
        }
        const fragments = Array.from(sources.values(), (fragment) => this.fragment(fragment, imageSlot, frame));
        const reasons = fragments.flatMap((fragment) => {
          if (accepts !== "inline" || fragment.content.kind !== "raster") return [];
          if (fragment.content.reason?.kind !== "fragment") {
            throw new Error("inline slot raster invariant: typed fragment reason required");
          }
          return [{ fragment: fragment.id, reason: fragment.content.reason.reason }];
        });
        if (accepts !== "inline" || !reasons.length) return { name, frame, fragments };
        if (roots.length !== 1) {
          throw new Error("inline slot raster invariant: one slot root and typed triggering reasons required");
        }
        this.pendingCaptures.splice(pendingStart);
        this.transfers = transfersBefore;
        this.textDecorators = decoratorsBefore;
        const raster = this.fragment({ id: name, roots, ranges: [], scope: "slot" }, false, frame, true);
        if (!raster.rect) throw new Error("inline slot raster invariant: missing slot ink bounds");
        for (const fragment of fragments) if (fragment.content.kind !== "hidden") {
          fragment.content = { kind: "slotRaster" };
          fragment.rect = null;
          fragment.box = this.emptyBox();
          fragment.decorations = [];
        }
        return { name, frame, fragments, raster: { rect: raster.rect, reasons } };
      });
    }
    rect(element) {
      return this.relative(element.getBoundingClientRect());
    }
    relative(rect, origin = this.origin) {
      const values = [rect.left, rect.top, rect.width, rect.height];
      if (values.some((value) => !Number.isFinite(value))) throw new Error("Non-finite DOM rectangle");
      return { x: rect.left - origin.left, y: rect.top - origin.top, w: rect.width, h: rect.height };
    }
    generatesBox(element) {
      if (["contents", "none"].includes(this.style(element).display) || !element.getClientRects().length) return false;
      const rect = this.rect(element);
      return rect.w > 0 && rect.h > 0;
    }
    /**
     * Text-frame heuristic with a definite slide-wide probe. An intrinsic-minimum
     * track item (1fr, or flex: 1 with min-width: auto) can grow under the probe and
     * climb to its container. A content-sized candidate's max-width is not kept as
     * the frame width. These limits affect placeholder editing room only: signed
     * paragraph margins and shape extension preserve rendered text positions.
     * With max-width on a content-sized wrapper, the frame can differ between
     * slides of one layout depending on whether the text reaches the maximum.
     * Rendering stays exact; such slides carry a per-slide a:xfrm.
     */
    slotFrame(element, inline, imageSlot) {
      const guards = [];
      for (let ancestor = element; ancestor && this.slide.contains(ancestor); ancestor = ancestor.parentElement) {
        guards.push(ancestor);
        if (ancestor === this.slide) break;
      }
      const range = this.doc.createRange();
      range.selectNodeContents(element);
      return guardMeasurementProbes([range], guards, { slide: this.slide, inlineSlot: inline }, () => {
        let candidate = inline ? element.parentElement : element;
        while (candidate && this.slide.contains(candidate)) {
          if (this.generatesBox(candidate) && (!inline || !this.style(candidate).display.startsWith("inline"))) {
            const frame = this.contentBox(candidate);
            if (frame.w > 0 && frame.h > 0 && (candidate === this.slide || imageSlot || this.style(candidate).display === "table-cell" || !isContentSized(
              candidate,
              frame,
              this.contentBox(this.slide).w,
              (element2) => this.contentBox(element2),
              this.slotContentSized
            ))) return frame;
          }
          if (candidate === this.slide) break;
          candidate = candidate.parentElement;
        }
        throw new Error("Slot has no frame ancestor inside its slide");
      });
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
    fragment(source, imageSlot, body, slotRaster = false) {
      return this.within(source.scope === "slot" ? "" : `fragment ${source.id}`, () => {
        this.fragmentClipsText = false;
        const guards = source.roots.length ? source.roots : Array.from(new Set(source.ranges.map((range) => {
          const node = range.commonAncestorContainer;
          const element2 = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
          return element2.closest("[data-peitho-slot]");
        })));
        const walker = new TextMeasurement(this, guards, source, body);
        const first = source.roots[0] ?? source.ranges[0]?.startContainer;
        const element = first.nodeType === Node.ELEMENT_NODE ? first : first.parentElement;
        const raster = source.roots.some((root) => root.hasAttribute("data-peitho-export-raster"));
        const images = source.roots.flatMap((root) => root.matches("img") ? [root] : Array.from(root.querySelectorAll("img")));
        if (source.table && (source.roots.length !== 1 || !element.matches("table"))) {
          throw new Error("table fragment root must be the table element itself");
        }
        const rootRects = source.roots.filter((root) => this.generatesBox(root)).map((root) => this.rect(root));
        const rangeRects = source.ranges.flatMap((range) => Array.from(range.getClientRects()).map((rect2) => this.relative(rect2)));
        const bounds = union([...rootRects, ...rangeRects]);
        const paint = this.fragmentPaint(source);
        let decision = slotRaster ? { kind: "raster" } : this.classifyFragment(source, imageSlot, images, bounds, paint);
        let content;
        let nativeRect;
        if (decision.kind === "hidden") content = { kind: "hidden" };
        else if (decision.kind === "raster") content = { ...decision };
        else if (decision.frameless) content = { kind: "text", paragraphs: [], textEndPx: 0 };
        else if (decision.picture) {
          const src = images[0].getAttribute("src");
          if (src === null) throw new Error("picture img is missing src");
          const picture = decision.picture;
          nativeRect = picture.rect;
          content = {
            kind: "picture",
            src,
            opacity: this.opacity(images[0]),
            crop: picture.crop,
            cornerRadius: { px: picture.radius }
          };
        } else {
          const table = source.roots.length === 1 && element.matches("table") ? element : null;
          const inspected = walker.inspect(table, rootRects);
          if (inspected.kind === "raster") {
            decision = { kind: "raster", reason: { kind: "fragment", reason: inspected.reason } };
            content = decision;
          } else if (table) {
            content = this.table(table, walker, inspected.plan);
            nativeRect = decision.grid;
          } else {
            nativeRect = inspected.plan.rect;
            content = { kind: "text", paragraphs: walker.read(inspected.plan), textEndPx: 0 };
          }
        }
        const painted = nativeRect !== void 0 ? nativeRect : decision.kind === "raster" && (!bounds || bounds.w <= 0 || bounds.h <= 0) ? paint.bounds : this.fragmentRect(source, rootRects);
        const rect = decision.kind === "hidden" || decision.kind === "native" && decision.frameless || painted === null || painted.w <= 0 || painted.h <= 0 ? null : painted;
        if (content.kind === "text") {
          if (rect === null) {
            if (decision.kind !== "native" || !decision.frameless) {
              throw new Error("native text classifier invariant: non-empty fragment has no rect");
            }
          } else content.textEndPx = walker.place(rect);
        }
        const ownBox = rootRects.length === 1 && rootRects[0].w > 0 && rootRects[0].h > 0;
        const box = slotRaster || rect === null || source.ranges.length || source.roots.length !== 1 || content.kind === "raster" && (!ownBox || this.style(element).display === "list-item") ? this.emptyBox() : this.box(element);
        if (rect !== null && images.length && (imageSlot || !raster && source.roots.every((root) => root.matches(PICTURE_ROOT)))) box.ownership = "background";
        const measured = {
          id: source.id,
          rect,
          box,
          content,
          decorations: rect === null || content.kind === "raster" || images.length ? [] : this.decorations(source)
        };
        if (this.fragmentClipsText) this.clipTextFragments.add(measured);
        if (source.roots.length === 1) {
          if (measured.box.ownership === "shape") {
            if (measured.box.fill) this.transfer(element, "background-color");
            if (measured.box.border) this.transfer(element, ...SIDES.map((side) => `border-${side.toLowerCase()}-color`));
          }
        }
        this.pendingCaptures.push({ source, measured, slot: this.captureSlot });
        return measured;
      });
    }
    /** Native text uses the inspected line extents for ranges, while fallback
     * geometry retains the DOM boxes. The inspected rect also owns placement. */
    fragmentRect(source, rootRects, ranges) {
      const rects = [...rootRects];
      for (const range of source.ranges) {
        const geometry = ranges?.get(range);
        if (!geometry) {
          rects.push(...Array.from(range.getClientRects()).map((rect) => this.relative(rect)));
          continue;
        }
        const boxes = geometry.rects;
        const bounds = union(boxes.map((rect) => this.relative(rect)));
        if (bounds === null) continue;
        rects.push(boxes.some((rect) => rect.height > 0) ? { ...bounds, y: geometry.top, h: geometry.bottom - geometry.top } : bounds);
      }
      return union(rects);
    }
    /** Paint visibility is independent of the root's formatting box. Paragraph
     * capabilities are inspected only by TextMeasurement's native source walk. */
    fragmentPaint(source) {
      const elements = /* @__PURE__ */ new Set();
      const texts = [];
      const visit = (node, range) => {
        if (range && !range.intersectsNode(node)) return;
        const element = node instanceof Element ? node : node.parentElement;
        if (element.closest(REVEAL_HIDDEN)) return;
        if (node.nodeType === Node.TEXT_NODE) {
          if (node.nodeValue?.trim()) texts.push(node);
          return;
        }
        if (!(node instanceof Element)) return;
        elements.add(node);
        for (const child of node.childNodes) visit(child, range);
      };
      source.roots.forEach((root) => visit(root));
      for (const range of source.ranges) Array.from(range.startContainer.childNodes).forEach((node) => visit(node, range));
      const rects = [];
      const textPaint = texts.flatMap((text) => {
        const element = text.parentElement;
        if (!this.contentPainted(element) || px(this.style(element).fontSize, "font-size") === 0) return [false];
        const boxes = this.glyphRects(text).filter((rect) => rect.width > 0 && rect.height > 0);
        if (!boxes.length && !text.data.replace(/\p{Default_Ignorable_Code_Point}/gu, "").trim()) return [];
        boxes.forEach((rect) => rects.push(this.relative(rect)));
        return [boxes.length > 0];
      });
      const embedded = [...elements].filter((element) => element.matches(NON_TEXT));
      const embeddedPaint = embedded.map((element) => {
        if (!this.contentPainted(element)) return false;
        const rect = this.rect(element);
        if (rect.w <= 0 || rect.h <= 0) return false;
        rects.push(rect);
        return true;
      });
      let decoration = false;
      let decorationPaint = false;
      for (const element of elements) {
        if (!this.cssPainted(element)) continue;
        const rect = this.rect(element);
        if (rect.w <= 0 || rect.h <= 0) continue;
        const css = this.style(element);
        const paints = this.color(css.backgroundColor).a > 0 || css.backgroundImage !== "none" || css.boxShadow !== "none" || px(css.outlineWidth || "0px", "outline width") > 0 && !["none", "hidden"].includes(css.outlineStyle) && this.color(css.outlineColor).a > 0 || this.borderImage(element) || SIDES.some((side) => px(css[`border${side}Width`], "border width") > 0 && !["none", "hidden"].includes(css[`border${side}Style`]) && this.color(css[`border${side}Color`]).a > 0);
        if (paints) {
          decoration = true;
          if (this.boxPainted(element)) {
            rects.push(rect);
            decorationPaint = true;
          }
        }
        if (this.pseudos(element).some((pseudo) => this.pseudoPaints(element, pseudo))) {
          decoration = true;
          if (this.contentPainted(element)) {
            rects.push(rect);
            decorationPaint = true;
          }
        }
      }
      const hasContent = texts.some((text) => text.data.replace(/\p{Default_Ignorable_Code_Point}/gu, "").trim().length > 0) || embedded.length > 0;
      const hasPaint = textPaint.some(Boolean) || embeddedPaint.some(Boolean) || !hasContent && decorationPaint;
      return {
        bounds: union(rects),
        hasContent,
        hasPaint,
        clippedDecorationOnly: !hasContent && decoration && !decorationPaint,
        partial: [...textPaint, ...embeddedPaint].some((value) => !value) || [...elements].some((element) => this.isBlock(element) && !this.boxPainted(element))
      };
    }
    /** #808's hidden decision also applies to retained DOM boxes. */
    hiddenByPaint(paint, requiredRaster = false) {
      return paint.clippedDecorationOnly || (paint.hasContent || requiredRaster) && !paint.hasPaint;
    }
    classifyFragment(source, imageSlot, images, bounds, paint) {
      const requiredRaster = source.roots.some((root) => root.hasAttribute("data-peitho-export-raster"));
      if (this.hiddenByPaint(paint, requiredRaster)) return { kind: "hidden" };
      if (requiredRaster) {
        const hint = source.roots.find((root) => root.hasAttribute("data-peitho-export-raster")).getAttribute("data-peitho-export-raster");
        return { kind: "raster", ...hint ? { reason: JSON.parse(hint) } : {} };
      }
      if (!paint.hasContent && !paint.hasPaint && (!bounds || bounds.w <= 0 || bounds.h <= 0 || source.roots.some((root) => !this.boxPainted(root)))) {
        return imageSlot || source.roots.some((root) => root.matches("table")) ? { kind: "hidden" } : { kind: "native", frameless: true };
      }
      const table = source.roots.length === 1 && source.roots[0].matches("table") ? source.roots[0] : null;
      if (table && !source.table) return { kind: "raster", reason: {
        kind: "fragment",
        reason: { kind: "embeddedElement", tag: "table" }
      } };
      if (imageSlot || images.length > 0 && source.roots.every((root) => root.matches(PICTURE_ROOT))) {
        if (images.length !== 1 || source.roots.length !== 1 || !source.roots[0].matches("img")) {
          const embedded = source.roots.flatMap((root) => [root, ...root.querySelectorAll(NON_TEXT)]).find((root) => root.matches(NON_TEXT));
          return { kind: "raster", reason: { kind: "fragment", reason: {
            kind: "embeddedElement",
            tag: embedded?.tagName.toLowerCase() ?? "img"
          } } };
        }
        const reason = this.pictureGeometryReason(this.style(images[0]));
        if (reason) return { kind: "raster", reason: { kind: "fragment", reason } };
        const picture = this.picture(images[0]);
        return picture === null ? { kind: "raster", reason: { kind: "fragment", reason: { kind: "unsupportedPicturePainting" } } } : picture.rect.w <= 0 || picture.rect.h <= 0 ? { kind: "hidden" } : { kind: "native", picture };
      }
      if (table) {
        const grid = this.tableGrid(table);
        const tableReason = this.tableRasterReason(table, grid);
        if (tableReason !== null) return { kind: "raster", reason: { kind: "table", reason: tableReason } };
        if (!paint.partial) return { kind: "native", ...grid ? { grid } : {} };
      }
      if (paint.hasPaint && (bounds === null || bounds.w <= 0 || bounds.h <= 0)) {
        return { kind: "raster", reason: { kind: "fragment", reason: { kind: "boxlessRoot" } } };
      }
      if (paint.partial && paint.hasPaint) return { kind: "raster", reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } };
      return { kind: "native" };
    }
    paragraphRasterReason(source) {
      const style = this.style(source.element);
      if (style.direction === "rtl") return { kind: "rightToLeft" };
      if (this.normalizedTextAlign(style) === null) return { kind: "unsupportedAlignment", value: style.textAlign };
      if (style.textAlignLast !== "auto") return { kind: "textAlignLast", value: style.textAlignLast };
      return null;
    }
    textElementReason(element, root) {
      if (element.matches(NON_TEXT) || element.matches("table") && !root.matches("li,blockquote,td,th,.peitho-footnotes")) {
        return { kind: "embeddedElement", tag: element.tagName.toLowerCase() };
      }
      if (this.listMarker(element)?.retainedGlyph) {
        const style = this.style(element);
        const unpinned = [...BOX_PAINT, "filter", "backdrop-filter", "mix-blend-mode"].some((property) => /\bcurrentcolor\b/i.test(style.getPropertyValue(property).replace(/"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/g, "")));
        const stroke = px(this.pseudoStyle(element, "::marker").getPropertyValue("-webkit-text-stroke-width") || "0px", "marker text stroke width") > 0;
        if (unpinned || stroke) return { kind: "unseparableMarkerPaint" };
      }
      return null;
    }
    transfer(element, ...properties) {
      let decision = this.transfers.get(element);
      if (!decision) this.transfers.set(element, decision = /* @__PURE__ */ new Set());
      properties.forEach((property) => decision.add(property));
    }
    recordRunStyle(style) {
      const paint = this.runPaint.get(style);
      if (paint?.highlight) this.transfer(paint.highlight, "background-color");
      paint?.decorators.forEach((element) => this.textDecorators.add(element));
      this.fragmentClipsText ||= paint?.clipText ?? false;
    }
    pseudoStyle(element, selector) {
      let entries = this.pseudoStyles.get(element);
      if (!entries) this.pseudoStyles.set(element, entries = /* @__PURE__ */ new Map());
      let style = entries.get(selector);
      if (!style) entries.set(selector, style = this.win.getComputedStyle(element, selector));
      return style;
    }
    /** A generated box can share the adjoining text line in inline flow or as a float. */
    retainedPseudoBox(element, selector) {
      const style = this.pseudoStyle(element, selector);
      if (!style.content || ["none", "normal"].includes(style.content) || style.display === "none" || ["absolute", "fixed"].includes(style.position) || !this.contentPainted(element, style)) return false;
      return style.display === "contents" || style.display.startsWith("inline") || !!style.cssFloat && style.cssFloat !== "none";
    }
    /** Rect-less pseudos are retained unless computed values prove no space or paint. */
    emptyInlinePseudo(element, selector) {
      const style = this.pseudoStyle(element, selector);
      return ['""', "''"].includes(style.content) && (style.display === "inline" || style.display === "inline-block" && [style.width, style.height, style.minWidth, style.minHeight].every((value) => value === "0px")) && SIDES.every((side) => [style[`margin${side}`], style[`padding${side}`], style[`border${side}Width`]].every((value) => value === "0px")) && this.color(style.backgroundColor).a === 0 && style.backgroundImage === "none" && style.borderImageSource === "none" && style.boxShadow === "none" && style.filter === "none" && style.backdropFilter === "none" && ["none", "hidden"].includes(style.outlineStyle);
    }
    retainedBoxRects(node) {
      const owner = node instanceof Element ? node : node.parentElement;
      if (!owner || !(node instanceof Element ? this.boxPainted(owner) : this.contentPainted(owner))) return [];
      if (node.nodeType === Node.TEXT_NODE && !node.nodeValue?.trim()) return [];
      const range = this.doc.createRange();
      range.selectNode(node);
      const paint = this.fragmentPaint({
        id: "",
        roots: node instanceof Element ? [node] : [],
        ranges: node instanceof Element ? [] : [range]
      });
      if (this.hiddenByPaint(paint)) return [];
      return (node instanceof Element ? Array.from(node.getClientRects()) : this.glyphRects(node)).filter((rect) => rect.width > 0 && rect.height > 0);
    }
    pseudo(element, selector, marker = false) {
      const style = this.pseudoStyle(element, selector);
      if (!marker && (!style.content || ["none", "normal"].includes(style.content) || style.display === "none")) return null;
      const value = (property, fallback) => style.getPropertyValue(property) || fallback;
      const decoration = style.backgroundImage !== "none" || style.boxShadow !== "none" || !!style.borderImageSource && style.borderImageSource !== "none" || this.color(style.backgroundColor).a > 0 || !!style.outlineStyle && !["none", "hidden"].includes(style.outlineStyle) && px(style.outlineWidth, "pseudo outline width") > 0 && this.color(style.outlineColor).a > 0 || SIDES.some((side) => px(style[`border${side}Width`], "pseudo border width") > 0 && !["none", "hidden"].includes(style[`border${side}Style`]) && this.color(style[`border${side}Color`]).a > 0);
      return {
        selector,
        color: style.color,
        visibility: style.visibility,
        decoration: !!decoration,
        boxPaint: {
          "background-color": style.backgroundColor,
          "background-image": style.backgroundImage,
          "box-shadow": style.boxShadow,
          "border-image-source": style.borderImageSource || "none",
          "object-position": value("object-position", "50% 50%"),
          "outline-color": style.outlineColor || style.color,
          ...Object.fromEntries(SIDES.map((side) => [`border-${side.toLowerCase()}-color`, style[`border${side}Color`]]))
        },
        owner: "background",
        textPaint: {
          "-webkit-text-fill-color": this.textFill(style),
          "text-shadow": style.textShadow || "none",
          "-webkit-text-stroke-width": value("-webkit-text-stroke-width", "0px"),
          "-webkit-text-stroke-color": value("-webkit-text-stroke-color", style.color),
          "text-decoration-color": style.textDecorationColor || style.color,
          "text-emphasis-color": value("text-emphasis-color", style.color),
          "-webkit-text-emphasis-color": value("-webkit-text-emphasis-color", style.color)
        }
      };
    }
    pseudoPaints(element, pseudo) {
      const content = this.pseudoStyle(element, pseudo.selector).content;
      const style = this.style(element);
      const counter = pseudo.selector === "::marker" && content === "normal" && !!style.listStyleType && style.listStyleType !== "none" && (!style.listStyleImage || style.listStyleImage === "none");
      return pseudo.visibility === "visible" && (pseudo.decoration || (quotedContent(content)?.trim().length ?? 0) > 0 || counter || /(?:url|image-set|counter|counters|attr)\(/i.test(content));
    }
    /** The wire marker and capture rule share this cached decision. */
    listMarker(element, raster = false) {
      if (this.listMarkers.has(element)) {
        const marker2 = this.listMarkers.get(element);
        if (marker2 && raster) {
          marker2.owner = "raster";
          marker2.retainedGlyph = false;
        }
        return marker2;
      }
      const style = this.style(element);
      let marker = null;
      if (style.display === "list-item") {
        const pseudo = this.pseudo(element, "::marker", true);
        const markerStyle = this.pseudoStyle(element, "::marker");
        const content = markerStyle.content;
        const image = !!style.listStyleImage && style.listStyleImage !== "none";
        const normal = !content || content === "normal";
        const supported = ["disc", "circle", "square", "decimal", "lower-alpha", "upper-alpha", "lower-roman", "upper-roman"];
        const authoredType = style.listStyleType;
        const wireType = authoredType === "lower-latin" ? "lower-alpha" : authoredType === "upper-latin" ? "upper-alpha" : authoredType;
        const type = supported.find((type2) => type2 === wireType);
        const paint = isListItem(element) && !image && normal && type && this.normalizedTextAlign(style) === "left" && style.listStylePosition === "outside" && ["font-family", "font-size", "font-weight", "font-style"].every((property) => markerStyle.getPropertyValue(property) === style.getPropertyValue(property)) && (!numberedMarker(type) || !this.hasListCounterOverride(element) && supportedOrdinal(type, ordinal(element, element.parentElement))) && this.defaultCounterStyle(authoredType) ? { style: type, color: this.color(this.textFill(markerStyle), this.opacity(element) * Number(markerStyle.opacity || "1")) } : { style: "none" };
        const glyph = normal && !image && !!style.listStyleType && style.listStyleType !== "none" || !normal && content !== "none" && (quotedContent(content)?.trim().length ?? 1) > 0;
        marker = {
          pseudo,
          paint,
          retainedGlyph: !raster && paint.style === "none" && glyph,
          owner: raster ? "raster" : paint.style === "none" ? "background" : "native",
          capturePitch: glyph || image ? Math.max(this.lineHeight(element), px(markerStyle.fontSize, "marker font-size")) : null
        };
      }
      this.listMarkers.set(element, marker);
      return marker;
    }
    hasListCounterOverride(item) {
      const touchesListItem = (element) => ["counter-reset", "counter-increment", "counter-set"].some((property) => /(^|[^\w-])list-item(?=$|[^\w-])/.test(this.style(element).getPropertyValue(property)));
      if (item.parentElement.matches("ol[reversed]") || touchesListItem(item.parentElement)) return true;
      for (let sibling = item; sibling; sibling = sibling.previousElementSibling) {
        if (isListItem(sibling) && (sibling.hasAttribute("value") || touchesListItem(sibling))) return true;
      }
      return false;
    }
    defaultCounterStyle(type) {
      const cached = this.defaultCounterStyles.get(type);
      if (cached !== void 0) return cached;
      const seen = /* @__PURE__ */ new Set();
      const standard = (sheet) => {
        if (seen.has(sheet)) return true;
        seen.add(sheet);
        const visit = (rules) => Array.from(rules).every((rule) => {
          if (new RegExp(`^@counter-style\\s+${type}\\s*\\{`, "i").test(rule.cssText)) return false;
          if ("styleSheet" in rule && rule.styleSheet && !standard(rule.styleSheet)) return false;
          return !("cssRules" in rule) || visit(rule.cssRules);
        });
        try {
          return visit(sheet.cssRules);
        } catch {
          return false;
        }
      };
      const standardType = ["disc", "circle", "square", "decimal"].includes(type) || Array.from(this.doc.styleSheets).every(standard);
      this.defaultCounterStyles.set(type, standardType);
      return standardType;
    }
    textFill(style) {
      const fill = style.getPropertyValue("-webkit-text-fill-color").trim();
      return !fill || /^currentcolor$/i.test(fill) ? style.color : fill;
    }
    clipText(element) {
      const style = this.style(element);
      return [style.getPropertyValue("background-clip"), style.getPropertyValue("-webkit-background-clip")].some((value) => value.split(",").some((clip) => clip.trim() === "text"));
    }
    borderImage(element) {
      const source = this.style(element).borderImageSource;
      return !!source && source !== "none";
    }
    note(fragment, kind, detail) {
      if (fragment.diagnostics.some((note) => note.kind === kind)) return;
      fragment.diagnostics.push({
        key: this.capturePage.key,
        step: this.capturePage.step,
        slot: fragment.slot,
        fragment: fragment.target === "slot" ? null : fragment.measured.id,
        kind,
        ...detail ? { detail } : {}
      });
    }
    pseudos(element) {
      return ["::before", "::after"].flatMap((selector) => {
        const pseudo = this.pseudo(element, selector);
        return pseudo ? [pseudo] : [];
      });
    }
    recordIsolation() {
      const page = this.capturePage;
      const label = `export measurement page ${page.key} step ${page.step}`;
      const ancestors = /* @__PURE__ */ new Set();
      for (let parent = page.slide.parentElement; parent; parent = parent.parentElement) ancestors.add(parent);
      page.ancestors = Array.from(ancestors);
      for (const element of this.doc.querySelectorAll("html, body, body *")) {
        if (element.hasAttribute(CAPTURE_KEEP)) throw new Error(`ExportCaptureDomError: ${label}: reserved capture attribute ${CAPTURE_KEEP}`);
        if (element.closest(REVEAL_HIDDEN)) continue;
        if (element === page.slide || page.slide.contains(element)) {
          page.isolation.push({
            element,
            visibility: this.style(element).visibility,
            boxPainted: this.boxPainted(element),
            contentPainted: this.contentPainted(element),
            pseudos: this.pseudos(element)
          });
        } else if (ancestors.has(element)) recordCaptureGuard(page, `${label} isolation ancestor ${element.tagName}`, element, true);
        else {
          const rect = element.getBoundingClientRect();
          if (rect.right > this.origin.left && rect.left < this.origin.left + page.clip.width && rect.bottom > this.origin.top && rect.top < this.origin.top + page.clip.height) {
            page.outside.push({ element, visibility: this.style(element).visibility, pseudos: this.pseudos(element) });
            recordCaptureGuard(page, `${label} overlapping outside element ${element.tagName}`, element, true);
          }
        }
      }
    }
    /** Effects remain CSS-only, so no affected box, cell paint or highlight transfers. */
    effects(element) {
      const style = this.style(element);
      return [
        ...style.filter && style.filter !== "none" ? ["filter"] : [],
        ...style.backdropFilter && style.backdropFilter !== "none" ? ["backdrop-filter"] : [],
        ...style.mixBlendMode && style.mixBlendMode !== "normal" ? ["mix-blend-mode"] : []
      ];
    }
    affected(element) {
      for (let current = element; current; current = current.parentElement) {
        const style = this.style(current);
        const outline = style.outlineStyle && !["none", "hidden"].includes(style.outlineStyle) && px(style.outlineWidth || "0px", "outline width") > 0;
        if (this.effects(current).length || outline) return true;
        if (current === this.slide) break;
      }
      return false;
    }
    assertTextElement(element) {
      if (element.matches(NON_TEXT)) {
        throw new ExportUnsupportedContentError(this.context, element.tagName.toLowerCase());
      }
    }
    recordTextDecorators() {
      const covered = (node) => this.pendingCaptures.some(({ source }) => source.roots.some((root) => root.contains(node)) || source.ranges.some((range) => range.intersectsNode(node)));
      for (const element of this.textDecorators) {
        const walker = this.doc.createTreeWalker(element, NodeFilter.SHOW_TEXT);
        let staticText = false;
        let joiningText = false;
        for (let node = walker.nextNode(); node; node = walker.nextNode()) {
          if (node.nodeValue && !node.parentElement.closest(REVEAL_HIDDEN) && this.contentPainted(node.parentElement) && !covered(node)) {
            const range = this.doc.createRange();
            range.selectNodeContents(node);
            if (Array.from(range.getClientRects()).some((rect) => rect.width > 0 && rect.height > 0)) {
              if (node.nodeValue.trim()) staticText = true;
              else joiningText = true;
            }
          }
        }
        const generatedText = [element, ...element.querySelectorAll("*")].some((node) => {
          if (node.closest(REVEAL_HIDDEN)) return false;
          return ["::before", "::after"].some((selector) => {
            const style = this.pseudoStyle(node, selector);
            return style.display === "inline" && !["absolute", "fixed"].includes(style.position) && (quotedContent(style.content)?.length ?? 0) > 0;
          });
        });
        const fragments = this.capturePage.fragments.filter((entry) => entry.elements.some((record) => element.contains(record.element)));
        if (staticText) {
          const fragment = fragments[0];
          if (fragment) throw new Error(`ExportCaptureOwnershipError: page ${this.capturePage.key} step ${this.capturePage.step} slot ${fragment.slot} fragment ${fragment.measured.id}: ancestor text decoration spans static layout text and editable content; its painting cannot be separated without changing the DOM`);
        } else {
          this.capturePage.textDecorators.push(element);
          if (generatedText) for (const fragment of fragments) this.note(fragment, "generated-decoration");
          if (joiningText) for (const fragment of fragments) this.note(fragment, "joining-decoration");
        }
      }
    }
    /** Record paint ownership at the same seam that emits boxes/decorations/highlights. */
    recordFragmentCapture(source, measured) {
      if (measured.content.kind === "hidden") return;
      const elements = /* @__PURE__ */ new Set();
      const visit = (element, range) => {
        if (element.closest(REVEAL_HIDDEN) || range && !range.intersectsNode(element)) return;
        elements.add(element);
        for (const child of element.children) visit(child, range);
      };
      source.roots.forEach((element) => visit(element));
      for (const range of source.ranges) {
        const container = range.commonAncestorContainer;
        const element = container.nodeType === Node.ELEMENT_NODE ? container : container.parentElement;
        for (const child of element.children) visit(child, range);
        elements.add(element);
      }
      for (const element of this.transfers.keys()) {
        if (source.roots.some((root) => root.contains(element)) || source.ranges.some((range) => range.intersectsNode(element))) {
          elements.add(element);
        }
      }
      const label = `export measurement page ${this.capturePage.key} step ${this.capturePage.step} slot ${this.captureSlot}` + (source.scope === "slot" ? "" : ` fragment ${source.id}`);
      const origin = this.origin;
      for (const root of source.roots) recordCaptureGuard(
        this.capturePage,
        label,
        root,
        false,
        measured.content.kind === "table" ? () => this.tableGrid(root, origin) : void 0
      );
      for (const range of source.ranges) recordCaptureGuard(this.capturePage, label, range);
      const records = [];
      const clipTextAncestors = [];
      if (source.scope === "slot") for (let parent = source.roots[0].parentElement; parent; parent = parent.parentElement) {
        if (this.clipText(parent)) clipTextAncestors.push(parent);
        if (parent === this.slide) break;
      }
      const fragment = {
        slot: this.captureSlot,
        target: source.scope ?? "fragment",
        measured,
        roots: source.roots,
        elements: records,
        clipTextAncestors,
        diagnostics: [],
        rasterReady: false
      };
      if (this.clipTextFragments.has(measured) || clipTextAncestors.length) this.note(fragment, "clip-text");
      const raster = measured.content.kind === "raster";
      for (const element of elements) {
        const style = this.style(element);
        const inlineContainer = source.ranges.some((range) => range.commonAncestorContainer === element);
        const rasterContent = measured.content.kind === "raster" && !inlineContainer && (source.scope === "slot" || source.roots.length !== 1 || element !== source.roots[0] || style.display === "list-item");
        const paint = [];
        const activePaint = /* @__PURE__ */ new Set();
        const add = (property, value, active) => {
          if (active) activePaint.add(property);
          paint.push({ property, value, owner: rasterContent ? "raster" : this.transfers.get(element)?.has(property) ? "shape" : "background" });
        };
        add("background-color", style.backgroundColor, this.color(style.backgroundColor, this.opacity(element)).a > 0);
        add("background-image", style.backgroundImage, style.backgroundImage !== "none");
        add("border-image-source", style.borderImageSource || "none", this.borderImage(element));
        add("box-shadow", style.boxShadow, style.boxShadow !== "none");
        add("outline-color", style.outlineColor, px(style.outlineWidth || "0px", "outline width") > 0 && !["none", "hidden"].includes(style.outlineStyle) && this.color(style.outlineColor).a > 0);
        add("filter", style.filter || "none", !!style.filter && style.filter !== "none");
        add("backdrop-filter", style.backdropFilter || "none", !!style.backdropFilter && style.backdropFilter !== "none");
        add("mix-blend-mode", style.mixBlendMode || "normal", !!style.mixBlendMode && style.mixBlendMode !== "normal");
        for (const side of SIDES) add(
          `border-${side.toLowerCase()}-color`,
          style[`border${side}Color`],
          px(style[`border${side}Width`], "capture border width") > 0 && !["none", "hidden"].includes(style[`border${side}Style`]) && this.color(style[`border${side}Color`], this.opacity(element)).a > 0
        );
        const retained = paint.filter(({ property, owner }) => activePaint.has(property) && owner === "background");
        const pseudos = this.pseudos(element).map((pseudo) => ({
          ...pseudo,
          owner: rasterContent ? "raster" : "background"
        }));
        const listImage = !!style.listStyleImage && style.listStyleImage !== "none";
        const marker = this.listMarker(element, raster);
        let pinColor = false;
        for (let parent = element.parentElement; parent && this.slide.contains(parent); parent = parent.parentElement) {
          pinColor ||= this.listMarker(parent)?.retainedGlyph ?? false;
        }
        const kinds = /* @__PURE__ */ new Set();
        if (!rasterContent && this.boxPainted(element)) {
          if (retained.some(({ property }) => property === "outline-color")) kinds.add("outline");
          for (let current = element; current; current = current.parentElement) {
            if (!raster) for (const kind of this.effects(current)) kinds.add(kind);
            if (current === this.slide) break;
          }
          if (listImage) kinds.add("list-image");
          if (this.borderImage(element)) kinds.add("border-image");
        }
        if (!rasterContent && !inlineContainer && this.boxPainted(element)) {
          if (!this.clipText(element) && retained.some(({ property }) => property === "background-image")) {
            const gradient = /gradient\(/i.test(style.backgroundImage);
            if (gradient) kinds.add("gradient");
            if (!gradient || /(?:url|image-set|cross-fade|paint)\(/i.test(style.backgroundImage)) kinds.add("image");
          }
          if (retained.some(({ property }) => property === "box-shadow")) kinds.add("shadow");
          if (!this.borderImage(element) && retained.some(({ property }) => property.startsWith("border-"))) kinds.add("border");
          if (!kinds.size && retained.some(({ property }) => property === "background-color")) {
            kinds.add([
              style.borderTopLeftRadius,
              style.borderTopRightRadius,
              style.borderBottomLeftRadius,
              style.borderBottomRightRadius
            ].some((radius) => radius !== "0px") ? "radius" : "fill");
          }
        }
        const generatedPaints = (pseudo) => this.contentPainted(element, this.pseudoStyle(element, pseudo.selector)) && this.pseudoPaints(element, pseudo);
        if (!rasterContent && (pseudos.some(generatedPaints) || marker?.paint.style === "none" && generatedPaints(marker.pseudo))) kinds.add("generated");
        for (const kind of kinds) {
          this.note(fragment, kind, ["filter", "backdrop-filter", "mix-blend-mode"].includes(kind) ? `CSS ${kind} is not carried to editable shape properties.` : void 0);
        }
        records.push({
          element,
          paint,
          visibility: style.visibility,
          image: element.matches("img"),
          rasterContent,
          pseudos,
          marker,
          color: style.color,
          pinColor
        });
      }
      this.capturePage.fragments.push(fragment);
    }
    emptyBox() {
      return { fill: null, border: null, radiusPx: 0, ownership: "shape" };
    }
    /** The single native-table classifier; raster reasons stay attached to the wire value. */
    tableRasterReason(table, grid) {
      if (this.clippedOrTransformed(this.rect(table), table)) return "clippedOrTransformed";
      const collapsed = this.style(table).borderCollapse === "collapse";
      const edges = (element) => {
        const css = this.style(element);
        return SIDES.map((side) => {
          const width = px(css[`border${side}Width`], `cell border-${side} width`);
          const style = css[`border${side}Style`];
          const color = this.color(css[`border${side}Color`], this.opacity(element));
          return { hidden: style === "hidden", line: this.boxPainted(element) && width > 0 && !["none", "hidden"].includes(style) && color.a > 0 ? { width, style, color } : null };
        });
      };
      let unsupportedPaint = false;
      const rows = Array.from(table.rows, (row) => Array.from(row.cells));
      const lines = rows.map((row) => row.map((cell) => {
        const css = this.style(cell);
        unsupportedPaint ||= css.backgroundImage !== "none" || /\binset\b/.test(css.boxShadow) || this.borderImage(cell) || this.clipText(cell) || this.affected(cell);
        const borders = edges(cell);
        unsupportedPaint ||= borders.some(({ line }) => line && line.style !== "solid");
        return borders;
      }));
      const structural = collapsed ? [table, ...table.querySelectorAll("tr,thead,tbody,tfoot,col,colgroup")].filter((element) => element.closest("table") === table).map((element) => ({ element, borders: edges(element) })) : [];
      if (unsupportedPaint || structural.some(({ borders }) => borders.some(({ line }) => line))) {
        return "unsupportedCellBorders";
      }
      if (!this.tableTiles(table, grid, collapsed)) return "nonTilingCells";
      const segments = (element) => {
        const { x, y, w, h } = this.rect(element);
        return [[x, y, y + h], [y, x, x + w], [x + w, y, y + h], [y + h, x, x + w]];
      };
      const hidden = structural.flatMap(({ element, borders }) => borders.flatMap((edge, side) => edge.hidden ? [{ side, segment: segments(element)[side] }] : []));
      for (const [r, row] of lines.entries()) {
        for (const [c, cell] of row.entries()) {
          if (hidden.length) {
            const sides = segments(rows[r][c]);
            if (hidden.some(({ side, segment: [at, start, end] }) => cell.some(({ line }, i) => line && i % 2 === side % 2 && Math.abs(sides[i][0] - at) <= GEOMETRY_TOLERANCE_PX && Math.min(sides[i][2], end) - Math.max(sides[i][1], start) > GEOMETRY_TOLERANCE_PX))) {
              return "unsupportedCellBorders";
            }
          }
          for (const [edge, facing] of [[cell[2], row[c + 1]?.[0]], [cell[3], lines[r + 1]?.[c]?.[1]]]) {
            if (collapsed && (edge?.hidden && facing?.line || edge?.line && facing?.hidden)) {
              return "unsupportedCellBorders";
            }
            const line = edge?.line, opposite = facing?.line;
            if (!line || !opposite) continue;
            if (JSON.stringify(line) !== JSON.stringify(opposite)) return "conflictingCellBorders";
            if (!collapsed) return "separateCellBorders";
          }
        }
      }
      return null;
    }
    /** The single native table frame definition, also read by the capture guard. */
    tableGrid(table, origin = this.origin) {
      return union(Array.from(table.rows).flatMap((row) => Array.from(row.cells, (cell) => this.relative(cell.getBoundingClientRect(), origin))));
    }
    /** Cells tile the grid; only collapsed outer strokes may grow the table box. */
    tableTiles(table, frame, collapsed) {
      if (frame === null) return false;
      const rows = Array.from(table.rows);
      const near = (a, b) => Math.abs(a - b) <= GEOMETRY_TOLERANCE_PX;
      const outer = [
        rows.flatMap((row) => Array.from(row.cells).slice(0, 1)),
        Array.from(rows[0]?.cells ?? []),
        rows.flatMap((row) => Array.from(row.cells).slice(-1)),
        Array.from(rows.at(-1)?.cells ?? [])
      ];
      const slack = outer.map((cells, side) => collapsed ? Math.max(0, ...cells.map((cell) => {
        const css = this.style(cell);
        return ["none", "hidden"].includes(css[`border${SIDES[side]}Style`]) ? 0 : px(css[`border${SIDES[side]}Width`], "collapsed outer border width") / 2;
      })) : 0);
      const box = this.rect(table);
      const outsets = [frame.x - box.x, frame.y - box.y, box.x + box.w - frame.x - frame.w, box.y + box.h - frame.y - frame.h];
      if (outsets.some((value, side) => value < -GEOMETRY_TOLERANCE_PX || value > slack[side] + GEOMETRY_TOLERANCE_PX)) return false;
      let y = frame.y;
      const columns = Array.from(rows[0]?.cells ?? [], (cell) => this.rect(cell).w);
      if (!columns.length || !near(columns.reduce((a, b) => a + b, 0), frame.w)) return false;
      for (const row of rows) {
        if (!row.cells.length) return false;
        const rowRect = this.rect(row);
        if (!near(rowRect.y, y) || !near(rowRect.h, this.rect(row.cells[0]).h) || row.cells.length !== columns.length) return false;
        let x = frame.x;
        for (const [i, cell] of Array.from(row.cells).entries()) {
          const r = this.rect(cell);
          if (!(r.w > 0 && r.h > 0) || !near(r.x, x) || !near(r.y, y) || !near(r.w, columns[i]) || !near(r.h, rowRect.h)) return false;
          x += r.w;
        }
        if (!near(x, frame.x + frame.w)) return false;
        y += rowRect.h;
      }
      return near(y, frame.y + frame.h);
    }
    /** Walk the containing-block chain as well as DOM ancestry. An out-of-flow
     * box escapes intervening overflow until its containing block is reached.
     * https://www.w3.org/TR/css-position-3/#def-cb */
    *clipAncestors(start, policy, target) {
      let positioning = null;
      let uncertainContainer = false;
      for (let ancestor = start; ancestor; ancestor = ancestor.parentElement) {
        const css = this.style(ancestor);
        const hasBox = !["none", "contents"].includes(css.display);
        const nonNone = (value) => !!value && value !== "none";
        const willChange = css.willChange.split(/\s*,\s*/);
        const fixedContainer = hasBox && css.display !== "inline" && ([css.transform, css.translate, css.rotate, css.scale, css.perspective, css.filter, css.backdropFilter].some(nonNone) || /(?:^|\s)(?:layout|paint|strict|content)(?:\s|$)/.test(css.contain) || ["auto", "hidden"].includes(css.contentVisibility) || willChange.some((value) => ["transform", "translate", "rotate", "scale", "perspective", "filter", "backdrop-filter"].includes(value)));
        const establishesContainer = fixedContainer || positioning === "absolute" && hasBox && ["relative", "absolute", "fixed", "sticky"].includes(css.position);
        if (policy === "visibility" && positioning && !establishesContainer && hasBox && css.display !== "inline" && willChange.includes("contain")) uncertainContainer = true;
        if (positioning && establishesContainer) positioning = null;
        let clip = uncertainContainer || target === "box" && ancestor === start ? null : this.effectiveClipRect(ancestor, start, css, positioning === null, policy);
        if (policy === "visibility") for (const region of [this.clipPathRect(ancestor, css), this.legacyClipRect(ancestor, css)]) {
          if (region) clip = clip ? {
            left: Math.max(clip.left, region.left),
            top: Math.max(clip.top, region.top),
            right: Math.min(clip.right, region.right),
            bottom: Math.min(clip.bottom, region.bottom),
            rounded: false
          } : region;
        }
        yield { css, clip };
        if (policy === "visibility" && ancestor.matches(":modal, :popover-open")) break;
        if (positioning === null && hasBox && (css.position === "absolute" || css.position === "fixed")) positioning = css.position;
        if (ancestor === this.slide) break;
      }
    }
    /** Clip offsets require one unfragmented HTML reference box. */
    clipReferenceBox(element, css, reference = "border-box") {
      if (element.namespaceURI !== "http://www.w3.org/1999/xhtml" || ["none", "contents"].includes(css.display) || element.getClientRects().length !== 1) return null;
      const box = this.rect(element);
      const edge = (side) => {
        if (reference === "margin-box") return -computedPx(css[`margin${side}`]);
        return (reference === "border-box" ? 0 : computedPx(css[`border${side}Width`])) + (reference === "content-box" ? computedPx(css[`padding${side}`]) : 0);
      };
      const [left, top, right, bottom] = SIDES.map(edge);
      const x = box.x + left, y = box.y + top;
      const w = Math.max(0, box.w - left - right), h = Math.max(0, box.h - top - bottom);
      if (![x, y, w, h].every(Number.isFinite)) return null;
      return { x, y, w, h };
    }
    /** Legacy clip uses border-box offsets and only applies to absolute/fixed boxes.
     * Chrome serializes both authored rect grammars with commas and px lengths. */
    legacyClipRect(element, css) {
      if (!["absolute", "fixed"].includes(css.position)) return null;
      const match = css.clip?.match(/^rect\(([^()]*)\)$/);
      if (!match) return null;
      const args = match[1].trim().split(/\s*,\s*/);
      if (args.length !== 4) return null;
      const box = this.clipReferenceBox(element, css);
      if (!box) return null;
      const edges = args.map((value, i) => value === "auto" ? i === 1 ? box.w : i === 2 ? box.h : 0 : computedPx(value));
      if (!edges.every(Number.isFinite)) return null;
      return { left: box.x + edges[3], top: box.y + edges[0], right: box.x + edges[1], bottom: box.y + edges[2], rounded: false };
    }
    /** Only resolve shapes whose empty region can be proved from a single CSS
     * box. Unknown syntax/geometry stays visible; radii cannot empty an inset. */
    clipPathRect(element, css) {
      const raw = css.clipPath;
      if (!raw || raw === "none") return null;
      const shape = raw.match(/^(?:(border-box|padding-box|content-box|margin-box)\s+)?(inset|rect|xywh|circle|ellipse)\((.*)\)(?:\s+(border-box|padding-box|content-box|margin-box))?$/);
      if (!shape || shape[1] && shape[4]) return null;
      const box = this.clipReferenceBox(element, css, shape[1] ?? shape[4] ?? "border-box");
      if (!box) return null;
      const { x, y, w, h } = box;
      const tokens = (raw2) => raw2.trim().match(/calc\([^()]*\)|[^\s]+/g) ?? [];
      const args = tokens(shape[3].split(/\s+round\s+/)[0]);
      const length = (raw2, basis) => this.pictureLength(raw2, basis) ?? NaN;
      let bounds;
      if (shape[2] === "circle" || shape[2] === "ellipse") {
        const radii = tokens(shape[3].split(/\s+at\s+/)[0]);
        if (radii.length !== (shape[2] === "circle" ? 1 : 2)) return null;
        const values = radii.map((radius, i) => length(
          radius,
          shape[2] === "circle" ? Math.hypot(w, h) / Math.SQRT2 : i === 0 ? w : h
        ));
        if (!values.every((value) => Number.isFinite(value) && value >= 0) || !values.includes(0)) return null;
        bounds = [x, y, x, y];
      } else if (shape[2] === "inset") {
        if (args.length < 1 || args.length > 4) return null;
        const offsets = [args[0], args[1] ?? args[0], args[2] ?? args[0], args[3] ?? args[1] ?? args[0]].map((value, i) => length(value, i % 2 === 0 ? h : w));
        bounds = [x + offsets[3], y + offsets[0], x + w - offsets[1], y + h - offsets[2]];
      } else {
        if (args.length !== 4) return null;
        if (shape[2] === "rect") {
          const edges = args.map((value, i) => value === "auto" ? i === 1 ? w : i === 2 ? h : 0 : length(value, i % 2 === 0 ? h : w));
          bounds = [x + edges[3], y + edges[0], x + edges[1], y + edges[2]];
        } else {
          const [dx, dy, width, height] = args.map((value, i) => length(value, i % 2 === 0 ? w : h));
          if (width < 0 || height < 0) return null;
          bounds = [x + dx, y + dy, x + dx + width, y + dy + height];
        }
      }
      if (!bounds.every(Number.isFinite)) return null;
      return { left: bounds[0], top: bounds[1], right: bounds[2], bottom: bounds[3], rounded: false };
    }
    /** An effective per-axis clip, or none when it cannot prove paint is clipped.
     * Overflow applies to block/flex/grid containers, not contents or ordinary
     * inline boxes. Clip margins use their authored reference box, per
     * https://www.w3.org/TR/css-overflow-3/#overflow-clip-margin */
    effectiveClipRect(ancestor, start, css, onContainingBlockChain, policy) {
      const legacy = policy === "main";
      if (!legacy && (!onContainingBlockChain || !["block", "flow-root", "inline-block", "list-item", "flex", "inline-flex", "grid", "inline-grid"].includes(css.display))) return null;
      if (ancestor === start && start.matches("img")) return null;
      const paintContainment = /(?:^|\s)(?:paint|strict|content)(?:\s|$)/.test(css.contain) || ["auto", "hidden"].includes(css.contentVisibility);
      const clips = (axis) => paintContainment || ["hidden", "clip", "scroll", "auto"].includes(axis);
      const clipX = clips(css.overflowX), clipY = clips(css.overflowY);
      if (!clipX && !clipY) return null;
      const marginX = !legacy && (paintContainment || css.overflowX === "clip");
      const marginY = !legacy && (paintContainment || css.overflowY === "clip");
      let reference = "padding-box", margin = 0;
      if (marginX || marginY) {
        const tokens = (css.overflowClipMargin || "0px").trim().split(/\s+/);
        const box = tokens.find((value) => ["content-box", "padding-box", "border-box"].includes(value));
        const lengths = tokens.filter((value) => value !== box);
        if (lengths.length > 1 || lengths.length === 1 && !/^(?:\d*\.)?\d+px$/.test(lengths[0])) return null;
        reference = box ?? reference;
        margin = lengths.length ? Number.parseFloat(lengths[0]) : 0;
        if (!Number.isFinite(margin)) return null;
      }
      const borderBox = this.rect(ancestor);
      const inset = (side, expanded) => {
        const edge = expanded ? reference : "padding-box";
        const length = (raw) => legacy ? px(raw, "ancestor clip inset") : /^(?:\d*\.)?\d+px$/.test(raw) ? Number.parseFloat(raw) : NaN;
        return (edge === "border-box" ? 0 : length(css[`border${side}Width`])) + (edge === "content-box" ? length(css[`padding${side}`]) : 0) - (expanded ? margin : 0);
      };
      const clip = {
        left: clipX ? borderBox.x + inset("Left", marginX) : -Infinity,
        top: clipY ? borderBox.y + inset("Top", marginY) : -Infinity,
        right: clipX ? borderBox.x + borderBox.w - inset("Right", marginX) : Infinity,
        bottom: clipY ? borderBox.y + borderBox.h - inset("Bottom", marginY) : Infinity,
        rounded: [css.borderTopLeftRadius, css.borderTopRightRadius, css.borderBottomRightRadius, css.borderBottomLeftRadius].some((raw) => raw.trim().split(/\s+/).some((value) => Number.parseFloat(value) !== 0))
      };
      return Object.values(clip).some((value) => typeof value === "number" && Number.isNaN(value)) ? null : clip;
    }
    /** Only a clipper with an empty clipped axis hides content. Paint outside a
     * nonempty clipper keeps main's classification; uncertain geometry is visible. */
    paintSurvivesEmptyClips(start, target) {
      const survival = this.clipSurvival.get(start) ?? {};
      const cached = survival[target];
      if (cached !== void 0) return cached;
      const ancestors = [...this.clipAncestors(start, "visibility", target)];
      const survives = ancestors.some(({ css }) => this.nonIdentityTransform(css) || css.perspective && css.perspective !== "none" || css.zoom && !["1", "normal", "100%"].includes(css.zoom) || css.columnCount && !["auto", "1"].includes(css.columnCount) || css.columnWidth && css.columnWidth !== "auto") || ancestors.every(({ clip }) => clip === null || clip.right > clip.left && clip.bottom > clip.top);
      survival[target] = survives;
      this.clipSurvival.set(start, survival);
      return survives;
    }
    /** Identity transforms establish containing blocks without changing clip geometry. */
    nonIdentityTransform(css) {
      const identity = (raw) => {
        if (!raw || raw === "none") return true;
        const matrix = raw.match(/^matrix(3d)?\(([^)]*)\)$/);
        if (!matrix) return false;
        const expected = matrix[1] ? [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] : [1, 0, 0, 1, 0, 0];
        const values = matrix[2].split(",").map(Number);
        return values.length === expected.length && values.every((value, i) => value === expected[i]);
      };
      const neutral = (raw, scale = false) => !raw || raw === "none" || raw.trim().split(/\s+/).every((value) => /^[+-]?(?:\d*\.)?\d+(?:px|%)?$/.test(value) && Number.parseFloat(value) === (scale ? value.endsWith("%") ? 100 : 1 : 0));
      const unrotated = (raw) => !raw || raw === "none" || /^[+-]?0(?:\.0+)?(?:deg|rad|grad|turn)$/.test(raw.trim().split(/\s+/).at(-1));
      return !identity(css.transform) || !neutral(css.translate) || !unrotated(css.rotate) || !neutral(css.scale, true);
    }
    /** The shared ancestor walk retains main's native picture/table eligibility. */
    clippedOrTransformed(painted, start) {
      for (const { css, clip } of this.clipAncestors(start, "main", "content")) {
        if ([css.clipPath, css.maskImage, css.webkitMaskImage, css.filter].some((v) => v && v !== "none") || this.nonIdentityTransform(css)) return true;
        if (clip && (clip.rounded || painted.x < clip.left || painted.x + painted.w > clip.right || painted.y < clip.top || painted.y + painted.h > clip.bottom)) return true;
      }
      return false;
    }
    /** The native parser and classifier consume exactly the same length grammar. */
    pictureLength(raw, basis) {
      const value = raw.trim();
      if (value === "0") return 0;
      if (/^[+-]?(?:\d*\.)?\d+(?:px|%)$/.test(value)) {
        const length = Number.parseFloat(value) * (value.endsWith("%") ? basis / 100 : 1);
        return Number.isFinite(length) ? length : null;
      }
      if (value.startsWith("calc(") && value.endsWith(")")) {
        const compact = value.slice(5, -1).replace(/\s+/g, "");
        const terms = compact.match(/[+-]?(?:\d*\.)?\d+(?:px|%)/g);
        if (terms && terms.join("").replace(/^\+/, "") === compact.replace(/^\+/, "")) {
          const lengths = terms.map((term) => this.pictureLength(term, basis));
          if (lengths.every((length) => length !== null)) {
            const sum = lengths.reduce((sum2, length) => sum2 + length, 0);
            if (Number.isFinite(sum)) return sum;
          }
        }
      }
      return null;
    }
    pictureGeometryReason(style) {
      const unsupported = (property, value) => ({ kind: "unsupportedPictureGeometry", property, value });
      if (!["fill", "contain", "cover", "none", "scale-down"].includes(style.objectFit)) {
        return unsupported("object-fit", style.objectFit);
      }
      for (const [property, value] of [
        ["object-position", style.objectPosition],
        ["border-top-left-radius", style.borderTopLeftRadius],
        ["border-top-right-radius", style.borderTopRightRadius],
        ["border-bottom-left-radius", style.borderBottomLeftRadius],
        ["border-bottom-right-radius", style.borderBottomRightRadius]
      ]) {
        const parts = value.trim().match(/calc\([^)]*\)|\S+/g) ?? [];
        if (parts.length < (property === "object-position" ? 2 : 1) || parts.length > 2 || parts.some((part) => this.pictureLength(part, 1) === null)) return unsupported(property, value);
      }
      return null;
    }
    /** Resolve the replaced content and its content clip exactly once, before capture. */
    picture(image) {
      const style = this.style(image);
      const viewBox = style.getPropertyValue("object-view-box");
      if (viewBox && viewBox !== "none" || style.content && style.content !== "normal" || [style.overflowX, style.overflowY].some((v) => v && !["clip", "hidden"].includes(v))) return null;
      const border = this.rect(image);
      const content = this.contentBox(image);
      if (content.w <= 0 || content.h <= 0) return { rect: content, crop: null, radius: 0 };
      const length = (raw, basis) => {
        const value = this.pictureLength(raw, basis);
        if (value !== null) return value;
        throw new Error(`Unsupported computed image length: ${raw}`);
      };
      const corners = [
        style.borderTopLeftRadius,
        style.borderTopRightRadius,
        style.borderBottomRightRadius,
        style.borderBottomLeftRadius
      ].map((raw) => {
        const parts = raw.trim().match(/calc\([^)]*\)|\S+/g);
        return [length(parts[0], border.w), length(parts[1] ?? parts[0], border.h)];
      });
      const factor = Math.min(1, ...[
        [border.w, corners[0][0] + corners[1][0]],
        [border.w, corners[3][0] + corners[2][0]],
        [border.h, corners[0][1] + corners[3][1]],
        [border.h, corners[1][1] + corners[2][1]]
      ].filter(([, sum]) => sum > 0).map(([side, sum]) => side / sum));
      const insets = [
        content.x - border.x,
        content.y - border.y,
        border.x + border.w - content.x - content.w,
        border.y + border.h - content.y - content.h
      ];
      const inner = corners.map(([rx, ry], i) => [
        Math.max(0, rx * factor - insets[i === 0 || i === 3 ? 0 : 2]),
        Math.max(0, ry * factor - insets[i < 2 ? 1 : 3])
      ]);
      const radius = inner[0][0];
      if (inner.some(([rx, ry]) => Math.abs(rx - radius) > 1e-8 || Math.abs(ry - radius) > 1e-8)) return null;
      const fit = style.objectFit;
      if (!["fill", "contain", "cover", "none", "scale-down"].includes(fit)) {
        throw new Error(`Unsupported computed image fit: ${fit}`);
      }
      let w = content.w, h = content.h;
      if (fit !== "fill") {
        if (!(image.naturalWidth > 0 && image.naturalHeight > 0)) throw new Error("Image has no natural size");
        const contain = Math.min(w / image.naturalWidth, h / image.naturalHeight);
        const scale = fit === "cover" ? Math.max(w / image.naturalWidth, h / image.naturalHeight) : fit === "none" ? 1 : fit === "scale-down" ? Math.min(1, contain) : contain;
        w = image.naturalWidth * scale;
        h = image.naturalHeight * scale;
      }
      const position = style.objectPosition.match(/calc\([^)]*\)|\S+/g);
      if (position?.length !== 2) throw new Error(`Unsupported computed image position: ${style.objectPosition}`);
      const offsets = [length(position[0], content.w - w), length(position[1], content.h - h)];
      const x = content.x + offsets[0], y = content.y + offsets[1];
      const painted = {
        x: Math.max(x, content.x),
        y: Math.max(y, content.y),
        w: Math.max(0, Math.min(x + w, content.x + content.w) - Math.max(x, content.x)),
        h: Math.max(0, Math.min(y + h, content.y + content.h) - Math.max(y, content.y))
      };
      const cropPx = {
        l: Math.max(0, content.x - x),
        t: Math.max(0, content.y - y),
        r: Math.max(0, x + w - content.x - content.w),
        b: Math.max(0, y + h - content.y - content.h)
      };
      const crop = Object.values(cropPx).some((v) => v > GEOMETRY_TOLERANCE_PX) ? { l: cropPx.l / w, t: cropPx.t / h, r: cropPx.r / w, b: cropPx.b / h } : null;
      const near = (a, b) => Math.abs(a - b) <= GEOMETRY_TOLERANCE_PX;
      const fillsContent = near(painted.x, content.x) && near(painted.y, content.y) && near(painted.x + painted.w, content.x + content.w) && near(painted.y + painted.h, content.y + content.h);
      if (radius > 0 && !fillsContent) return null;
      if (this.clippedOrTransformed(painted, image)) return null;
      return { rect: fillsContent ? content : painted, crop, radius };
    }
    table(table, walker, plan) {
      walker.read(plan);
      const rows = Array.from(table.rows);
      const content = {
        kind: "table",
        columns: Array.from(rows[0]?.cells ?? [], (cell) => cell.getBoundingClientRect().width),
        rows: rows.map((row) => ({
          heightPx: row.getBoundingClientRect().height,
          cells: Array.from(row.cells, (cell) => {
            const style = this.style(cell);
            const fill = this.fill(cell);
            const borders = this.borders(cell).map((border) => border && border.color.a > 0 ? border : null);
            if (fill) this.transfer(cell, "background-color");
            borders.forEach((border, index) => {
              if (border) this.transfer(cell, `border-${SIDES[index].toLowerCase()}-color`);
            });
            return {
              rect: this.rect(cell),
              padding: {
                l: px(style.paddingLeft, "cell padding-left"),
                t: px(style.paddingTop, "cell padding-top"),
                r: px(style.paddingRight, "cell padding-right"),
                b: px(style.paddingBottom, "cell padding-bottom")
              },
              fill,
              borders,
              paragraphs: walker.cell(cell, plan)
            };
          })
        }))
      };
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
    /** Content and generated pseudos are subject to the box's own overflow. */
    contentPainted(element, pseudo) {
      return this.cssPainted(element, pseudo) && this.paintSurvivesEmptyClips(element, "content");
    }
    /** A box's existence and own paint escape its overflow, but never clip/clip-path. */
    boxPainted(element) {
      return this.cssPainted(element) && this.paintSurvivesEmptyClips(element, "box");
    }
    cssPainted(element, pseudo) {
      for (let current = element; current; current = current.parentElement) {
        const style2 = this.style(current);
        if (style2.display === "none" || style2.contentVisibility === "hidden") return false;
      }
      const style = pseudo ?? this.style(element);
      return !["hidden", "collapse"].includes(style.visibility) && style.display !== "none" && style.contentVisibility !== "hidden" && Number(pseudo?.opacity || "1") > 0 && this.opacity(element) > 0;
    }
    /** The only CSS color conversion seam: rasterize into the default sRGB canvas. */
    color(raw, opacity = 1) {
      let color = this.colors.get(raw);
      if (!color) {
        if (!this.colorContext) {
          const canvas = this.doc.createElement("canvas");
          canvas.width = canvas.height = 1;
          this.colorContext = canvas.getContext("2d", { willReadFrequently: true }) ?? void 0;
          if (!this.colorContext) throw new Error("color normalization requires a 2d canvas context");
        }
        const context = this.colorContext;
        const paint = (value) => {
          context.fillStyle = "#010203";
          context.fillStyle = value;
          const first = context.fillStyle;
          context.fillStyle = "#030201";
          context.fillStyle = value;
          if (!value.trim() || first !== context.fillStyle) {
            throw new Error(`Unable to normalize color ${JSON.stringify(raw)}`);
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
      if (style.backgroundImage !== "none" || this.clipText(element) || this.borderImage(element) || this.affected(element)) return null;
      const color = this.color(style.backgroundColor, this.opacity(element));
      return color.a > 0 ? color : null;
    }
    borders(element) {
      const style = this.style(element);
      if (this.borderImage(element) || this.affected(element)) return [null, null, null, null];
      return SIDES.map((side) => {
        const width = px(style[`border${side}Width`], `border-${side} width`);
        if (width <= 0 || style[`border${side}Style`] !== "solid") return null;
        return { widthPx: width, color: this.color(style[`border${side}Color`], this.opacity(element)) };
      });
    }
    box(element) {
      const cached = this.boxes.get(element);
      if (cached) return cached;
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
      const box = {
        fill: this.fill(element),
        border: uniform ? borders[0] : null,
        radiusPx: radius ?? 0,
        ownership: !this.affected(element) && !this.borderImage(element) && !this.clipText(element) && style.backgroundImage === "none" && style.boxShadow === "none" && radius !== null && radii.every((value) => value === radii[0]) && solidSides && (uniform || radius === 0) ? "shape" : "background"
      };
      this.boxes.set(element, box);
      return box;
    }
    /** stepState's zero-blur inset emphasis marker is itself a solid rectangle. */
    codeMarker(element) {
      if (!element.matches(".code-line")) return null;
      const style = this.style(element);
      if (style.backgroundImage !== "none" || this.clipText(element) || this.borderImage(element) || [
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
        border: null,
        radiusPx: 0
      };
    }
    decorations(source) {
      const decorations = [];
      const push = (decoration, element, ...properties) => {
        if (decoration.rect.w <= 0 || decoration.rect.h <= 0) return;
        decorations.push(decoration);
        this.transfer(element, ...properties);
      };
      const seen = /* @__PURE__ */ new Set();
      const ownRoot = source.roots.length === 1 ? source.roots[0] : null;
      const visit = (element) => {
        if (seen.has(element) || element.closest(REVEAL_HIDDEN) || !this.boxPainted(element)) return;
        seen.add(element);
        const style = this.style(element);
        const box = this.box(element);
        const marker = this.codeMarker(element);
        const rect = this.rect(element);
        const inline = style.display === "inline" || style.display === "inline-block" && !element.matches(".code-line");
        const allowedRadius = box.radiusPx === 0 || ["block", "flow-root", "list-item", "flex", "grid"].includes(style.display);
        if (!this.affected(element) && !inline && !element.matches("td,th") && allowedRadius && (box.ownership === "shape" || marker !== null)) {
          if (element !== ownRoot && (box.fill || box.border)) push(
            { rect, fill: box.fill, border: box.border, radiusPx: box.radiusPx },
            element,
            ...box.fill ? ["background-color"] : [],
            ...box.border ? SIDES.map((side) => `border-${side.toLowerCase()}-color`) : []
          );
          if (marker) push(marker, element, "box-shadow");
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
              border: null,
              radiusPx: 0
            }, element, `border-${SIDES[index].toLowerCase()}-color`);
          });
        }
        for (const child of element.children) visit(child);
      };
      source.roots.forEach(visit);
      return decorations;
    }
    runStyle(element, override, paragraph, highlightWithin) {
      const style = override ?? this.style(element);
      let underline = false;
      let strike = false;
      let baselineShift = "none";
      let highlight = null;
      let highlightOwner;
      let clipText = false;
      const decorators = [];
      for (let current = element; current; current = current.parentElement) {
        const inherited = current === element ? style : this.style(current);
        clipText ||= this.clipText(current);
        if (paragraph && /underline|line-through/.test(inherited.textDecorationLine)) decorators.push(current);
        underline ||= inherited.textDecorationLine.includes("underline");
        strike ||= inherited.textDecorationLine.includes("line-through");
        if (baselineShift === "none" && ["super", "sub"].includes(inherited.verticalAlign)) {
          baselineShift = inherited.verticalAlign;
        }
        if (!highlight && paragraph && current !== paragraph && paragraph.contains(current) && (!highlightWithin || highlightWithin(current)) && ["inline", "inline-block"].includes(inherited.display) && !current.matches(".code-line")) {
          highlight = this.fill(current);
          if (highlight) highlightOwner = current;
        }
        if (current === this.slide) break;
      }
      const run = {
        fontFamily: style.fontFamily,
        sizePx: px(style.fontSize, "run font-size"),
        color: this.color(this.textFill(style), this.opacity(element)),
        bold: style.fontWeight === "bold" || Number.parseFloat(style.fontWeight) >= 600,
        italic: /^(italic|oblique)/.test(style.fontStyle),
        underline,
        strike,
        letterSpacingPx: style.letterSpacing === "normal" ? 0 : px(style.letterSpacing, "letter-spacing"),
        baselineShift,
        highlight
      };
      this.runPaint.set(run, { highlight: highlightOwner, decorators, clipText });
      return run;
    }
    lineHeight(element, style = this.style(element)) {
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
      const probe2 = this.doc.createElement("div");
      Object.assign(probe2.style, font, {
        position: "absolute",
        visibility: "hidden",
        width: "max-content",
        margin: "0",
        padding: "0",
        border: "0",
        lineHeight: "normal"
      });
      probe2.textContent = "\u200B";
      this.doc.body.append(probe2);
      try {
        const height = probe2.getBoundingClientRect().height;
        this.normalLineHeights.set(key, height);
        return height;
      } finally {
        probe2.remove();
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
      throw new Error("paragraph has no block container");
    }
    inspectLines(pending, guards, body) {
      const representable = pending.map((entry) => {
        const origin = entry.body ?? body;
        const container = this.contentBox(this.blockContainer(entry.source.element));
        entry.paragraph.marginLeftPx = container.x - origin.x;
        entry.paragraph.marginRightPx = origin.x + origin.w - (container.x + container.w);
        return this.paragraphTextGeometry(entry, container);
      });
      const inspected = inspectLineBoxes(pending.map((entry, index) => ({
        ...entry,
        allowFirstLineOffset: !entry.multiFragment && entry.paragraph.displacement?.kind === "firstLineIndent",
        hasText: entry.paragraph.runs.some((run) => run.text.length > 0),
        noLine: !entry.paragraph.runs.length && entry.paragraph.list !== null && !entry.paragraph.list.continuation && pending[index + 1]?.paragraph.level > entry.paragraph.level
      })), guards, {
        doc: this.doc,
        slide: this.slide,
        originTop: this.origin.top,
        style: (element) => this.style(element),
        emptyBox: (source, noLine) => {
          const content = this.contentBox(source.element);
          return { top: content.y, bottom: content.y + (noLine ? 0 : content.h), linePitchPx: this.lineHeight(
            source.element
          ) };
        }
      });
      if (inspected.kind === "raster") return inspected;
      return representable.every(Boolean) ? inspected : { kind: "raster", reason: { kind: "unrepresentableInlineContent" } };
    }
    /** Every paragraph uses pre-probe exported glyphs, regardless of its CSS.
     * Retained boxes only decide fallback when measured geometry cannot be expressed. */
    paragraphTextGeometry(entry, column) {
      const { paragraph, multiFragment } = entry;
      const geometry = entry.slotParagraph ?? entry;
      const { textGlyphs, retainedBoxes } = geometry;
      const ink = textGlyphs.filter((rect) => rect.width > GEOMETRY_TOLERANCE_PX && rect.height > 0);
      if (!ink.length || ink.some((rect) => ![rect.left, rect.right, rect.top, rect.bottom].every(Number.isFinite))) return true;
      const near = (value) => Math.abs(value) <= GEOMETRY_TOLERANCE_PX;
      const { ordinaryAnchors } = textLineGeometry(geometry.rects, geometry.excludedRects);
      const lines = ordinaryAnchors.map(() => []);
      for (const rect of ink) {
        const index = ordinaryAnchors.findIndex((anchor) => containsGlyphMidpoint(anchor, rect));
        if (index < 0) continue;
        lines[index].push(rect);
      }
      const occupied = lines.filter((line) => line.length > 0);
      if (!occupied.length) return true;
      const lineOf = (glyph) => {
        const index = glyph ? ordinaryAnchors.findIndex((anchor) => containsGlyphMidpoint(anchor, glyph)) : -1;
        return index < 0 ? -1 : occupied.indexOf(lines[index]);
      };
      const ordinaryInk = ink.filter((glyph) => lineOf(glyph) >= 0);
      const firstLine = lineOf(ordinaryInk[0]), lastLine = lineOf(ordinaryInk.at(-1));
      const memberships = ink.map(lineOf);
      const firstOther = memberships.findIndex((line) => line >= 0 && line !== firstLine);
      const lastOther = memberships.reduce((last, line, index) => line >= 0 && line !== lastLine ? index : last, -1);
      if (memberships.some((line, index) => line < 0 && (index < (firstOther < 0 ? ink.length : firstOther) || index > lastOther))) return true;
      const edges = occupied.map((line) => ({
        left: Math.min(...line.map((rect) => rect.left)) - this.origin.left,
        right: Math.max(...line.map((rect) => rect.right)) - this.origin.left
      }));
      const edgeBoxes = occupied.map(() => false);
      const inGap = (box, line, left, right) => right - left > GEOMETRY_TOLERANCE_PX && (box.rects === void 0 || box.rects.some((rect) => Math.min(rect.right, right) > Math.max(rect.left, left) && overlapsLineInk(rect, line)));
      for (const box of retainedBoxes) {
        const { position } = box;
        if (box.pseudo && position > geometry.glyphs.indexOf(ink[0]) && position <= geometry.glyphs.indexOf(ink.at(-1))) continue;
        const nonempty = (rect) => rect.width > GEOMETRY_TOLERANCE_PX && rect.height > 0 && lineOf(rect) >= 0;
        const before = geometry.glyphs.slice(0, position).reverse().find(nonempty);
        const after = geometry.glyphs.slice(position).find(nonempty);
        const beforeLine = lineOf(before), afterLine = lineOf(after);
        if (beforeLine !== afterLine) {
          if ((paragraph.align === "center" || paragraph.align === "right") && beforeLine >= 0 && (!box.pseudo || box.pseudo.selector === "::after" && beforeLine === lastLine)) {
            edgeBoxes[beforeLine] ||= inGap(
              box,
              occupied[beforeLine],
              before.right,
              this.origin.left + column.x + column.w
            );
          }
          if (afterLine >= 0 && (!box.pseudo || box.pseudo.selector === "::before" && afterLine === firstLine)) {
            edgeBoxes[afterLine] ||= inGap(box, occupied[afterLine], this.origin.left + column.x, after.left);
          }
        }
      }
      const first = edges[firstLine];
      const columnRight = column.x + column.w;
      if (paragraph.align === "left" || paragraph.align === "justify") {
        const starts = occupied.map((line) => line[0].left - this.origin.left - column.x);
        const indent = starts[firstLine];
        const nativeMarker = paragraph.list && !paragraph.list.continuation && paragraph.list.marker.style !== "none";
        const exact = paragraph.align === "left" && !multiFragment && !nativeMarker && indent >= 0 && indent < column.w && starts.every((start, index) => index === firstLine || near(start));
        if (!exact) {
          return !starts.some((start, index) => edgeBoxes[index] && !near(start));
        }
        if (!near(indent)) paragraph.displacement = { kind: "firstLineIndent", px: indent };
        return true;
      }
      if (paragraph.align !== "center" && paragraph.align !== "right") return true;
      const shifts = edges.map((line) => paragraph.align === "center" ? (line.left + line.right - column.x - columnRight) / 2 : line.right - columnRight);
      if (shifts.every(near)) return true;
      const singleLine = occupied.length === 1 && !paragraph.softWrapped && !paragraph.runs.some((run) => run.breakBefore > 0);
      if (multiFragment || !singleLine || first.left < column.x || first.right > columnRight) return !shifts.some((shift, index) => edgeBoxes[index] && !near(shift));
      paragraph.displacement = { kind: "alignmentShift", px: shifts[0], lineWidthPx: first.right - first.left };
      return true;
    }
    paragraph(source, runs) {
      const style = this.style(source.element);
      const align = this.textAlign(style);
      return {
        align,
        level: 0,
        list: null,
        softWrapped: true,
        marginLeftPx: 0,
        marginRightPx: 0,
        spaceBeforePx: 0,
        linePitchPx: 0,
        runs
      };
    }
    normalizedTextAlign(style) {
      const rtl = style.direction === "rtl";
      const align = style.textAlign === "start" ? rtl ? "right" : "left" : style.textAlign === "end" ? rtl ? "left" : "right" : style.textAlign;
      return ["left", "right", "center", "justify"].includes(align) ? align : null;
    }
    textAlign(style, root = false) {
      if (!root && style.direction === "rtl") throw new Error("right-to-left text is not supported");
      const align = this.normalizedTextAlign(style);
      if (align === null) throw new Error(`Unsupported computed text-align: ${JSON.stringify(style.textAlign)}`);
      return align;
    }
    pageNumberText(pseudo, number) {
      const original = quotedContent(this.pseudoStyle(this.slide, pseudo).content);
      if (original === null) return null;
      let sentinel = "\uE000peitho-page-number\uE001";
      while (original.includes(sentinel)) sentinel += "\uE001";
      const marked = withoutExportTransitions(this.capturePage, () => {
        try {
          this.slide.setAttribute("data-peitho-page-number", sentinel);
          return quotedContent(this.win.getComputedStyle(this.slide, pseudo).content);
        } finally {
          this.slide.setAttribute("data-peitho-page-number", number);
        }
      });
      if (marked === null) return null;
      const parts = marked.split(sentinel);
      if (parts.length !== 2) return null;
      const [prefix, suffix] = parts;
      if (prefix + number + suffix !== original) return null;
      return { prefix, number, suffix };
    }
    pageNumber() {
      const number = this.slide.getAttribute("data-peitho-page-number");
      if (number === null || !number.trim()) return null;
      const rootStyle = this.style(this.slide);
      const candidates = [];
      for (const pseudo of ["::before", "::after"]) {
        const style = this.pseudoStyle(this.slide, pseudo);
        if (style.position !== "absolute" || !this.contentPainted(this.slide) || !["block", "flow-root", "block flow", "block flow-root"].includes(style.display) || ["hidden", "collapse"].includes(style.visibility) || Number(style.opacity) === 0) continue;
        const align = style.direction === "rtl" ? null : this.normalizedTextAlign(style);
        if (align === null) continue;
        if (rootStyle.position === "static" && rootStyle.transform === "none") continue;
        if ([style.transform, style.translate, style.rotate, style.scale].some((value) => value && value !== "none")) continue;
        const values = [style.left, style.top, style.width, style.height];
        if (values.some((value) => !/^-?(?:\d+(?:\.\d*)?|\.\d+)px$/.test(value))) continue;
        const text = this.pageNumberText(pseudo, number);
        if (text === null) continue;
        const [left, top, width, height] = values.map((value) => px(value, "page number geometry"));
        const extras = SIDES.map((side) => px(style[`padding${side}`], "page number padding") + px(style[`border${side}Width`], "page number border"));
        const contentWidth = width - (style.boxSizing === "border-box" ? extras[0] + extras[2] : 0);
        const contentHeight = height - (style.boxSizing === "border-box" ? extras[1] + extras[3] : 0);
        const linePitchPx = this.lineHeight(this.slide, style);
        if (contentWidth <= 0 || contentHeight <= 0 || linePitchPx <= 0) continue;
        const run = this.runStyle(this.slide, style);
        run.color = this.color(this.textFill(style), this.opacity(this.slide) * Number(style.opacity));
        let softWrapped = false;
        if (!forbidsSoftWraps(style)) {
          const selector = `section.peitho-slide[data-slide-key="${this.capturePage.key}"][data-peitho-step="${this.capturePage.step}"]${pseudo}`;
          const unwrappedWidth = withoutExportTransitions(
            this.capturePage,
            () => this.win.getComputedStyle(this.slide, pseudo).width,
            [`${selector} { text-wrap-mode: nowrap !important; width: max-content !important; min-width: 0 !important; max-width: none !important; }`]
          );
          if (!/^-?(?:\d+(?:\.\d*)?|\.\d+)px$/.test(unwrappedWidth)) continue;
          const unwrappedContentWidth = px(unwrappedWidth, "unwrapped page number width") - (style.boxSizing === "border-box" ? extras[0] + extras[2] : 0);
          softWrapped = unwrappedContentWidth > contentWidth + GEOMETRY_TOLERANCE_PX;
        }
        candidates.push({ pseudo: this.pseudo(this.slide, pseudo), measured: {
          text,
          rect: {
            x: px(this.style(this.slide).borderLeftWidth, "slide border-left") + left + px(style.marginLeft, "page number margin-left") + extras[0],
            y: px(this.style(this.slide).borderTopWidth, "slide border-top") + top + px(style.marginTop, "page number margin-top") + extras[1],
            w: contentWidth,
            h: contentHeight
          },
          style: run,
          align,
          linePitchPx,
          softWrapped
        } });
      }
      if (candidates.length !== 1) return null;
      const candidate = candidates[0];
      this.capturePage.pageNumber = candidate.pseudo;
      if (candidate.pseudo.decoration) this.capturePage.diagnostics.push({
        key: this.capturePage.key,
        step: this.capturePage.step,
        slot: null,
        fragment: null,
        kind: "page-number-decoration"
      });
      return candidate.measured;
    }
  };
  function forbidsSoftWraps(style) {
    return style.textWrapMode === "nowrap" || !style.textWrapMode && ["nowrap", "pre"].includes(style.whiteSpace);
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
    space = null;
    push(text, style, href) {
      if (!text) return;
      if (this.space && this.runs.length && !this.breaks) this.runs.push({ ...this.space, text: " ", breakBefore: 0 });
      this.space = null;
      this.runs.push({ text, style, href, breakBefore: this.breaks });
      this.breaks = 0;
    }
    collapse(text, style, href) {
      const collapsed = text.replace(/[\t\n\r\f ]+/g, " ");
      if (collapsed.startsWith(" ") && this.runs.length && !this.breaks) this.space = { style, href };
      this.push(collapsed.replace(/^ | $/g, ""), style, href);
      if (collapsed.endsWith(" ")) this.space = { style, href };
    }
    lineBreak() {
      this.breaks += 1;
      this.space = null;
    }
    text(text, style, href, collapse, code) {
      if (code || ["preserve", "break-spaces", "preserve-breaks"].includes(collapse)) {
        text.split(/\r\n|[\n\r]/).forEach((part, index) => {
          if (index) this.lineBreak();
          if (collapse === "preserve-breaks" && !code) this.collapse(part, style, href);
          else this.push(part, style, href);
        });
      } else if (collapse === "preserve-spaces") this.push(text.replace(/\r\n|[\t\n\r\f]/g, " "), style, href);
      else this.collapse(text, style, href);
    }
    finish(style, record) {
      if (this.breaks) this.breaks -= 1;
      if (this.breaks) this.runs.push({ text: "", style: style(), href: null, breakBefore: this.breaks });
      const merged = [];
      for (const run of this.runs) {
        record(run.style);
        const previous = merged.at(-1);
        if (previous && run.breakBefore === 0 && run.href === previous.href && JSON.stringify(run.style) === JSON.stringify(previous.style)) previous.text += run.text;
        else merged.push(run);
      }
      return merged;
    }
  };
  var TextMeasurement = class {
    constructor(measurement, guards, source, body) {
      this.measurement = measurement;
      this.guards = guards;
      this.source = source;
      this.body = body;
    }
    measurement;
    guards;
    source;
    body;
    rangeGeometry = /* @__PURE__ */ new Map();
    paragraphs = [];
    textBottom;
    itemCounts = /* @__PURE__ */ new Map();
    startedLists = /* @__PURE__ */ new Map();
    pending = [];
    styles = [];
    cells = /* @__PURE__ */ new Map();
    elements = /* @__PURE__ */ new Set();
    refusal = null;
    plan;
    root;
    /** The only paragraph discovery/run-rect walk. Unsupported native facts are
     * values here; the accepted plan is consumed without rediscovering sources. */
    inspect(table, rootRects) {
      if (table) {
        for (const row of table.rows) for (const cell of row.cells) this.discoverCell(cell);
      } else {
        for (const root of this.source.roots) {
          this.root = root;
          this.block(root);
        }
        for (const range of this.source.ranges) {
          const container = range.commonAncestorContainer;
          const element = container instanceof Element ? container : container.parentElement;
          this.root = element;
          const nodes = Array.from(element.childNodes).filter((node) => range.intersectsNode(node));
          this.add({ element, nodes, range, code: false });
        }
      }
      if (this.refusal) return { kind: "raster", reason: this.refusal };
      for (const [index, entry] of this.pending.entries()) {
        const block = this.measurement.blockContainer(entry.source.element);
        entry.retainedBoxes = entry.retainedBoxes.filter((box) => {
          if (!box.pseudo) return true;
          const { element, selector } = box.pseudo;
          if (!block.contains(element)) return true;
          return !this.pending.some((other, otherIndex) => (selector === "::before" ? otherIndex < index : otherIndex > index) && other.textGlyphs.some((rect2) => rect2.width > GEOMETRY_TOLERANCE_PX && rect2.height > 0) && other.source.nodes.some((node) => element.contains(node)));
        });
      }
      const inspected = this.measurement.inspectLines(this.pending, this.guards, this.body);
      if (inspected.kind === "raster") return inspected;
      if (!table && inspected.boxes.some((box, index) => index > 0 && box.top < inspected.boxes[index - 1].bottom)) {
        return { kind: "raster", reason: { kind: "nonStackedParagraphs" } };
      }
      for (const [index, entry] of this.pending.entries()) if (entry.source.range) {
        const { top, bottom } = inspected.boxes[index];
        Object.assign(this.rangeGeometry.get(entry.source.range), { top, bottom });
      }
      const rect = table ? null : this.measurement.fragmentRect(this.source, rootRects, this.rangeGeometry);
      if (rect && inspected.boxes[0] && inspected.boxes[0].top < rect.y) {
        return { kind: "raster", reason: { kind: "firstParagraphAboveBox" } };
      }
      for (const [index, entry] of this.pending.entries()) if (entry.cell && entry.body) {
        const { cell, body, paragraph } = entry;
        const gap = cellFirstLineGap(inspected.boxes[index].top, body.y);
        const top = body.y + gap;
        const marginRounding = 0.5 / EMU_PER_CSS_PX;
        if (gap < 0 || body.x + Math.min(0, paragraph.marginLeftPx) - cell.x <= -marginRounding || cell.x + cell.w - (body.x + body.w - Math.min(0, paragraph.marginRightPx)) <= -marginRounding || top - cell.y <= -marginRounding || top >= body.y + body.h) {
          return { kind: "raster", reason: { kind: "textLeavingCell" } };
        }
      }
      if (this.pending.some((entry) => {
        const { glyphs, textGlyphs, retainedBoxes } = entry.slotParagraph ?? entry;
        const ink = textGlyphs.filter((rect2) => rect2.width > GEOMETRY_TOLERANCE_PX && rect2.height > 0);
        const first = glyphs.indexOf(ink[0]), last = glyphs.indexOf(ink.at(-1));
        return first >= 0 && retainedBoxes.some((box) => {
          if (box.position <= first || box.position > last) return false;
          if (!box.rects) return true;
          if (["absolute", "fixed"].includes(this.measurement.style(box.element).position)) return false;
          if (box.element.matches(NON_TEXT) && this.source.inlineRanges?.some((range) => range.intersectsNode(box.element))) return false;
          return box.rects.some((rect2) => overlapsLineInk(rect2, ink));
        });
      })) return { kind: "raster", reason: { kind: "unrepresentableInlineContent" } };
      const plan = this.plan = {
        paragraphs: this.paragraphs,
        pending: this.pending,
        styles: this.styles,
        cells: this.cells,
        elements: this.elements,
        lines: inspected,
        rect
      };
      return { kind: "native", plan };
    }
    read(plan) {
      if (plan !== this.plan || this.refusal) throw new Error("native text classifier invariant: uninspected plan");
      plan.elements.forEach((element) => this.measurement.assertTextElement(element));
      for (const { source } of plan.pending) {
        if (this.measurement.paragraphRasterReason(source)) throw new Error("native text classifier invariant: paragraph");
      }
      this.finish(measureLineBoxes(plan.lines));
      plan.styles.forEach((style) => this.measurement.recordRunStyle(style));
      return plan.paragraphs;
    }
    cell(element, plan) {
      const paragraphs = plan.cells.get(element);
      if (plan !== this.plan || !paragraphs) throw new Error("native text classifier invariant: unplanned cell");
      return paragraphs;
    }
    discoverCell(element) {
      const start = this.pending.length;
      this.root = element;
      this.block(element, false, false);
      const rect = this.measurement.rect(element);
      const style = this.measurement.style(element);
      const entries = this.pending.slice(start);
      if (entries.length > 1) this.refusal = { kind: "multipleCellParagraphs" };
      const left = rect.x + px(style.paddingLeft, "cell padding-left");
      const right = rect.x + rect.w - px(style.paddingRight, "cell padding-right");
      for (const entry of entries) {
        const top = rect.y + px(style.paddingTop, "cell padding-top");
        const bottom = rect.y + rect.h - px(style.paddingBottom, "cell padding-bottom");
        entry.body = { x: left, y: top, w: right - left, h: bottom - top };
        entry.cell = rect;
      }
      if (entries[0]) entries[0].cellTop = rect.y + px(style.paddingTop, "cell padding-top");
      this.cells.set(element, entries.map(({ paragraph }) => paragraph));
    }
    finish(boxes) {
      let previous;
      for (const [index, entry] of this.pending.entries()) {
        const { paragraph, cellTop } = entry;
        const { top, bottom, linePitchPx } = boxes[index];
        paragraph.linePitchPx = linePitchPx;
        const gap = top - (cellTop ?? previous ?? 0);
        paragraph.spaceBeforePx = cellTop === void 0 ? gap : cellFirstLineGap(top, cellTop);
        previous = bottom;
        this.textBottom = bottom;
      }
    }
    /** Vertical offsets use the fragment union; columns already use the body box. */
    place(origin) {
      if (this.paragraphs[0]) this.paragraphs[0].spaceBeforePx -= origin.y;
      return this.textBottom === void 0 ? 0 : this.textBottom - origin.y;
    }
    block(element, code = false, listOwnership = true) {
      if (this.refusal || element.closest(REVEAL_HIDDEN)) return;
      this.refusal = this.measurement.textElementReason(element, this.root);
      if (this.refusal) return;
      this.elements.add(element);
      if (!this.measurement.boxPainted(element) && element.textContent?.trim()) {
        this.refusal = { kind: "partiallyHidden" };
        return;
      }
      code ||= element.matches("pre");
      const inlineOnly = !Array.from(element.children).some((child) => this.measurement.isBlock(child));
      const before = this.paragraphs.length;
      const inline = [];
      const flush = () => {
        if (!inline.length) return;
        if (code && inlineOnly || inline.some((node) => node.nodeType === Node.ELEMENT_NODE || /\S/.test(node.nodeValue ?? ""))) {
          this.add({ element, nodes: inline.splice(0), code }, listOwnership);
        } else inline.length = 0;
      };
      for (const node of element.childNodes) {
        if (node.nodeType === Node.COMMENT_NODE) continue;
        if (node.nodeType === Node.ELEMENT_NODE && this.measurement.isBlock(node)) {
          flush();
          if (listOwnership && node.matches("ol,ul") && element.matches("li") && !this.itemCounts.has(element)) {
            this.add({ element, nodes: [], code }, listOwnership);
          }
          this.block(node, code, listOwnership);
        } else inline.push(node);
      }
      flush();
      if (listOwnership && element.matches("li") && !this.itemCounts.has(element)) {
        this.add({ element, nodes: [], code }, listOwnership);
      } else if (this.paragraphs.length === before && (element.matches(PARAGRAPH) || !element.matches(BLOCK) && element.childNodes.length === 0)) {
        this.add({ element, nodes: [], code }, listOwnership);
      }
    }
    readRuns(source, paragraphRanges) {
      const builder = new RunBuilder();
      const rects = [];
      const excludedRects = [];
      const glyphs = [];
      const textGlyphs = [];
      const retainedBoxes = [];
      let firstTextElement, lastTextElement;
      let revealSkipped = false;
      const boundary = this.measurement.blockContainer(source.element);
      const generated = (element, selector) => {
        if (this.measurement.retainedPseudoBox(element, selector)) {
          retainedBoxes.push({ position: glyphs.length, pseudo: { element, selector } });
        }
      };
      const ancestors = [];
      let withinParagraph = true;
      let sameContext = true;
      const flexGrid = ["flex", "inline-flex", "grid", "inline-grid"];
      const floatAncestors = [];
      const floatingChildren = (parent) => {
        for (const child of parent.children) {
          if (child.contains(source.element) || this.source.roots.some((root) => root.contains(child))) continue;
          const style2 = this.measurement.style(child);
          if (style2.display === "none") continue;
          if (style2.display === "contents") {
            floatingChildren(child);
            continue;
          }
          if (!["left", "inline-start"].includes(style2.cssFloat) || ["absolute", "fixed"].includes(style2.position)) continue;
          const rects2 = Array.from(child.getClientRects());
          if (rects2.length) retainedBoxes.push({ position: 0, rects: rects2, element: child });
        }
      };
      for (let element = source.element; element; element = element.parentElement) {
        const css = this.measurement.style(element);
        if (withinParagraph) ancestors.push(element);
        else {
          if (flexGrid.includes(css.display)) break;
          floatAncestors.push(element);
          if (css.display !== "contents") {
            for (const ancestor of floatAncestors) {
              if (["left", "inline-start"].includes(this.measurement.pseudoStyle(ancestor, "::before").cssFloat)) generated(ancestor, "::before");
              floatingChildren(ancestor);
            }
            floatAncestors.length = 0;
          }
        }
        if (css.display !== "contents" && (!!css.cssFloat && css.cssFloat !== "none" || ["absolute", "fixed"].includes(css.position) || [css.overflowX, css.overflowY].some((value) => value && !["visible", "clip"].includes(value)) || /(?:^|\s)flow-root(?:\s|$)/.test(css.display) || css.display.startsWith("table") || ["inline-block", "inline-table", ...flexGrid].includes(css.display) || /(?:^|\s)(?:layout|paint|strict|content)(?:\s|$)/.test(css.contain) || css.containerType && css.containerType !== "normal" || css.contentVisibility && css.contentVisibility !== "visible" || css.columnSpan === "all" || css.columnCount && css.columnCount !== "auto" || css.columnWidth && css.columnWidth !== "auto")) sameContext = false;
        if (element === boundary) withinParagraph = false;
        if (element.matches("section.peitho-slide") || !withinParagraph && !sameContext) break;
      }
      const retain = (node, position) => {
        if (node.nodeType !== Node.TEXT_NODE && !(node instanceof Element)) return;
        if (this.source.roots.some((root) => root.contains(node)) || (this.source.inlineRanges ?? this.source.ranges).some((range) => range.intersectsNode(node))) return;
        const boxes = node instanceof Element ? [node, ...node.querySelectorAll("*")] : [node];
        for (const candidate of boxes) {
          const rects2 = this.measurement.retainedBoxRects(candidate);
          if (rects2.length) retainedBoxes.push({
            position,
            rects: rects2,
            element: candidate instanceof Element ? candidate : candidate.parentElement
          });
        }
      };
      const retainSiblings = (element, side, position) => {
        for (let node = element[side]; node; node = node[side]) retain(node, position);
      };
      ancestors.filter((element) => element !== boundary).forEach((element) => retainSiblings(element, "previousSibling", 0));
      if (source.range && source.nodes[0]) retainSiblings(source.nodes[0], "previousSibling", 0);
      [...ancestors].reverse().forEach((element) => generated(element, "::before"));
      const within = (candidate) => this.source.roots.some((root) => root.contains(candidate)) || this.source.ranges.some((range) => {
        const container = range.commonAncestorContainer;
        return container instanceof Element && container.contains(candidate);
      });
      const style = (element) => this.measurement.runStyle(element, void 0, boundary, within);
      const visit = (node) => {
        if (this.refusal || source.range && !source.range.intersectsNode(node)) return;
        if (paragraphRanges && !paragraphRanges.some((range) => range.intersectsNode(node))) {
          retain(node, glyphs.length);
          return;
        }
        const element = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
        if (element.closest(REVEAL_HIDDEN)) {
          revealSkipped = true;
          return;
        }
        if (node.nodeType === Node.ELEMENT_NODE) {
          if (!paragraphRanges) {
            this.refusal = this.measurement.textElementReason(element, this.root);
            if (this.refusal) return;
            this.elements.add(element);
          }
          if (element.matches("br")) {
            if (!element.getClientRects().length) return;
            if (!paragraphRanges) builder.lineBreak();
            const boxes = this.measurement.glyphRects(element);
            rects.push(...boxes);
            glyphs.push(...boxes);
          }
          generated(element, "::before");
          for (const child of element.childNodes) visit(child);
          if (!element.textContent && !element.matches("br")) {
            const rects2 = this.measurement.retainedBoxRects(element);
            if (rects2.length) retainedBoxes.push({ position: glyphs.length, rects: rects2, element });
          }
          generated(element, "::after");
        } else if (node.nodeType === Node.TEXT_NODE) {
          if (!this.measurement.contentPainted(element)) {
            if (!paragraphRanges && node.nodeValue?.trim()) this.refusal = { kind: "partiallyHidden" };
            return;
          }
          const target = hasDisplacedInlineAncestor(element, source, this.measurement) ? excludedRects : rects;
          const boxes = this.measurement.glyphRects(node);
          target.push(...boxes);
          glyphs.push(...boxes);
          if (node.nodeValue?.trim() || source.code || ["preserve", "break-spaces", "preserve-spaces"].includes(this.measurement.style(element).whiteSpaceCollapse)) {
            textGlyphs.push(...boxes);
            if (boxes.some((box) => box.width > GEOMETRY_TOLERANCE_PX && box.height > 0)) {
              firstTextElement ??= element;
              lastTextElement = element;
            }
          }
          if (!paragraphRanges) builder.text(
            node.nodeValue ?? "",
            style(element),
            element.closest("a[href]")?.getAttribute("href") ?? null,
            this.measurement.style(element).whiteSpaceCollapse,
            source.code
          );
        }
      };
      source.nodes.forEach(visit);
      ancestors.filter((element) => element !== boundary).forEach((element) => retainSiblings(element, "nextSibling", glyphs.length));
      if (source.range && source.nodes.at(-1)) retainSiblings(source.nodes.at(-1), "nextSibling", glyphs.length);
      ancestors.forEach((element) => generated(element, "::after"));
      const ink = textGlyphs.filter((box) => box.width > GEOMETRY_TOLERANCE_PX && box.height > 0);
      const first = glyphs.indexOf(ink[0]), last = glyphs.indexOf(ink.at(-1));
      return {
        runs: builder.finish(
          () => style(source.element),
          (runStyle) => this.styles.push(runStyle)
        ),
        rects,
        excludedRects,
        glyphs,
        textGlyphs,
        retainedBoxes: retainedBoxes.filter((box) => {
          if (!box.pseudo) return true;
          const { element, selector } = box.pseudo;
          if (box.position <= first) return selector === "::before" && !!firstTextElement && element.contains(firstTextElement);
          if (box.position > last) return selector === "::after" && !!lastTextElement && element.contains(lastTextElement);
          return !this.measurement.emptyInlinePseudo(element, selector);
        }),
        revealSkipped
      };
    }
    add(source, listOwnership = true) {
      if (this.refusal) return;
      this.refusal = this.measurement.paragraphRasterReason(source);
      if (this.refusal) return;
      const { runs, rects, excludedRects, glyphs, textGlyphs, retainedBoxes, revealSkipped } = this.readRuns(source);
      if (this.refusal) return;
      const paragraph = this.measurement.paragraph(source, runs);
      const forcedLines = 1 + runs.reduce((total, run) => total + run.breakBefore, 0);
      const { count: lines, ambiguous } = textLineGeometry(rects, excludedRects);
      const uncertain = ambiguous || glyphs.some((rect) => ![rect.top, rect.bottom, rect.height].every(Number.isFinite)) || runs.length > 0 && lines < forcedLines;
      paragraph.softWrapped = uncertain || lines > forcedLines;
      const paragraphRanges = source.range && this.source.multiFragment ? this.source.inlineRanges?.filter((range) => range.startContainer === source.element) : void 0;
      let slotParagraph = this.source.inlineParagraphs?.get(source.element);
      if (!slotParagraph && paragraphRanges && paragraphRanges.length > 1) {
        slotParagraph = this.readRuns({ ...source, range: void 0, nodes: Array.from(source.element.childNodes) }, paragraphRanges);
        this.source.inlineParagraphs?.set(source.element, slotParagraph);
      }
      if (source.range) this.rangeGeometry.set(source.range, {
        rects: revealSkipped ? glyphs : Array.from(source.range.getClientRects()),
        top: 0,
        bottom: 0
      });
      this.pending.push({
        source,
        paragraph,
        rects,
        excludedRects,
        glyphs,
        textGlyphs,
        retainedBoxes,
        multiFragment: this.source.multiFragment ?? false,
        slotParagraph
      });
      if (listOwnership) this.assignList(paragraph, source.element);
      if (paragraph.list?.marker.style !== void 0 && paragraph.list.marker.style !== "none" && paragraph.align !== "left") this.refusal = { kind: "nonLeftListMarker" };
      this.paragraphs.push(paragraph);
    }
    assignList(paragraph, element) {
      const item = this.closestWithinFragment(element, "li");
      if (!isListItem(item)) return;
      const list = item.parentElement;
      if (!this.root.contains(list) && item !== this.root) return;
      const count = this.itemCounts.get(item) ?? 0;
      const marker = this.measurement.listMarker(item)?.paint ?? { style: "none" };
      const numbered = numberedMarker(marker.style);
      if (!numbered) this.startedLists.delete(list);
      const start = numbered && count === 0 && this.startedLists.get(list) !== marker.style ? ordinal(item, list) : null;
      if (numbered) this.startedLists.set(list, marker.style);
      let level = 0;
      for (let parent = item === this.root ? null : item.parentElement; parent && this.root.contains(parent); parent = parent.parentElement) {
        if (parent.matches("li")) level += 1;
        if (parent === this.root) break;
      }
      paragraph.level = level;
      paragraph.list = {
        start,
        continuation: count > 0,
        marker,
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
  function isListItem(element) {
    return !!element?.matches("li") && !!element.parentElement?.matches("ol,ul");
  }
  function numberedMarker(style) {
    return ["decimal", "lower-alpha", "upper-alpha", "lower-roman", "upper-roman"].includes(style);
  }
  function supportedOrdinal(style, value) {
    const max = ["lower-alpha", "upper-alpha"].includes(style) ? 26 : ["lower-roman", "upper-roman"].includes(style) ? 3999 : 32767;
    return Number.isInteger(value) && value >= 1 && value <= max;
  }
  function ordinal(item, list) {
    const index = Array.from(list.children).filter(isListItem).indexOf(item);
    if (index < 0) throw new Error("Unable to measure list ordinal: item is absent from its list");
    return (list.matches("ol") ? list.start : 1) + index;
  }
  return __toCommonJS(exportMeasure_exports);
})();
