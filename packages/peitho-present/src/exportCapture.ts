/** Capture consumes Measurement's paint decisions; the document guard owns animation timing. */
import type { MeasuredFragment } from "../../../bindings/MeasuredFragment";
import type { ListMarkerKind } from "../../../bindings/ListMarkerKind";
import type { ExportPageIdentity } from "../../../bindings/ExportPageIdentity";
import type { ExportRasterIdentity } from "../../../bindings/ExportRasterIdentity";
import type { ExportCaptureClip } from "../../../bindings/ExportCaptureClip";
import type { ExportDecorationDiagnostic } from "../../../bindings/ExportDecorationDiagnostic";
import type { ExportBackgroundPreparation } from "../../../bindings/ExportBackgroundPreparation";
import type { ExportRasterPreparation } from "../../../bindings/ExportRasterPreparation";
import type { Rect } from "../../../bindings/Rect";
import { isInlineContainer, rangeContentRects } from "./exportLineBoxes";

export type { ExportPageIdentity, ExportRasterIdentity, ExportCaptureClip,
  ExportDecorationDiagnostic, ExportBackgroundPreparation, ExportRasterPreparation };

export const ERROR = "data-peitho-export-measure-error";
// Owned by stepState.ts, never inferred from step numbers.
export const REVEAL_HIDDEN = "[data-reveal-hidden]";
export const CAPTURE_KEEP = "data-peitho-export-keep";

export type PaintProperty = "background-color" | "background-image" | "box-shadow"
  | "border-left-color" | "border-top-color" | "border-right-color" | "border-bottom-color" | "outline-color"
  | "border-image-source" | "filter" | "backdrop-filter" | "mix-blend-mode";
export const BOX_PAINT: readonly PaintProperty[] = ["background-color", "background-image", "box-shadow", "outline-color",
  "border-image-source", "border-left-color", "border-top-color", "border-right-color", "border-bottom-color"];
const HIDDEN_TEXT_PAINT = {
  "-webkit-text-fill-color": "transparent", "text-shadow": "none", "-webkit-text-stroke-width": "0px",
  "-webkit-text-stroke-color": "transparent", "text-decoration-color": "transparent",
  "text-emphasis-color": "transparent", "-webkit-text-emphasis-color": "transparent"
};
export type RecordedPaint = { property: PaintProperty; value: string; owner: "shape" | "background" | "raster" };
export type RecordedPseudo = {
  selector: "::before" | "::after" | "::marker";
  color: string;
  textPaint: Record<string, string>; boxPaint: Record<string, string>;
  visibility: string; decoration: boolean; owner: "background" | "raster";
};
export type IsolationElement = { element: Element; visibility: string; pseudos: RecordedPseudo[] };
export type RecordedElement = {
  element: Element; paint: RecordedPaint[]; visibility: string; image: boolean;
  rasterContent: boolean; pseudos: RecordedPseudo[];
  color: string; pinColor: boolean;
  marker: { paint: ListMarkerKind; pseudo: RecordedPseudo; retainedGlyph: boolean; owner: "native" | "background" | "raster"; capturePitch: number | null } | null;
};
export type RecordedFragment = {
  slot: string; target: "slot" | "fragment"; measured: MeasuredFragment; elements: RecordedElement[]; roots: Element[];
  diagnostics: ExportDecorationDiagnostic[]; rasterReady: boolean;
  clipTextAncestors: Element[];
};
type GeometryGuard = { label: string; read(): number[][]; before: number[][]; checkNodes(): void };
export type RecordedPage = ExportPageIdentity & {
  slide: Element; clip: ExportCaptureClip; fragments: RecordedFragment[]; guards: GeometryGuard[];
  backgroundPrepared: boolean; textDecorators: Element[];
  pageNumber: RecordedPseudo | null; diagnostics: ExportDecorationDiagnostic[];
  isolation: Array<IsolationElement & { boxPainted: boolean; contentPainted: boolean }>;
  ancestors: Element[]; outside: IsolationElement[];
  mutations: Map<Element, Map<string, string | null>>;
  keeps: Map<Element, string>; tag: string;
};
type CaptureState = {
  readonly sheet: CaptureSheet;
  phase: "measuring" | "measured" | "failed"; backgroundStarted: boolean; pages: RecordedPage[];
  raster?: { fragment: RecordedFragment; restore(): void };
};
// Attributes are observability signals, never authorization to classify/capture.
const states = new WeakMap<Document, CaptureState>();

