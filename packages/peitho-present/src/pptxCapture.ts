/** Capture consumes decisions recorded by Measurement; it never classifies CSS. */
import type { MeasuredFragment } from "../../../bindings/MeasuredFragment";
import type { MeasuredPage } from "../../../bindings/MeasuredPage";
import { PPTX_LAYOUT_EPSILON_PX } from "./pptxLineBoxes";

export type PptxPageIdentity = Pick<MeasuredPage, "key" | "step">;
export type PptxRasterIdentity = PptxPageIdentity & { fragment: string };
export type PptxCaptureClip = { x: number; y: number; width: number; height: number };
export type PptxDecorationDiagnostic = PptxRasterIdentity & {
  slot: string; kind: "gradient" | "shadow" | "image" | "border" | "radius" | "fill";
};
export type PptxBackgroundPreparation = PptxPageIdentity & {
  clip: PptxCaptureClip; diagnostics: PptxDecorationDiagnostic[];
};
export type PptxRasterPreparation = PptxRasterIdentity & { clip: PptxCaptureClip };

export type PaintProperty = "background-color" | "background-image" | "box-shadow"
  | "border-left-color" | "border-top-color" | "border-right-color" | "border-bottom-color";
export type RecordedPaint = { property: PaintProperty; value: string; active: boolean; owner: "shape" | "background" | "raster" };
export type RecordedElement = {
  element: Element; paint: RecordedPaint[]; visibility: string; image: boolean;
};
export type RecordedFragment = {
  slot: string; measured: MeasuredFragment; elements: RecordedElement[]; roots: Element[];
  diagnostics: PptxDecorationDiagnostic[]; rasterReady: boolean;
};
type GeometryGuard = { label: string; read(): number[][]; before: number[][]; checkNodes(): void };
export type RecordedPage = PptxPageIdentity & {
  slide: Element; clip: PptxCaptureClip; fragments: RecordedFragment[]; guards: GeometryGuard[];
  backgroundPrepared: boolean; textDecorators: Element[];
};
type CaptureState = {
  phase: "measuring" | "measured" | "failed"; backgroundStarted: boolean; pages: RecordedPage[];
  raster?: { fragment: RecordedFragment; restore(): void };
};
// Attributes are observability signals, never authorization to classify/capture.
const states = new WeakMap<Document, CaptureState>();
const ERROR = "data-peitho-pptx-measure-error";
const REVEAL_HIDDEN = "[data-reveal-hidden]";

function fail(name: string, detail: string): never {
  const error = new Error(`${name}: ${detail}`);
  error.name = name;
  throw error;
}

function stateError(detail: string): never { return fail("PptxCaptureStateError", detail); }
function pageLabel(page: PptxPageIdentity): string { return `page ${page.key} step ${page.step}`; }

export function beginPptxMeasurement(doc: Document): RecordedPage[] {
  const prior = states.get(doc);
  if (prior?.backgroundStarted) stateError("background preparation is terminal; discard this document");
  if (prior?.raster) stateError("restore raster isolation before measurement");
  if (prior?.phase === "measuring") stateError("measurement is already running");
  if (prior?.phase === "failed" && !doc.documentElement.hasAttribute(ERROR)) stateError("this measurement document failed");
  const state: CaptureState = { phase: "measuring", backgroundStarted: false, pages: [] };
  states.set(doc, state);
  return state.pages;
}

export function completePptxMeasurement(doc: Document): void { states.get(doc)!.phase = "measured"; }
export function failPptxMeasurement(doc: Document): void {
  const state = states.get(doc);
  if (state) state.phase = "failed";
}

function ready(doc: Document, allowBackground = false): CaptureState {
  const state = states.get(doc);
  if (state?.backgroundStarted && !allowBackground) {
    stateError("background preparation is terminal; discard this document");
  }
  if (!state || state.phase !== "measured") stateError("a successful measurement must run on this document first");
  const error = doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-pptx-error");
  if (error !== null) stateError(`document failed: ${error}`);
  return state;
}

function findPage(state: CaptureState, identity: PptxPageIdentity): RecordedPage {
  const page = state.pages.find((candidate) => candidate.key === identity.key && candidate.step === identity.step);
  if (!page) fail("PptxCaptureDomError", `${pageLabel(identity)}: no measured page`);
  return page;
}

function rectValues(rect: DOMRect): number[] { return [rect.left, rect.top, rect.width, rect.height]; }