function fail(name: string, detail: string): never {
  const error = new Error(`${name}: ${detail}`);
  error.name = name;
  throw error;
}

function stateError(detail: string): never { return fail("ExportCaptureStateError", detail); }
function pageLabel(page: ExportPageIdentity): string { return `page ${page.key} step ${page.step}`; }
function fragmentLabel(page: ExportPageIdentity, fragment: RecordedFragment): string {
  return `${pageLabel(page)} slot ${fragment.slot}`
    + (fragment.target === "slot" ? "" : ` fragment ${fragment.measured.id}`);
}

export function beginExportMeasurement(doc: Document): RecordedPage[] {
  const prior = states.get(doc);
  if (prior?.backgroundStarted) stateError("background preparation is terminal; discard this document");
  if (prior?.raster) stateError("restore raster isolation before measurement");
  if (prior?.phase === "measuring") stateError("measurement is already running");
  if (prior?.phase === "failed" && !doc.documentElement.hasAttribute(ERROR)) stateError("this measurement document failed");
  // Rust installs the first cascade layer before theme CSS and layout scripts.
  // Adopt it before any geometry: dynamically inserting a layered style here or
  // during capture can re-resolve Linux system fonts and invalidate MathML boxes.
  const sheet = prior?.sheet ?? new CaptureSheet(doc);
  if (!sheet.check()) {
    fail("ExportCaptureDomError", "static capture stylesheet changed before measurement");
  }
  const state: CaptureState = { sheet, phase: "measuring", backgroundStarted: false, pages: [] };
  states.set(doc, state);
  return state.pages;
}

/** Refresh the shared document invariant after readiness and before layout reads. */
export function checkExportMeasurementDocument(doc: Document): void {
  if (!states.get(doc)!.sheet.check()) fail("ExportCaptureDomError", "static capture stylesheet changed during measurement");
}

export function completeExportMeasurement(doc: Document): void {
  checkExportMeasurementDocument(doc);
  const state = states.get(doc)!;
  state.phase = "measured";
  for (const page of state.pages) allowAttribute(page, doc.documentElement, "data-peitho-export-measured");
}
export function failExportMeasurement(doc: Document): void {
  const state = states.get(doc);
  if (state) state.phase = "failed";
}

function ready(doc: Document, allowBackground = false): CaptureState {
  const state = states.get(doc);
  if (state?.backgroundStarted && !allowBackground) {
    stateError("background preparation is terminal; discard this document");
  }
  if (!state || state.phase !== "measured") stateError("a successful measurement must run on this document first");
  const error = doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-export-error");
  if (error !== null) {
    try { state.raster?.restore(); } finally { state.raster = undefined; }
    stateError(`document failed: ${error}`);
  }
  return state;
}

function findPage(state: CaptureState, identity: ExportPageIdentity): RecordedPage {
  const page = state.pages.find((candidate) => candidate.key === identity.key && candidate.step === identity.step);
  if (!page) fail("ExportCaptureDomError", `${pageLabel(identity)}: no measured page`);
  return page;
}

function rectValues(rect: DOMRect): number[] { return [rect.left, rect.top, rect.width, rect.height]; }

/** Snapshot while measuring, including node identity and both axes of content geometry. */
export function recordCaptureGuard(page: RecordedPage, label: string, source: Element | Range, shallow = false,
  nativeFrame?: () => Rect | null): void {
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
  for (let node = shallow ? null : walker.nextNode(); node; node = walker.nextNode()) {
    if (element || range.intersectsNode(node)) nodes.push(node);
  }
  const expected = nodes.map((node) => ({ node, parent: node.parentNode,
    data: node.nodeType === Node.TEXT_NODE || node.nodeType === Node.COMMENT_NODE ? node.nodeValue : null,
    annotations: node instanceof Element ? new Map(Array.from(node.attributes, ({ name, value }) => [name, value])) : null }));
  const inlineContainers = new Set<Element>();
  const read = (isInline: (element: Element) => boolean): number[][] => {
    let frame: Rect | null | undefined;
    try { frame = nativeFrame?.(); }
    catch (error) {
      fail("ExportCaptureLayoutError", `${label}: capture changed measured layout; native frame is invalid: ${String(error)}`);
    }
    return [
      // Native tables use the same cell-grid geometry as the wire. Keep the DOM
      // border-box snapshot too: capture owns paint beyond the grid's outer edges.
      ...(frame ? [[frame.x, frame.y, frame.w, frame.h]] : []),
      ...(element ? [rectValues(element.getBoundingClientRect())] : []),
      ...(element === page.slide ? [[page.slide.scrollWidth, page.slide.scrollHeight]] : []),
      ...(shallow ? [] : Array.from(rangeContentRects(range, isInline), rectValues))
    ];
  };
  const before = read((element) => {
    const inline = isInlineContainer(element);
    if (inline) inlineContainers.add(element);
    return inline;
  });
  // Keep recorded containers skipped if display or children change; checkNodes
  // and text rects guard their content. New elements still contribute boxes.
  page.guards.push({ label, read: () => read(element => inlineContainers.has(element)), before, checkNodes() {
    for (const { node, parent: expectedParent, data, annotations } of expected) {
      if (!node.isConnected || node.parentNode !== expectedParent || (!shallow && !page.slide.contains(node))
        || (data !== null && node.nodeValue !== data)) {
        fail("ExportCaptureDomError", `${label}: measured node is missing, replaced, or changed`);
      }
      if (annotations) {
        const allowed = page.mutations.get(node as Element);
        for (const name of new Set([...annotations.keys(), ...Array.from((node as Element).attributes, (attr) => attr.name)])) {
          const value = allowed?.has(name) ? allowed.get(name)! : annotations.get(name) ?? null;
          if ((node as Element).getAttribute(name) !== value) {
            fail("ExportCaptureDomError", `${label}: unrecorded attribute mutation ${name}`);
          }
        }
      }
    }
  } });
}

export function checkCaptureGeometry(page: RecordedPage): void {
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
    if (now.length !== guard.before.length || now.some((rect, index) => rect.some((value, side) =>
      !Number.isFinite(value) || value !== guard.before[index][side]))) {
      fail("ExportCaptureLayoutError", `${guard.label}: capture changed measured layout; `
        + `recorded=${JSON.stringify(guard.before)} current=${JSON.stringify(now)}`);
    }
  }
}

function mutation<T>(doc: Document, state: CaptureState, run: () => T): T {
  try {
    const result = run();
    const error = doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-export-error");
    if (error !== null) stateError(`document failed: ${error}`);
    return result;
  }
  catch (error) {
    try { state.raster?.restore(); } finally { state.raster = undefined; }
    state.phase = "failed";
    if (!doc.documentElement.hasAttribute(ERROR)) {
      doc.documentElement.setAttribute(ERROR, error instanceof Error ? error.message : String(error));
    }
    throw error;
  }
}

function allowAttribute(page: RecordedPage, element: Element, name: string): void {
  let allowed = page.mutations.get(element);
  if (!allowed) page.mutations.set(element, allowed = new Map());
  allowed.set(name, element.getAttribute(name));
}

function disableTransitions(style: CSSStyleDeclaration): void {
  // Running transitions outrank even inline !important. Disabling the transition
  // itself makes capture paint changes and probes immediate; animations are untouched.
  style.setProperty("transition", "none", "important");
}

function set(page: RecordedPage, element: Element, property: string, value: string): void {
  const style = (element as HTMLElement | SVGElement).style;
  if (!style) fail("ExportCaptureDomError", `cannot style measured ${element.tagName}`);
  disableTransitions(style);
  style.setProperty(property, value, "important");
  allowAttribute(page, element, "style");
}

function cleared(property: PaintProperty): string {
  if (property === "mix-blend-mode") return "normal";
  return ["background-image", "border-image-source", "box-shadow", "filter", "backdrop-filter"].includes(property) ? "none" : "transparent";
}

function paintsColor(value: string): boolean {
  const color = value.trim().toLowerCase();
  if (!color || color === "transparent") return false;
  // Computed colors serialize alpha with a slash, or a comma in legacy rgba().
  const alpha = color.match(/\/\s*([^()]*)\)$/)?.[1]
    ?? (color.startsWith("rgba(") ? color.match(/,\s*([^,()]*)\)$/)?.[1] : undefined);
  return alpha === undefined || Number.parseFloat(alpha) !== 0;
}

function hideText(page: RecordedPage, element: Element, retainedMarker = false): void {
  for (const [property, value] of Object.entries(HIDDEN_TEXT_PAINT)) {
    // currentcolor remains relative to each inheriting pseudo's own color.
    // A transparent fill on the li would also erase its retained ::marker;
    // ::marker cannot override text-fill, but it can override color.
    set(page, element, property, retainedMarker && property === "-webkit-text-fill-color" ? "currentcolor" : value);
  }
  if (retainedMarker) set(page, element, "color", "transparent");
}