/** Snapshot while measuring, including node identity and both axes of content geometry. */
export function recordCaptureGuard(page: RecordedPage, label: string, source: Element | Range): void {
  const element = source instanceof Element ? source : null;
  const range = element ? element.ownerDocument.createRange() : source as Range;
  if (element) range.selectNodeContents(element);
  const parent = element ?? range.commonAncestorContainer;
  const walker = parent.ownerDocument!.createTreeWalker(parent, NodeFilter.SHOW_ALL);
  const nodes: Node[] = element ? [element] : [];
  if (!element) {
    // Live Ranges adjust their offsets when a marker is removed. Keep the
    // original boundary nodes too, so removal cannot look like a valid Range.
    for (const boundary of [range.startContainer.childNodes[range.startOffset - 1],
      range.endContainer.childNodes[range.endOffset]]) {
      if (boundary?.nodeType === Node.COMMENT_NODE && boundary.nodeValue?.startsWith("peitho-frag")) nodes.push(boundary);
    }
  }
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (element || range.intersectsNode(node)) nodes.push(node);
  }
  const expected = nodes.map((node) => ({ node, parent: node.parentNode,
    data: node.nodeType === Node.TEXT_NODE || node.nodeType === Node.COMMENT_NODE ? node.nodeValue : null,
    annotations: node instanceof Element ? ["data-peitho-frag", "data-peitho-slot", "data-peitho-accepts",
      "data-peitho-pptx-raster", "data-slide-key", "data-peitho-step", "data-reveal-hidden"]
      .map((name) => [name, node.getAttribute(name)] as const) : [] }));
  const read = (): number[][] => [
    ...(element ? [rectValues(element.getBoundingClientRect())] : []),
    ...(element === page.slide ? [[page.slide.scrollWidth, page.slide.scrollHeight]] : []),
    ...Array.from(range.getClientRects(), rectValues)
  ];
  page.guards.push({ label, read, before: read(), checkNodes() {
    for (const { node, parent: expectedParent, data, annotations } of expected) {
      if (!node.isConnected || node.parentNode !== expectedParent || !page.slide.contains(node)
        || (data !== null && node.nodeValue !== data)
        || annotations.some(([name, value]) => (node as Element).getAttribute(name) !== value)) {
        fail("PptxCaptureDomError", `${label}: measured node is missing, replaced, or changed`);
      }
    }
  } });
}

export function checkCaptureGeometry(page: RecordedPage): void {
  for (const guard of page.guards) {
    guard.checkNodes();
    const now = guard.read();
    if (now.length !== guard.before.length || now.some((rect, index) => rect.some((value, side) =>
      !Number.isFinite(value) || Math.abs(value - guard.before[index][side]) > PPTX_LAYOUT_EPSILON_PX))) {
      fail("PptxCaptureLayoutError", `${guard.label}: capture changed measured layout`);
    }
  }
}

function mutation<T>(doc: Document, state: CaptureState, run: () => T): T {
  try {
    const result = run();
    const error = doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-pptx-error");
    if (error !== null) stateError(`document failed: ${error}`);
    return result;
  }
  catch (error) {
    state.phase = "failed";
    if (!doc.documentElement.hasAttribute(ERROR)) {
      doc.documentElement.setAttribute(ERROR, error instanceof Error ? error.message : String(error));
    }
    throw error;
  }
}

function set(element: Element, property: string, value: string): void {
  const style = (element as HTMLElement | SVGElement).style;
  if (!style) fail("PptxCaptureDomError", `cannot style measured ${element.tagName}`);
  style.setProperty(property, value, "important");
}

function cleared(property: PaintProperty): string {
  return property === "background-image" || property === "box-shadow" ? "none" : "transparent";
}

function hideText(element: Element): void {
  for (const [property, value] of Object.entries({
    color: "transparent", "text-shadow": "none", "-webkit-text-fill-color": "transparent",
    "-webkit-text-stroke-color": "transparent", "text-decoration-color": "transparent"
  })) set(element, property, value);
}

function hideElement(record: RecordedElement, label: string): void {
  const { element, paint } = record;
  // Freeze retained paint before changing currentColor, including colors in
  // gradients/shadows/borders. Widths, radii and all layout properties stay put.
  let retained = false;
  for (const { property, value, active, owner } of paint) {
    switch (owner) {
      case "shape": case "raster": set(element, property, cleared(property)); break;
      case "background":
        set(element, property, value);
        retained ||= active;
        break;
      default: fail("PptxCaptureOwnershipError", `${label}: unknown decoration ownership ${String(owner)}`);
    }
  }
  hideText(element);
  set(element, "visibility", retained ? record.visibility : "hidden");
  // Replaced content can be hidden independently of its own retained background
  // and border. object-position changes painting only, preserving intrinsic size.
  if (record.image) set(element, "object-position", "1000000000px 1000000000px");
}

function cssString(value: string): string {
  return Array.from(value, (char) => /[a-z0-9_-]/i.test(char) ? char : `\\${char.codePointAt(0)!.toString(16)} `).join("");
}