function hideTextPseudos(page: RecordedPage, element: Element): string[] {
  const inline = (element as HTMLElement | SVGElement).style;
  const originalColor = inline.getPropertyValue("color");
  const originalPriority = inline.getPropertyPriority("color");
  const probes: Array<{ selector: string; style: CSSStyleDeclaration; ownColor: boolean }> = [];
  // Probe after hiding text. Temporarily clear ordinary elements' color too,
  // so inherited color cannot look like authored pseudo paint; restore it for
  // retained currentColor box paint before capture.
  set(page, element, "color", "transparent");
  try {
    for (const selector of ["::first-letter", "::first-line"]) {
      const style = element.ownerDocument.defaultView!.getComputedStyle(element, selector);
      probes.push({ selector, style, ownColor: paintsColor(style.color) });
    }
  } finally {
    if (originalColor) inline.setProperty("color", originalColor, originalPriority);
    else inline.removeProperty("color");
    allowAttribute(page, element, "style");
  }
  const rules: string[] = [];
  for (const { selector, style, ownColor } of probes) {
    // Computed styles are live: inspect other paint after restoring color, so
    // an authored currentColor fill/stroke/decoration remains detectable.
    const color = (property: string): boolean => {
      const value = style.getPropertyValue(property).trim();
      return paintsColor(value.toLowerCase() === "currentcolor" ? style.color : value);
    };
    const stroke = Number.parseFloat(style.getPropertyValue("-webkit-text-stroke-width")) > 0
      && color("-webkit-text-stroke-color");
    const decoration = !!style.textDecorationLine && style.textDecorationLine !== "none"
      && color("text-decoration-color");
    const emphasis = ["text-emphasis", "-webkit-text-emphasis"].some((property) => {
      const value = style.getPropertyValue(`${property}-style`);
      return !!value && value !== "none" && color(`${property}-color`);
    });
    // Adding a rule to a pseudo with no own paint can create a first-letter
    // box, split text shaping, and shift layout by sub-pixels.
    if (!ownColor && !color("-webkit-text-fill-color")
      && (!style.textShadow || style.textShadow === "none") && !stroke && !decoration && !emphasis) continue;
    rules.push(`${mark(page, element)}${selector} { transition: none !important; `
      + Object.entries({ color: "transparent", ...HIDDEN_TEXT_PAINT })
        .map(([property, value]) => `${property}: ${value} !important;`).join(" ") + " }");
  }
  return rules;
}

function hideElement(page: RecordedPage, record: RecordedElement, label: string): void {
  const { element, paint } = record;
  // Pin recorded paint before a retained-marker li changes color. Descendants
  // pin their own original color so inherited currentColor paint stays intact.
  for (const { property, value, owner } of paint) {
    switch (owner) {
      case "shape": case "raster": set(page, element, property, cleared(property)); break;
      case "background":
        set(page, element, property, value);
        break;
      default: fail("ExportCaptureOwnershipError", `${label}: unknown decoration ownership ${String(owner)}`);
    }
  }
  if (record.pinColor) set(page, element, "color", record.color);
  hideText(page, element, record.marker?.retainedGlyph && !record.rasterContent);
  set(page, element, "visibility", record.visibility === "collapse" ? "collapse"
    : record.rasterContent ? "hidden" : record.visibility);
  // Replaced content can be hidden independently of its own retained background
  // and border. object-position changes painting only, preserving intrinsic size.
  if (record.image) set(page, element, "object-position", "1000000000px 1000000000px");
}

function mark(page: RecordedPage, element: Element): string {
  let key = page.keeps.get(element);
  if (!key) page.keeps.set(element, key = `${page.tag}-${page.keeps.size}`);
  set(page, element, "transition", "none");
  element.setAttribute(CAPTURE_KEEP, key);
  allowAttribute(page, element, CAPTURE_KEEP);
  return `[${CAPTURE_KEEP}="${key}"]`;
}

function pseudoRule(page: RecordedPage, element: Element, pseudo: RecordedPseudo,
  mode: "keep" | "hide" | "text"): string {
  // ::marker ignores text-fill, visibility and box declarations. Its inherited
  // fill is kept paintable on retained-glyph items; use only allowed properties.
  if (pseudo.selector === "::marker") {
    return `${mark(page, element)}::marker { transition: none !important; color: ${mode === "keep"
      ? pseudo.textPaint["-webkit-text-fill-color"] : "transparent"} !important; `
      + `text-shadow: ${mode === "keep" ? pseudo.textPaint["text-shadow"] : "none"} !important; }`;
  }
  const values = mode === "keep" ? { color: pseudo.color, ...pseudo.boxPaint, ...pseudo.textPaint } : HIDDEN_TEXT_PAINT;
  const visibility = pseudo.visibility === "collapse" ? "collapse" : mode === "hide" ? "hidden" : pseudo.visibility;
  return `${mark(page, element)}${pseudo.selector} { transition: none !important; visibility: ${visibility} !important; `
    + Object.entries(values).map(([property, value]) => `${property}: ${value} !important;`).join(" ") + " }";
}

const CAPTURE_RULE_COUNT_ERROR = "capture stylesheet rule count differs; a rule did not parse or was blocked";
type CaptureRule = { rule: CSSRule; text: string };
type RuleGroup = { sheet: CaptureSheet; rules: CaptureRule[] };

class CaptureSheet {
  private readonly node: HTMLStyleElement;
  private readonly parent: HTMLHeadElement;
  private readonly next: Node | null;
  private readonly text: string | null;
  private readonly sheet: CSSStyleSheet;
  private readonly layer: CSSGroupingRule;
  private expected: CaptureRule[] = [];

  constructor(private readonly doc: Document) {
    const nodes = doc.querySelectorAll("[data-peitho-export-capture]");
    const node = nodes[0];
    if (nodes.length !== 1 || node.tagName !== "STYLE" || node.parentNode !== doc.head
      || node.attributes.length !== 1 || node.getAttribute("data-peitho-export-capture") !== "") {
      fail("ExportCaptureSheetError", "expected one static capture stylesheet in head with data-peitho-export-capture");
    }
    this.node = node as HTMLStyleElement;
    this.parent = doc.head;
    this.next = this.node.nextSibling;
    this.text = this.node.textContent;
    try {
      const sheet = this.node.sheet;
      const layer = sheet?.cssRules[0] as CSSLayerBlockRule | undefined;
      if (!sheet || sheet.disabled || sheet.cssRules.length !== 1 || layer?.name !== "peitho-export-capture"
        || layer.cssRules.length !== 0) throw new Error("invalid static capture layer");
      this.sheet = sheet;
      this.layer = layer;
    } catch {
      fail("ExportCaptureSheetError", "malformed static capture stylesheet: expected an empty peitho-export-capture layer");
    }
  }

  insert(rules: string[]): RuleGroup {
    const group: RuleGroup = { sheet: this, rules: [] };
    const layer = this.layer;
    const before = new Set(Array.from(layer.cssRules));
    try {
      // New style nodes used to be prepended, placing newer groups before older
      // ones in document order. Insert at the start, keeping each group's order.
      rules.forEach((text, index) => {
        const rule = layer.cssRules[layer.insertRule(text, index)];
        group.rules.push({ rule, text: rule.cssText });
      });
      if (layer.cssRules.length === before.size + rules.length) {
        this.expected.unshift(...group.rules);
        return group;
      }
    } catch {
      // A rejected rule can follow successful inserts; roll back the whole call.
    }
    for (let index = layer.cssRules.length - 1; index >= 0; index--) {
      if (!before.has(layer.cssRules[index])) layer.deleteRule(index);
    }
    throw new Error(CAPTURE_RULE_COUNT_ERROR);
  }

  remove(group: RuleGroup): void {
    const rules = new Set(group.rules.map(({ rule }) => rule));
    const layer = this.layer;
    for (let index = layer.cssRules.length - 1; index >= 0; index--) {
      if (rules.has(layer.cssRules[index])) layer.deleteRule(index);
    }
    this.expected = this.expected.filter(({ rule }) => !rules.has(rule));
  }