/** Terminal paint-only mutation of one measured page. Returns JSON for CDP. */
export function preparePptxBackground(doc: Document, identity: PptxPageIdentity): string {
  const state = ready(doc, true);
  if (state.raster) stateError("restore raster isolation before background preparation");
  const pending = findPage(state, identity).fragments.find((fragment) =>
    fragment.measured.content.kind === "raster" && !fragment.rasterReady);
  if (pending) stateError(`${pageLabel(identity)} slot ${pending.slot} fragment ${pending.measured.id}: `
    + "complete raster isolation/capture/restore before background preparation");
  state.backgroundStarted = true;
  return mutation(doc, state, () => {
    const page = findPage(state, identity);
    if (page.backgroundPrepared) stateError(`${pageLabel(page)}: background is already prepared`);
    page.backgroundPrepared = true;
    checkCaptureGeometry(page);
    for (const fragment of page.fragments) {
      const label = `${pageLabel(page)} slot ${fragment.slot} fragment ${fragment.measured.id}`;
      switch (fragment.measured.box.ownership) {
        case "shape": case "background": break;
        default: fail("PptxCaptureOwnershipError", `${label}: unknown box decoration ownership`);
      }
      for (const element of fragment.elements) hideElement(element, label);
    }
    // Text decorations propagate from ancestors; changing only the slot's own
    // decoration color does not hide an underline originating on its heading.
    for (const element of page.textDecorators) set(element, "text-decoration-color", "transparent");
    const markerStyle = doc.createElement("style");
    const selector = `section.peitho-slide[data-slide-key="${cssString(page.key)}"][data-peitho-step="${page.step}"]`;
    const visible = ":not([data-reveal-hidden], [data-reveal-hidden] *)";
    markerStyle.textContent = `${selector} [data-peitho-slot]${visible}::marker, ${selector} [data-peitho-slot] ${visible}::marker {
      color: transparent !important; text-shadow: none !important;
      -webkit-text-fill-color: transparent !important; -webkit-text-stroke-color: transparent !important;
    }`;
    doc.head.append(markerStyle);
    page.slide.removeAttribute("data-peitho-page-number");
    page.slide.removeAttribute("data-peitho-page-total");
    checkCaptureGeometry(page);
    const result: PptxBackgroundPreparation = { key: page.key, step: page.step, clip: page.clip,
      diagnostics: page.fragments.flatMap((fragment) => fragment.diagnostics) };
    return JSON.stringify(result);
  });
}

/** Isolate one capture-only fragment. The caller captures before restoring it. */
export function isolatePptxRaster(doc: Document, identity: PptxRasterIdentity): string {
  const state = ready(doc);
  if (state.raster) stateError("a raster is already isolated; restore it first");
  const page = findPage(state, identity);
  const fragment = page.fragments.find((entry) => entry.measured.id === identity.fragment);
  if (!fragment) fail("PptxCaptureDomError", `${pageLabel(page)} fragment ${identity.fragment}: no measured fragment`);
  if (fragment.measured.content.kind !== "raster") {
    stateError(`${pageLabel(page)} slot ${fragment.slot} fragment ${identity.fragment}: not a measured raster`);
  }
  return mutation(doc, state, () => {
    for (const entry of state.pages) checkCaptureGeometry(entry);
    const originals = new Map<Element, string | null>();
    const remember = (element: Element): void => {
      if (!originals.has(element)) originals.set(element, element.getAttribute("style"));
    };
    state.raster = { fragment, restore() {
      for (const [element, original] of originals) {
        if (original === null) element.removeAttribute("style");
        else element.setAttribute("style", original);
      }
    } };
    // Visibility leaves every in-flow box in place. Explicit visibility on all
    // non-target nodes also defeats layout-authored visibility:visible rules.
    for (const element of doc.querySelectorAll("html, body, body *")) {
      if (element.closest(REVEAL_HIDDEN)) continue;
      remember(element);
      set(element, "visibility", "hidden");
    }
    // Root/body backgrounds propagate to the canvas independently of normal
    // descendant visibility. The CDP caller also requests a transparent canvas.
    for (const element of [doc.documentElement, doc.body]) {
      set(element, "background-color", "transparent");
      set(element, "background-image", "none");
    }
    for (const { element, visibility } of fragment.elements) {
      remember(element);
      set(element, "visibility", visibility);
    }
    for (const root of fragment.roots.length === 1 ? fragment.roots : []) {
      remember(root);
      const record = fragment.elements.find(({ element }) => element === root);
      if (!record) fail("PptxCaptureDomError", `${pageLabel(page)} slot ${fragment.slot} fragment ${identity.fragment}: missing raster root`);
      for (const { property, owner } of record.paint) {
        if (owner !== "shape" && owner !== "background") {
          fail("PptxCaptureOwnershipError", `${pageLabel(page)} slot ${fragment.slot} fragment ${identity.fragment}: unknown raster box ownership`);
        }
        set(root, property, cleared(property));
      }
    }
    for (const entry of state.pages) checkCaptureGeometry(entry);
    const rect = fragment.measured.rect;
    const result: PptxRasterPreparation = { ...identity, clip: {
      x: page.clip.x + rect.x, y: page.clip.y + rect.y, width: rect.w, height: rect.h
    } };
    return JSON.stringify(result);
  });
}

export function restorePptxRaster(doc: Document): null {
  const state = ready(doc);
  if (!state.raster) stateError("no raster isolation to restore");
  mutation(doc, state, () => {
    const raster = state.raster!;
    raster.restore();
    for (const entry of state.pages) checkCaptureGeometry(entry);
    raster.fragment.rasterReady = true;
    state.raster = undefined;
  });
  return null;
}