  check(): boolean {
    try {
      const sheet = this.node.sheet;
      if (!this.node.isConnected || this.node.parentNode !== this.parent
        || this.node.nextSibling !== this.next
        || this.node.textContent !== this.text || this.node.attributes.length !== 1
        || this.node.getAttribute("data-peitho-export-capture") !== "" || sheet !== this.sheet || sheet.disabled
        || sheet.cssRules.length !== 1 || sheet.cssRules[0] !== this.layer) return false;
      const rules = this.layer.cssRules;
      if (rules.length !== this.expected.length || !this.expected.every(({ rule, text }, index) =>
        rules[index] === rule && rules[index].cssText === text)) return false;
    } catch {
      return false;
    }
    // One document seam for measurement, probes and capture. getAnimations()
    // resolves pending CSS, includes pseudos/step copies, and finds new objects
    // after class or capture-style changes. Never cache the animation list.
    const CSSAnimation = this.doc.defaultView?.CSSAnimation;
    if (CSSAnimation) {
      for (const animation of this.doc.getAnimations()) {
        // Progress-based timelines require percentage seeks. An unresolved
        // reverse-playing infinite effect can also throw when paused.
        if (animation instanceof CSSAnimation && animation.timeline === this.doc.timeline
          && animation.effect?.getComputedTiming().iterations === Infinity && animation.currentTime !== null
          && (animation.playState !== "paused" || animation.currentTime !== 0 || animation.pending)) {
          animation.pause();
          // Seeking after pause synchronously completes its pending task. Zero
          // is local time: effect timing still applies the authored start delay.
          animation.currentTime = 0;
        }
      }
    }
    return true;
  }
}

function insertCaptureRules(page: RecordedPage, rules: string[]): RuleGroup {
  const state = states.get(page.slide.ownerDocument);
  if (!state) stateError("measurement must adopt the static capture stylesheet first");
  const sheet = state.sheet;
  if (!sheet.check()) {
    fail("ExportCaptureDomError", `${pageLabel(page)}: injected capture stylesheet changed`);
  }
  let group: RuleGroup;
  try { group = sheet.insert(rules); }
  catch {
    fail("ExportCaptureDomError", `${pageLabel(page)}: ${CAPTURE_RULE_COUNT_ERROR}`);
  }
  // Rules can themselves create/restart an animation before a probe reads CSS.
  if (!sheet.check()) fail("ExportCaptureDomError", `${pageLabel(page)}: injected capture stylesheet changed`);
  return group;
}

/** A synchronous probe uses capture's transition suppression and first CSS layer. */
export function withoutExportTransitions<T>(page: RecordedPage, run: () => T, rules: string[] = []): T {
  const doc = page.slide.ownerDocument;
  const declaration = doc.createElement("span").style;
  disableTransitions(declaration);
  const injected = insertCaptureRules(page, [`*, ::before, ::after, ::marker { ${declaration.cssText} }`]);
  const originals = new Map<Element, string>();
  const flush = (): void => {
    checkExportMeasurementDocument(doc);
    doc.documentElement.getBoundingClientRect();
  };
  try {
    // Inline !important outranks even the first layer. Preserve complete style
    // attributes so probing cannot rewrite authored shorthand/longhand values.
    for (const element of doc.querySelectorAll<HTMLElement | SVGElement>("[style]")) {
      const style = element.style;
      if (!style || !Array.from(style).some(property => (property === "transition" || property.startsWith("transition-"))
        && style.getPropertyPriority(property) === "important")) continue;
      originals.set(element, element.getAttribute("style")!);
      disableTransitions(style);
    }
    flush();
    const probe = rules.length ? insertCaptureRules(page, rules) : null;
    try { return run(); }
    finally {
      if (probe) {
        probe.sheet.remove(probe);
      }
    }
  } finally {
    try {
      // The probe has restored its attribute and rules. Commit final values while
      // transitions are still disabled, then restore the original cascade.
      flush();
    } finally {
      for (const [element, original] of originals) element.setAttribute("style", original);
      injected.sheet.remove(injected);
    }
    flush();
  }
}

/** Terminal paint-only mutation of one measured page. Returns JSON for CDP. */
export function prepareExportBackground(doc: Document, identity: ExportPageIdentity): string {
  const state = ready(doc, true);
  if (state.raster) stateError("restore raster isolation before background preparation");
  const page = findPage(state, identity);
  if (page.backgroundPrepared) stateError(`${pageLabel(page)}: background is already prepared`);
  const pending = page.fragments.find((fragment) => fragment.measured.content.kind === "raster" && !fragment.rasterReady);
  if (pending) stateError(`${fragmentLabel(identity, pending)}: `
    + "complete raster isolation/capture/restore before background preparation");
  state.backgroundStarted = true;
  return mutation(doc, state, () => {
    page.backgroundPrepared = true;
    checkCaptureGeometry(page);
    const rules: string[] = [];
    for (const fragment of page.fragments) {
      const label = fragmentLabel(page, fragment);
      switch (fragment.measured.box.ownership) {
        case "shape": case "background": break;
        default: fail("ExportCaptureOwnershipError", `${label}: unknown box decoration ownership`);
      }
      for (const record of fragment.elements) {
        hideElement(page, record, label);
        for (const pseudo of record.pseudos) rules.push(pseudoRule(page, record.element, pseudo,
          pseudo.owner === "background" ? "keep" : "hide"));
        if (!record.rasterContent) rules.push(...hideTextPseudos(page, record.element));
        if (record.marker) {
          if (record.marker.owner === "background") rules.push(pseudoRule(page, record.element, record.marker.pseudo, "keep"));
          else {
            // ::marker restricts supported properties; color is required for its
            // native glyph. Only marker color changes, never element currentColor.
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
    // An unmeasured number is background-owned. Attributes and its box remain
    // intact. For a measured number, only that exact pseudo is transferred.
    if (page.pageNumber) rules.push(pseudoRule(page, page.slide, page.pageNumber,
      page.pageNumber.decoration ? "text" : "hide"));
    if (rules.length) insertCaptureRules(page, rules);
    checkCaptureGeometry(page);
    const result: ExportBackgroundPreparation = { key: page.key, step: page.step, clip: page.clip,
      diagnostics: [...page.diagnostics, ...page.fragments.flatMap((fragment) => fragment.diagnostics)] };
    return JSON.stringify(result);
  });
}

function captureClip(element: Element): ExportCaptureClip {
  return documentRect(element.getBoundingClientRect(), element.ownerDocument.defaultView!);
}

function documentRect(rect: DOMRect, win: Window): ExportCaptureClip {
  return { x: rect.left + win.scrollX, y: rect.top + win.scrollY, width: rect.width, height: rect.height };
}

function unionClips(rects: ExportCaptureClip[], label: string): ExportCaptureClip | null {
  if (rects.some(({ x, y, width, height }) => width < 0 || height < 0
    || [x, y, width, height, x + width, y + height].some((value) => !Number.isFinite(value)))) {
    fail("ExportCaptureClipError", `${label}: non-finite or negative raster bounds`);
  }
  const boxes = rects.filter(({ width, height }) => width > 0 && height > 0);
  if (!boxes.length) return null;
  const x = Math.min(...boxes.map((rect) => rect.x));
  const y = Math.min(...boxes.map((rect) => rect.y));
  return { x, y, width: Math.max(...boxes.map((rect) => rect.x + rect.width)) - x,
    height: Math.max(...boxes.map((rect) => rect.y + rect.height)) - y };
}

function overflow(element: Element, paint: Map<Element, RecordedPage["isolation"][number]>, label: string): ExportRasterPreparation["overflow"][number] {
  const rects = Array.from(element.querySelectorAll("*")).filter((node) => paint.get(node)?.boxPainted).map(captureClip);
  // Inline glyphs can overhang their element boxes (notably KaTeX stretch
  // glyphs). Include each text range, including direct text in the root.
  const doc = element.ownerDocument;
  const walker = doc.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!paint.get(node.parentElement!)?.contentPainted) continue;
    const range = doc.createRange();
    range.selectNodeContents(node);
    rects.push(...Array.from(range.getClientRects(), (rect) => documentRect(rect, doc.defaultView!)));
  }
  return { rect: captureClip(element), scrollWidth: element.scrollWidth, scrollHeight: element.scrollHeight,
    clientWidth: element.clientWidth, clientHeight: element.clientHeight,
    descendantsRect: unionClips(rects, label) };
}

function rasterClip(page: RecordedPage, rect: ExportCaptureClip, overflow: ExportRasterPreparation["overflow"], markerPitch: number | null, label: string): ExportCaptureClip {
  // These are layout/glyph boxes only. Root decoration retained in the
  // background (shadow, border, outline, generated boxes) adds no extra outset.
  const bounds = unionClips([rect, ...overflow.flatMap((entry) =>
    [entry.rect, ...(entry.descendantsRect ? [entry.descendantsRect] : [])])], label);
  if (!bounds) fail("ExportCaptureClipError", `${label}: raster has no capture area`);
  // Whole CSS-pixel edges give exact device-pixel dimensions at integer scale
  // factors. Isolation keeps the extra fraction free of foreign paint.
  // CSSOM exposes no outside-marker rectangle. Full slide width and one line
  // pitch above/below the ink are conservative; Rust trims only flagged PNGs.
  const x = markerPitch === null ? Math.max(Math.floor(bounds.x), page.clip.x) : page.clip.x;
  const y = Math.max(Math.floor(bounds.y - (markerPitch ?? 0)), page.clip.y);
  const right = markerPitch === null ? Math.min(Math.ceil(bounds.x + bounds.width), page.clip.x + page.clip.width)
    : page.clip.x + page.clip.width;
  const bottom = Math.min(Math.ceil(bounds.y + bounds.height + (markerPitch ?? 0)), page.clip.y + page.clip.height);
  if (right <= x || bottom <= y) fail("ExportCaptureClipError", `${label}: raster bounds lie outside the measured slide`);
  return { x, y, width: right - x, height: bottom - y };
}

/** Isolate one capture-only fragment. The caller captures before restoring it. */
export function isolateExportRaster(doc: Document, identity: ExportRasterIdentity): string {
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
    const paint = new Map(page.isolation.map(record => [record.element, record]));
    const originalOverflow = roots.map((root) => overflow(root, paint, label));
    const originals = new Map<Element, { style: string | null; keep: string | null }>();
    const remember = (element: Element): void => {
      if (!originals.has(element)) originals.set(element, { style: element.getAttribute("style"), keep: element.getAttribute(CAPTURE_KEEP) });
    };
    const rules: string[] = [];
    let injected: RuleGroup | undefined;
    const rect = { x: page.clip.x + measured.x, y: page.clip.y + measured.y, width: measured.w, height: measured.h };
    const pitches = elements.flatMap(record => record.marker?.owner === "raster" && record.marker.capturePitch !== null
      ? [record.marker.capturePitch] : []);
    const trim = pitches.length > 0;
    const clip = rasterClip(page, rect, originalOverflow, trim ? Math.max(...pitches) : null, label);
    const outside = page.outside.filter(({ element }) => {
      const bounds = captureClip(element);
      return bounds.x < clip.x + clip.width && bounds.x + bounds.width > clip.x
        && bounds.y < clip.y + clip.height && bounds.y + bounds.height > clip.y;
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
        // Restore with transitions disabled as well: restoring a fill/border
        // must finish immediately before the terminal background capture.
        set(page, element, "transition", "none");
      }
    } };
    // Measurement records only this page and overlapping outside elements. Other
    // pages keep their own inline styles and do not receive capture attributes.
    for (const record of [...page.isolation, ...outside]) {
      remember(record.element);
      set(page, record.element, "visibility", record.visibility === "collapse" ? "collapse" : "hidden");
      for (const pseudo of record.pseudos) rules.push(pseudoRule(page, record.element, pseudo, "hide"));
    }
    // Root/body and containing wrappers can paint inside the clip. Clear only
    // their own box paint, leaving unrelated page subtrees alone.
    for (const element of page.ancestors) {
      remember(element);
      for (const property of BOX_PAINT) {
        set(page, element, property, cleared(property));
      }
    }
    // A layout ancestor can own the slot glyphs' background-clip:text mask.
    // Hiding that owner would erase the only glyph paint in this picture.
    for (const element of fragment.clipTextAncestors) {
      remember(element);
      set(page, element, "visibility", page.isolation.find(record => record.element === element)!.visibility);
    }
    for (const record of elements) {
      remember(record.element);
      set(page, record.element, "visibility", record.visibility);
      for (const pseudo of record.pseudos) rules.push(pseudoRule(page, record.element, pseudo,
        pseudo.owner === "raster" ? "keep" : "hide"));
      // The complete item, including its marker, is visible. Do not create a
      // ::marker rule here: Chrome can switch its built-in bullet painting when
      // the pseudo acquires authored paint. No item text is hidden in a raster,
      // so the background retained-marker colour restoration is unnecessary.
    }
    for (const root of roots.length === 1 ? roots : []) {
      const record = elements.find(({ element }) => element === root);
      if (!record) fail("ExportCaptureDomError", `${label}: missing raster root`);
      // A raster list item owns its complete li box and marker together.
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
    const result: ExportRasterPreparation = { ...identity, clip, rect, overflow: originalOverflow, ...(trim ? { trim: true } : {}) };
    return JSON.stringify(result);
  });
}

export function restoreExportRaster(doc: Document): null {
  const state = ready(doc);
  if (!state.raster) stateError("no raster isolation to restore");
  mutation(doc, state, () => {
    const raster = state.raster!;
    const page = state.pages.find((entry) => entry.fragments.includes(raster.fragment))!;
    try { checkCaptureGeometry(page); } finally { raster.restore(); state.raster = undefined; }
    checkCaptureGeometry(page);
    raster.fragment.rasterReady = true;
    state.raster = undefined;
  });
  return null;
}
