import { readFileSync, writeFileSync } from "node:fs";
import { mainMeasurementCases } from "./exportMainCases";
import { afterAll, afterEach, beforeEach, expect, it, vi } from "vitest";
import type { ExportMeasurement } from "../../../bindings/ExportMeasurement";
type TestMeasureOptions = { timeoutMs?: number; quietPeriodMs?: number };
type TestMeasure = (doc?: Document, options?: TestMeasureOptions) => Promise<string>;
let measureExport: TestMeasure;
const mainSource = process.env.EXPORT_MAIN_MEASURE_SOURCE;
const historicalProtocol: { sourceFile: string; entryPoint: string; pagesId: string; context: string; measuredAttribute: string } =
  JSON.parse(readFileSync("test/fixtures/export-main-protocol.json", "utf8"));
const protocol = mainSource?.endsWith(`/${historicalProtocol.sourceFile}`) ? historicalProtocol : {
  entryPoint: "measureExport", pagesId: "peitho-export-pages", context: "export measurement",
  measuredAttribute: "data-peitho-export-measured"
};
// Copy Rust's empty static capture layer into hand-built documents.
const staticCaptureTemplate = new DOMParser().parseFromString(
  readFileSync("test/fixtures/export-measure-document.html", "utf8"), "text/html"
).head.querySelector<HTMLStyleElement>("style[data-peitho-export-capture]")!;
const staticCaptureText = staticCaptureTemplate.textContent!;
let staticCaptureNext: Text;

function installStaticCaptureSheet(): HTMLStyleElement {
  const node = document.importNode(staticCaptureTemplate, true);
  // Rust emits whitespace and theme CSS after the static element. Keep a stable
  // next sibling so unrelated appends to head do not move the adopted sheet.
  staticCaptureNext = document.createTextNode("\n  ");
  document.head.prepend(node, staticCaptureNext);
  return node;
}

beforeEach(async () => {
  installStaticCaptureSheet();
  vi.resetModules();
  const api = mainSource ? await import(mainSource) : await import("../src/exportMeasure");
  measureExport = withMeasurementTimers(api[protocol.entryPoint]);
});

// Existing geometry/capture cases advance readiness without spending wall time.
// Readiness cases install their own fake timers and control every tick themselves.
function withMeasurementTimers(measure: typeof import("../src/exportMeasure")["measureExport"]): TestMeasure {
  return async (doc = document, options = {}) => {
    const measureOptions = { quietPeriodMs: 500, ...options };
    if (vi.isFakeTimers()) return measure(doc, measureOptions);
    vi.useFakeTimers();
    try {
      const result = measure(doc, measureOptions);
      void result.catch(() => {});
      await vi.advanceTimersByTimeAsync(measureOptions.quietPeriodMs);
      return await result;
    } finally {
      vi.useRealTimers();
    }
  };
}

const fontsDescriptor = Object.getOwnPropertyDescriptor(document, "fonts");
const animationsDescriptor = Object.getOwnPropertyDescriptor(document, "getAnimations");
const timelineDescriptor = Object.getOwnPropertyDescriptor(document, "timeline");
const rangeDescriptor = Object.getOwnPropertyDescriptor(Range.prototype, "getClientRects");

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
  document.body.replaceChildren();
  document.head.querySelectorAll("style[data-peitho-export-capture]").forEach((style) => style.remove());
  staticCaptureNext.remove();
  for (const name of Array.from(document.documentElement.attributes, (attribute) => attribute.name)) {
    document.documentElement.removeAttribute(name);
  }
  if (fontsDescriptor) Object.defineProperty(document, "fonts", fontsDescriptor);
  else Reflect.deleteProperty(document, "fonts");
  if (animationsDescriptor) Object.defineProperty(document, "getAnimations", animationsDescriptor);
  else Reflect.deleteProperty(document, "getAnimations");
  if (timelineDescriptor) Object.defineProperty(document, "timeline", timelineDescriptor);
  else Reflect.deleteProperty(document, "timeline");
  if (rangeDescriptor) Object.defineProperty(Range.prototype, "getClientRects", rangeDescriptor);
  else Reflect.deleteProperty(Range.prototype, "getClientRects");
});

const rect = (x: number, y: number, w: number, h: number): DOMRect => new DOMRect(x, y, w, h);
const isProbe = (element: Element): boolean => element.hasAttribute("data-peitho-measure-probe");

/** jsdom has no layout or canvas: every browser measurement stub lives here. */
function layout() {
  const boxes = new Map<Element, DOMRect>();
  const probedWidths = new Map<Element, number>();
  const lines = new Map<Node, DOMRect[]>();
  const styles = new Map<Element, Record<string, string>>();
  const pseudos = new Map<Element, Record<string, Record<string, string>>>();
  const probeBoxes = new Map<Node, { top: number; bottom: number; startBottom?: number }>();
  const probeReads: Array<{ align: string; parent: Element | null; previous: Node | null; next: Node | null;
    text: string }> = [];
  const defaults: Record<string, string> = {
    display: "block", visibility: "visible", opacity: "1", direction: "ltr", textAlign: "start", textAlignLast: "auto",
    fontFamily: 'Inter, "Noto Sans JP", sans-serif', fontSize: "24px", lineHeight: "30px",
    fontWeight: "400", fontStyle: "normal", color: "rgb(17, 34, 51)", letterSpacing: "normal",
    textDecorationLine: "none", verticalAlign: "baseline", whiteSpace: "normal",
    whiteSpaceCollapse: "collapse", position: "static", transform: "none",
    translate: "none", rotate: "none", scale: "none", objectFit: "fill", objectPosition: "50% 50%",
    columnCount: "auto", columnWidth: "auto",
    backgroundColor: "rgba(0, 0, 0, 0)", backgroundImage: "none", boxShadow: "none",
    backgroundClip: "border-box", webkitBackgroundClip: "border-box", borderImageSource: "none",
    outlineStyle: "none", outlineWidth: "0px", outlineColor: "rgb(0, 0, 0)",
    filter: "none", backdropFilter: "none", mixBlendMode: "normal", listStyleImage: "none", listStylePosition: "outside",
    counterReset: "none", counterIncrement: "none", counterSet: "none",
    textShadow: "none", textDecorationColor: "rgb(17, 34, 51)",
    webkitTextFillColor: "currentcolor", webkitTextStrokeWidth: "0px", webkitTextStrokeColor: "rgb(17, 34, 51)",
    textEmphasisColor: "rgb(17, 34, 51)", transition: "all 0s ease 0s",
    borderLeftStyle: "none", borderTopStyle: "none", borderRightStyle: "none", borderBottomStyle: "none",
    borderLeftWidth: "0px", borderTopWidth: "0px", borderRightWidth: "0px", borderBottomWidth: "0px",
    borderLeftColor: "rgb(0, 0, 0)", borderTopColor: "rgb(0, 0, 0)",
    borderRightColor: "rgb(0, 0, 0)", borderBottomColor: "rgb(0, 0, 0)",
    borderTopLeftRadius: "0px", borderTopRightRadius: "0px", borderBottomLeftRadius: "0px",
      borderBottomRightRadius: "0px",
    paddingLeft: "0px", paddingTop: "0px", paddingRight: "0px", paddingBottom: "0px", paddingInlineStart: "0px",
    marginLeft: "0px", marginTop: "0px", marginRight: "0px", marginBottom: "0px",
    "--peitho-canvas-width": "1280px", "--peitho-canvas-height": "720px"
  };
  const tableBox = (element: Element): DOMRect | undefined => {
    const table = element.closest("table");
    if (!table || !element.matches("table,tr,td,th")) return undefined;
    const rows = Array.from(table.rows);
    const widths = Array.from(rows[0]?.cells ?? [], cell => boxes.get(cell)?.width ?? 200);
    const heights = rows.map(row => boxes.get(row)?.height ?? Math.max(30, ...Array.from(row.cells, cell => boxes.get(cell)?.height ?? 30)));
    const first = boxes.get(rows[0]?.cells[0]) ?? boxes.get(rows[0]) ?? rect(110,220,200,30);
    const index = element.matches("tr") ? rows.indexOf(element as HTMLTableRowElement)
      : element.matches("td,th") ? rows.indexOf(element.parentElement as HTMLTableRowElement) : 0;
    const y = first.y + heights.slice(0,index).reduce((a,b)=>a+b,0);
    const width = widths.reduce((a,b)=>a+b,0);
    if (element.matches("table")) return rect(first.x,first.y,width,heights.reduce((a,b)=>a+b,0));
    if (element.matches("tr")) return rect(first.x,y,width,heights[index]);
    const column = (element as HTMLTableCellElement).cellIndex;
    return rect(first.x+widths.slice(0,column).reduce((a,b)=>a+b,0),y,widths[column],heights[index]);
  };
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    if (isProbe(this)) {
      const role = this.getAttribute("data-peitho-measure-probe");
      const align = role === "start-top" ? "top" : role === "start-bottom" ? "start-bottom" : "bottom";
      let previous = this.previousSibling;
      let next = this.nextSibling;
      while (previous instanceof Element && isProbe(previous)) previous = previous.previousSibling;
      while (next instanceof Element && isProbe(next)) next = next.nextSibling;
      const neighbor = role === "end" ? previous : next;
      probeReads.push({ align, parent: this.parentElement, previous, next, text: neighbor?.textContent ?? "" });
      let owner = this.parentElement!;
      const displayOf = (element: Element): string => styles.get(element)?.display
        ?? (element.matches("span,a,b,strong,em,i,code,sup,sub") ? "inline" : "block");
      while (owner.parentElement && (displayOf(owner).startsWith("inline") || displayOf(owner) === "contents")) {
        owner = owner.parentElement;
      }
      let extent = neighbor ? probeBoxes.get(neighbor) : undefined;
      for (let ancestor: Element | null = this.parentElement; ancestor && !extent; ancestor = ancestor.parentElement) {
        extent = probeBoxes.get(ancestor);
        if (ancestor === owner) break;
      }
      const box = boxes.get(owner) ?? tableBox(owner) ?? rect(110, 220, 200, 30);
      const css = styles.get(owner) ?? {};
      const inset = (name: string): number => Number.parseFloat(css[name] ?? "0");
      const top = extent?.top ?? box.top + inset("borderTopWidth") + inset("paddingTop");
      const bottom = extent?.bottom ?? Math.max(top, box.bottom - inset("borderBottomWidth") - inset("paddingBottom"));
      const startBottom = extent?.startBottom ?? top;
      return rect(box.left, align === "top" ? top : role === "start-bottom" ? startBottom : bottom, 0, 0);
    }
    const box = boxes.get(this) ?? tableBox(this) ?? rect(110, 220, 200, 30);
    const width = this.querySelector(":scope > [data-peitho-measure-probe=slot-frame]") ? probedWidths.get(this) : undefined;
    return width === undefined ? box : rect(box.x, box.y, width, box.height);
  });
  vi.spyOn(Element.prototype, "getClientRects").mockImplementation(function (this: Element) {
    if (isProbe(this)) return [rect(0, 0, 0, 0)] as unknown as DOMRectList;
    return (["none", "contents"].includes(styles.get(this)?.display ?? "") ? [] : [this.getBoundingClientRect()]) as unknown as DOMRectList;
  });
  const rangeRects = vi.fn(function (this: Range) {
    const previous = this.startContainer.childNodes[this.startOffset - 1];
    if (previous?.nodeType === Node.COMMENT_NODE && lines.has(previous)) return lines.get(previous)!;
    if (this.startContainer === this.endContainer) {
      const selected = Array.from(this.startContainer.childNodes).slice(this.startOffset, this.endOffset)
        .filter((node) => !(node instanceof Element && isProbe(node)));
      if (selected.length === 1 && lines.has(selected[0])) return lines.get(selected[0])!;
    }
    if (lines.has(this.startContainer)) return lines.get(this.startContainer)!;
    // Production joins fragment ranges with a space outside either range. It
    // has its own advance, never the enclosing span's full rect.
    const node = this.startContainer;
    if (node.nodeType === Node.TEXT_NODE && /^[\t\n\r\f ]+$/.test(node.nodeValue ?? "")
      && node.previousSibling?.nodeValue?.trim() === "peitho-frag"
      && node.nextSibling?.nodeValue?.trim().startsWith("peitho-frag ")) {
      const before = lines.get(node.previousSibling.previousSibling!)?.at(-1);
      const after = lines.get(node.nextSibling.nextSibling!)?.[0];
      const box = node.parentElement!.getBoundingClientRect();
      const x = before?.right ?? box.left;
      return [rect(x, before?.top ?? after?.top ?? box.top,
        Math.max(1, (after?.left ?? x + 6) - x), before?.height ?? after?.height ?? 24)];
    }
    const element = this.startContainer.nodeType === Node.ELEMENT_NODE
      ? this.startContainer as Element : this.startContainer.parentElement!;
    return [element.getBoundingClientRect()];
  });
  Object.defineProperty(Range.prototype, "getClientRects", { configurable: true, value: rangeRects });
  vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => {
    const display = element.matches("span,a,b,strong,em,i,code,br,sup,sub") ? "inline"
      : element.matches("li") ? "list-item" : element.matches("td,th") ? "table-cell" : "block";
    const inherited = { ...styles.get(element) };
    const values: Record<string, string> = {
      ...defaults, display, listStyleType: element.parentElement?.matches("ol") ? "decimal" : "disc", position: element.matches("section.peitho-slide") ? "relative" : "static",
      ...(pseudo ? { ...Object.fromEntries(
        ["fontFamily", "fontSize", "fontWeight", "fontStyle", "color", "webkitTextFillColor"].map((property) =>
          [property, inherited[property] ?? defaults[property]])),
        content: pseudo === "::marker" ? "normal" : "none", ...pseudos.get(element)?.[pseudo] } : styles.get(element))
    };
    const read = (property: string): string => {
      // Chrome flattens attr() and adjacent strings in computed content.
      if (property === "content" && (values.content ?? "").includes("attr(")) {
        const expanded = values.content.replace(/attr\(([\w-]+)\)/g,
          (_, name: string) => JSON.stringify(element.getAttribute(name) ?? ""));
        const strings = Array.from(expanded.matchAll(/"(?:\\.|[^"\\])*"/g));
        if (expanded.replace(/"(?:\\.|[^"\\])*"/g, "").trim() === "") {
          return JSON.stringify(strings.map(match => JSON.parse(match[0]) as string).join(""));
        }
      }
      // Chrome's computed styles are live across the capture color probe.
      if ((pseudo === "::first-letter" || pseudo === "::first-line")
        && (property === "color" || property === "webkitTextFillColor")) {
        const inline = (element as HTMLElement).style.getPropertyValue(property === "color" ? "color" : "-webkit-text-fill-color");
        return pseudos.get(element)?.[pseudo]?.[property] ?? (inline || styles.get(element)?.[property] || defaults[property]);
      }
      return values[property] ?? "";
    };
    return new Proxy(values, { get(_target, key: string) {
      if (key === "getPropertyValue") return (property: string) => read(property in values ? property : property.replace(
        /-([a-z])/g, (_, c: string) => c.toUpperCase()).replace(/^Webkit/, "webkit"));
      if (key === "textWrapMode") return values[key]; // Undefined in engines without this longhand.
      return read(key);
    } }) as unknown as CSSStyleDeclaration;
  });
  const colors: Record<string, number[]> = {
    "rgb(69, 103, 137)": [69, 103, 137, 255],
    "rgb(238, 243, 248)": [238, 243, 248, 255],
    "rgb(255, 255, 255)": [255, 255, 255, 255],
    "rgb(255, 0, 0)": [255, 0, 0, 255],
    "rgb(153, 153, 153)": [153, 153, 153, 255],
    "rgb(20, 40, 60)": [20, 40, 60, 255],
    "rgb(17, 34, 51)": [17, 34, 51, 255], "rgb(0, 0, 0)": [0, 0, 0, 255],
    "rgba(0, 0, 0, 0)": [0, 0, 0, 0], "oklch(0.5 0.1 250 / 0.5)": [49, 102, 154, 128],
    "color(display-p3 1 0 0)": [255, 0, 0, 255], "rgb(255, 255, 0)": [255, 255, 0, 255],
    "rgb(17 34 51 / 0.01)": [17, 34, 51, 3], "rgb(17 34 51 / 0)": [17, 34, 51, 0],
    "rgb(51, 51, 51)": [51, 51, 51, 255], "rgb(204, 0, 0)": [204, 0, 0, 255],
    "rgb(34, 48, 82)": [34, 48, 82, 255], "rgba(9, 14, 28, 0.85)": [9, 14, 28, 217],
    "rgb(219, 229, 245)": [219, 229, 245, 255]
  };
  let paint = "#000000";
  const pixels = (value: string): number[] | undefined => {
    const opaque = value.match(/^rgb\(from (.*) r g b \/ 1\)$/);
    if (opaque && colors[opaque[1]]) return [...colors[opaque[1]].slice(0, 3), 255];
    return colors[value];
  };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
    get fillStyle() { return paint; },
    set fillStyle(value: string) { if (pixels(value) || /^#[\da-f]{6}$/i.test(value)) paint = value; },
    clearRect: vi.fn(), fillRect: vi.fn(),
    getImageData: () => {
      const [r, g, b, a] = pixels(paint) ?? [0, 0, 0, 255];
      // Reproduce the precision loss of an 8-bit premultiplied backing store.
      const channel = (value: number): number => a < 4 ? (a ? Math.round(value * a / 255) * 255 / a : 0) : value;
      return { data: new Uint8ClampedArray([channel(r), channel(g), channel(b), a]) };
    }
  } as unknown as CanvasRenderingContext2D);
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready: Promise.resolve() } });
  const image = (element: HTMLImageElement, complete: boolean, width = 100, height = 100): void => {
    Object.defineProperties(element, { complete: { configurable: true, value: complete }, naturalWidth: {
      configurable: true, value: width }, naturalHeight: { configurable: true, value: height } });
  };
  return { boxes, probedWidths, lines, styles, pseudos, rangeRects, image, probeBoxes, probeReads };
}

function textNodes(root: Node): Array<{ node: Text; data: string }> {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const result: Array<{ node: Text; data: string }> = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    result.push({ node: node as Text, data: node.nodeValue! });
  }
  return result;
}

/** Structure/paint fixtures need distinct lines; jsdom otherwise overlaps every box. */
function stackParagraphs(browser: ReturnType<typeof layout>, elements: Iterable<Element>): void {
  Array.from(elements).sort((a, b) => a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1)
    .forEach((element, index) => browser.boxes.set(element, rect(110, 220 + index * 30, 200, 30)));
}

/** Check text identity/data while probes exist as well as after their removal. */
function unchangedProbeText(root: Node): () => void {
  const before = textNodes(root);
  const original = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    if (isProbe(this)) expect(textNodes(root)).toEqual(before);
    return original.call(this);
  });
  return () => {
    expect(textNodes(root)).toEqual(before);
  };
}

type TestPageRecord = { key: string; step: number; slots?: Array<{ name: string; empty: boolean }> };
function fixture(html: string, pages: TestPageRecord[] = [{ key: "intro", step: 3 }]): HTMLElement {
  const template = document.createElement("template");
  template.innerHTML = html;
  // Component fixtures default to their explicit roots; contract tests below
  // supply independent Rust-shaped records, including deleted slot declarations.
  const slots = Array.from(new Set(Array.from(template.content.querySelectorAll("[data-peitho-slot]"),
    (root) => root.getAttribute("data-peitho-slot")!)), (name) => {
      const tables = Array.from(template.content.querySelectorAll("table[data-peitho-frag]"))
        .filter(table => table.closest("[data-peitho-slot]")?.getAttribute("data-peitho-slot") === name)
        .map(table => table.getAttribute("data-peitho-frag")!);
      return { name, empty: false, ...(tables.length ? { tables } : {}) };
    });
  const records = pages.map((page) => ({ ...page, slots: page.slots ?? slots }));
  document.body.innerHTML = `<script id="${protocol.pagesId}" type="application/json">${JSON.stringify(records)}</script>
    <section class="peitho-slide" data-slide-key="intro" data-peitho-step="3">${html}</section>`;
  return document.querySelector("section")!;
}

async function measured(options?: { timeoutMs?: number }): Promise<ExportMeasurement> {
  return JSON.parse(await measureExport(document, options));
}

// Each capture test gets a new module state: terminal documents cannot be reset
// by clearing attributes, even though vitest reuses its jsdom document.
async function captureApi() {
  vi.resetModules();
  const api = await import("../src/exportMeasure");
  return { ...api, measureExport: withMeasurementTimers(api.measureExport) };
}

function captureRules(): string {
  return Array.from(document.head.querySelectorAll<HTMLStyleElement>("style[data-peitho-export-capture]"),
    (node) => Array.from(node.sheet?.cssRules ?? [], rule => rule.cssText).join("\n")).join("\n");
}

function captureStyle(): HTMLStyleElement {
  const nodes = document.head.querySelectorAll<HTMLStyleElement>("style[data-peitho-export-capture]");
  expect(nodes).toHaveLength(1);
  return nodes[0];
}

function captureLayer(): CSSGroupingRule {
  const rules = captureStyle().sheet!.cssRules;
  expect(rules).toHaveLength(1);
  return rules[0] as CSSGroupingRule;
}

function expectEmptyCaptureSheet(): void {
  expect(captureStyle().textContent).toBe(staticCaptureText);
  expect(captureLayer().cssRules).toHaveLength(0);
}

function pseudoRule(element: Element, selector: string): CSSStyleDeclaration | undefined {
  const key = element.getAttribute("data-peitho-export-keep");
  const flatten = (rules: CSSRule[]): CSSStyleRule[] => rules.flatMap((rule) =>
    "selectorText" in rule ? [rule as CSSStyleRule]
      : "cssRules" in rule ? flatten(Array.from((rule as CSSGroupingRule).cssRules)) : []);
  return Array.from(document.head.querySelectorAll<HTMLStyleElement>("style[data-peitho-export-capture]"))
    .flatMap((node) => flatten(Array.from(node.sheet?.cssRules ?? [])))
    .filter((rule) => rule.selectorText === `[data-peitho-export-keep="${key}"]${selector}`).at(-1)?.style;
}

function markerPaint(style: string) {
  return style === "none" ? { style } : { style, color: { r: 17, g: 34, b: 51, a: 1 } };
}

it.each(["disc", "circle", "square", "decimal", "lower-alpha", "upper-alpha", "lower-roman", "upper-roman"])(
  "records exact marker style %s and its own effective opacity", async (style) => {
    const browser = layout();
    const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ul>`);
    const item = slide.querySelector<HTMLElement>("li")!;
    browser.styles.set(item, { listStyleType: style, opacity: "0.5" });
    browser.pseudos.set(item, { "::marker": { color: "rgb(255, 255, 0)", opacity: "0.5" } });
    const api = await captureApi();
    const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(paragraphs(measurement)[0].list).toEqual({ marker: { style, color: { r: 255, g: 255, b: 0, a: 0.25 } },
      start: ["disc", "circle", "square"].includes(style) ? null : 1, continuation: false, hangingPx: 0 });
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    const rule = pseudoRule(item, "::marker")!;
    expect(rule.getPropertyValue("color")).toBe("transparent");
    expect(rule.getPropertyValue("-webkit-text-fill-color")).toBe("");
  });

it.each([
  { textAlign: "left", position: "outside", align: "left", marker: "disc" },
  { textAlign: "start", position: "outside", align: "left", marker: "disc" },
  { textAlign: "center", position: "outside", align: "center", marker: "none" },
  { textAlign: "right", position: "outside", align: "right", marker: "none" },
  { textAlign: "end", position: "outside", align: "right", marker: "none" },
  { textAlign: "justify", position: "outside", align: "justify", marker: "none" },
  { textAlign: "left", position: "inside", align: "left", marker: "none" }
])("shares the $textAlign/$position marker decision with background capture", async ({ textAlign, position, align, marker }) => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ul>');
  const item = slide.querySelector<HTMLElement>("li")!;
  browser.styles.set(item, { textAlign, listStylePosition: position });
  const api = await captureApi();
  const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(paragraphs(result)[0]).toMatchObject({ align, list: { marker: markerPaint(marker), start: null } });
  vi.mocked(window.getComputedStyle).mockClear();
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(vi.mocked(window.getComputedStyle).mock.calls).toEqual([[item, "::first-letter"], [item, "::first-line"]]);
  expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe(marker === "none" ? "rgb(17, 34, 51)" : "transparent");
  expect(background.diagnostics.some(({ kind }: { kind: string }) => kind === "generated")).toBe(marker === "none");
});

it("wire marker colour uses the same text fill as a retained glyph", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks">
    <li data-peitho-frag="body:0">Wire</li><li data-peitho-frag="body:0">Retained</li></ul>`);
  stackParagraphs(browser, slide.querySelectorAll("li"));
  const items = Array.from(slide.querySelectorAll<HTMLElement>("li"));
  items.forEach((item) => browser.styles.set(item, { color: "rgb(51, 51, 51)", webkitTextFillColor: "rgb(204, 0, 0)" }));
  browser.pseudos.set(items[1], { "::marker": { content: '"> "' } });
  const api = await captureApi();
  const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(paragraphs(result).map(({ list }) => list?.marker)).toEqual([
    { style: "disc", color: { r: 204, g: 0, b: 0, a: 1 } }, { style: "none" }
  ]);
  vi.mocked(window.getComputedStyle).mockClear();
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(vi.mocked(window.getComputedStyle).mock.calls).toEqual([
    [items[0], "::first-letter"], [items[0], "::first-line"],
    [items[1], "::first-letter"], [items[1], "::first-line"]
  ]);
  expect(pseudoRule(items[0], "::marker")!.getPropertyValue("color")).toBe("transparent");
  expect(pseudoRule(items[1], "::marker")!.getPropertyValue("color")).toBe("rgb(204, 0, 0)");
});

it.each(["p", "div", "li"])("a %s list-item outside an ol/ul retains its marker", async (tag) => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <${tag} data-peitho-frag="body:0">Item</${tag}></div>`);
  const item = slide.querySelector<HTMLElement>("[data-peitho-frag]")!;
  browser.styles.set(item, { display: "list-item", listStyleType: "disc" });
  const api = await captureApi();
  const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
  // A bare li also discovers an empty trailing paragraph at the same position.
  // That formerly invalid measurement now keeps the item and marker together.
  if (tag === "li") {
    expect(result.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
      reason: { kind: "fragment", reason: { kind: "nonStackedParagraphs" } } });
    return;
  }
  expect(paragraphs(result).every(({ list }) => list === null)).toBe(true);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe("rgb(17, 34, 51)");
  expect(item.style.color).toBe("transparent");
  expect(item.style.getPropertyValue("-webkit-text-fill-color")).toBe("currentcolor");
  expect(background.diagnostics).toContainEqual(expect.objectContaining({ kind: "generated" }));
});

it.each(["counterReset", "counterIncrement", "counterSet"].flatMap((property) =>
  ["list", "preceding", "item"].map((target) => ({ property, target }))))(
  "$property touching list-item on the $target retains numbered markers downstream", async ({ property, target }) => {
    const browser = layout();
    const slide = fixture(`<ol data-peitho-slot="body" data-peitho-accepts="blocks">
      <li data-peitho-frag="body:0">First</li><li data-peitho-frag="body:0">Second</li>
      <li data-peitho-frag="body:0">Third</li></ol>`);
    stackParagraphs(browser, slide.querySelectorAll("li"));
    const items = Array.from(slide.querySelectorAll("li"));
    browser.styles.set(target === "list" ? slide.querySelector("ol")! : items[target === "preceding" ? 0 : 1],
      { [property]: "chapter 2 list-item 7" });
    const api = await captureApi();
    const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(paragraphs(result).map(({ list }) => ({ marker: list?.marker, start: list?.start }))).toEqual(
      items.map((_, index) => ({ marker: markerPaint(target === "item" && index === 0 ? "decimal" : "none"),
        start: target === "item" && index === 0 ? 1 : null })));
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    expect(pseudoRule(items[1], "::marker")!.getPropertyValue("color")).toBe("rgb(17, 34, 51)");
  });

it.each(["none", "chapter 1", "other-list-item 2", "list-item-extra 3"])(
  "counter properties %s do not change HTML ordinals", async (value) => {
    const browser = layout();
    const slide = fixture(`<ol start="7" data-peitho-slot="body" data-peitho-accepts="blocks">
      <li data-peitho-frag="body:0">First</li><li data-peitho-frag="body:0">Second</li></ol>`);
    stackParagraphs(browser, slide.querySelectorAll("li"));
    browser.styles.set(slide.querySelector("ol")!, { counterReset: value });
    browser.styles.set(slide.querySelector("li")!, { counterIncrement: value, counterSet: value });
    expect(paragraphs(await measured()).map(({ list }) => list)).toMatchObject([
      { marker: { style: "decimal" }, start: 7 }, { marker: { style: "decimal" }, start: null }
    ]);
  });

it("a reversed(list-item) counter reset is also background-owned", async () => {
  const browser = layout();
  const slide = fixture(`<ol data-peitho-slot="body" data-peitho-accepts="blocks">
    <li data-peitho-frag="body:0">Item</li></ol>`);
  browser.styles.set(slide.querySelector("ol")!, { counterReset: "reversed(list-item)" });
  expect(paragraphs(await measured())[0].list).toMatchObject({ marker: { style: "none" }, start: null });
});

it("list-item counter overrides do not affect bullet ownership", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks">
    <li data-peitho-frag="body:0">Disc</li><li data-peitho-frag="body:0">Circle</li>
    <li data-peitho-frag="body:0">Square</li></ul>`);
  stackParagraphs(browser, slide.querySelectorAll("li"));
  const types = ["disc", "circle", "square"];
  browser.styles.set(slide.querySelector("ul")!, { counterReset: "list-item 5" });
  slide.querySelectorAll("li").forEach((item, index) => browser.styles.set(item,
    { listStyleType: types[index], counterIncrement: "list-item 2", counterSet: "list-item 7" }));
  expect(paragraphs(await measured()).map(({ list }) => list?.marker)).toEqual(types.map(markerPaint));
});

const textPseudoPaints: Array<{ property: string; paint: Record<string, string> }> = [
  { property: "color", paint: { color: "rgb(204, 0, 0)" } },
  { property: "fill", paint: { webkitTextFillColor: "rgb(204, 0, 0)" } },
  { property: "shadow", paint: { textShadow: "rgb(204, 0, 0) 3px 3px" } },
  { property: "stroke", paint: { webkitTextStrokeWidth: "1px", webkitTextStrokeColor: "rgb(204, 0, 0)" } },
  { property: "decoration", paint: { textDecorationLine: "underline", textDecorationColor: "rgb(204, 0, 0)" } },
  { property: "emphasis", paint: { textEmphasisStyle: "filled circle", textEmphasisColor: "rgb(204, 0, 0)" } },
  { property: "webkit emphasis", paint: { webkitTextEmphasisStyle: "filled circle", webkitTextEmphasisColor: "rgb(204, 0, 0)" } }
];
it.each(["retained marker", "paragraph"].flatMap((kind) => ["::first-letter", "::first-line"].flatMap((selector) =>
  textPseudoPaints.map((paint) => ({ kind, selector, ...paint })))))(
  "$kind hides only $selector with its own $property", async ({ kind, selector, paint }) => {
    const browser = layout();
    const retained = kind === "retained marker";
    const slide = fixture(retained
      ? `<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ul>`
      : `<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Paragraph</p>`);
    const item = slide.querySelector<HTMLElement>(retained ? "li" : "p")!;
    if (retained) browser.styles.set(item, { listStyleType: "hiragana" });
    // Isolate the paint being tested: shadow/stroke/decoration/emphasis can
    // survive even when both the pseudo's foreground colors are transparent.
    browser.pseudos.set(item, { [selector]: { color: "transparent", webkitTextFillColor: "transparent", ...paint } });
    const api = await captureApi();
    await api.measureExport(document);
    vi.mocked(window.getComputedStyle).mockClear();
    const insert = vi.spyOn(CSSGroupingRule.prototype, "insertRule");
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    expect(vi.mocked(window.getComputedStyle).mock.calls).toEqual([[item, "::first-letter"], [item, "::first-line"]]);
    const rule = pseudoRule(item, selector);
    expect(rule).toBeDefined();
    for (const [property, value] of Object.entries({ color: "transparent", "-webkit-text-fill-color": "transparent",
      "text-shadow": "none", "-webkit-text-stroke-width": "0px", "-webkit-text-stroke-color": "transparent",
      "text-decoration-color": "transparent", "text-emphasis-color": "transparent" })) {
      expect(rule!.getPropertyValue(property)).toBe(value);
      expect(rule!.getPropertyPriority(property)).toBe("important");
    }
    // jsdom drops the WebKit emphasis alias from parsed CSSStyleDeclaration.
    const target = `[data-peitho-export-keep="${item.getAttribute("data-peitho-export-keep")}"]${selector}`;
    const inserted = insert.mock.calls.find(([text]) => text.startsWith(`${target} {`))?.[0];
    expect(inserted).toContain("-webkit-text-emphasis-color: transparent !important;");
    expect(pseudoRule(item, selector === "::first-letter" ? "::first-line" : "::first-letter")).toBeUndefined();
    if (retained) expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe("rgb(17, 34, 51)");
    else expect(item.style.color).toBe("");
  });

it.each(["retained marker", "paragraph"])("plain %s text does not create first-letter or first-line boxes", async (kind) => {
  const browser = layout();
  const retained = kind === "retained marker";
  const slide = fixture(retained
    ? `<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">AV Item</li></ul>`
    : `<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">AV Paragraph</p>`);
  const item = slide.querySelector<HTMLElement>(retained ? "li" : "p")!;
  if (retained) browser.styles.set(item, { listStyleType: "hiragana" });
  const api = await captureApi();
  await api.measureExport(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(item.style.color).toBe(retained ? "transparent" : "");
  expect(item.style.getPropertyValue("-webkit-text-fill-color")).toBe(retained ? "currentcolor" : "transparent");
  expect(pseudoRule(item, "::first-letter")).toBeUndefined();
  expect(pseudoRule(item, "::first-line")).toBeUndefined();
  if (retained) expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe("rgb(17, 34, 51)");
});

const currentColorPseudoPaints: Array<Record<string, string>> = [
  { webkitTextFillColor: "currentcolor" },
  { textDecorationLine: "underline", textDecorationColor: "currentcolor" }
];
it.each(["::first-letter", "::first-line"].flatMap((selector) => currentColorPseudoPaints.map((paint) => ({ selector, paint }))))(
  "ordinary $selector hides its own currentcolor paint and preserves inline color", async ({ selector, paint }) => {
    const browser = layout();
    const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"
      style="color: rgb(17, 34, 51) !important">Paragraph</p>`);
    const element = slide.querySelector<HTMLElement>("p")!;
    browser.pseudos.set(element, { [selector]: paint });
    const api = await captureApi();
    await api.measureExport(document);
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    expect(pseudoRule(element, selector)).toBeDefined();
    expect(element.style.color).toBe("rgb(17, 34, 51)");
    expect(element.style.getPropertyPriority("color")).toBe("important");
  });

it.each(["transparent", "rgba(17, 34, 51, 0)", "rgb(17 34 51 / 0)", "color(display-p3 1 0 0 / 0)"])(
  "retained markers need no pseudo hiding rules for fully transparent %s paint", async (color) => {
    const browser = layout();
    const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ul>`);
    const item = slide.querySelector("li")!;
    browser.styles.set(item, { listStyleType: "hiragana" });
    browser.pseudos.set(item, Object.fromEntries(["::first-letter", "::first-line"].map((selector) =>
      [selector, { color, webkitTextFillColor: color }])));
    const api = await captureApi();
    await api.measureExport(document);
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    expect(pseudoRule(item, "::first-letter")).toBeUndefined();
    expect(pseudoRule(item, "::first-line")).toBeUndefined();
  });

it.each([
  { property: "fontFamily", value: "serif" }, { property: "fontSize", value: "32px" },
  { property: "fontWeight", value: "700" }, { property: "fontStyle", value: "italic" }
].flatMap((font) => [true, false].map((inherited) => ({ ...font, inherited }))))(
  "marker $property must match its paragraph font (inherited: $inherited)", async ({ property, value, inherited }) => {
    const browser = layout();
    const slide = fixture(`<ol data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ol>`);
    const item = slide.querySelector("li")!;
    if (inherited) browser.styles.set(item, { [property]: value });
    else browser.pseudos.set(item, { "::marker": { [property]: value } });
    const api = await captureApi();
    const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(paragraphs(result)[0].list).toMatchObject({ marker: markerPaint(inherited ? "decimal" : "none"),
      start: inherited ? 1 : null });
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe(inherited ? "transparent" : "rgb(17, 34, 51)");
  });

it.each(["decimal", "lower-alpha", "upper-alpha", "lower-roman", "upper-roman", "lower-latin", "upper-latin"].flatMap((style) =>
  [-1, 0, 1, 26, 27, 3999, 4000, 32767, 32768].map((value) => ({ style, value }))))(
  "$style at ordinal $value only transfers a representable marker", async ({ style, value }) => {
    const browser = layout();
    const slide = fixture(`<ol start="${value}" data-peitho-slot="body" data-peitho-accepts="blocks">
      <li data-peitho-frag="body:0">Item</li></ol>`);
    const item = slide.querySelector("li")!;
    browser.styles.set(item, { listStyleType: style });
    const supported = value >= 1 && value <= (style === "decimal" ? 32767 : style.includes("roman") ? 3999 : 26);
    const wire = style.replace("latin", "alpha");
    const api = await captureApi();
    const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(paragraphs(result)[0].list).toMatchObject({ marker: markerPaint(supported ? wire : "none"), start: supported ? value : null });
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe(supported ? "transparent" : "rgb(17, 34, 51)");
  });

it.each([
  { style: "lower-alpha", attributes: 'start="0"', expected: ["none", "lower-alpha", "lower-alpha"], starts: [null, 1, null] },
  { style: "upper-alpha", attributes: 'start="25"', expected: ["upper-alpha", "upper-alpha", "none"], starts: [25, null, null] },
  { style: "lower-latin", attributes: 'start="26"', expected: ["lower-alpha", "none", "none"], starts: [26, null, null] },
  { style: "lower-roman", attributes: 'start="3999"', expected: ["lower-roman", "none", "none"], starts: [3999, null, null] },
  { style: "decimal", attributes: 'start="32766"', expected: ["decimal", "decimal", "none"], starts: [32766, null, null] },
  { style: "decimal", attributes: 'start="0"', expected: ["none", "decimal", "decimal"], starts: [null, 1, null] },
  { style: "upper-alpha", attributes: 'reversed start="1"', expected: ["none", "none", "none"], starts: [null, null, null] },
  { style: "upper-roman", attributes: 'reversed start="4000"', expected: ["none", "none", "none"], starts: [null, null, null] }
])("$style checks every item's ordinal at the style's boundary", async ({ style, attributes, expected, starts }) => {
  const browser = layout();
  const slide = fixture(`<ol ${attributes} data-peitho-slot="body" data-peitho-accepts="blocks">
    <li data-peitho-frag="body:0"><p>First</p><p>Continued</p></li>
    <li data-peitho-frag="body:0">Second</li><li data-peitho-frag="body:0">Third</li></ol>`);
  stackParagraphs(browser, slide.querySelectorAll("li > p, li:not(:has(p))"));
  slide.querySelectorAll("li").forEach((item) => browser.styles.set(item, { listStyleType: style }));
  expect(paragraphs(await measured()).map(({ list }) => list)).toMatchObject([
    { marker: markerPaint(expected[0]), start: starts[0], continuation: false },
    { marker: markerPaint(expected[0]), start: null, continuation: true },
    { marker: markerPaint(expected[1]), start: starts[1], continuation: false },
    { marker: markerPaint(expected[2]), start: starts[2], continuation: false }
  ]);
});

it.each(["decimal", "lower-alpha", "upper-alpha", "lower-roman", "upper-roman"].flatMap((style) => [
  { attributes: "reversed", valueIndex: -1, firstNative: false },
  { attributes: 'start="7"', valueIndex: 0, firstNative: false },
  { attributes: 'start="7"', valueIndex: 1, firstNative: true }
].map((scenario) => ({ style, ...scenario }))))(
  "$style retains reversed numbering and all items at or after li[value] ($attributes, $valueIndex)",
  async ({ style, attributes, valueIndex, firstNative }) => {
    const browser = layout();
    const slide = fixture(`<ol ${attributes} data-peitho-slot="body" data-peitho-accepts="blocks">
      ${[0, 1, 2].map((index) => `<li ${index === valueIndex ? 'value="12"' : ""}
        data-peitho-frag="body:0">Item ${index}</li>`).join("")}</ol>`);
    stackParagraphs(browser, slide.querySelectorAll("li"));
    const items = Array.from(slide.querySelectorAll("li"));
    items.forEach((item) => browser.styles.set(item, { listStyleType: style }));
    const api = await captureApi();
    const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(paragraphs(result).map(({ list }) => list)).toMatchObject(items.map((_, index) => ({
      marker: markerPaint(firstNative && index === 0 ? style : "none"), start: firstNative && index === 0 ? 7 : null
    })));
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    items.forEach((item, index) => expect(pseudoRule(item, "::marker")!.getPropertyValue("color"))
      .toBe(firstNative && index === 0 ? "transparent" : "rgb(17, 34, 51)"));
  });

it.each(["decimal", "lower-alpha", "upper-roman"])("a ul start attribute cannot supply an undefined %s ordinal", async (style) => {
  const browser = layout();
  const slide = fixture(`<ul start="7" data-peitho-slot="body" data-peitho-accepts="blocks">
    <li data-peitho-frag="body:0">First</li><li data-peitho-frag="body:0">Second</li></ul>`);
  stackParagraphs(browser, slide.querySelectorAll("li"));
  slide.querySelectorAll("li").forEach((item) => browser.styles.set(item, { listStyleType: style }));
  expect(paragraphs(await measured()).map(({ list }) => list)).toMatchObject([
    { marker: markerPaint(style), start: 1 }, { marker: markerPaint(style), start: null }
  ]);
});

it.each(["hiragana", '"→ "', "authored"])("retained %s marker uses allowed color and leaves fill paintable", async (type) => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">
    Item <strong>child</strong><ul><li>nested</li></ul></li></ul>`);
  stackParagraphs(browser, slide.querySelectorAll("li"));
  const item = slide.querySelector<HTMLElement>("li")!;
  browser.styles.set(item, { listStyleType: type === "authored" ? "disc" : type,
    backgroundColor: "rgb(255, 255, 0)", outlineStyle: "solid", outlineWidth: "1px", outlineColor: "rgb(17, 34, 51)" });
  browser.pseudos.set(item, { "::marker": { content: type === "authored" ? '"> "' : "normal", color: "rgb(255, 255, 0)" },
    "::after": { content: '"accent"', color: "rgb(17, 34, 51)", backgroundImage: "linear-gradient(currentcolor, currentcolor)" } });
  const child = item.querySelector<HTMLElement>("strong")!;
  browser.styles.set(child, { backgroundImage: "linear-gradient(currentcolor, currentcolor)" });
  const api = await captureApi();
  const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(paragraphs(result)[0].list).toHaveProperty("marker", { style: "none" });
  vi.mocked(window.getComputedStyle).mockClear();
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(vi.mocked(window.getComputedStyle).mock.calls).toEqual([item, ...item.querySelectorAll("*")]
    .flatMap((element) => [[element, "::first-letter"], [element, "::first-line"]]));
  expect(item.style.color).toBe("transparent");
  expect(item.style.getPropertyValue("-webkit-text-fill-color")).toBe("currentcolor");
  expect(item.style.outlineColor).toBe("rgb(17, 34, 51)");
  expect(child.style.color).toBe("rgb(17, 34, 51)");
  expect(child.style.getPropertyValue("-webkit-text-fill-color")).toBe("transparent");
  expect(child.style.backgroundImage).toContain("currentcolor");
  expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe("rgb(255, 255, 0)");
  expect(pseudoRule(item, "::marker")!.getPropertyValue("-webkit-text-fill-color")).toBe("");
  expect(pseudoRule(item, "::after")!.getPropertyValue("color")).toBe("rgb(17, 34, 51)");
});

it.each(["backgroundImage", "boxShadow", "filter"])("rasterizes a retained marker with unpinnable li %s", async (property) => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ul>`);
  const item = slide.querySelector("li")!;
  browser.styles.set(item, { listStyleType: "hiragana", [property]: property === "backgroundImage"
    ? "linear-gradient(currentcolor, currentcolor)" : property === "filter" ? "drop-shadow(1px 1px currentcolor)" : "1px 1px 2px currentcolor" });
  const api = await captureApi();
  const result = JSON.parse(await api.measureExport(document)) as ExportMeasurement;
  expect(result.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unseparableMarkerPaint" } } });
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  api.restoreExportRaster(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(item.style.visibility).toBe("hidden");
});

it.each(['"> "', 'url("marker.svg") " > "'])("authored marker %s overrides an image fallback and keeps text-clipped paint", async (content) => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ul>`);
  const item = slide.querySelector<HTMLElement>("li")!;
  browser.styles.set(item, { listStyleImage: 'url("fallback.png")', backgroundClip: "text",
    backgroundImage: "linear-gradient(rgb(17, 34, 51), rgb(255, 255, 0))" });
  browser.pseudos.set(item, { "::marker": { content, color: "rgb(255, 255, 0)" } });
  const api = await captureApi();
  await api.measureExport(document);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(item.style.color).toBe("transparent");
  expect(item.style.getPropertyValue("-webkit-text-fill-color")).toBe("currentcolor");
  expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe("rgb(255, 255, 0)");
  expect(background.diagnostics).toContainEqual(expect.objectContaining({ kind: "clip-text" }));
});

it("rasterizes a retained marker text stroke before recording native ownership", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ul>`);
  const item = slide.querySelector("li")!;
  browser.pseudos.set(item, { "::marker": { content: '"> "', webkitTextStrokeWidth: "1px" } });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unseparableMarkerPaint" } } });
});

it("custom definitions of built-in counter names stay background-owned", async () => {
  const browser = layout();
  const sheet = document.createElement("style");
  sheet.textContent = '@counter-style lower-alpha { system: cyclic; symbols: "x"; suffix: ") "; }';
  document.head.append(sheet);
  try {
    const slide = fixture(`<ol data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ol>`);
    browser.styles.set(slide.querySelector("li")!, { listStyleType: "lower-alpha" });
    expect(paragraphs(await measured())[0].list).toMatchObject({ marker: { style: "none" }, start: null });
  } finally { sheet.remove(); }
});

it.each(["lower", "upper"].flatMap((letterCase) =>
  ["none", "latin", "alpha"].map((override) => ({ letterCase, override }))))(
  "$letterCase-latin maps to alpha and checks the authored counter name (override: $override)", async ({ letterCase, override }) => {
    const browser = layout();
    const sheet = document.createElement("style");
    sheet.textContent = override === "none" ? "li { list-style-position: outside; }"
      : `@counter-style ${letterCase}-${override} { system: cyclic; symbols: "x"; suffix: ") "; }`;
    document.head.append(sheet);
    try {
      const slide = fixture(`<ol data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ol>`);
      browser.styles.set(slide.querySelector("li")!, { listStyleType: `${letterCase}-latin` });
      expect(paragraphs(await measured())[0].list).toMatchObject({
        marker: markerPaint(override === "latin" ? "none" : `${letterCase}-alpha`), start: override === "latin" ? null : 1
      });
    } finally { sheet.remove(); }
  });

it.each([true, false])("counter-style scans are cached per authored type for one measurement (readable: %s)", async (readable) => {
  const browser = layout();
  const sheet = document.createElement("style");
  sheet.textContent = "li { list-style-position: outside; }";
  document.head.append(sheet);
  const rules = sheet.sheet!.cssRules;
  const readRules = vi.fn(() => {
    if (!readable) throw new DOMException("Cannot access stylesheet rules", "SecurityError");
    return rules;
  });
  Object.defineProperty(sheet.sheet!, "cssRules", { configurable: true, get: readRules });
  try {
    const types = ["lower-alpha", "upper-alpha", "lower-latin", "lower-alpha", "upper-alpha", "lower-latin"];
    const slide = fixture(`<ol data-peitho-slot="body" data-peitho-accepts="blocks">${types.map((type, index) =>
      `<li data-peitho-frag="body:${index}">${type}</li>`).join("")}</ol>`);
    slide.querySelectorAll("li").forEach((item, index) => browser.styles.set(item, { listStyleType: types[index] }));
    const expected = types.map((type) => markerPaint(readable ? type.replace("latin", "alpha") : "none"));
    for (const scans of [3, 6]) {
      const result = await measured();
      expect(result.pages[0].slots[0].fragments.flatMap((_, index) => paragraphs(result, index).map(({ list }) => list?.marker)))
        .toEqual(expected);
      expect(readRules).toHaveBeenCalledTimes(scans);
    }
  } finally { sheet.remove(); }
});

it.each([true, false])("classifies markers and retains glyphs with readable CSSOM: %s", async (readable) => {
  const browser = layout();
  const types = ["lower-alpha", "upper-alpha", "lower-roman", "upper-roman", "disc", "circle", "square", "decimal"];
  const sheets = [document.createElement("style"), document.createElement("style")];
  sheets.forEach((sheet) => { sheet.textContent = "li { list-style-position: outside; }"; });
  document.head.append(...sheets);
  const rules = sheets[1].sheet!.cssRules;
  const readRules = vi.fn(() => {
    if (!readable) throw new DOMException("Cannot access stylesheet rules", "SecurityError");
    return rules;
  });
  Object.defineProperty(sheets[1].sheet!, "cssRules", { configurable: true, get: readRules });
  try {
    const slide = fixture(`<ol data-peitho-slot="body" data-peitho-accepts="blocks">${types.map((type) =>
      `<li data-peitho-frag="body:0">${type}</li>`).join("")}</ol>`);
    stackParagraphs(browser, slide.querySelectorAll("li"));
    const items = Array.from(slide.querySelectorAll<HTMLElement>("li"));
    items.forEach((item, index) => { browser.styles.set(item, { listStyleType: types[index] }); });
    const expected = types.map((type) => !readable && /alpha|roman/.test(type) ? "none" : type);
    const api = await captureApi();
    const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(paragraphs(measurement).map(({ list }) => list?.marker)).toEqual(expected.map(markerPaint));
    expect(readRules).toHaveBeenCalled();
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    items.forEach((item, index) => {
      const retained = expected[index] === "none";
      const marker = pseudoRule(item, "::marker")!;
      expect(marker.getPropertyValue("color")).toBe(retained ? "rgb(17, 34, 51)" : "transparent");
      expect(marker.getPropertyValue("-webkit-text-fill-color")).toBe("");
      if (retained) expect(item.style.getPropertyValue("-webkit-text-fill-color")).toBe("currentcolor");
    });
  } finally { sheets.forEach((sheet) => sheet.remove()); }
});

it("numbering restarts on a computed counter style change, independent of the list tag", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">First</li>
    <li data-peitho-frag="body:0">Second</li><li data-peitho-frag="body:0">Third</li></ul>`);
  stackParagraphs(browser, slide.querySelectorAll("li"));
  const items = slide.querySelectorAll("li");
  browser.styles.set(items[0], { listStyleType: "lower-alpha" });
  browser.styles.set(items[1], { listStyleType: "upper-roman" });
  browser.styles.set(items[2], { listStyleType: "upper-roman" });
  expect(paragraphs(await measured()).map(({ list }) => list)).toMatchObject([
    { marker: { style: "lower-alpha" }, start: 1 },
    { marker: { style: "upper-roman" }, start: 2 },
    { marker: { style: "upper-roman" }, start: null }
  ]);
});

it("joining whitespace under an inline slot underline is diagnosed without treating it as static text", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->First<!--peitho-frag--> <!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>`);
  browser.styles.set(slide.querySelector("h1")!, { textDecorationLine: "underline" });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(measurement.pages[0].slots[0].fragments).toHaveLength(2);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.diagnostics).toEqual(["title:0", "title:1"].map((fragment) => ({ key: "intro", step: 3,
    slot: "title", fragment, kind: "joining-decoration" })));
  expect(slide.querySelector<HTMLElement>("h1")!.style.textDecorationColor).toBe("transparent");
});

it.each([1, 2])("raster effects belong to the captured content with %s roots", async (count) => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">`
    + Array.from({ length: count }, () => `<div data-peitho-frag="body:0" data-peitho-export-raster
      style="filter: invert(1); backdrop-filter: blur(2px); mix-blend-mode: screen">SVG</div>`).join("") + `</div>`);
  const roots = Array.from(slide.querySelectorAll<HTMLElement>("[data-peitho-export-raster]"));
  for (const root of roots) browser.styles.set(root, { filter: "invert(1)", backdropFilter: "blur(2px)", mixBlendMode: "screen" });
  const api = await captureApi();
  await api.measureExport(document);
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  for (const root of roots) {
    expect(root.style.filter).toBe("invert(1)");
    expect(root.style.backdropFilter).toBe("blur(2px)");
    expect(root.style.mixBlendMode).toBe("screen");
  }
  api.restoreExportRaster(document);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.diagnostics).toEqual([]);
});

it.each(["root", "slot", "ancestor"])("clip-text at the %s retains its glyph background and reports every fragment", async (owner) => {
  const browser = layout();
  const slide = fixture(owner === "root"
    ? `<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Gradient <b>solid</b></p>`
    : `<h1><span data-peitho-slot="body" data-peitho-accepts="inline"><!--peitho-frag body:0-->Gradient <b>solid</b>`
      + `<!--peitho-frag body:1-->next<!--peitho-frag--></span></h1>`);
  const element = slide.querySelector<HTMLElement>(owner === "root" ? "p" : owner === "slot" ? "span" : "h1")!;
  browser.styles.set(element, { backgroundImage: "linear-gradient(currentcolor, currentcolor)",
    backgroundClip: "text", webkitBackgroundClip: "text", color: "rgb(255, 255, 0)", webkitTextFillColor: "rgba(0, 0, 0, 0)" });
  // The stub models inherited text fill explicitly; real inheritance/paint has a Chrome regression below.
  for (const child of slide.querySelectorAll("span,p")) browser.styles.set(child, {
    ...browser.styles.get(child), color: "rgb(255, 255, 0)", webkitTextFillColor: "rgba(0, 0, 0, 0)" });
  browser.styles.set(slide.querySelector("b")!, { webkitTextFillColor: "rgb(17, 34, 51)" });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  const fragments = measurement.pages[0].slots[0].fragments;
  const content = fragments[0].content;
  if (content.kind !== "text") throw new Error("expected text");
  expect(content.paragraphs[0].runs.map((run) => run.style.color.a)).toEqual([0, 1]);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.diagnostics).toEqual(fragments.map((fragment) => ({ key: "intro", step: 3,
    slot: "body", fragment: fragment.id, kind: "clip-text" })));
  expect(element.style.visibility).not.toBe("hidden");
  expect(element.style.backgroundImage).not.toBe("none");
  expect(element.style.color).toBe("");
  expect(slide.querySelector<HTMLElement>("b")!.style.getPropertyValue("-webkit-text-fill-color")).toBe("transparent");
});

it.each([
  { color: "rgba(0, 0, 0, 0)", webkitTextFillColor: "currentcolor" },
  { color: "rgb(255, 255, 0)", webkitTextFillColor: "rgba(0, 0, 0, 0)" }
])("every run uses effective text fill rather than color: %j", async (style) => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  browser.styles.set(slide.querySelector("p")!, style);
  const result = await measured();
  expect(paragraphs(result)[0].runs[0].style.color.a).toBe(0);
});

it("clip-text notes belong only to fragments with text inside the owner's glyph mask", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <!-- render.rs::render_image_fragment_inner emits a bare img fragment root. -->
    <figure><img data-peitho-frag="body:0" src="native.png"></figure>
    <p data-peitho-frag="body:1">Text<i></i></p></div>`);
  browser.image(slide.querySelector("img")!, true);
  browser.styles.set(slide.querySelector("figure")!, { backgroundClip: "text", backgroundImage: "linear-gradient(red, blue)" });
  browser.styles.set(slide.querySelector("i")!, { backgroundClip: "text", backgroundImage: "linear-gradient(red, blue)" });
  const api = await captureApi();
  await api.measureExport(document);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.diagnostics.filter((note: { kind: string }) => note.kind === "clip-text")).toEqual([]);
});

it.each(["self", "ancestor"])("generated link text keeps its paint with a reported %s decorator", async (owner) => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><a href="/">Link</a></p>`);
  const link = slide.querySelector<HTMLElement>("a")!;
  const decorator = owner === "self" ? link : slide.querySelector<HTMLElement>("p")!;
  browser.styles.set(decorator, { textDecorationLine: "underline" });
  browser.pseudos.set(link, { "::after": { content: '" ↗"', display: "inline" } });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(paragraphs(measurement)[0].runs[0].style.underline).toBe(true);
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(result.diagnostics).toContainEqual({ key: "intro", step: 3, slot: "body", fragment: "body:0", kind: "generated-decoration" });
  expect(decorator.style.textDecorationColor).toBe("transparent");
  expect(pseudoRule(link, "::after")!.getPropertyValue("-webkit-text-fill-color")).toBe("rgb(17, 34, 51)");
});

it.each([
  { type: "disc", image: "none", marker: "disc" },
  { type: "circle", image: "none", marker: "circle" },
  { type: "square", image: "none", marker: "square" },
  { type: "none", image: "none", marker: "none" },
  { type: "disc", image: 'url("bullet.png")', marker: "none" },
  { type: "armenian", image: "none", marker: "none" }
])("list ownership $type / $image is one measurement decision", async ({ type, image, marker }) => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ul>`);
  const item = slide.querySelector<HTMLElement>("li")!;
  browser.styles.set(item, { listStyleType: type, listStyleImage: image });
  if (type === "none") browser.pseudos.set(item, { "::before": { content: '"→"' } });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(paragraphs(measurement)[0].list).toEqual({ start: null, continuation: false, hangingPx: 0, marker: markerPaint(marker) });
  vi.mocked(window.getComputedStyle).mockClear();
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(vi.mocked(window.getComputedStyle).mock.calls).toEqual([[item, "::first-letter"], [item, "::first-line"]]);
  expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe(marker !== "none" ? "transparent" : "rgb(17, 34, 51)");
  if (marker === "none" && image === "none") {
    expect(background.diagnostics).toEqual([{ key: "intro", step: 3, slot: "body", fragment: "body:0", kind: "generated" }]);
  }
});

it("ordered numbering starts and restarts after background-owned markers", async () => {
  const browser = layout();
  const slide = fixture(`<ol start="7" data-peitho-slot="body" data-peitho-accepts="blocks">
    <li data-peitho-frag="body:0">custom</li><li data-peitho-frag="body:0"><p>native</p><p>continuation</p></li>
    <li data-peitho-frag="body:0">native next</li><li class="custom" data-peitho-frag="body:0">custom again</li>
    <li data-peitho-frag="body:0">native restart</li></ol>`);
  stackParagraphs(browser, slide.querySelectorAll("li > p, li:not(:has(p))"));
  browser.styles.set(slide.querySelector("li")!, { listStyleType: "none" });
  browser.styles.set(slide.querySelector(".custom")!, { listStyleType: "none" });
  const result = await measured();
  expect(paragraphs(result).map(({ list }) => list)).toEqual([
    { start: null, continuation: false, hangingPx: 0, marker: markerPaint("none") },
    { start: 8, continuation: false, hangingPx: 0, marker: markerPaint("decimal") },
    { start: null, continuation: true, hangingPx: 0, marker: markerPaint("decimal") },
    { start: null, continuation: false, hangingPx: 0, marker: markerPaint("decimal") },
    { start: null, continuation: false, hangingPx: 0, marker: markerPaint("none") },
    { start: 11, continuation: false, hangingPx: 0, marker: markerPaint("decimal") }
  ]);
});

it("an authored ::marker is background-owned even with a standard list-style-type", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">Item</li></ul>`);
  const item = slide.querySelector<HTMLElement>("li")!;
  browser.pseudos.set(item, { "::marker": { content: '"custom "' } });
  const api = await captureApi();
  const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(paragraphs(result)[0].list).toHaveProperty("marker", { style: "none" });
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.diagnostics).toContainEqual(expect.objectContaining({ kind: "generated" }));
  expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe("rgb(17, 34, 51)");
});

it.each(["root", "decoration", "cell"])("border images never transfer a %s border", async (scenario) => {
  const browser = layout();
  const slide = fixture(scenario === "cell"
    ? `<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>Cell</td></tr></table>`
    : `<div data-peitho-slot="body" data-peitho-accepts="blocks"><blockquote data-peitho-frag="body:0">`
      + (scenario === "root" ? `Text` : `<p>Text</p>`) + `</blockquote></div>`);
  const element = slide.querySelector<HTMLElement>(scenario === "cell" ? "td" : scenario === "root" ? "blockquote" : "p")!;
  browser.styles.set(element, { borderImageSource: 'url("border.png")', backgroundColor: "rgb(255, 255, 0)",
    ...Object.fromEntries(["Left", "Top", "Right", "Bottom"].flatMap((side) =>
      [[`border${side}Style`, "solid"], [`border${side}Width`, "3px"]])) });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  const fragment = measurement.pages[0].slots[0].fragments[0];
  if (scenario === "root") expect(fragment.box.ownership).toBe("background");
  expect(fragment.decorations).toEqual([]);
  if (scenario === "cell") {
    expect(fragment.content).toEqual({ kind: "raster", reason: { kind: "table", reason: "unsupportedCellBorders" } });
    api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
    api.restoreExportRaster(document);
  }
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  if (scenario === "cell") expect(result.diagnostics).toEqual([]);
  else expect(result.diagnostics).toContainEqual({ key: "intro", step: 3, slot: "body", fragment: "body:0", kind: "border-image" });
  expect(element.style.borderLeftColor).toBe(scenario === "cell" ? "transparent" : "rgb(0, 0, 0)");
});

// jsdom has no animation engine. These objects model the browser API boundary;
// real Chrome tests own keyframe sampling and finite entrance-animation behavior.
const defaultAnimationTimeline = { currentTime: 0 };
class ResolvedAnimation {
  private time: number | null = 250;
  timeline: object | null = defaultAnimationTimeline;
  playbackRate = 1;
  playState: AnimationPlayState = "running";
  pending = false;
  readonly seek = vi.fn((value: number) => { this.time = value; this.pending = false; });
  readonly pause = vi.fn(() => { this.playState = "paused"; this.pending = true; });
  readonly effect;

  constructor(iterations: number, target: Element | null = null, pseudoElement: string | null = null, delay = 0) {
    const timing = Object.freeze({ iterations, delay, duration: 12000, direction: "alternate", fill: "both" });
    this.effect = { target, pseudoElement, getComputedTiming: vi.fn(() => timing), updateTiming: vi.fn() };
  }
  get currentTime(): number | null { return this.time; }
  set currentTime(value: number) { this.seek(value); }
}
class ResolvedCSSAnimation extends ResolvedAnimation {}

function resolvedAnimations(animations: ResolvedAnimation[]) {
  vi.stubGlobal("CSSAnimation", ResolvedCSSAnimation);
  Object.defineProperty(document, "timeline", { configurable: true, value: defaultAnimationTimeline });
  const enumerate = vi.fn(() => animations);
  Object.defineProperty(document, "getAnimations", { configurable: true, value: enumerate });
  return enumerate;
}

it.each([-3000, 0, 3000])("capture document pins infinite CSS animations before the first geometry read, preserving delay %s", async delay => {
  const animation = new ResolvedCSSAnimation(Infinity, document.body, null, delay);
  resolvedAnimations([animation]);
  layout();
  fixture("");
  const geometry = vi.mocked(Element.prototype.getBoundingClientRect);
  const read = geometry.getMockImplementation()!;
  geometry.mockImplementation(function (this: Element) {
    expect(animation.playState).toBe("paused");
    expect(animation.currentTime).toBe(0);
    expect(animation.pending).toBe(false);
    return read.call(this);
  });
  const styles = Array.from(document.querySelectorAll("style"));
  await measureExport(document);
  expect(geometry).toHaveBeenCalled();
  expect(animation.pause).toHaveBeenCalledTimes(1);
  expect(animation.seek).toHaveBeenCalledExactlyOnceWith(0);
  expect(animation.effect.getComputedTiming()).toMatchObject({ iterations: Infinity, delay });
  expect(animation.effect.updateTiming).not.toHaveBeenCalled();
  expect(Array.from(document.querySelectorAll("style"))).toEqual(styles);
  expect(captureLayer().cssRules).toHaveLength(0);
});

it.each([0, 0.5, 1, 3])("capture document leaves finite CSS animations with %s iterations untouched", async iterations => {
  const animation = new ResolvedCSSAnimation(iterations);
  resolvedAnimations([animation]);
  const capture = await import("../src/exportCapture");
  capture.beginExportMeasurement(document);
  capture.completeExportMeasurement(document);
  expect(animation.pause).not.toHaveBeenCalled();
  expect(animation.seek).not.toHaveBeenCalled();
  expect(animation.effect.updateTiming).not.toHaveBeenCalled();
  expect(animation.currentTime).toBe(250);
  expect(animation.playState).toBe("running");
});

it.each(["scroll", "view", "null", "other document"])("capture document leaves an infinite CSS animation with timeline %s untouched without throwing", async kind => {
  const animation = new ResolvedCSSAnimation(Infinity);
  animation.timeline = kind === "null" ? null : { currentTime: kind === "other document" ? 250 : "50%" };
  // A numeric seek is invalid on progress-based timelines. Excluded timelines
  // must never reach either mutation, even in an otherwise unexpected state.
  animation.seek.mockImplementation(() => { throw new TypeError("currentTime requires a percentage"); });
  animation.pause.mockImplementation(() => { throw new Error("excluded animation must not be paused"); });
  resolvedAnimations([animation]);
  const capture = await import("../src/exportCapture");
  expect(() => capture.beginExportMeasurement(document)).not.toThrow();
  expect(() => capture.completeExportMeasurement(document)).not.toThrow();
  expect(animation.effect.getComputedTiming).not.toHaveBeenCalled();
  expect(animation.pause).not.toHaveBeenCalled();
  expect(animation.seek).not.toHaveBeenCalled();
  expect(animation.currentTime).toBe(250);
  expect(animation.playState).toBe("running");
});

it.each(["missing effect", "unresolved time"])("capture document skips an infinite CSS animation with %s without throwing", async kind => {
  const animation = new ResolvedCSSAnimation(Infinity);
  if (kind === "missing effect") Object.defineProperty(animation, "effect", { value: null });
  else {
    Object.defineProperty(animation, "currentTime", { get: () => null });
    animation.playbackRate = -1;
  }
  // Pausing an unresolved, reverse-playing infinite effect can throw.
  animation.pause.mockImplementation(() => { throw new DOMException("unresolved infinite animation", "InvalidStateError"); });
  resolvedAnimations([animation]);
  const capture = await import("../src/exportCapture");
  expect(() => capture.beginExportMeasurement(document)).not.toThrow();
  expect(() => capture.completeExportMeasurement(document)).not.toThrow();
  expect(animation.pause).not.toHaveBeenCalled();
  expect(animation.seek).not.toHaveBeenCalled();
});

it("capture document pins only the infinite CSS animation on a mixed element, excluding Web Animations and transitions", async () => {
  const infinite = new ResolvedCSSAnimation(Infinity, document.body);
  const finite = new ResolvedCSSAnimation(1, document.body);
  const webAnimation = new ResolvedAnimation(Infinity, document.body);
  const transition = new ResolvedAnimation(Infinity, document.body);
  resolvedAnimations([infinite, finite, webAnimation, transition]);
  const capture = await import("../src/exportCapture");
  capture.beginExportMeasurement(document);
  capture.completeExportMeasurement(document);
  expect(infinite.pause).toHaveBeenCalledTimes(1);
  expect(infinite.currentTime).toBe(0);
  for (const animation of [finite, webAnimation, transition]) {
    expect(animation.pause).not.toHaveBeenCalled();
    expect(animation.seek).not.toHaveBeenCalled();
    expect(animation.currentTime).toBe(250);
  }
  expect(webAnimation.effect.getComputedTiming).not.toHaveBeenCalled();
  expect(transition.effect.getComputedTiming).not.toHaveBeenCalled();
});

it.each(["::before", "::after", "::marker"])("capture document includes infinite %s animations and reveal-step copies", async pseudo => {
  const slide = fixture("", [{ key: "intro", step: 3 }, { key: "intro", step: 4 }]);
  const copy = slide.cloneNode(true) as HTMLElement;
  copy.setAttribute("data-peitho-step", "4");
  slide.after(copy);
  const animations = [slide, copy].map(target => new ResolvedCSSAnimation(Infinity, target, pseudo));
  resolvedAnimations(animations);
  const capture = await import("../src/exportCapture");
  capture.beginExportMeasurement(document);
  capture.completeExportMeasurement(document);
  for (const animation of animations) {
    expect(animation.pause).toHaveBeenCalledTimes(1);
    expect(animation.currentTime).toBe(0);
  }
});

it("capture document discovers an animation created during asynchronous readiness before subsequent geometry", async () => {
  layout();
  fixture("");
  const animations: ResolvedAnimation[] = [];
  resolvedAnimations(animations);
  const late = new ResolvedCSSAnimation(Infinity);
  let created = false;
  Object.defineProperty(document, "fonts", { configurable: true, value: {
    get ready() {
      if (!created) {
        created = true;
        return Promise.resolve().then(() => { animations.push(late); });
      }
      return Promise.resolve();
    }
  } });
  const geometry = vi.mocked(Element.prototype.getBoundingClientRect);
  const read = geometry.getMockImplementation()!;
  geometry.mockImplementation(function (this: Element) {
    if (animations.length) expect(late.currentTime).toBe(0);
    return read.call(this);
  });
  await measureExport(document);
  expect(late.pause).toHaveBeenCalledTimes(1);
  expect(late.currentTime).toBe(0);
});

it("capture document re-pins late, resumed and restarted animations across raster and background capture", async () => {
  layout();
  fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <div data-peitho-frag="body:0" data-peitho-export-raster>Card</div></div>`);
  const animations: ResolvedAnimation[] = [];
  const enumerate = resolvedAnimations(animations);
  const api = await captureApi();
  await api.measureExport(document);
  const late = new ResolvedCSSAnimation(Infinity);
  animations.push(late);
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  expect(late.pause).toHaveBeenCalledTimes(1);
  expect(late.currentTime).toBe(0);
  // A play() at zero can be pending even before time advances.
  late.playState = "running";
  late.pending = true;
  api.restoreExportRaster(document);
  expect(late.pause).toHaveBeenCalledTimes(2);
  const restarted = new ResolvedCSSAnimation(Infinity);
  animations.splice(0, 1, restarted);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(restarted.pause).toHaveBeenCalledTimes(1);
  expect(restarted.currentTime).toBe(0);
  expect(enumerate.mock.calls.length).toBeGreaterThan(3);
});

it("capture document re-pins an already paused animation sought away from zero", async () => {
  const animation = new ResolvedCSSAnimation(Infinity);
  resolvedAnimations([animation]);
  const capture = await import("../src/exportCapture");
  capture.beginExportMeasurement(document);
  animation.currentTime = 900;
  capture.completeExportMeasurement(document);
  expect(animation.playState).toBe("paused");
  expect(animation.currentTime).toBe(0);
  expect(animation.pause).toHaveBeenCalledTimes(2);
});

it("capture document pins animations restarted by capture's own paint mutations before checking geometry", async () => {
  layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  const animations: ResolvedAnimation[] = [];
  resolvedAnimations(animations);
  const api = await captureApi();
  await api.measureExport(document);
  const element = slide.querySelector("p")!;
  const set = element.style.setProperty.bind(element.style);
  vi.spyOn(element.style, "setProperty").mockImplementation((property, value, priority) => {
    set(property, value, priority);
    // Model an authored [style] selector restarting its CSS animation.
    animations.splice(0, animations.length, new ResolvedCSSAnimation(Infinity, element));
  });
  const geometry = vi.mocked(Element.prototype.getBoundingClientRect);
  const read = geometry.getMockImplementation()!;
  geometry.mockImplementation(function (this: Element) {
    for (const animation of animations) expect(animation.currentTime).toBe(0);
    return read.call(this);
  });
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(animations).toHaveLength(1);
  expect(animations[0].pause).toHaveBeenCalledTimes(1);
});

it("capture document pins animations created by probe rules and their restoration", async () => {
  layout();
  fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  const animations: ResolvedAnimation[] = [];
  const enumerate = resolvedAnimations(animations);
  const api = await captureApi();
  const capture = await import("../src/exportCapture");
  const guards = vi.spyOn(capture, "recordCaptureGuard");
  await api.measureExport(document);
  const page = guards.mock.calls[0][0];
  let previousRules = captureLayer().cssRules.length;
  enumerate.mockImplementation(() => {
    const rules = captureLayer().cssRules.length;
    if (rules !== previousRules) {
      previousRules = rules;
      animations.push(new ResolvedCSSAnimation(Infinity));
    }
    return animations;
  });
  const geometry = vi.mocked(Element.prototype.getBoundingClientRect);
  const read = geometry.getMockImplementation()!;
  geometry.mockImplementation(function (this: Element) {
    for (const animation of animations) expect(animation.currentTime).toBe(0);
    return read.call(this);
  });
  capture.withoutExportTransitions(page, () => {
    expect(animations).toHaveLength(2);
    for (const animation of animations) expect(animation.currentTime).toBe(0);
  }, ["p { color: red !important; }"]);
  expect(animations).toHaveLength(4);
  for (const animation of animations) expect(animation.pause).toHaveBeenCalledTimes(1);
  expect(captureLayer().cssRules).toHaveLength(0);
});

it("static capture sheet adoption creates no DOM elements", async () => {
  const capture = await import("../src/exportCapture");
  const node = captureStyle();
  const layer = captureLayer();
  const create = vi.spyOn(document, "createElement");
  const prepend = vi.spyOn(document.head, "prepend");
  expect(capture.beginExportMeasurement(document)).toEqual([]);
  expect(create).not.toHaveBeenCalled();
  expect(prepend).not.toHaveBeenCalled();
  expect(captureStyle()).toBe(node);
  expect(captureLayer()).toBe(layer);
});

it.each(["missing element", "duplicate element", "wrong element", "wrong parent", "missing sheet", "disabled sheet",
  "extra attribute", "attribute value", "missing layer", "extra top-level rule", "wrong grouping rule", "wrong layer name",
  "extra layer rule"])(
  "static capture sheet rejects %s at measurement start before geometry or resources", async target => {
    layout();
    fixture("");
    const node = captureStyle();
    const sheet = node.sheet!;
    const layer = captureLayer();
    const fonts = vi.fn(() => Promise.resolve());
    Object.defineProperty(document, "fonts", { configurable: true, value: { get ready() { return fonts(); } } });
    if (target === "missing element") node.remove();
    if (target === "duplicate element") node.after(node.cloneNode(true));
    if (target === "wrong element") {
      const replacement = document.createElement("div");
      replacement.setAttribute("data-peitho-export-capture", "");
      node.replaceWith(replacement);
    }
    if (target === "wrong parent") document.body.append(node);
    if (target === "missing sheet") vi.spyOn(node, "sheet", "get").mockReturnValue(null);
    if (target === "disabled sheet") sheet.disabled = true;
    if (target === "extra attribute") node.setAttribute("media", "print");
    if (target === "attribute value") node.setAttribute("data-peitho-export-capture", "changed");
    if (target === "missing layer") sheet.deleteRule(0);
    if (target === "extra top-level rule") sheet.insertRule("p { color: red; }", 1);
    if (target === "wrong grouping rule" || target === "wrong layer name") {
      sheet.deleteRule(0);
      sheet.insertRule(target === "wrong grouping rule" ? "@media all {}" : "@layer other {}", 0);
    }
    if (target === "extra layer rule") layer.insertRule("p { color: red; }", 0);
    const styles = Array.from(document.head.querySelectorAll("style"));
    const api = await captureApi();
    const geometry = vi.spyOn(Element.prototype, "getBoundingClientRect");
    await expect(api.measureExport(document)).rejects.toThrow(/ExportCaptureSheetError: .*static capture stylesheet/);
    expect(fonts).not.toHaveBeenCalled();
    expect(geometry).not.toHaveBeenCalled();
    expect(Array.from(document.head.querySelectorAll("style"))).toEqual(styles);
    expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
    expect(document.documentElement.getAttribute("data-peitho-export-measure-error")).toMatch(/ExportCaptureSheetError/);
    // A failed adoption cannot defer creation until a capture entry point.
    expect(() => api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" })).toThrow();
    expect(() => api.restoreExportRaster(document)).toThrow();
    expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 })).toThrow();
    expect(Array.from(document.head.querySelectorAll("style"))).toEqual(styles);
    node.remove();
    document.head.querySelectorAll("[data-peitho-export-capture]").forEach(element => element.remove());
  });

it("a dropped inner capture rule is a located error", async () => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  browser.pseudos.set(slide.querySelector("p")!, { "::after": { content: '"keep"' } });
  const api = await captureApi();
  await api.measureExport(document);
  const node = captureStyle();
  const layer = captureLayer();
  const insert = layer.insertRule.bind(layer);
  vi.spyOn(layer, "insertRule").mockImplementation((rule, index = 0) => {
    const inserted = insert(rule, index);
    layer.deleteRule(inserted);
    return inserted;
  });
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow("ExportCaptureDomError: page intro step 3: capture stylesheet rule count differs; a rule did not parse or was blocked");
  expect(captureStyle()).toBe(node);
  expectEmptyCaptureSheet();
});

it("persistent capture sheet retains its static node and layer even if rollback throws", async () => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  browser.pseudos.set(slide.querySelector("p")!, {
    "::before": { content: '"before"' }, "::after": { content: '"after"' }
  });
  const api = await captureApi();
  await api.measureExport(document);
  const node = captureStyle();
  const layer = captureLayer();
  const rollback = vi.fn(() => { throw new Error("rollback failed"); });
  const insert = layer.insertRule.bind(layer);
  vi.spyOn(layer, "insertRule").mockImplementation((rule, index = 0) =>
    insert(index === 1 ? "invalid" : rule, index));
  vi.spyOn(layer, "deleteRule").mockImplementation(rollback);
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow(expect.objectContaining({ name: "ExportCaptureDomError",
      message: "ExportCaptureDomError: page intro step 3: capture stylesheet rule count differs; a rule did not parse or was blocked" }));
  expect(rollback).toHaveBeenCalledExactlyOnceWith(0);
  expect(captureStyle()).toBe(node);
  expect(captureLayer()).toBe(layer);
});

it.each([false, true])("static capture sheet is adopted without any style creation or removal across measurement, probes, raster and background (number probes: %s)", async numberProbes => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <div data-peitho-frag="body:0" data-peitho-export-raster>Card</div><p data-peitho-frag="body:1">Text</p></div>`);
  if (numberProbes) {
    slide.setAttribute("data-peitho-page-number", "3");
    browser.pseudos.set(slide, { "::after": numberStyle });
  }
  browser.pseudos.set(slide.querySelector("[data-peitho-export-raster]")!, { "::before": { content: '"card"' } });
  browser.pseudos.set(slide.querySelector("p")!, { "::after": { content: '"decoration"' } });
  const api = await captureApi();
  const theme = document.createElement("style");
  theme.textContent = "@layer theme { p { color: red !important; } }";
  document.head.append(theme);
  const node = captureStyle();
  const layer = captureLayer();
  const styles = Array.from(document.head.querySelectorAll("style"));
  const expectStyles = (): void => {
    const current = Array.from(document.head.querySelectorAll("style"));
    expect(current).toHaveLength(styles.length);
    current.forEach((style, index) => expect(style).toBe(styles[index]));
    expect(captureStyle()).toBe(node);
    expect(captureLayer()).toBe(layer);
  };
  const create = document.createElement.bind(document);
  vi.spyOn(document, "createElement").mockImplementation((tag, options) => {
    expect(tag.toLowerCase()).not.toBe("style");
    return create(tag, options);
  });
  const mutations: MutationRecord[] = [];
  const observer = new MutationObserver(records => mutations.push(...records));
  observer.observe(document.head, { childList: true });
  try {
    await api.measureExport(document);
    expectStyles();
    const capture = await import("../src/exportCapture");
    // Reuse the recorded page to exercise a synchronous probe explicitly.
    const guards = vi.spyOn(capture, "recordCaptureGuard");
    await api.measureExport(document);
    capture.withoutExportTransitions(guards.mock.calls[0][0], expectStyles,
      [".peitho-slide::after { width: max-content !important; }"]);
    expectStyles();
    api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
    expectStyles();
    api.restoreExportRaster(document);
    expectStyles();
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    expectStyles();
    mutations.push(...observer.takeRecords());
    const captureNodes = (nodes: NodeList): Node[] => Array.from(nodes)
      .filter(candidate => candidate instanceof HTMLStyleElement);
    expect(mutations.flatMap(record => captureNodes(record.addedNodes))).toEqual([]);
    expect(mutations.flatMap(record => captureNodes(record.removedNodes))).toEqual([]);
    expect(captureStyle()).toBe(node);
    expect(Array.from(node!.attributes, attr => [attr.name, attr.value])).toEqual([["data-peitho-export-capture", ""]]);
    expect(node!.textContent).toBe(staticCaptureText);
    expect(captureLayer().cssRules.length).toBeGreaterThan(1);
  } finally {
    observer.disconnect();
    theme.remove();
  }
});

it("persistent capture sheet is reused by a second successful measurement on the same document", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::after": numberStyle });
  const api = await captureApi();
  const discovery = vi.spyOn(document, "querySelectorAll");
  const first = await api.measureExport(document);
  const node = captureStyle();
  const layer = captureLayer();
  expect(await api.measureExport(document)).toBe(first);
  expect(captureStyle()).toBe(node);
  expect(captureLayer()).toBe(layer);
  expect(discovery.mock.calls.filter(([selector]) => selector === "[data-peitho-export-capture]")).toHaveLength(1);
  expectEmptyCaptureSheet();
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 })).not.toThrow();
});

it.each(["insert sibling", "remove original sibling"].flatMap(change =>
  ["after measurement", "after raster restore"].map(when => ({ change, when }))))(
  "persistent capture sheet rejects $change with an empty layer $when", async ({ change, when }) => {
    const browser = layout();
    const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>Card</div>`);
    slide.setAttribute("data-peitho-page-number", "3");
    browser.pseudos.set(slide, { "::after": numberStyle });
    browser.pseudos.set(slide.querySelector("div")!, { "::before": { content: '"card"' } });
    const original = document.createElement("meta");
    const inserted = document.createElement("meta");
    captureStyle().after(original);
    try {
      const api = await captureApi();
      await api.measureExport(document);
      const node = captureStyle();
      expect(node.nextSibling).toBe(original);
      if (when === "after raster restore") {
        api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
        api.restoreExportRaster(document);
      }
      expectEmptyCaptureSheet();
      if (change === "insert sibling") node.after(inserted);
      else original.remove();
      expect(() => api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }))
        .toThrow("ExportCaptureDomError: page intro step 3: injected capture stylesheet changed");
    } finally {
      original.remove();
      inserted.remove();
    }
  });

it("persistent capture sheet rejects a different sibling after background preparation", async () => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  browser.pseudos.set(slide.querySelector("p")!, { "::after": { content: '"decoration"' } });
  const api = await captureApi();
  const capture = await import("../src/exportCapture");
  const guards = vi.spyOn(capture, "recordCaptureGuard");
  await api.measureExport(document);
  const page = guards.mock.calls[0][0];
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(captureLayer().cssRules.length).toBeGreaterThan(0);
  const sibling = document.createElement("meta");
  captureStyle().after(sibling);
  try {
    expect(() => capture.checkCaptureGeometry(page)).toThrow(
      "ExportCaptureDomError: page intro step 3: injected capture stylesheet changed");
  } finally {
    sibling.remove();
  }
});

it.each(["disabled sheet", "moved node", "edited text"])(
  "persistent capture sheet rejects %s before a second measurement probe inserts rules", async target => {
    const browser = layout();
    const slide = fixture("");
    slide.setAttribute("data-peitho-page-number", "3");
    browser.pseudos.set(slide, { "::after": numberStyle });
    const api = await captureApi();
    await api.measureExport(document);
    expectEmptyCaptureSheet();
    const node = captureStyle();
    if (target === "disabled sheet") node.sheet!.disabled = true;
    if (target === "moved node") document.body.append(node);
    if (target === "edited text") node.textContent += " ";
    await expect(api.measureExport(document)).rejects.toThrow(
      "ExportCaptureDomError: static capture stylesheet changed before measurement");
  });

it("static capture sheet is adopted and guarded even when no operation needs transient rules", async () => {
  layout();
  fixture("");
  const api = await captureApi();
  const node = captureStyle();
  const layer = captureLayer();
  await api.measureExport(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(captureStyle()).toBe(node);
  expect(captureLayer()).toBe(layer);
  expectEmptyCaptureSheet();
});

it.each(["foreign rule", "replaced layer"])("static capture sheet rejects a %s before any transient insertion", async target => {
  layout();
  fixture("");
  const api = await captureApi();
  await api.measureExport(document);
  const layer = captureLayer();
  if (target === "foreign rule") layer.insertRule("p { color: red; }", 0);
  if (target === "replaced layer") {
    const sheet = captureStyle().sheet!;
    sheet.deleteRule(0);
    sheet.insertRule(layer.cssText, 0);
  }
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow("ExportCaptureDomError: page intro step 3: injected capture stylesheet changed");
});

it("static capture sheet rejects a foreign rule during readiness without publishing a measured signal", async () => {
  layout();
  fixture("");
  const layer = captureLayer();
  Object.defineProperty(document, "fonts", { configurable: true, value: {
    get ready() {
      return Promise.resolve().then(() => layer.insertRule("p { color: red; }", 0));
    }
  } });
  const api = await captureApi();
  await expect(api.measureExport(document)).rejects.toThrow(
    "ExportCaptureDomError: static capture stylesheet changed during measurement");
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
});

it("persistent capture sheet prepends ordered groups and removes their own rules across intervening inserts", async () => {
  const browser = layout();
  const first = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`,
    [{ key: "intro", step: 3 }, { key: "intro", step: 4 }]);
  const second = first.cloneNode(true) as HTMLElement;
  second.setAttribute("data-peitho-step", "4");
  first.after(second);
  for (const slide of [first, second]) browser.pseudos.set(slide.querySelector("p")!, {
    "::before": { content: '"before"' }, "::after": { content: '"after"' }
  });
  const api = await captureApi();
  const capture = await import("../src/exportCapture");
  const guards = vi.spyOn(capture, "recordCaptureGuard");
  await api.measureExport(document);
  const page = guards.mock.calls.find(([record]) => record.step === 4)![0];
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  const layer = captureLayer();
  const older = Array.from(layer.cssRules);
  expect(older).toHaveLength(2);
  expect(older.map(rule => (rule as CSSStyleRule).selectorText.split("::")[1])).toEqual(["before", "after"]);
  let newer: CSSRule[] = [];
  capture.withoutExportTransitions(page, () => {
    const outer = Array.from(layer.cssRules);
    expect(outer.slice(0, 3).map(rule => (rule as CSSStyleRule).selectorText))
      .toEqual([".outer-first", ".outer-second", "*, ::before, ::after, ::marker"]);
    expect(outer.slice(3)).toEqual(older);
    capture.withoutExportTransitions(page, () => {
      const inner = Array.from(layer.cssRules);
      expect(inner.slice(0, 3).map(rule => (rule as CSSStyleRule).selectorText))
        .toEqual([".inner-first", ".inner-second", "*, ::before, ::after, ::marker"]);
      expect(inner.slice(3)).toEqual(outer);
      api.prepareExportBackground(document, { key: "intro", step: 4 });
      newer = Array.from(layer.cssRules).slice(0, 2);
      expect(newer.map(rule => (rule as CSSStyleRule).selectorText.split("::")[1])).toEqual(["before", "after"]);
      expect(Array.from(layer.cssRules).slice(2)).toEqual(inner);
    }, [".inner-first { color: red !important; }", ".inner-second { color: blue !important; }"]);
    expect(Array.from(layer.cssRules)).toEqual([...newer, ...outer]);
  }, [".outer-first { color: red !important; }", ".outer-second { color: blue !important; }"]);
  const remaining = Array.from(layer.cssRules);
  expect(remaining).toHaveLength(4);
  [...newer, ...older].forEach((rule, index) => expect(remaining[index]).toBe(rule));
  capture.checkCaptureGeometry(page);
});

it.each(["unparsable rule", "dropped rule", "extra rule", "throw after insert"])(
  "persistent capture sheet rolls back every new rule and preserves older identities: %s", async target => {
    const browser = layout();
    const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
    browser.pseudos.set(slide.querySelector("p")!, { "::before": { content: '"before"' }, "::after": { content: '"after"' } });
    const api = await captureApi();
    const capture = await import("../src/exportCapture");
    const guards = vi.spyOn(capture, "recordCaptureGuard");
    await api.measureExport(document);
    const page = guards.mock.calls[0][0];
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    const layer = captureLayer();
    const older = Array.from(layer.cssRules);
    const text = older.map(rule => rule.cssText);
    const insert = layer.insertRule.bind(layer);
    vi.spyOn(layer, "insertRule").mockImplementation((rule, index = 0) => {
      if (target === "dropped rule" && rule.startsWith(".second")) return index;
      const inserted = insert(rule, index);
      if (rule.startsWith(".second")) {
        if (target === "extra rule") insert(".extra { color: green; }", index + 1);
        if (target === "throw after insert") throw new DOMException("insertion failed", "SyntaxError");
      }
      return inserted;
    });
    const run = vi.fn();
    const rules = [".first { color: red; }", target === "unparsable rule" ? "invalid" : ".second { color: blue; }"];
    expect(() => capture.withoutExportTransitions(page, run, rules))
      .toThrow(expect.objectContaining({ name: "ExportCaptureDomError",
        message: "ExportCaptureDomError: page intro step 3: capture stylesheet rule count differs; a rule did not parse or was blocked" }));
    expect(run).not.toHaveBeenCalled();
    expect(Array.from(layer.cssRules, rule => rule.cssText)).toEqual(text);
    older.forEach((rule, index) => expect(layer.cssRules[index]).toBe(rule));
    capture.checkCaptureGeometry(page);
  });

it.each(["disconnected", "different parent", "different sibling", "text", "extra attribute", "missing attribute",
  "attribute value", "disabled sheet", "missing sheet", "missing layer", "replaced layer", "extra top-level rule",
  "foreign layer rule", "deleted layer rule", "identical rule replacement", "reordered rules", "edited declaration", "blocked removal"])(
  "persistent capture sheet rejects %s with the existing stylesheet-changed error", async target => {
    const browser = layout();
    const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>Card</div>`);
    browser.pseudos.set(slide.querySelector("div")!, { "::before": { content: '"before"' }, "::after": { content: '"after"' } });
    const api = await captureApi();
    await api.measureExport(document);
    api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
    const node = captureStyle();
    const sheet = node.sheet!;
    const layer = captureLayer();
    expect(layer.cssRules.length).toBeGreaterThan(1);
    const sibling = document.createComment("changed capture sibling");
    try {
      if (target === "disconnected") node.remove();
      if (target === "different parent") document.body.append(node);
      if (target === "different sibling") node.after(sibling);
      if (target === "text") node.textContent += "p { color: red; }";
      if (target === "extra attribute") node.setAttribute("media", "all");
      if (target === "missing attribute") node.removeAttribute("data-peitho-export-capture");
      if (target === "attribute value") node.setAttribute("data-peitho-export-capture", "changed");
      if (target === "disabled sheet") sheet.disabled = true;
      if (target === "missing sheet") vi.spyOn(node, "sheet", "get").mockReturnValue(null);
      if (target === "missing layer") sheet.deleteRule(0);
      if (target === "replaced layer") {
        const text = layer.cssText;
        sheet.deleteRule(0);
        sheet.insertRule(text, 0);
      }
      if (target === "extra top-level rule") sheet.insertRule("p { color: red; }", 1);
      if (target === "foreign layer rule") layer.insertRule("p { color: red; }", 0);
      if (target === "deleted layer rule") layer.deleteRule(0);
      if (target === "identical rule replacement" || target === "reordered rules") {
        const text = layer.cssRules[0].cssText;
        layer.deleteRule(0);
        layer.insertRule(text, target === "reordered rules" ? 1 : 0);
      }
      if (target === "edited declaration") (layer.cssRules[0] as CSSStyleRule).style.setProperty("color", "red", "important");
      if (target === "blocked removal") vi.spyOn(layer, "deleteRule").mockImplementation(() => {});
      expect(() => api.restoreExportRaster(document))
        .toThrow(expect.objectContaining({ name: "ExportCaptureDomError",
          message: "ExportCaptureDomError: page intro step 3: injected capture stylesheet changed" }));
    } finally {
      node.remove();
      sibling.remove();
    }
  });

it("persistent capture sheet detects rules reinserted after raster restore", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>Card</div>`);
  browser.pseudos.set(slide.querySelector("div")!, { "::after": { content: '"card"' } });
  const api = await captureApi();
  await api.measureExport(document);
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  const layer = captureLayer();
  const text = layer.cssRules[0].cssText;
  api.restoreExportRaster(document);
  expectEmptyCaptureSheet();
  layer.insertRule(text, 0);
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow("ExportCaptureDomError: page intro step 3: injected capture stylesheet changed");
});

it("raster bounds exclude hidden descendants, their text and reveal-hidden subtrees", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>
    <b>visible</b><i>hidden</i><span data-reveal-hidden><em>future</em></span></div>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const root = slide.querySelector("div")!;
  browser.boxes.set(root, rect(100, 100, 200, 40));
  browser.boxes.set(slide.querySelector("b")!, rect(90, 90, 220, 60));
  browser.styles.set(slide.querySelector("i")!, { visibility: "hidden" });
  for (const node of slide.querySelectorAll("i,span,em")) {
    browser.boxes.set(node, rect(0, 0, 1000, 700));
    browser.lines.set(node.firstChild!, [rect(0, 0, 1100, 710)]);
  }
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  expect(result.clip).toEqual({ x: 90, y: 90, width: 220, height: 60 });
});

it.each([false, true])("an empty generated box is kept but only reported when it paints: %s", async (paint) => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  const element = slide.querySelector("p")!;
  browser.pseudos.set(element, { "::after": { content: '""', ...(paint ? { backgroundColor: "rgb(255, 255, 0)" } : {}) } });
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(result.diagnostics.map((note: { kind: string }) => note.kind)).toEqual(paint ? ["generated"] : []);
  expect(pseudoRule(element, "::after")!.getPropertyValue("visibility")).toBe("visible");
});

it.each([false, true])("page numbers transfer only the measured pseudo (decoration: %s)", async (decoration) => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  slide.setAttribute("data-peitho-page-total", "12");
  browser.pseudos.set(slide, { "::before": { content: '"ornament"' }, "::after": {
    content: 'attr(data-peitho-page-number) " / 12"', position: "absolute", left: "0px", top: "0px", width: "80px", height: "20px",
    backgroundColor: decoration ? "rgb(255, 255, 0)" : "rgba(0, 0, 0, 0)"
  } });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(measurement.pages[0].pageNumber?.text).toEqual({ prefix: "", number: "3", suffix: " / 12" });
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(slide.getAttribute("data-peitho-page-number")).toBe("3");
  expect(slide.getAttribute("data-peitho-page-total")).toBe("12");
  expect(pseudoRule(slide, "::before")).toBeUndefined();
  const rule = pseudoRule(slide, "::after")!;
  expect(rule.getPropertyValue("visibility")).toBe(decoration ? "visible" : "hidden");
  expect(rule.getPropertyValue("-webkit-text-fill-color")).toBe("transparent");
  expect(rule.getPropertyValue("background-color")).toBe("");
  expect(result.diagnostics).toEqual(decoration ? [{ key: "intro", step: 3,
    slot: null, fragment: null, kind: "page-number-decoration" }] : []);
});

it.each(["content-box", "border-box"])("page numbers measure content geometry, alignment and line pitch (%s)", async (boxSizing) => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.styles.set(slide, { position: "relative", borderLeftWidth: "2px", borderTopWidth: "3px" });
  browser.pseudos.set(slide, { "::after": {
    content: 'attr(data-peitho-page-number)', position: "absolute", left: "100px", top: "600px",
    width: "80px", height: "40px", boxSizing, marginLeft: "5px", marginTop: "7px",
    paddingLeft: "11px", paddingTop: "13px", paddingRight: "17px", paddingBottom: "3px",
    borderLeftWidth: "2px", borderTopWidth: "3px", borderRightWidth: "4px", borderBottomWidth: "5px",
    textAlign: "end", fontSize: "18px", lineHeight: "23.25px"
  } });
  const result = await measured();
  expect(result.pages[0].pageNumber).toMatchObject({
    text: { prefix: "", number: "3", suffix: "" }, align: "right", linePitchPx: 23.25, softWrapped: false,
    rect: { x: 120, y: 626, w: boxSizing === "content-box" ? 80 : 46, h: boxSizing === "content-box" ? 40 : 16 }
  });
});

it("reports the slide root's computed text style without any text fragments", async () => {
  const browser = layout();
  const slide = fixture("");
  browser.styles.set(slide, { fontFamily: "Root Family", fontSize: "28px", lineHeight: "37.5px",
    textAlign: "center", fontWeight: "700", fontStyle: "italic", color: "rgb(20, 40, 60)" });
  const result = await measured();
  expect(result.pages[0]).toMatchObject({ rootStyle: {
    style: { fontFamily: "Root Family", sizePx: 28, color: { r: 20, g: 40, b: 60, a: 1 }, bold: true, italic: true },
    align: "center", linePitchPx: 37.5
  } });
});

it("unmeasurable in-flow page numbers keep their attributes, layout and paint", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "1");
  slide.setAttribute("data-peitho-page-total", "2");
  browser.pseudos.set(slide, { "::after": { content: '"1 / 2"', position: "static", display: "block" } });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(measurement.pages[0].pageNumber).toBeNull();
  const original = slide.outerHTML;
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(slide.outerHTML).toBe(original);
  expectEmptyCaptureSheet();
});

it("raster root generated paint stays in the background; descendant generated paint stays in the raster", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster><span>Math</span></div>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const root = slide.querySelector<HTMLElement>("div")!;
  const child = root.querySelector<HTMLElement>("span")!;
  browser.boxes.set(root, rect(100, 100, 200, 40));
  browser.boxes.set(child, rect(80, 100, 350, 50));
  Object.defineProperties(root, { scrollWidth: { configurable: true, value: 350 }, scrollHeight: { configurable: true, value: 50 },
    clientWidth: { configurable: true, value: 200 }, clientHeight: { configurable: true, value: 40 } });
  browser.styles.set(root, { backgroundImage: "linear-gradient(currentcolor, currentcolor)" });
  browser.pseudos.set(root, { "::after": { content: '"root"' } });
  browser.pseudos.set(child, { "::before": { content: '"child"' } });
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  expect(result.rect).toEqual({ x: 100, y: 100, width: 200, height: 40 });
  expect(result.clip).toEqual({ x: 80, y: 100, width: 350, height: 50 });
  expect(result.overflow).toEqual([{ rect: { x: 100, y: 100, width: 200, height: 40 },
    scrollWidth: 350, scrollHeight: 50, clientWidth: 200, clientHeight: 40,
    descendantsRect: { x: 80, y: 100, width: 350, height: 50 } }]);
  expect(pseudoRule(root, "::after")!.getPropertyValue("visibility")).toBe("hidden");
  expect(pseudoRule(child, "::before")!.getPropertyValue("visibility")).toBe("visible");
  api.restoreExportRaster(document);
  expect(root.hasAttribute("data-peitho-export-keep")).toBe(false);
  expectEmptyCaptureSheet();
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(pseudoRule(root, "::after")!.getPropertyValue("visibility")).toBe("visible");
  expect(pseudoRule(child, "::before")!.getPropertyValue("visibility")).toBe("hidden");
  expect(background.diagnostics.map((note: { kind: string }) => note.kind)).toEqual(["gradient", "generated"]);
});

it("raster clips snap fractional glyph overflow outward without changing measured geometry", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster><span>(math)</span> root text</div>`);
  browser.boxes.set(slide, rect(0, 720, 1280, 720));
  const root = slide.querySelector<HTMLElement>("div")!;
  const child = root.querySelector("span")!;
  browser.boxes.set(root, rect(100, 945.296875, 200, 94.515625));
  browser.boxes.set(child, rect(100, 945.296875, 200, 94.515625));
  browser.lines.set(child.firstChild!, [rect(98.5, 938.65625, 204, 105.125)]);
  browser.lines.set(root.lastChild!, [rect(90, 960, 220, 30)]);
  browser.styles.set(root, { boxShadow: "rgb(0, 0, 0) 0px 0px 100px 50px",
    borderTopStyle: "solid", borderTopWidth: "20px" });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  const measuredRect = { ...measurement.pages[0].slots[0].fragments[0].rect };
  vi.mocked(window.getComputedStyle).mockClear();
  const result = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  expect(window.getComputedStyle).not.toHaveBeenCalled();
  expect(result.rect).toEqual({ x: 100, y: 945.296875, width: 200, height: 94.515625 });
  expect(result.clip).toEqual({ x: 90, y: 938, width: 220, height: 106 });
  expect(result.overflow[0].descendantsRect).toEqual({ x: 90, y: 938.65625, width: 220, height: 105.125 });
  expect(measurement.pages[0].slots[0].fragments[0].rect).toEqual(measuredRect);
  expect(root.style.boxShadow).toBe("none");
  expect(root.style.borderTopColor).toBe("transparent");
  api.restoreExportRaster(document);
});

it.each([
  { name: "fractional root", bounds: [300.25, 400.125, 64.25, 64.25], clip: [300, 400, 65, 65] },
  { name: "subpixel root", bounds: [300.75, 400.75, 0.125, 0.125], clip: [300, 400, 1, 1] },
  { name: "slide edge", bounds: [1279.75, 719.75, 1, 1], clip: [1279, 719, 1, 1] }
])("raster clips snap all root edges outward before slide intersection: $name", async ({ bounds, clip }) => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>SVG</div>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(slide.querySelector("div")!, rect(...bounds as [number, number, number, number]));
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  const [x, y, width, height] = clip;
  expect(result.clip).toEqual({ x, y, width, height });
  expect(result.rect).toEqual({ x: bounds[0], y: bounds[1], width: bounds[2], height: bounds[3] });
  api.restoreExportRaster(document);
});

it.each([
  { name: "top and left", descendant: [-20, 710, 150, 60], clip: [0, 720, 300, 120] },
  { name: "bottom and right", descendant: [1200, 1380, 180, 100], clip: [100, 800, 1180, 640] },
  { name: "all edges", descendant: [-20, 700, 1400, 800], clip: [0, 720, 1280, 720] },
  { name: "no overflow", descendant: [120, 810, 20, 20], clip: [100, 800, 200, 40] }
])("raster clips intersect the slide at $name", async ({ descendant, clip }) => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster><span>math</span></div>`);
  browser.boxes.set(slide, rect(0, 720, 1280, 720));
  const root = slide.querySelector("div")!;
  browser.boxes.set(root, rect(100, 800, 200, 40));
  browser.boxes.set(root.querySelector("span")!, rect(...descendant as [number, number, number, number]));
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  const [x, y, width, height] = clip;
  expect(result.clip).toEqual({ x, y, width, height });
  expect(result.rect).toEqual({ x: 100, y: 800, width: 200, height: 40 });
  api.restoreExportRaster(document);
});

it("a snapped raster clip excludes sibling and outside paint in its extra transparent padding", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <div data-peitho-frag="body:0" data-peitho-export-raster><span>math</span></div>
    <p data-peitho-frag="body:1">Foreign sibling</p></div>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const root = slide.querySelector("[data-peitho-export-raster]")!;
  const child = root.querySelector("span")!;
  const sibling = slide.querySelector<HTMLElement>("p")!;
  const outside = document.createElement("aside");
  slide.after(outside);
  browser.boxes.set(root, rect(100, 100, 200, 40));
  browser.boxes.set(child, rect(90.25, 80.25, 219.5, 79.5));
  browser.boxes.set(sibling, rect(120, 80, 20, 0.25));
  browser.boxes.set(outside, rect(89.75, 100, 0.5, 10));
  for (const foreign of [sibling, outside]) {
    browser.styles.set(foreign, { visibility: "visible" });
    browser.pseudos.set(foreign, { "::before": { content: '"foreign"', visibility: "visible" } });
  }
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  expect(result.clip).toEqual({ x: 90, y: 80, width: 220, height: 80 });
  expect(result.rect).toEqual({ x: 100, y: 100, width: 200, height: 40 });
  for (const foreign of [sibling, outside]) {
    expect(foreign.style.visibility).toBe("hidden");
    expect(pseudoRule(foreign, "::before")!.getPropertyValue("visibility")).toBe("hidden");
  }
  api.restoreExportRaster(document);
});

it("raster union spans every root in a multi-root fragment", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <div data-peitho-frag="body:0" data-peitho-export-raster><span>one</span></div>
    <div data-peitho-frag="body:0" data-peitho-export-raster><span>two</span></div></div>`);
  browser.boxes.set(slide, rect(0, 720, 1280, 720));
  const [first, second] = slide.querySelectorAll("[data-peitho-export-raster]");
  browser.boxes.set(first, rect(100, 800, 100, 40));
  browser.boxes.set(second, rect(300, 900, 100, 40));
  browser.boxes.set(first.querySelector("span")!, rect(80, 790, 150, 60));
  browser.boxes.set(second.querySelector("span")!, rect(280.5, 890.25, 140.25, 70.25));
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  expect(result.clip).toEqual({ x: 80, y: 790, width: 341, height: 171 });
  expect(result.rect).toEqual({ x: 100, y: 800, width: 300, height: 140 });
  expect(result.overflow).toHaveLength(2);
  api.restoreExportRaster(document);
});

it("a raster wholly outside the slide fails with page, slot and fragment context", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>math</div>`);
  browser.boxes.set(slide, rect(0, 720, 1280, 720));
  browser.boxes.set(slide.querySelector("div")!, rect(1500, 800, 100, 40));
  const api = await captureApi();
  await api.measureExport(document);
  expect(() => api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }))
    .toThrow(/ExportCaptureClipError.*page intro step 3 slot body fragment body:0/);
});

it.each(["private attribute", "inline style", "stylesheet", "CSSOM", "foreign attribute"])(
  "capture rejects unrecorded changes to its %s", async (target) => {
    const browser = layout();
    const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>Card</div>`);
    const root = slide.querySelector<HTMLElement>("div")!;
    browser.pseudos.set(root, { "::after": { content: '"root"' } });
    const api = await captureApi();
    await api.measureExport(document);
    api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
    const style = document.head.querySelector<HTMLStyleElement>("style[data-peitho-export-capture]")!;
    if (target === "private attribute") root.setAttribute("data-peitho-export-keep", "foreign");
    if (target === "inline style") root.style.paddingLeft = "20px";
    if (target === "foreign attribute") root.setAttribute("data-foreign", "true");
    if (target === "stylesheet") style.textContent += "p { color: red }";
    if (target === "CSSOM") style.sheet!.insertRule("p { color: red }", 0);
    expect(() => api.restoreExportRaster(document)).toThrow(/ExportCaptureDomError/);
  });

it("capture disables transitions during hiding, isolation and restore, while preserving animation and collapse", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <div data-peitho-frag="body:0" data-peitho-export-raster style="transition: all .3s; animation: pulse 1s">Card</div>
    <p data-peitho-frag="body:1" style="transition: color .3s; animation: pulse 1s">Text</p><p data-peitho-frag="body:2"></p></div>`);
  const card = slide.querySelector<HTMLElement>("[data-peitho-export-raster]")!;
  const text = slide.querySelector<HTMLElement>("p")!;
  const collapsed = slide.querySelectorAll<HTMLElement>("p")[1];
  browser.styles.set(collapsed, { visibility: "collapse" });
  const api = await captureApi();
  await api.measureExport(document);
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  for (const element of [card, text]) expect(element.style.getPropertyPriority("transition")).toBe("important");
  expect(collapsed.style.visibility).toBe("collapse");
  api.restoreExportRaster(document);
  for (const element of [card, text]) {
    expect(element.style.transition).toBe("none");
    expect(element.style.animation).toBe("pulse 1s");
  }
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(text.style.transition).toBe("none");
  expect(text.style.getPropertyValue("-webkit-text-fill-color")).toBe("transparent");
  expect(text.style.color).toBe("");
  expect(collapsed.style.visibility).toBe("collapse");
  expect(window.getComputedStyle(collapsed).visibility).toBe("collapse");
});

it("raster isolation leaves non-overlapping pages untouched", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>Card</div>`,
    [{ key: "intro", step: 3 }, { key: "intro", step: 4 }]);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const other = slide.cloneNode(true) as HTMLElement;
  other.setAttribute("data-peitho-step", "4");
  slide.after(other);
  for (const element of [other, ...other.querySelectorAll("*")]) browser.boxes.set(element, rect(0, 1440, 1280, 720));
  const api = await captureApi();
  await api.measureExport(document);
  const original = other.outerHTML;
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  expect(other.outerHTML).toBe(original);
  api.restoreExportRaster(document);
  expect(other.outerHTML).toBe(original);
});

it("raster isolation restyles outside elements only when they overlap its fragment clip", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>Card</div>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(slide.querySelector("div")!, rect(100, 100, 200, 40));
  const far = document.createElement("aside");
  const overlap = document.createElement("aside");
  slide.after(far, overlap);
  browser.boxes.set(far, rect(700, 700, 20, 20));
  browser.boxes.set(overlap, rect(120, 100, 20, 20));
  const api = await captureApi();
  await api.measureExport(document);
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  expect(far.getAttribute("style")).toBeNull();
  expect(overlap.style.visibility).toBe("hidden");
  api.restoreExportRaster(document);
  expect(far.getAttribute("style")).toBeNull();
});

it.each(["root", "inline", "bullet"])("generated paint is retained and reported for a %s", async (scenario) => {
  const browser = layout();
  const slide = fixture(scenario === "inline"
    ? `<h1><span data-peitho-slot="body" data-peitho-accepts="inline"><!--peitho-frag body:0-->Title<!--peitho-frag--></span></h1>`
    : `<div data-peitho-slot="body" data-peitho-accepts="blocks">${scenario === "bullet"
      ? '<ul><li data-peitho-frag="body:0">Item</li></ul>' : '<p data-peitho-frag="body:0">Text</p>'}</div>`);
  const element = slide.querySelector<HTMLElement>(scenario === "inline" ? "span" : scenario === "bullet" ? "li" : "p")!;
  browser.styles.set(element, { color: "rgb(255, 255, 0)", listStyleType: "none" });
  browser.pseudos.set(element, { "::after": { content: '"accent"', color: "rgb(255, 255, 0)",
    webkitTextFillColor: "currentcolor", backgroundImage: "linear-gradient(currentcolor, currentcolor)",
    textShadow: "currentcolor 1px 1px 1px" }, "::before": { content: '"// "',
    color: "rgb(0, 0, 0)", webkitTextFillColor: "rgb(0, 0, 0)" } });
  const api = await captureApi();
  await api.measureExport(document);
  vi.mocked(window.getComputedStyle).mockClear();
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(vi.mocked(window.getComputedStyle).mock.calls).toEqual([[element, "::first-letter"], [element, "::first-line"]]);
  expect(element.style.color).toBe("");
  expect(element.style.visibility).toBe("visible");
  expect(element.style.getPropertyValue("-webkit-text-fill-color")).toBe("transparent");
  expect(element.getAttribute("data-peitho-export-keep")).toBeTruthy();
  expect(captureRules()).toContain("::after");
  expect(captureRules()).toContain("-webkit-text-fill-color: rgb(255, 255, 0) !important");
  expect(captureRules()).toContain("-webkit-text-fill-color: rgb(0, 0, 0) !important");
  expect(captureRules()).toContain("text-shadow: currentcolor 1px 1px 1px !important");
  expect(result.diagnostics).toEqual([{ key: "intro", step: 3, slot: "body", fragment: "body:0", kind: "generated" }]);
});

it("generated paint restores inherited box paint after its host fill transfers", async () => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  const element = slide.querySelector<HTMLElement>("p")!;
  browser.styles.set(element, { backgroundColor: "rgb(255, 255, 0)" });
  browser.pseudos.set(element, { "::after": { content: '""', backgroundColor: "rgb(255, 255, 0)",
    backgroundImage: "linear-gradient(currentcolor, currentcolor)" } });
  const api = await captureApi();
  await api.measureExport(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(element.style.backgroundColor).toBe("transparent");
  expect(pseudoRule(element, "::after")!.getPropertyValue("background-color")).toBe("rgb(255, 255, 0)");
  expect(pseudoRule(element, "::after")!.getPropertyValue("background-image")).toContain("currentcolor");
  expect(element.style.color).toBe("");
});

it("many identical retained code-line decorations produce one diagnostic per kind", async () => {
  const browser = layout();
  const slide = fixture(`<pre data-peitho-slot="body" data-peitho-accepts="code" data-peitho-frag="body:0"><code>`
    + Array.from({ length: 20 }, () => '<span class="code-line">code</span>').join("\n") + `</code></pre>`);
  for (const line of slide.querySelectorAll(".code-line")) {
    browser.styles.set(line, { display: "inline-block", backgroundImage: "linear-gradient(red, blue)" });
    browser.pseudos.set(line, { "::before": { content: '""' } });
  }
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(result.diagnostics.map((note: { kind: string }) => note.kind)).toEqual(["gradient"]);
});

it("retains currentColor gradients, outlines and image markers and deduplicates diagnostics", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0">`
    + `<p>One</p><p>Two</p></li></ul>`);
  stackParagraphs(browser, slide.querySelectorAll("p"));
  const item = slide.querySelector<HTMLElement>("li")!;
  browser.styles.set(item, { outlineStyle: "solid", outlineWidth: "2px", listStyleImage: 'url("bullet.png")' });
  for (const child of item.querySelectorAll("p")) {
    browser.styles.set(child, { backgroundImage: "linear-gradient(currentcolor, currentcolor)" });
    browser.pseudos.set(child, { "::after": { content: '""' } });
  }
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(result.diagnostics.map((entry: { kind: string }) => entry.kind)).toEqual(["outline", "list-image", "gradient"]);
  expect(item.style.visibility).toBe("visible");
  expect(item.style.listStyleImage).toBe("");
  expect(item.style.outlineColor).toBe("rgb(0, 0, 0)");
  expect(item.querySelector<HTMLElement>("p")!.style.color).toBe("");
  expect(item.querySelector<HTMLElement>("p")!.style.backgroundImage).toContain("currentcolor");
});

it.each(["filter", "backdropFilter", "mixBlendMode"])("%s prevents paint transfers at measurement", async (property) => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><code>Text</code></p>`);
  const element = slide.querySelector<HTMLElement>("p")!;
  browser.styles.set(element, { backgroundColor: "rgb(255, 255, 0)",
    [property]: property === "mixBlendMode" ? "multiply" : "blur(2px)" });
  browser.styles.set(element.querySelector("code")!, { backgroundColor: "rgb(255, 255, 0)" });
  const api = await captureApi();
  const measured: ExportMeasurement = JSON.parse(await api.measureExport(document));
  const fragment = measured.pages[0].slots[0].fragments[0];
  expect(fragment.box.ownership).toBe("background");
  expect(fragment.decorations).toEqual([]);
  if (fragment.content.kind !== "text") throw new Error("expected text");
  expect(fragment.content.paragraphs[0].runs[0].style.highlight).toBeNull();
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  const kind = property.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);
  expect(result.diagnostics).toContainEqual(expect.objectContaining({ kind, detail: expect.stringContaining("not carried") }));
  expect(element.style.backgroundColor).toBe("rgb(255, 255, 0)");
  expect(element.style.color).toBe("");
});

it.each(["<svg><text>vector</text></svg>", "<canvas></canvas>", "<video></video>", "<input>", "<select></select>"])(
  "text measurement classifies non-text content %s as raster", async (embedded) => {
    layout();
    fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text ${embedded}</p>`);
    const api = await captureApi();
    const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(result.pages[0].slots[0].fragments[0].content).toMatchObject({ kind: "raster",
      reason: { kind: "fragment", reason: { kind: "embeddedElement" } } });
  });

it("highlight ownership stops at the inline slot while its inner highlight still transfers", async () => {
  const browser = layout();
  const slide = fixture(`<h1><em>Chapter: <span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->Plain <code>inner</code><!--peitho-frag--></span></em></h1>`);
  const ancestor = slide.querySelector<HTMLElement>("em")!;
  browser.styles.set(ancestor, { backgroundColor: "rgb(255, 255, 0)" });
  browser.styles.set(slide.querySelector("code")!, { backgroundColor: "rgb(255, 255, 0)" });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  const content = measurement.pages[0].slots[0].fragments[0].content;
  if (content.kind !== "text") throw new Error("expected text");
  expect(content.paragraphs[0].runs.map(({ style }) => style.highlight !== null)).toEqual([false, true]);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(ancestor.getAttribute("style")).toBeNull();
  expect(ancestor.firstChild!.nodeValue).toBe("Chapter: ");
  expect(slide.querySelector<HTMLElement>("code")!.style.backgroundColor).toBe("transparent");
});

it("duplicate background preparation leaves the document usable for another page", async () => {
  layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`,
    [{ key: "intro", step: 3 }, { key: "intro", step: 4 }]);
  const next = slide.cloneNode(true) as HTMLElement;
  next.setAttribute("data-peitho-step", "4");
  slide.after(next);
  const api = await captureApi();
  await api.measureExport(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 })).toThrow(/already prepared/);
  expect(document.documentElement.hasAttribute("data-peitho-export-measure-error")).toBe(false);
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 4 })).not.toThrow();
});

it("export capture background pass hides content according to decoration ownership", async () => {
  const browser = layout();
  const slide = fixture(`<aside>Static layout text</aside><div data-peitho-slot="body" data-peitho-accepts="blocks">
    <pre data-peitho-frag="body:0"><code><span class="code-line">code</span></code></pre>
    <blockquote data-peitho-frag="body:1"><p>Quote <code>inline</code></p></blockquote>
    <table data-peitho-frag="body:2"><tbody><tr><td>cell</td></tr></tbody></table>
    <!-- render.rs::render_image_fragment_inner emits a bare img fragment root. -->
    <figure><img data-peitho-frag="body:3" src="assets/native.png"></figure>
    <div data-peitho-frag="body:4" data-peitho-export-raster><b>Card</b></div>
    <p data-peitho-frag="body:5">Placeholder</p>
    <p data-peitho-frag="body:6" data-reveal-hidden>Future</p></div>`);
  browser.boxes.set(slide, rect(100, 900, 1280, 720));
  const slot = slide.querySelector<HTMLElement>("[data-peitho-slot]")!;
  const [code, quote, table, picture, card, placeholder, future] = Array.from(
    slide.querySelectorAll<HTMLElement>("[data-peitho-frag]"));
  const line = code.querySelector<HTMLElement>(".code-line")!;
  const inline = quote.querySelector<HTMLElement>("code")!;
  browser.boxes.set(card, rect(110, 950, 200, 30));
  browser.boxes.set(card.querySelector("b")!, rect(110, 950, 200, 30));
  browser.styles.set(slot, { backgroundImage: "linear-gradient(red, blue)" });
  browser.styles.set(code, { backgroundColor: "rgb(255, 255, 0)" });
  browser.styles.set(quote, { borderLeftWidth: "4px", borderLeftStyle: "solid" });
  browser.styles.set(inline, { backgroundColor: "rgb(255, 255, 0)" });
  browser.styles.set(line, { display: "inline-block", backgroundColor: "rgb(255, 255, 0)",
    boxShadow: "rgb(0, 0, 0) 3px 0px 0px 0px inset" });
  browser.styles.set(table.querySelector("td")!, { backgroundColor: "rgb(255, 255, 0)" });
  browser.styles.set(card, { backgroundImage: "linear-gradient(red, blue)" });
  browser.image(picture as HTMLImageElement, true);
  slide.setAttribute("data-peitho-page-number", "1");
  slide.setAttribute("data-peitho-page-total", "2");
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(measurement.pages[0].slots[0].fragments[0].decorations).toHaveLength(2);
  expect(measurement.pages[0].slots[0].fragments[1].decorations).toHaveLength(1);
  const beforeText = textNodes(slide);
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow(/ExportCaptureStateError.*body:4.*raster/i);
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:4" });
  api.restoreExportRaster(document);
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(result).toEqual({ key: "intro", step: 3, clip: { x: 100, y: 900, width: 1280, height: 720 },
    diagnostics: [{ key: "intro", step: 3, slot: "body", fragment: "body:4", kind: "gradient" }] });
  expect(slide.getAttribute("data-peitho-page-number")).toBe("1");
  expect(slide.getAttribute("data-peitho-page-total")).toBe("2");
  expect(code.style.visibility).toBe("visible");
  expect(line.style.backgroundColor).toBe("transparent");
  expect(line.style.boxShadow).toBe("none");
  expect(quote.style.borderLeftColor).toBe("transparent");
  expect(inline.style.backgroundColor).toBe("transparent");
  expect(table.querySelector<HTMLElement>("td")!.style.backgroundColor).toBe("transparent");
  expect(picture.style.visibility).toBe("visible");
  expect(card.style.visibility).toBe("visible");
  expect(card.style.backgroundImage).toBe("linear-gradient(red, blue)");
  expect(card.querySelector<HTMLElement>("b")!.style.visibility).toBe("hidden");
  expect(placeholder.style.color).toBe("");
  expect(placeholder.style.textShadow).toBe("none");
  expect(placeholder.style.getPropertyValue("-webkit-text-stroke-color")).toBe("transparent");
  expect(placeholder.style.textDecorationColor).toBe("transparent");
  expect(slot.style.cssText).toBe("transition: none !important;");
  expect(slide.querySelector<HTMLElement>("aside")!.style.cssText).toBe("transition: none !important;");
  expect(future.getAttribute("style")).toBeNull();
  expect(textNodes(slide)).toEqual(beforeText);
  expect(Array.from(slide.querySelectorAll<HTMLElement>("*"))).toSatisfy((nodes: HTMLElement[]) =>
    nodes.every((node) => node.style.display !== "none"));
});

it("background probes only hidden-text pseudos and reuses recorded ownership decisions", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <p data-peitho-frag="body:0">Solid <code>highlight</code></p>
    <p data-peitho-frag="body:1">Gradient</p></div>`);
  const [solid, gradient] = Array.from(slide.querySelectorAll<HTMLElement>("p"));
  browser.styles.set(solid, { backgroundColor: "rgb(255, 255, 0)" });
  browser.styles.set(gradient, { backgroundImage: "linear-gradient(red, blue)" });
  browser.styles.set(solid.querySelector("code")!, { backgroundColor: "rgb(255, 255, 0)" });
  const api = await captureApi();
  await api.measureExport(document);
  browser.styles.set(solid, { backgroundImage: "url(changed.png)", boxShadow: "0px 0px 4px black" });
  browser.styles.set(gradient, { backgroundColor: "rgb(255, 255, 0)" });
  browser.styles.set(solid.querySelector("code")!, { backgroundImage: "url(changed.png)" });
  vi.mocked(window.getComputedStyle).mockClear();
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(vi.mocked(window.getComputedStyle).mock.calls).toEqual([solid, solid.querySelector("code")!, gradient]
    .flatMap((element) => [[element, "::first-letter"], [element, "::first-line"]]));
  expect(solid.style.visibility).toBe("visible");
  expect(gradient.style.backgroundImage).toBe("linear-gradient(red, blue)");
  expect(solid.querySelector<HTMLElement>("code")!.style.backgroundColor).toBe("transparent");
  expect(result.diagnostics.map((entry: { kind: string }) => entry.kind)).toEqual(["gradient"]);
});

it.each([false, true])("highlight ownership follows emitted runs through whitespace collapse and merging (separator: %s)", async (separator) => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">`
    + `${separator ? "prefix" : ""}<code class="space"> </code><code class="first">one</code><code class="second">two</code></p>`);
  for (const code of slide.querySelectorAll("code")) browser.styles.set(code, { backgroundColor: "rgb(255, 255, 0)" });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  const content = measurement.pages[0].slots[0].fragments[0].content;
  expect(content.kind).toBe("text");
  if (content.kind !== "text") throw new Error("expected text");
  expect(content.paragraphs[0].runs.filter(({ style }) => style.highlight).map(({ text }) => text))
    .toEqual([separator ? " onetwo" : "onetwo"]);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(slide.querySelector<HTMLElement>(".first")!.style.backgroundColor).toBe("transparent");
  expect(slide.querySelector<HTMLElement>(".second")!.style.backgroundColor).toBe("transparent");
  expect(slide.querySelector<HTMLElement>(".space")!.style.backgroundColor)
    .toBe(separator ? "transparent" : "rgb(255, 255, 0)");
});

it("inline-slot ranges share recorded highlights, preserve layout paint, and keep their boundary nodes", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">
    <!--peitho-frag title:0--><code>first</code><!--peitho-frag title:1-->second<!--peitho-frag--></span></h1>`);
  const slot = slide.querySelector<HTMLElement>("span")!;
  browser.styles.set(slot, { backgroundColor: "rgb(255, 255, 0)", boxShadow: "0px 0px 4px black" });
  browser.styles.set(slot.querySelector("code")!, { backgroundColor: "rgb(255, 255, 0)" });
  const api = await captureApi();
  await api.measureExport(document);
  const children = Array.from(slot.childNodes);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(Array.from(slot.childNodes)).toEqual(children);
  expect(slot.style.color).toBe("");
  expect(slot.style.backgroundColor).toBe("transparent");
  expect(slot.style.visibility).toBe("visible");
  expect(slot.style.boxShadow).toBe("0px 0px 4px black");
  expect(slot.querySelector<HTMLElement>("code")!.style.backgroundColor).toBe("transparent");
});

it("hides text decoration originating above an inline slot while preserving the slot's layout paint", async () => {
  const browser = layout();
  const slide = fixture(`<aside>Static</aside><h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->Title<!--peitho-frag--></span></h1>`);
  const slot = slide.querySelector<HTMLElement>("span")!;
  browser.styles.set(slide.querySelector("h1")!, { textDecorationLine: "underline" });
  browser.styles.set(slot, { backgroundImage: "linear-gradient(red, blue)" });
  const api = await captureApi();
  await api.measureExport(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(slide.querySelector<HTMLElement>("h1")!.style.textDecorationColor).toBe("transparent");
  expect(slot.style.visibility).toBe("visible");
  expect(slot.style.backgroundImage).toBe("linear-gradient(red, blue)");
  expect(slide.querySelector("aside")!.getAttribute("style")).toBeNull();
});

it("refuses ambiguous text decoration shared by static layout text and visible retained content paint", async () => {
  const browser = layout();
  const slide = fixture(`<h1>Static <span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->Title<!--peitho-frag--></span></h1>`);
  browser.styles.set(slide.querySelector("h1")!, { textDecorationLine: "underline" });
  browser.styles.set(slide.querySelector("span")!, { backgroundImage: "linear-gradient(red, blue)" });
  const api = await captureApi();
  await expect(api.measureExport(document)).rejects.toThrow(/ExportCaptureOwnershipError.*slot title fragment title:0/);
});

it("reports propagated underline segments omitted under generated text", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->Title<!--peitho-frag--></span></h1>`);
  browser.styles.set(slide.querySelector("h1")!, { textDecorationLine: "underline" });
  browser.pseudos.set(slide.querySelector("span")!, { "::before": { content: '"// "', display: "inline" } });
  const api = await captureApi();
  await api.measureExport(document);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.diagnostics).toContainEqual({ key: "intro", step: 3, slot: "title", fragment: "title:0", kind: "generated-decoration" });
});

it("background reports retained in-content paint and keeps it visible below transferred ancestors", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><blockquote
    data-peitho-frag="body:0"><p class="gradient">Gradient</p><p class="shadow">Shadow</p>
    <p class="image">Image</p></blockquote></div>`);
  stackParagraphs(browser, slide.querySelectorAll("p"));
  browser.styles.set(slide.querySelector(".gradient")!, { backgroundImage: "linear-gradient(red, blue)" });
  browser.styles.set(slide.querySelector(".shadow")!, { backgroundColor: "rgb(255, 255, 0)",
    boxShadow: "rgb(0, 0, 0) 0px 0px 4px 0px" });
  browser.styles.set(slide.querySelector(".image")!, { backgroundImage: 'url("design.png")' });
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(result.diagnostics).toEqual(["gradient", "shadow", "image"].map((kind) => ({
    key: "intro", step: 3, slot: "body", fragment: "body:0", kind })));
  for (const node of slide.querySelectorAll<HTMLElement>("p")) {
    expect(node.style.visibility).toBe("visible");
    expect(node.style.color).toBe("");
  }
});

it("background touches one page, preserves reveal state, and is terminal despite attribute removal", async () => {
  layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`,
    [{ key: "intro", step: 3 }, { key: "intro", step: 4 }]);
  const other = slide.cloneNode(true) as HTMLElement;
  other.setAttribute("data-peitho-step", "4");
  other.setAttribute("data-peitho-page-number", "2");
  slide.after(other);
  const original = other.outerHTML;
  const api = await captureApi();
  await api.measureExport(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(other.outerHTML).toBe(original);
  for (const attribute of Array.from(document.documentElement.attributes)) {
    document.documentElement.removeAttribute(attribute.name);
  }
  await expect(api.measureExport(document)).rejects.toThrow(/ExportCaptureStateError.*background/i);
  expect(() => api.isolateExportRaster(document, { key: "intro", step: 4, fragment: "body:0" }))
    .toThrow(/ExportCaptureStateError.*background/i);
});

it("capture refuses missing measurement and missing measured DOM with located errors", async () => {
  layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  let api = await captureApi();
  document.documentElement.setAttribute("data-peitho-export-measured", "true");
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow(/ExportCaptureStateError.*measurement/i);
  document.documentElement.removeAttribute("data-peitho-export-measure-error");
  api = await captureApi();
  await api.measureExport(document);
  slide.querySelector("p")!.replaceWith(slide.querySelector("p")!.cloneNode(true));
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow(/ExportCaptureDomError.*page intro step 3 slot body fragment body:0/);
});

it("capture fails with fragment context if an inline boundary was removed", async () => {
  layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->Title<!--peitho-frag--></span></h1>`);
  const api = await captureApi();
  await api.measureExport(document);
  slide.querySelector("span")!.firstChild!.remove();
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow(/ExportCaptureDomError.*page intro step 3 slot title fragment title:0/);
  await expect(api.measureExport(document)).rejects.toThrow(/ExportCaptureStateError.*background/i);
});

it("native table cells retain outer shadows while removing their measured fill and solid borders", async () => {
  const browser = layout();
  const slide = fixture(`<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">`
    + `<tbody><tr><td>Cell</td></tr></tbody></table>`);
  const cell = slide.querySelector<HTMLElement>("td")!;
  browser.styles.set(cell, { backgroundColor: "rgb(255, 255, 0)", boxShadow: "0px 0px 4px black",
    borderLeftStyle: "solid", borderLeftWidth: "2px", borderRightStyle: "solid", borderRightWidth: "3px" });
  const api = await captureApi();
  await api.measureExport(document);
  const result = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(cell.style.visibility).toBe("visible");
  expect(cell.style.color).toBe("");
  expect(cell.style.backgroundColor).toBe("transparent");
  expect(cell.style.borderRightColor).toBe("transparent");
  expect(cell.style.borderLeftColor).toBe("transparent");
  expect(cell.style.borderLeftWidth).toBe("");
  expect(cell.style.boxShadow).toBe("0px 0px 4px black");
  expect(result.diagnostics).toContainEqual({ key: "intro", step: 3, slot: "body", fragment: "body:0", kind: "shadow" });
  expect(result.diagnostics.map((entry: { kind: string }) => entry.kind)).toEqual(["shadow"]);
});

it.each([
  ["x", [110.015625, 220, 200, 30]],
  ["y", [110, 220.015625, 200, 30]],
  ["width", [110, 220, 200.015625, 30]],
  ["height", [110, 220, 200, 30.015625]]
])("capture guards %s against the measured geometry", async (side, current) => {
  layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  const paragraph = slide.querySelector<HTMLElement>("p")!;
  const api = await captureApi();
  await api.measureExport(document);
  const original = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const box = original.call(this);
    if (this === paragraph && paragraph.style.getPropertyValue("-webkit-text-fill-color") === "transparent") {
      const shifted = DOMRect.fromRect(box);
      Reflect.set(shifted, side, Reflect.get(shifted, side) + 1 / 64);
      return shifted;
    }
    return box;
  });
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow("ExportCaptureLayoutError: export measurement page intro step 3 slot body fragment body:0: capture changed measured layout; "
      + `recorded=[[110,220,200,30],[110,220,200,30]] current=${JSON.stringify([current, current])}`);
});

it("capture reports recorded and current viewport ancestor rects", async () => {
  const browser = layout();
  fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  browser.boxes.set(document.documentElement, rect(0, 0, 1265, 10080));
  const api = await captureApi();
  await api.measureExport(document);
  browser.boxes.set(document.documentElement, rect(0, 0, 1280, 10080));
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow("ExportCaptureLayoutError: export measurement page intro step 3 isolation ancestor HTML: capture changed measured layout; "
      + "recorded=[[0,0,1265,10080]] current=[[0,0,1280,10080]]");
});

it("capture preserves a terminal document error raised during hiding", async () => {
  layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  const paragraph = slide.querySelector<HTMLElement>("p")!;
  const api = await captureApi();
  await api.measureExport(document);
  const original = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    if (paragraph.style.getPropertyValue("-webkit-text-fill-color") === "transparent") document.documentElement.setAttribute("data-peitho-export-error", "layout failed during hide");
    return original.call(this);
  });
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 })).toThrow("layout failed during hide");
  expect(document.documentElement.getAttribute("data-peitho-export-error")).toBe("layout failed during hide");
});

it("raster isolation strips the own box, preserves raster content, restores exactly, and precedes background", async () => {
  const browser = layout();
  const slide = fixture(`<aside style="color: red">Static</aside><div data-peitho-slot="body" data-peitho-accepts="blocks">
    <div data-peitho-frag="body:0" data-peitho-export-raster style="padding: 8px"><b>Card</b></div>
    <p data-peitho-frag="body:1">Text</p></div>`);
  browser.boxes.set(slide, rect(0, 720, 1280, 720));
  const card = slide.querySelector<HTMLElement>("[data-peitho-export-raster]")!;
  browser.boxes.set(card, rect(20, 750, 300, 120));
  browser.boxes.set(card.querySelector("b")!, rect(30, 760, 280, 30));
  browser.styles.set(card, { backgroundImage: "linear-gradient(red, blue)", boxShadow: "0px 0px 4px black" });
  browser.styles.set(card.querySelector("b")!, { backgroundColor: "rgb(255, 255, 0)" });
  const api = await captureApi();
  await api.measureExport(document);
  const original = new Map(Array.from(document.body.querySelectorAll<HTMLElement>("*"), (node) => [node, node.getAttribute("style")]));
  const result = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  expect(result).toMatchObject({ key: "intro", step: 3, fragment: "body:0",
    clip: { x: 20, y: 750, width: 300, height: 120 }, rect: { x: 20, y: 750, width: 300, height: 120 },
    overflow: [{ rect: { x: 20, y: 750, width: 300, height: 120 } }] });
  expect(card.style.backgroundImage).toBe("none");
  expect(card.style.boxShadow).toBe("none");
  expect(card.style.visibility).toBe("visible");
  expect(card.querySelector<HTMLElement>("b")!.style.visibility).toBe("visible");
  expect(card.querySelector<HTMLElement>("b")!.style.backgroundColor).toBe("");
  expect(slide.querySelector<HTMLElement>("aside")!.style.visibility).toBe("hidden");
  expect(() => api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }))
    .toThrow(/ExportCaptureStateError/);
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow(/ExportCaptureStateError.*raster/i);
  api.restoreExportRaster(document);
  for (const [node, style] of original) {
    const expected = document.createElement("div");
    if (style !== null) expected.setAttribute("style", style);
    if (node.style.transition === "none") expected.style.setProperty("transition", "none", "important");
    expect(node.getAttribute("style")).toBe(expected.getAttribute("style"));
  }
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(card.style.backgroundImage).toBe("linear-gradient(red, blue)");
  expect(card.querySelector<HTMLElement>("b")!.style.visibility).toBe("hidden");
  expect(() => api.restoreExportRaster(document)).toThrow(/ExportCaptureStateError.*background/i);
});

it("horizontal probe shifts preserve the pre-insertion fragment geometry", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->AAAA<!--peitho-frag--> </span></h1>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const heading = slide.querySelector("h1")!;
  const slot = heading.querySelector("span")!;
  const before = slot.innerHTML;
  const hasProbes = (): boolean => !!slot.querySelector("[data-peitho-measure-probe]");
  browser.boxes.set(heading, rect(110, 48, 900, 96));
  browser.styles.set(heading, { textAlign: "center" });
  browser.probeBoxes.set(slot, { top: 48, startBottom: 48, bottom: 96 });
  Object.defineProperty(slot, "getBoundingClientRect", { configurable: true, value: () => hasProbes()
    ? rect(109.34375, 48, 901.3125, 96) : rect(110, 48, 900, 96) });
  browser.rangeRects.mockImplementation(() => hasProbes()
    ? [rect(0, 48, 0, 0), rect(199.34375, 52, 121.625, 45), rect(0, 96, 0, 0)]
    : [rect(200, 52, 120.3125, 45)]);
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.rect).toEqual({ x: 200, y: 48, w: 120.3125, h: 48 });
  expect(fragment.content).toMatchObject({ paragraphs: [{ marginLeftPx: 0, linePitchPx: 48 }] });
  expect(slot.innerHTML).toBe(before);
});

it("kerning at an earlier fragment edge does not mask later mid-line-wrap classification", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->AAAA<!--peitho-frag--> `
    + `<!--peitho-frag title:1-->BBBBBBBB BBBBBBBB BBBBBBBB cc<!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const slot = slide.querySelector("span")!;
  const before = slot.innerHTML;
  const hasProbes = (): boolean => !!slot.querySelector("[data-peitho-measure-probe]");
  const texts = textNodes(slot).map(({ node }) => node).filter((node) => /[AB]/.test(node.data));
  browser.probeBoxes.set(texts[0], { top: 48, startBottom: 48, bottom: 96 });
  browser.probeBoxes.set(texts[1], { top: 48, startBottom: 96, bottom: 144 });
  browser.rangeRects.mockImplementation(function (this: Range) {
    const boxes = this.toString().startsWith("AAAA") ? [rect(200, 52, 120, 45)]
      : [rect(350, 52, 200, 45), rect(110, 100, 250, 45)];
    return boxes.map((box) => hasProbes() ? rect(box.x - 0.65625, box.y, box.width + 1.3125, box.height) : box);
  });
  expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "inlineMidLineWrap" });
  expect(slot.innerHTML).toBe(before);
});

it.each(["top", "height", "count", "root-top", "root-height", "nan-top", "root-nan"])(
  "the vertical probe guard rejects a content/root %s change and cleans up", async (change) => {
    const browser = layout();
    const slide = fixture('<pre data-peitho-slot="body" data-peitho-accepts="code" data-peitho-frag="body:0">'
      + 'first\nsecond\nthird</pre>');
    const pre = slide.querySelector("pre")!;
    const text = pre.firstChild;
    const before = pre.innerHTML;
    // Content-sizing probes may change layout until removal; this guard exercises line probes.
    const hasProbes = (): boolean => !!pre.querySelector("[data-peitho-measure-probe]:not([data-peitho-measure-probe=slot-frame])");
    browser.boxes.set(pre, rect(110, 220, 200, 90));
    browser.rangeRects.mockImplementation(() => {
      const boxes = [rect(110, 224, 100, 24), rect(110, 254, 100, 24), rect(110, 284, 100, 24)];
      if (hasProbes()) {
        if (change === "top") boxes[1].y += 1 / 64;
        if (change === "height") boxes[1].height += 1 / 64;
        if (change === "count") boxes.splice(1, 1);
        if (change === "nan-top") boxes[1].y = Number.NaN;
      }
      return boxes;
    });
    if (change.startsWith("root-")) Object.defineProperty(pre, "getBoundingClientRect", {
      configurable: true, value: () => rect(110, 220 + (hasProbes() && change === "root-top" ? 1 / 64 : 0), 200,
        hasProbes() && change === "root-nan" ? Number.NaN : 90 + (hasProbes() && change === "root-height" ? 1 / 64 : 0))
    });
    await expect(measureExport(document)).rejects.toThrow(
      "export measurement page intro step 3 slot body fragment body:0: measurement probe changed layout"
    );
    expect(pre.innerHTML).toBe(before);
    expect(pre.firstChild).toBe(text);
  }
);

it("export measurement preserves fragment identity and editable runs", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" `
    + `data-peitho-accepts="inline"><!--peitho-frag title:0-->A `
    + `<b>bold</b><!--peitho-frag `
    + `title:1-->second<!--peitho-frag--></span></h1>
    <div data-peitho-slot="body" data-peitho-accepts="blocks"><p `
      + `data-peitho-frag="body:0">Before <a `
      + `href="#part"><code>code</code></a><br><br>after<sup>1</sup></p>`
      + `</div>
    <div data-peitho-slot="empty" data-peitho-accepts="image"></div>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const heading = slide.querySelector("h1")!;
  browser.boxes.set(heading, rect(120, 230, 1000, 72.5));
  browser.styles.set(heading, { paddingLeft: "10px", paddingTop: "5px", paddingRight: "20px", paddingBottom: "5px" });
  const slot = heading.querySelector("span")!;
  browser.styles.set(slot, { lineHeight: "31.25px" });
  browser.probeBoxes.set(slot.childNodes[1], { top: 235, bottom: 297.5 });
  browser.probeBoxes.set(slot.querySelector("b")!.firstChild!, { top: 235, bottom: 297.5 });
  browser.probeBoxes.set(slot.childNodes[4], { top: 266.25, bottom: 297.5 });
  const comments = Array.from(slot.childNodes).filter((node) => node.nodeType === Node.COMMENT_NODE);
  browser.lines.set(comments[0], [rect(130, 235, 50, 24), rect(130, 266.25, 70, 24)]);
  browser.lines.set(comments[1], [rect(205, 266.25, 75, 24)]);
  browser.lines.set(slot.childNodes[1], [rect(130, 235, 50, 24)]);
  browser.lines.set(slot.querySelector("b")!.firstChild!, [rect(130, 266.25, 70, 24)]);
  browser.styles.set(slide.querySelector("b")!, { fontWeight: "700" });
  browser.styles.set(slide.querySelector("code")!, { color: "oklch(0.5 0.1 250 / 0.5)", letterSpacing: "1.25px",
    backgroundColor: "rgb(255, 255, 0)", display: "inline" });
  browser.styles.set(slide.querySelector("sup")!, { verticalAlign: "super", display: "inline" });

  const result = await measured();
  expect(result.canvas).toEqual({ w: 1280, h: 720 });
  expect(result.pages[0]).toMatchObject({ key: "intro", step: 3, pageNumber: null });
  const [title, body, empty] = result.pages[0].slots;
  expect(title.frame).toEqual({ x: 30, y: 35, w: 970, h: 62.5 });
  expect(title.fragments.map(({ id }) => id)).toEqual(["title:0", "title:1"]);
  expect(title.fragments[0].rect).toEqual({ x: 30, y: 35, w: 70, h: 62.5 });
  expect(title.fragments[0].content).toMatchObject({ kind: "text", paragraphs: [{ linePitchPx: 31.25, runs: [{
    text: "A " }, { text: "bold", style: { bold: true } }] }] });
  expect(browser.rangeRects).toHaveBeenCalled();
  expect(body.fragments[0].content).toMatchObject({ kind: "text", paragraphs: [{ runs: [
    { text: "Before ", href: null, breakBefore: 0 },
    { text: "code", href: "#part", style: { color: { r: 49, g: 102, b: 154, a: 128 / 255 },
      letterSpacingPx: 1.25, highlight: { r: 255, g: 255, b: 0, a: 1 } } },
    { text: "after", breakBefore: 2 }, { text: "1", style: { baselineShift: "super" } }
  ] }] });
  expect(empty.fragments).toEqual([]);
  expect(result).not.toHaveProperty("fonts");
  expect(document.documentElement.getAttribute("data-peitho-export-measured")).toBe("true");
  expect(document.documentElement.hasAttribute("data-peitho-export-measure-error")).toBe(false);
});

function paragraphs(result: ExportMeasurement, fragmentIndex = 0) {
  const content = result.pages[0].slots[0].fragments[fragmentIndex].content;
  if (content.kind !== "text") throw new Error("Expected text fixture");
  return content.paragraphs;
}

it("descends into block-level children of pre without losing the single code paragraph", async () => {
  const browser = layout();
  const slide = fixture(`<pre data-peitho-slot="body" data-peitho-accepts="code" data-peitho-frag="body:0">`
    + `<code>a\nb\nc</code></pre>`);
  const pre = slide.querySelector("pre")!;
  const code = pre.querySelector("code")!;
  browser.boxes.set(pre, rect(110, 220, 300, 126));
  browser.boxes.set(code, rect(110, 224, 300, 122));
  browser.styles.set(code, { display: "block", paddingTop: "16px", paddingBottom: "16px", lineHeight: "30px" });
  browser.lines.set(code.firstChild!, [rect(110, 242, 20, 24), rect(110, 272, 20, 24), rect(110, 302, 20, 24)]);
  const result = paragraphs(await measured());
  expect(result).toHaveLength(1);
  expect(result[0]).toMatchObject({ linePitchPx: 30, spaceBeforePx: 20, runs: [
    { text: "a", breakBefore: 0 }, { text: "b", breakBefore: 1 }, { text: "c", breakBefore: 1 }
  ] });
  expect(browser.probeReads.every(({ parent }) => parent === code)).toBe(true);
});

it.each([1, 2])("cell block children surface as %s separate paragraphs", async (count) => {
  const browser = layout();
  const slide = fixture(`<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">`
    + `<tr><td>${Array.from({ length: count }, (_, index) => `<div>child ${index}</div>`).join("")}</td></tr></table>`);
  const cell = slide.querySelector("td")!;
  browser.boxes.set(cell, rect(110, 220, 300, 50 * count));
  for (const [index, child] of Array.from(cell.children).entries()) {
    browser.boxes.set(child, rect(110, 220 + index * 50, 300, 50));
    browser.styles.set(child, { paddingTop: "10px", paddingBottom: "10px" });
    browser.lines.set(child.firstChild!, [rect(110, 232 + index * 50, 100, 24)]);
  }
  const content = (await measured()).pages[0].slots[0].fragments[0].content;
  if (count > 1) {
    expect(content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "multipleCellParagraphs" } } });
    return;
  }
  if (content.kind !== "table") throw new Error("Expected table fixture");
  const result = content.rows[0].cells[0].paragraphs;
  expect(result).toHaveLength(count);
  expect(result.map(({ linePitchPx, spaceBeforePx, list, level }) => ({ linePitchPx, spaceBeforePx, list, level })))
    .toEqual(Array.from({ length: count }, (_, index) => ({
      linePitchPx: 30, spaceBeforePx: index === 0 ? 10 : 20, list: null, level: 0
    })));
  expect(browser.probeReads.every(({ parent }) => parent?.parentElement === cell)).toBe(true);
});

it.each([false, true])("Range START selects the content's line after a break opportunity "
  + "(wrapped: %s)", async (wrapped) => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->Aaaaaaa<!--peitho-frag--> `
    + `<!--peitho-frag title:1-->Bbbbbbbb<!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const slot = slide.querySelector("span")!;
  const texts = textNodes(slot).map(({ node }) => node).filter((node) => /[AB]/.test(node.data));
  browser.probeBoxes.set(texts[0], { top: 48, startBottom: 48, bottom: 96 });
  browser.probeBoxes.set(texts[1], { top: 48, startBottom: 96, bottom: wrapped ? 144 : 96 });
  browser.lines.set(texts[0], [rect(110, 52, 150, 45)]);
  browser.lines.set(texts[1], [rect(wrapped ? 110 : 270, wrapped ? 100 : 52, 150, 45)]);
  const fragments = (await measured()).pages[0].slots[0].fragments;
  expect(fragments[0].rect).toMatchObject({ y: 48, h: 48 });
  expect(fragments[1].rect).toMatchObject({ y: wrapped ? 96 : 48, h: 48 });
  expect(fragments[1].content).toMatchObject({ paragraphs: [{ spaceBeforePx: 0, linePitchPx: 48 }] });
});

it("START rejects a displaced leading glyph that disagrees with the ordinary glyph's line", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">prefix `
    + `<!--peitho-frag title:0--><sup>1</sup>text<!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const slot = slide.querySelector("span")!;
  const sup = slot.querySelector("sup")!;
  browser.styles.set(sup, { verticalAlign: "super" });
  browser.lines.set(sup.firstChild!, [rect(110, 90, 12, 8)]);
  browser.lines.set(slot.childNodes[3], [rect(110, 88, 100, 64)]);
  browser.probeBoxes.set(slot, { top: 48, startBottom: 96, bottom: 144 });
  const before = slot.innerHTML;
  expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "ambiguousInlineStart" });
  expect(slot.innerHTML).toBe(before);
});

it.each([
  { name: "excluded first on the probe line, ordinary on the next", tag: "code", property: "display",
    value: "inline-block", excluded: rect(110, 52, 80, 45), ordinary: rect(110, 100, 100, 45),
    B: 96, end: 144, expectedTop: null },
  { name: "both on the probe line", tag: "sup", property: "verticalAlign", value: "super",
    excluded: rect(110, 54, 12, 12), ordinary: rect(130, 52, 100, 45), B: 96, end: 96, expectedTop: 48 },
  { name: "both on the next line", tag: "span", property: "position", value: "relative",
    excluded: rect(110, 108, 12, 12), ordinary: rect(130, 100, 100, 45), B: 96, end: 144, expectedTop: 96 },
  { name: "excluded only with B greater than T", tag: "code", property: "display", value: "inline-block",
    excluded: rect(110, 100, 80, 45), ordinary: null, B: 96, end: 144, expectedTop: null },
  { name: "excluded only with B equal to T", tag: "sup", property: "verticalAlign", value: "super",
    excluded: rect(110, 52, 12, 12), ordinary: null, B: 48, end: 96, expectedTop: 48 }
])("excluded-first Range membership: $name", async (
  { tag, property, value, excluded, ordinary, B, end, expectedTop }
) => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">prefix `
    + `<!--peitho-frag title:0--><${tag} data-leading-inline>first</${tag}>`
    + `${ordinary ? "ordinary" : ""}<!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const slot = slide.querySelector("span")!;
  const leading = slot.querySelector("[data-leading-inline]")!;
  const before = slot.innerHTML;
  browser.styles.set(leading, { [property]: value });
  browser.lines.set(leading.firstChild!, [excluded]);
  if (ordinary) browser.lines.set(leading.nextSibling!, [ordinary]);
  browser.probeBoxes.set(slot, { top: 48, startBottom: B, bottom: end });
  if (expectedTop === null) {
    expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "ambiguousInlineStart" });
  } else {
    const fragment = (await measured()).pages[0].slots[0].fragments[0];
    expect(fragment.rect).toMatchObject({ y: expectedTop, h: end - expectedTop });
    expect(fragment.content).toMatchObject({ paragraphs: [{ linePitchPx: 48 }] });
  }
  expect(slot.innerHTML).toBe(before);
});

it("Range probe re-wrapping records its typed fallback and cleans up", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->AAAA<!--peitho-frag--> </span></h1>`);
  const slot = slide.querySelector("span")!;
  const before = slot.innerHTML;
  browser.rangeRects.mockImplementation(() => slot.querySelector("[data-peitho-measure-probe]")
    ? [rect(110, 52, 100, 45), rect(110, 100, 100, 45)] : [rect(110, 52, 200, 45)]);
  expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "inlineProbeRewrap" });
  expect(slot.innerHTML).toBe(before);
});

it("multi-column rejection excludes the slide root", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>');
  browser.styles.set(slide, { columnCount: "2" });
  expect(paragraphs(await measured())[0].linePitchPx).toBe(30);
});

it.each([
  { name: "centered narrower first line", align: "center", firstLeft: 170, secondLeft: 110, indent: "0px" },
  { name: "right-aligned narrower first line", align: "right", firstLeft: 230, secondLeft: 110, indent: "0px" },
  { name: "text indent", align: "left", firstLeft: 150, secondLeft: 110, indent: "40px" }
])("leading wrapped Range accepts $name with T == B", async ({ align, firstLeft, secondLeft, indent }) => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->Short then a considerably longer line<!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const heading = slide.querySelector("h1")!;
  const slot = heading.querySelector("span")!;
  const style = { textAlign: align, textIndent: indent, fontSize: "40px", lineHeight: "48px" };
  browser.styles.set(heading, style);
  browser.styles.set(slot, style);
  browser.probeBoxes.set(slot, { top: 48, startBottom: 48, bottom: 144 });
  browser.lines.set(slot.childNodes[1], [rect(firstLeft, 52, 100, 45), rect(secondLeft, 100, 220, 45)]);
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.rect).toMatchObject({ y: 48, h: 96 });
  expect(fragment.content).toMatchObject({ paragraphs: [{ align, spaceBeforePx: 0, linePitchPx: 48 }] });
});

it("mid-line Range wrapping is rasterized independently of line 2's left (250)", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">prefix `
    + `<!--peitho-frag title:0-->Title wraps<!--peitho-frag--></span></h1>`);
  const before = slide.innerHTML;
  const slot = slide.querySelector("span")!;
  browser.probeBoxes.set(slot, { top: 48, startBottom: 96, bottom: 144 });
  browser.lines.set(slot.childNodes[2], [rect(150, 52, 80, 45), rect(250, 100, 80, 45)]);
  const result = await measured();
  expect(result.pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "inlineMidLineWrap" });
  expect(slide.innerHTML).toBe(before);
});

it("a singleton mid-line Range whose later line starts at 110 uses a first-line indent", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">prefix `
    + `<!--peitho-frag title:0-->Title wraps<!--peitho-frag--></span></h1>`);
  const before = slide.innerHTML;
  const slot = slide.querySelector("span")!;
  browser.probeBoxes.set(slot, { top: 48, startBottom: 96, bottom: 144 });
  browser.lines.set(slot.childNodes[2], [rect(150, 52, 80, 45), rect(110, 100, 80, 45)]);
  const result = await measured();
  expect(paragraphs(result)[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 } });
  expect(slide.innerHTML).toBe(before);
});

it("a second Range that wraps whole to the next line may wrap again", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + `<!--peitho-frag title:0-->Aaaaaaa<!--peitho-frag--> `
    + `<!--peitho-frag title:1-->Bbbbbbbb wraps again<!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const slot = slide.querySelector("span")!;
  const texts = textNodes(slot).map(({ node }) => node).filter((node) => /[AB]/.test(node.data));
  browser.probeBoxes.set(texts[0], { top: 48, startBottom: 48, bottom: 96 });
  browser.probeBoxes.set(texts[1], { top: 48, startBottom: 96, bottom: 192 });
  browser.lines.set(texts[0], [rect(110, 52, 150, 45)]);
  browser.lines.set(texts[1], [rect(170, 100, 120, 45), rect(110, 148, 220, 45)]);
  const fragment = (await measured()).pages[0].slots[0].fragments[1];
  expect(fragment.rect).toMatchObject({ y: 96, h: 96 });
  expect(fragment.content).toMatchObject({ paragraphs: [{ spaceBeforePx: 0, linePitchPx: 48 }] });
});

it.each([0, 0.5])("element START selects T with no preceding line content (B - T = %s)", async (leading) => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>');
  const paragraph = slide.querySelector("p")!;
  browser.probeBoxes.set(paragraph, { top: 220, startBottom: 220 + leading, bottom: 250 });
  browser.lines.set(paragraph.firstChild!, [rect(110, 224, 100, 24)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ spaceBeforePx: 0, linePitchPx: 30 });
});

it("whitespace between block children of pre is a gap, not an extra code paragraph", async () => {
  const browser = layout();
  const slide = fixture(`<pre data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0">`
    + `<code>first();</code>\n \t<code>second();</code></pre>`);
  const pre = slide.querySelector("pre")!;
  browser.boxes.set(pre, rect(110, 220, 300, 90));
  for (const [index, child] of Array.from(pre.children).entries()) {
    browser.boxes.set(child, rect(110, 220 + index * 60, 300, 30));
    browser.styles.set(child, { display: "block" });
    browser.lines.set(child.firstChild!, [rect(110, 224 + index * 60, 100, 24)]);
  }
  expect(paragraphs(await measured())).toMatchObject([
    { spaceBeforePx: 0, linePitchPx: 30, runs: [{ text: "first();" }] },
    { spaceBeforePx: 30, linePitchPx: 30, runs: [{ text: "second();" }] }
  ]);
});

it("a code container's only whitespace inline group remains a paragraph", async () => {
  layout();
  fixture('<pre data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0"> \t  </pre>');
  const result = paragraphs(await measured());
  expect(result).toHaveLength(1);
  expect(result[0].runs).toMatchObject([{ text: " \t  " }]);
});

it("misplaced raster markers retain slot and fragment identity", async () => {
  layout();
  fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<span data-peitho-export-raster>Raster</span></p>');
  await expect(measureExport(document)).rejects.toThrow(
    "export measurement page intro step 3 slot body fragment body:0: "
    + "data-peitho-export-raster must be on the element carrying data-peitho-frag"
  );
});

it.each([["columnCount", "2"], ["columnWidth", "160px"]])(
  "rasterizes columns on any ancestor of the probe container (%s)", async (property, value) => {
    const browser = layout();
    const slide = fixture(`<div><div><p data-peitho-slot="body" data-peitho-accepts="blocks" `
      + `data-peitho-frag="body:0">Text</p></div></div>`);
    browser.styles.set(slide.firstElementChild!, { [property]: value });
    expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
      reason: { kind: "fragment", reason: { kind: "multiColumn" } } });
  }
);

it.each([
  { html: '<span data-peitho-slot="title" data-peitho-accepts="inline">Unmarked title</span>',
    error: "inline slots require boundary comments for fragment content" },
  { html: '<span data-peitho-slot="title" data-peitho-accepts="inline" data-peitho-frag="title:0">Title</span>',
    error: "inline slots require boundary comments instead of data-peitho-frag" },
  { html: '<div data-peitho-slot="body" data-peitho-accepts="blocks" '
    + 'data-peitho-frag="body:0"><span '
    + 'data-peitho-export-raster>Raster</span></div>',
    error: "data-peitho-export-raster must be on the element carrying data-peitho-frag" },
  { html: '<div data-peitho-export-raster>Raster</div>',
    error: "data-peitho-export-raster must be on the element carrying data-peitho-frag" },
  { html: '<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
      + '<table><tr><td>Table</td></tr></table></div>',
    error: "table fragment root must be the table element itself" },
  { html: '<div data-peitho-slot="body" data-peitho-accepts="blocks">'
      + '<table data-peitho-frag="body:0"><tr><td>One</td></tr></table>'
      + '<table data-peitho-frag="body:0"><tr><td>Two</td></tr></table></div>',
    error: "table fragment root must be the table element itself" }
])("enforces the Task 7 DOM-root contract: $error", async ({ html, error }) => {
  const browser = layout();
  const slide = fixture(html);
  // These rows describe IR tables; an injected table in text has no such record.
  if (html.includes("<table")) {
    document.getElementById("peitho-export-pages")!.textContent = JSON.stringify([
      { key: "intro", step: 3, slots: [{ name: "body", empty: false, tables: ["body:0"] }] }
    ]);
  }
  for (const image of slide.querySelectorAll("img")) browser.image(image, true);
  await expect(measureExport(document)).rejects.toThrow(error);
});

it.each(["p", "pre", "code-line"])("%s long tokens only receive absolute inline/block probes", async (shape) => {
  const browser = layout();
  const token = shape === "p" ? "Supercalifragilisticexpialidocious" : "=".repeat(50);
  const tag = shape === "p" ? "p" : "pre";
  const slide = fixture(`<${tag} data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">${
    shape === "code-line" ? `<span class="code-line">${token}</span>` : token
  }</${tag}>`);
  const paragraph = slide.querySelector(tag)!;
  browser.styles.set(paragraph, { whiteSpace: "pre-wrap", whiteSpaceCollapse: "preserve", overflowWrap: "anywhere" });
  const codeLine = paragraph.querySelector("span");
  if (codeLine) browser.styles.set(codeLine, { display: "inline-block" });
  const count = shape === "p" ? 1 : 3;
  const pitch = 29.6875;
  browser.boxes.set(paragraph, rect(110, 220, 300, count * pitch));
  browser.lines.set((codeLine ?? paragraph).firstChild!, Array.from({ length: count }, (_, index) =>
    rect(110, 222 + index * pitch, 300, 27)));
  const before = paragraph.innerHTML;
  expect(paragraphs(await measured())[0].linePitchPx).toBe(pitch);
  expect(browser.probeReads.map(({ align }) => align).sort()).toEqual(["bottom", "start-bottom", "top"]);
  expect(paragraph.innerHTML).toBe(before);
});

it("out-of-flow start probes precede leading brs", async () => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><br>text</p>`);
  const paragraph = slide.querySelector("p")!;
  const br = paragraph.querySelector("br")!;
  browser.probeBoxes.set(paragraph, { top: 220, bottom: 301 });
  browser.lines.set(br, [rect(110, 220, 0, 35)]);
  browser.lines.set(paragraph.lastChild!, [rect(110, 260.5, 100, 35)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ spaceBeforePx: 0, linePitchPx: 40.5 });
  expect(browser.probeReads.find(({ align }) => align === "top")?.next).toBe(br);
});

it("atomic-only text keeps its wrapped line count beside a trailing br", async () => {
  const browser = layout();
  const slide = fixture(`<pre data-peitho-slot="body" data-peitho-accepts="code" `
    + `data-peitho-frag="body:0"><span>wrapped text</span><br></pre>`);
  const pre = slide.querySelector("pre")!;
  const span = pre.querySelector("span")!;
  const br = pre.querySelector("br")!;
  browser.styles.set(span, { display: "inline-block" });
  browser.probeBoxes.set(pre, { top: 220, bottom: 301 });
  browser.lines.set(span.firstChild!, [rect(110, 223, 100, 35), rect(110, 263.5, 100, 35)]);
  browser.lines.set(br, [rect(210, 263.5, 0, 35)]);
  expect(paragraphs(await measured())[0].linePitchPx).toBe(40.5);
});

it.each([
  ["display", "inline-block"], ["position", "relative"], ["transform", "translateY(2px)"],
  ["verticalAlign", "top"], ["verticalAlign", "super"]
])("line grouping merges excluded glyphs within an ordinary line: %s %s", async (property, value) => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0">Normal<span>small</span></p>`);
  const paragraph = slide.querySelector("p")!;
  const span = paragraph.querySelector("span")!;
  browser.styles.set(span, { [property]: value });
  browser.lines.set(paragraph.firstChild!, [rect(110, 220, 80, 20)]);
  browser.lines.set(span.firstChild!, [rect(190, 225, 20, 8)]);
  browser.probeBoxes.set(paragraph, { top: 220, bottom: 260.5 });
  expect(paragraphs(await measured())[0].linePitchPx).toBe(40.5);
});

it.each([
  { name: "wrapped footnote", html: '漢字漢字漢字<sup>1</sup>', selector: "sup", height: 63.703125,
    property: "verticalAlign", value: "super", shifted: [rect(110, 254, 12, 16)] },
  { name: "wrapped atomic code", html: 'word <code>xxxxxxxx</code>', selector: "code", height: 59.375,
    property: "display", value: "inline-block", shifted: [rect(110, 251.6875, 120, 27)] },
  { name: "multiple shifted rects on the same new line", html: 'word <sup>1 2</sup>', selector: "sup", height: 59.375,
    property: "verticalAlign", value: "super", shifted: [rect(110, 254, 12, 16), rect(124, 254, 12, 16)] },
  { name: "same-line and wrapped atomic code", html: 'word <code>two lines</code>', selector: "code", height: 59.375,
    property: "display", value: "inline-block", shifted: [rect(180, 222, 40, 27), rect(110, 251.6875, 120, 27)] }
])("line count retains $name outside ordinary line groups", async ({ html, selector, height, property, value,
  shifted }) => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0">${html}</p>`);
  const paragraph = slide.querySelector("p")!;
  const inline = paragraph.querySelector(selector)!;
  browser.styles.set(inline, { [property]: value });
  browser.boxes.set(paragraph, rect(110, 220, 120, height));
  browser.lines.set(paragraph.firstChild!, [rect(110, 222, 120, 27)]);
  browser.lines.set(inline.firstChild!, shifted);
  expect(paragraphs(await measured())[0].linePitchPx).toBe(height / 2);
});

it.each([["columnCount", "1"], ["columnCount", "2"], ["columnWidth", "160px"]])(
  "rasterizes a multi-column paragraph container (%s: %s)", async (property, value) => {
    const browser = layout();
    const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>');
    const paragraph = slide.querySelector("p")!;
    const unchanged = unchangedProbeText(paragraph);
    browser.styles.set(paragraph, { [property]: value });
    expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
      reason: { kind: "fragment", reason: { kind: "multiColumn" } } });
    expect(Array.from(paragraph.querySelectorAll("span")).some(isProbe)).toBe(false);
    unchanged();
  }
);

it.each(["flex", "inline-flex", "grid", "inline-grid"])("direct %s text is rasterized before inserting probes",
  async (display) => {
  const browser = layout();
  const slide = fixture(`<h1 data-peitho-slot="title" data-peitho-accepts="blocks" `
    + `data-peitho-frag="title:0">Title</h1>`);
  const heading = slide.querySelector("h1")!;
  browser.styles.set(heading, { display });
  const before = heading.innerHTML;
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "flexOrGrid" } } });
  expect(heading.innerHTML).toBe(before);
});

it.each(["unrendered", "inverted"])("out-of-flow probes fail closed and clean up after %s geometry",
  async (mode) => {
  const browser = layout();
  const slide = fixture(`<pre data-peitho-slot="body" data-peitho-accepts="code" `
    + `data-peitho-frag="body:0">first\n</pre>`);
  const pre = slide.querySelector("pre")!;
  const text = pre.firstChild!;
  const before = pre.innerHTML;
  if (mode === "unrendered") {
    const original = vi.mocked(Element.prototype.getClientRects).getMockImplementation()!;
    vi.spyOn(Element.prototype, "getClientRects").mockImplementation(function (this: Element) {
      return isProbe(this) ? [] as unknown as DOMRectList : original.call(this);
    });
  }
  if (mode === "inverted") browser.probeBoxes.set(pre, { top: 250, bottom: 220 });
  const detail = mode === "unrendered" ? "measurement probe is not rendered" : "measurement probe end precedes start";
  await expect(measureExport(document)).rejects.toThrow(`export measurement page intro step 3 slot body fragment body:0: ${detail}`);
  expect(pre.innerHTML).toBe(before);
  expect(Array.from(pre.childNodes)).toEqual([text]);
  expect(text.nodeValue).toBe("first\n");
});

it.each([-0.003125, -1 / 32, -0.05, 0.003125])("cell origin subtraction treats %s as padding rounding only "
  + "within 1/32px", async (gap) => {
  const browser = layout();
  const slide = fixture(`<table data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><tr><td>text</td></tr></table>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const cell = slide.querySelector("td")!;
  browser.styles.set(cell, { paddingTop: "8.8px" });
  browser.boxes.set(cell, rect(110, 0, 200, 60));
  browser.probeBoxes.set(cell, { top: 8.8 + gap, bottom: 49.3 + gap });
  const content = (await measured()).pages[0].slots[0].fragments[0].content;
  if (gap <= -1 / 32) {
    // Rust rejects a negative first-line gap outside the rounding interval.
    expect(content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "textLeavingCell" } } });
  } else expect(content).toMatchObject({ rows: [{ cells: [{ paragraphs: [{
    spaceBeforePx: expect.closeTo(gap < 0 ? 0 : gap, 8), linePitchPx: expect.closeTo(40.5, 8)
  }] }] }] });
});

it.each([
  { name: "mixed fonts", html: 'aaa <code>x</code> bbbb', top: 220, span: 81, count: 2, height: 81 },
  { name: "code only", html: '<code>npm install</code>', top: 220, span: 40.5, count: 1, height: 200 },
  { name: "br then code", html: 'Run:<br><code>cmd</code>', top: 220, span: 81, count: 2, height: 200 },
  { name: "tall inline", html: 'aaa <span>tall</span> bbbb', top: 220, span: 121.5, count: 3, height: 121.5 },
  { name: "tight line height", html: 'three lines', top: 220, span: 126, count: 3, height: 200 }
])("line probes measure $name independently of stretched boxes and "
  + "font metrics", async ({ html, top, span, count, height }) => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0">${html}</p>`);
  const paragraph = slide.querySelector("p")!;
  browser.boxes.set(paragraph, rect(110, 220, 320, height));
  browser.styles.set(paragraph, { fontFamily: "Helvetica", fontSize: "30px", lineHeight: "40.5px" });
  if (paragraph.querySelector("code")) browser.styles.set(paragraph.querySelector("code")!, {
    fontFamily: "Menlo", fontSize: "25.5px" });
  if (paragraph.querySelector("span")) browser.styles.set(paragraph.querySelector("span")!, { fontSize: "60px" });
  browser.probeBoxes.set(paragraph, { top, bottom: top + span });
  const glyphs = Array.from({ length: count }, (_, index) => rect(110, 224 + index * span / count, 100, 35));
  for (const node of Array.from(paragraph.childNodes)) {
    if (node.nodeType === Node.TEXT_NODE) browser.lines.set(node, glyphs);
    else if ((node as Element).matches("br")) browser.lines.set(node, [glyphs[0]]);
    else browser.lines.set(node.firstChild!, [glyphs[0]]);
  }
  expect(paragraphs(await measured())[0]).toMatchObject({ spaceBeforePx: 0, linePitchPx: span / count });
  expect(browser.probeReads.map(({ align }) => align).sort()).toEqual(["bottom", "start-bottom", "top"]);
});

it("line probes measure a middle-aligned collapsed-border cell against the padding origin", async () => {
  const browser = layout();
  const slide = fixture(`<table data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><tr><td>one</td><td>three</td></tr>`
    + `</table>`);
  const [one, three] = slide.querySelectorAll("td");
  for (const cell of [one, three]) {
    browser.boxes.set(cell, rect(110, 468.5, 200, 138.5));
    browser.styles.set(cell, { paddingTop: "10px", paddingLeft: "8px", borderTopWidth: "2px",
      borderLeftWidth: "2px", verticalAlign: "middle" });
  }
  browser.boxes.set(three, rect(310, 468.5, 200, 138.5));
  browser.probeBoxes.set(one, { top: 523.5, bottom: 564 });
  browser.probeBoxes.set(three, { top: 483, bottom: 604.5 });
  browser.lines.set(three.firstChild!, [rect(310, 485, 100, 35), rect(310, 525.5, 100, 35), rect(310, 566, 100, 35)]);
  const content = (await measured()).pages[0].slots[0].fragments[0].content;
  expect(content).toMatchObject({ rows: [{ cells: [
    { paragraphs: [{ spaceBeforePx: 45, marginLeftPx: 2, linePitchPx: 40.5 }] },
    { paragraphs: [{ spaceBeforePx: 4.5, linePitchPx: 40.5 }] }
  ] }] });
});

it.each(["flex", "grid"])("line probes locate a %s-centered title inside a fixed-height box", async (display) => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" `
    + `data-peitho-accepts="inline"><!--peitho-frag `
    + `title:0-->Title<!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const heading = slide.querySelector("h1")!;
  const slot = slide.querySelector("span")!;
  browser.styles.set(heading, { display, alignItems: "center", lineHeight: "58.8px" });
  browser.styles.set(slot, { fontFamily: "Helvetica", fontSize: "56px", lineHeight: "58.8px" });
  browser.boxes.set(heading, rect(120, 248, 800, 200));
  browser.probeBoxes.set(slot, { top: 318.6015, bottom: 377.3985 });
  browser.lines.set(slot.firstChild!, [rect(140, 320, 160, 66)]);
  browser.lines.set(slot.childNodes[1], [rect(140, 320, 160, 66)]);
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.rect!.y).toBeCloseTo(118.6015, 8);
  expect(fragment.rect!.h).toBeCloseTo(58.797, 8);
  expect(fragment.content).toMatchObject({ paragraphs: [{ spaceBeforePx: 0, linePitchPx: expect.closeTo(58.797,
    8) }] });
});

it("line probes measure only the anonymous text before a nested list", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="list"><li `
    + `data-peitho-frag="body:0">Parent<ul><li>Child</li></ul></li></ul>`);
  const [parent, child] = slide.querySelectorAll("li");
  browser.boxes.set(parent, rect(110, 220, 320, 200));
  browser.boxes.set(child, rect(150, 260.5, 280, 40.5));
  browser.probeBoxes.set(parent, { top: 220, bottom: 260.5 });
  browser.lines.set(parent.firstChild!, [rect(110, 223, 100, 35)]);
  browser.probeBoxes.set(child, { top: 260.5, bottom: 301 });
  expect(paragraphs(await measured())).toMatchObject([
    { linePitchPx: 40.5, spaceBeforePx: 0 }, { linePitchPx: 40.5, spaceBeforePx: 0 }
  ]);
});

it.each([
  { tag: "p", html: '  Text<br><br>  ' },
  { tag: "p", html: '<sup>1</sup> text' },
  { tag: "p", html: 'Text<sup style="position:relative">1</sup>' },
  { tag: "p", html: '<br>Text<code>last</code>' },
  { tag: "pre", html: '<code><span>first\n</span><span>\nlast\n\n</span></code>' }
])("element probes are first/last children of $tag ($html)", async ({ tag, html }) => {
  const browser = layout();
  const slide = fixture(`<${tag} data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0">${html}</${tag}>`);
  const paragraph = slide.querySelector(tag)!;
  const before = paragraph.innerHTML;
  const children = Array.from(paragraph.childNodes);
  const unchanged = unchangedProbeText(paragraph);
  await measured();
  expect(browser.probeReads).toHaveLength(3);
  expect(browser.probeReads.every(({ parent }) => parent === paragraph)).toBe(true);
  expect(browser.probeReads.find(({ align }) => align === "top"))
    .toMatchObject({ previous: null, next: children[0] });
  expect(browser.probeReads.find(({ align }) => align === "bottom"))
    .toMatchObject({ previous: children.at(-1), next: null });
  expect(paragraph.innerHTML).toBe(before);
  unchanged();
});

it("anonymous and continuation probes use the li's direct-child segment edges", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="list"><li data-peitho-frag="body:0">`
    + `<code>Parent</code><ul><li>child</li></ul><span>Continue</span><div><p>block</p></div>tail</li></ul>`);
  const item = slide.querySelector("li")!;
  const [code, list, span, block, tail] = Array.from(item.childNodes);
  const unchanged = unchangedProbeText(item);
  await measured();
  const reads = browser.probeReads.filter(({ parent }) => parent === item);
  expect(reads.filter(({ align }) => align === "top")).toMatchObject([
    { previous: null, next: code }, { previous: list, next: span }, { previous: block, next: tail }
  ]);
  expect(reads.filter(({ align }) => align === "bottom")).toMatchObject([
    { previous: code, next: list }, { previous: span, next: block }, { previous: tail, next: null }
  ]);
  unchanged();
});

it("Range probes are direct slot children immediately inside their boundary comments", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">Outside `
    + `<!--peitho-frag title:0-->  a <code>b</code><!--peitho-frag title:1-->next<!--peitho-frag--> after</span></h1>`);
  const slot = slide.querySelector("span")!;
  const comments = Array.from(slot.childNodes).filter((node) => node.nodeType === Node.COMMENT_NODE);
  const unchanged = unchangedProbeText(slot);
  await measured();
  expect(browser.probeReads.every(({ parent }) => parent === slot)).toBe(true);
  expect(browser.probeReads.filter(({ align }) => align === "top").map(({ previous }) => previous))
    .toEqual([comments[0], comments[1]]);
  expect(browser.probeReads.filter(({ align }) => align === "bottom").map(({ next }) => next))
    .toEqual([comments[1], comments[2]]);
  unchanged();
});

it.each(["start", "end", "both"])("rejects a nested Range %s boundary with fragment identity", async (nested) => {
  layout();
  const start = '<!--peitho-frag title:0-->';
  const end = '<!--peitho-frag-->';
  const html = nested === "start" ? `<b>${start}Title</b>${end}`
    : nested === "end" ? `${start}<b>Title${end}</b>` : `<b>${start}Title${end}</b>`;
  fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">${html}</span></h1>`);
  await expect(measureExport(document)).rejects.toThrow("export measurement page intro step 3 slot title fragment title:0: "
    + "Range fragment boundaries must be direct children of the slot element");
});

it.each([
  { tag: "p", html: 'Text<br>', count: 1 },
  { tag: "p", html: 'Text<br><br>', count: 2 },
  { tag: "p", html: 'Text<br><br><br>', count: 3 },
  { tag: "pre", html: '<code>a\n</code>', count: 1 },
  { tag: "pre", html: '<code>a\n\n</code>', count: 2 },
  { tag: "pre", html: 'Text<br>\n', count: 2 },
  { tag: "pre", html: '<code><span>a\n\n</span></code>', count: 2 }
])("container-end probes include blank final lines ($html)", async ({ tag, html, count }) => {
  const browser = layout();
  const slide = fixture(`<${tag} data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0">${html}</${tag}>`);
  const paragraph = slide.querySelector(tag)!;
  const pitch = 29.6875;
  browser.boxes.set(paragraph, rect(110, 220, 200, count * pitch));
  const glyphs = Array.from({ length: count }, (_, index) => rect(110, 222 + index * pitch, 100, 27));
  for (const { node, data } of textNodes(paragraph)) browser.lines.set(node,
    data === "\n" ? [glyphs.at(-1)!] : data.includes("\n") ? glyphs : [glyphs[0]]);
  for (const [index, br] of Array.from(paragraph.querySelectorAll("br")).entries()) {
    browser.lines.set(br, [glyphs[Math.min(index, count - 1)]]);
  }
  const unchanged = unchangedProbeText(paragraph);
  const original = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    if (this.getAttribute("data-peitho-measure-probe") === "end") {
      // Chrome's END static position leads a blank line at its top unless it is at the container end.
      const atEnd = this.parentElement === paragraph && this.nextSibling === null;
      return rect(110, 220 + (count - (atEnd ? 0 : 1)) * pitch, 0, 0);
    }
    return original.call(this);
  });
  expect(paragraphs(await measured())[0].linePitchPx).toBe(pitch);
  expect(browser.probeReads.find(({ align }) => align === "top")?.parent).toBe(paragraph);
  unchanged();
});

it("line probes count wrapped superscript-only text without guessing one line", async () => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><sup>first next</sup></p>`);
  const paragraph = slide.querySelector("p")!;
  const sup = paragraph.querySelector("sup")!;
  browser.styles.set(sup, { verticalAlign: "super" });
  browser.probeBoxes.set(paragraph, { top: 220, bottom: 301 });
  browser.lines.set(sup.firstChild!, [rect(110, 220, 100, 12), rect(110, 260.5, 100, 12)]);
  expect(paragraphs(await measured())[0].linePitchPx).toBe(40.5);
});

it("classifies nonempty text without any glyph or box paint as hidden and preserves the DOM", async () => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
  const paragraph = slide.querySelector("p")!;
  browser.lines.set(paragraph.firstChild!, []);
  const before = paragraph.innerHTML;
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "hidden" });
  expect(paragraph.innerHTML).toBe(before);
});

it.each(["li", "td", "h1"])("empty %s paragraphs never read probes", async (tag) => {
  const browser = layout();
  const html = tag === "li" ? '<ul><li data-peitho-frag="body:0"></li></ul>'
    : tag === "td" ? '<table data-peitho-frag="body:0"><tr><td></td></tr></table>'
      : '<h1 data-peitho-frag="body:0"></h1>';
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">${html}</div>`);
  const before = slide.innerHTML;
  await measured();
  expect(browser.probeReads).toEqual([]);
  expect(slide.innerHTML).toBe(before);
});

it.each(["root", "scroll", "read"])("line probes leave text intact and remove probes after a %s "
  + "failure", async (mode) => {
  layout();
  const slide = fixture(`<pre data-peitho-slot="body" data-peitho-accepts="code" `
    + `data-peitho-frag="body:0">first\n</pre>`);
  const pre = slide.querySelector("pre")!;
  const text = pre.firstChild!;
  const before = pre.innerHTML;
  const hasProbes = (): boolean => Array.from(pre.querySelectorAll("span")).some(isProbe);
  if (mode === "root") Object.defineProperty(pre, "getBoundingClientRect", {
    configurable: true, value: () => rect(110, 220, 200, hasProbes() ? 31 : 30)
  });
  if (mode === "scroll") Object.defineProperty(slide, "scrollHeight", { configurable: true, get: () =>
    hasProbes() ? 721 : 720 });
  if (mode === "read") {
    const original = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      if (isProbe(this) && (this as HTMLElement).style.display === "block") throw new Error("probe read failed");
      return original.call(this);
    });
  }
  await expect(measureExport(document)).rejects.toThrow(mode === "read" ? /fragment body:0: probe read failed/
    : /^export measurement page intro step 3 slot body fragment body:0: measurement probe changed layout/);
  expect(pre.innerHTML).toBe(before);
  expect(pre.childNodes).toHaveLength(1);
  expect(pre.firstChild).toBe(text);
  expect(text.nodeValue).toBe("first\n");
});

it.each(["code", "break", "nested"])("line probes reproduces the measured %s list without font-derived "
  + "gaps", async (shape) => {
  const browser = layout();
  const html = shape === "nested" ? 'Parent text<ul><li><code>child</code></li><li>child2</li></ul>'
    : shape === "break" ? 'Run:<br><code>cmd</code>' : '<code>npm install</code>';
  const next = shape === "nested" ? "" : '<li data-peitho-frag="body:0">next item</li>';
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="list"><li `
    + `data-peitho-frag="body:0">${html}</li>${next}</ul>`);
  const items = Array.from(slide.querySelectorAll("li"));
  const height = shape === "break" ? 81 : shape === "nested" ? 121.5 : 40.5;
  browser.boxes.set(items[0], rect(110, 220, 320, height));
  for (const item of items) browser.styles.set(item, { fontSize: "30px", lineHeight: "40.5px" });
  browser.styles.set(slide.querySelector("code")!, { fontFamily: "Menlo", fontSize: "25.5px" });
  if (shape === "nested") {
    browser.probeBoxes.set(items[0], { top: 220, bottom: 260.5 });
    browser.boxes.set(items[0].querySelector("ul")!, rect(150, 260.5, 280, 81));
    browser.boxes.set(items[1], rect(150, 260.5, 280, 40.5));
    browser.boxes.set(items[2], rect(150, 301, 280, 40.5));
    browser.lines.set(items[0].firstChild!, [rect(110, 223.25, 100, 34)]);
    browser.lines.set(slide.querySelector("code")!.firstChild!, [rect(150, 265.25, 100, 34)]);
    browser.lines.set(items[2].firstChild!, [rect(150, 304.25, 100, 34)]);
  } else {
    browser.boxes.set(items[1], rect(110, 220 + height, 320, 40.5));
    browser.lines.set(slide.querySelector("code")!.firstChild!, [rect(110, shape === "break" ? 264.5 : 224, 100, 34)]);
    browser.lines.set(items[1].firstChild!, [rect(110, shape === "break" ? 303.5 : 263, 100, 34)]);
    if (shape === "break") {
      browser.lines.set(items[0].firstChild!, [rect(110, 220, 100, 39)]);
      browser.lines.set(items[0].querySelector("br")!, [rect(170, 220, 0, 39)]);
    }
  }
  expect(paragraphs(await measured()).map(({ spaceBeforePx, linePitchPx }) => ({ spaceBeforePx, linePitchPx })))
    .toEqual(items.map(() => ({ spaceBeforePx: 0, linePitchPx: 40.5 })));
});

it("divides the probed line extent by glyph line count", async () => {
  const browser = layout();
  const slide = fixture(`<blockquote data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><p>two `
    + `lines</p><p>Next</p></blockquote>`);
  const [first, next] = slide.querySelectorAll("p");
  browser.boxes.set(first, rect(110, 220, 320, 104));
  browser.styles.set(first, { borderTopWidth: "2px", paddingTop: "5px", borderBottomWidth: "2px",
    paddingBottom: "5px" });
  browser.lines.set(first.firstChild!, [rect(110, 223, 100, 35), rect(110, 267, 100, 37)]);
  browser.boxes.set(next, rect(110, 317, 320, 30));
  expect(paragraphs(await measured())).toMatchObject([
    { spaceBeforePx: 7, linePitchPx: 45 }, { spaceBeforePx: 0, linePitchPx: 30 }
  ]);
});

it.each([-0.003125, -0.25, -0.95, -1])("rasterizes the exact negative CSS gap %s", async (gap) => {
  const browser = layout();
  const slide = fixture(`<blockquote data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><p>First</p><p>Next</p></blockquote>`);
  const [first, next] = slide.querySelectorAll("p");
  browser.boxes.set(first, rect(110, 220, 200, 30));
  browser.boxes.set(next, rect(110, 250 + gap, 200, 30));
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "nonStackedParagraphs" } } });
});

it.each([-0.003125, -0.4, -10])("rasterizes the exact negative first offset %s", async gap => {
  const browser = layout();
  const slide = fixture(`<blockquote data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><p>Text</p></blockquote>`);
  browser.boxes.set(slide.querySelector("p")!, rect(109.6, 220 + gap, 200, 30));
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "firstParagraphAboveBox" } } });
});

it.each([0, 0.003125, 7])("preserves negative left margins with a nonnegative first offset %s", async gap => {
  const browser = layout();
  const slide = fixture(`<blockquote data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><p>Text</p></blockquote>`);
  browser.boxes.set(slide.querySelector("p")!, rect(109.6, 220 + gap, 200, 30));
  expect(paragraphs(await measured())[0]).toMatchObject({ marginLeftPx: expect.closeTo(-0.4, 8),
    spaceBeforePx: expect.closeTo(gap, 8) });
});

it.each(["blockquote", "li"])("rasterizes only the %s whose first paragraph starts above its box", async root => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + (root === "li" ? "<ul>" : "")
    + `<${root} data-peitho-frag="body:0"><p>First</p><p>Next</p></${root}>`
    + (root === "li" ? "</ul>" : "")
    + '<p data-peitho-frag="body:1">Editable</p></div>');
  const [first, next] = slide.querySelectorAll(`${root} > p`);
  browser.boxes.set(first, rect(110, 210, 200, 30));
  browser.boxes.set(next, rect(110, 250, 200, 30));
  const fragments = (await measured()).pages[0].slots[0].fragments;
  expect(fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "firstParagraphAboveBox" } } });
  expect(fragments[1].content.kind).toBe("text");
  expect(document.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it("compares the first line with the union of its fragment's roots", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"><ul>'
    + '<li data-peitho-frag="body:0"><p>First</p></li><li data-peitho-frag="body:0">Next</li></ul></div>');
  const [first, next] = slide.querySelectorAll("li");
  browser.boxes.set(first, rect(110, 230, 200, 30));
  browser.boxes.set(first.querySelector("p")!, rect(110, 220, 200, 30));
  browser.boxes.set(next, rect(110, 215, 200, 65));
  browser.probeBoxes.set(next.firstChild!, { top: 260, bottom: 280 });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.rect?.y).toBe(215 - slide.getBoundingClientRect().top);
  expect(fragment.content).toMatchObject({ kind: "text", paragraphs: [{ spaceBeforePx: 5 }, { spaceBeforePx: 10 }] });
});

it("rasterizes an inline slot when a fragment's first line starts above its reported range box", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>');
  const slot = slide.querySelector("span")!;
  // A zero-height range retains its own top instead of adopting the probed extent.
  browser.lines.set(slot.childNodes[0], [rect(110, 221, 100, 0), rect(110, 222, 100, 0)]);
  browser.lines.set(slot.childNodes[1], [rect(110, 220, 100, 30)]);
  const result = (await measured()).pages[0].slots[0];
  expect(result.raster?.reasons).toEqual([{ fragment: "title:0", reason: { kind: "firstParagraphAboveBox" } }]);
  expect(result.fragments.map(fragment => fragment.content.kind)).toEqual(["slotRaster", "slotRaster"]);
});

it("compares inline text with its final line-box rect instead of its glyph rect", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>');
  const slot = slide.querySelector("span")!;
  browser.lines.set(slot.childNodes[0], [rect(110, 221, 100, 28)]);
  const fragments = (await measured()).pages[0].slots[0].fragments;
  expect(fragments.map(fragment => fragment.content.kind)).toEqual(["text", "text"]);
  expect(fragments[0].content).toMatchObject({ paragraphs: [{ spaceBeforePx: 0 }] });
  expect(fragments[0].rect?.y).toBe(220 - slide.getBoundingClientRect().top);
});

it.each([-0.95, -1, 0.02])("classifies the probe gap for anonymous text after a block (%s)", async (gap) => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="list"><li `
    + `data-peitho-frag="body:0"><p>Lead</p>After block</li></ul>`);
  const item = slide.querySelector("li")!;
  browser.boxes.set(item.querySelector("p")!, rect(110, 220, 200, 40.5));
  browser.probeBoxes.set(item.lastChild!, { top: 260.5 + gap, bottom: 301 + gap });
  const result = await measured();
  if (gap < 0) expect(result.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "nonStackedParagraphs" } } });
  else expect(paragraphs(result)[1].spaceBeforePx).toBeCloseTo(gap, 8);
});

it("line probes gives a nested-list-only item zero height", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="list"><li `
    + `data-peitho-frag="body:0"><ul><li>Child</li></ul></li></ul>`);
  for (const item of slide.querySelectorAll("li")) {
    browser.boxes.set(item, rect(110, 220, 200, 40.5));
    browser.styles.set(item, { lineHeight: "40.5px" });
  }
  expect(paragraphs(await measured())).toMatchObject([
    { runs: [], spaceBeforePx: 0, linePitchPx: 40.5 }, { spaceBeforePx: 0, linePitchPx: 40.5 }
  ]);
});

it("rasterizes an exact negative child margin after a zero-height parent", async () => {
  const browser = layout();
  const slide = fixture(`<ul data-peitho-slot="body" data-peitho-accepts="list"><li `
    + `data-peitho-frag="body:0"><ul><li>Child</li></ul></li></ul>`);
  const [parent, child] = slide.querySelectorAll("li");
  browser.boxes.set(parent, rect(110, 220, 200, 40.5));
  browser.boxes.set(child, rect(150, 219.75, 160, 40.5));
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "nonStackedParagraphs" } } });
});

it("measurement context identifies page, slot and fragment exactly once", async () => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:7">Text</p>`);
  browser.styles.set(slide.querySelector("p")!, { color: "invalid-color" });
  await expect(measureExport(document)).rejects.toThrow(
    /^export measurement page intro step 3 slot body fragment body:7: Unable to normalize/);
});

it("measurement context identifies a slot-level error", async () => {
  layout(); fixture('<div data-peitho-slot="body" data-peitho-accepts="unknown"></div>');
  await expect(measureExport(document)).rejects.toThrow(/^export measurement page intro step 3 slot body: /);
});

it("measurement context identifies a page-level pseudo error", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::after": { ...numberStyle, color: "invalid-color" } });
  await expect(measureExport(document)).rejects.toThrow(/^export measurement page intro step 3: Unable to normalize/);
});

it("page matching errors include the page identity only once", async () => {
  layout();
  const page = { key: "intro", step: 3 };
  const slide = fixture("", [page, page]);
  slide.after(slide.cloneNode(true));
  await expect(measureExport(document)).rejects.toThrow(
    "export measurement page intro step 3: expected one slide section, found 2"
  );
});

it("picture errors include the fragment identity only once", async () => {
  const browser = layout();
  const slide = fixture('<img data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  browser.image(slide.querySelector("img")!, true);
  await expect(measureExport(document)).rejects.toThrow(
    "export measurement page intro step 3 slot image fragment image:0: picture img is missing src"
  );
});

it.each(["blocks", "inline"])("boxless %s slots retain their ancestor frame on later pages", async (accepts) => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="footnotes" data-peitho-accepts="${accepts}"></span></h1>`);
  browser.boxes.set(slide, rect(0, 720, 1280, 720));
  browser.boxes.set(slide.querySelector("h1")!, rect(20, 750, 1000, 60));
  const slot = slide.querySelector("span")!;
  browser.boxes.set(slot, rect(0, 0, 0, 0));
  browser.styles.set(slot, { display: "none" });
  expect((await measured()).pages[0].slots[0].frame).toEqual({ x: 20, y: 30, w: 1000, h: 60 });
});

it("uses the slide content box for a non-inline contents slot independently of its fragments", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<p data-peitho-frag="body:0">First</p><p data-peitho-frag="body:1">Second</p></div>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.styles.set(slide, { borderLeftWidth: "2px", borderTopWidth: "3px", paddingLeft: "20px",
    paddingRight: "40px", paddingTop: "30px", paddingBottom: "50px" });
  const root = slide.querySelector("div")!;
  browser.styles.set(root, { display: "contents" });
  browser.boxes.set(root, rect(0, 0, 0, 0));
  browser.boxes.set(root.children[0], rect(130, 240, 400, 30));
  browser.boxes.set(root.children[1], rect(150, 300, 500, 45));
  const slot = (await measured()).pages[0].slots[0];
  expect(slot.frame).toEqual({ x: 22, y: 33, w: 1218, h: 637 });
  expect(slot.fragments.map(({ rect }) => rect)).toEqual([
    { x: 30, y: 40, w: 400, h: 30 }, { x: 50, y: 100, w: 500, h: 45 }
  ]);
});

it.each(["image", "blocks"])("uses content-sized wrappers only for image slot frames (accepts=%s)", async (accepts) => {
  const browser = layout();
  const content = accepts === "image" ? '<img src="assets/image.png" loading="eager" data-peitho-frag="body:0">'
    : '<p data-peitho-frag="body:0">Text.</p>';
  const slide = fixture(`<div class="frame"><div data-peitho-slot="body" data-peitho-accepts="${accepts}">${content}</div></div>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const wrapper = slide.querySelector(".frame")!;
  browser.boxes.set(wrapper, rect(380.25, 580.125, 104.25, 104.25));
  browser.styles.set(wrapper, { display: "inline-block",
    borderLeftWidth: "2px", borderRightWidth: "2px", borderTopWidth: "2px", borderBottomWidth: "2px",
    paddingLeft: "18px", paddingRight: "18px", paddingTop: "18px", paddingBottom: "18px" });
  browser.probedWidths.set(wrapper, 1320);
  const slot = wrapper.firstElementChild!;
  browser.styles.set(slot, { display: "contents" });
  browser.boxes.set(slot, rect(0, 0, 0, 0));
  const fragment = slot.firstElementChild!;
  browser.boxes.set(fragment, rect(400.25, 600.125, 64.25, 64.25));
  if (fragment instanceof HTMLImageElement) browser.image(fragment, true);
  else browser.lines.set(fragment.firstChild!, [rect(400.25, 600.125, 64.25, 64.25)]);
  const append = vi.spyOn(wrapper, "append");
  const before = slide.innerHTML;
  expect((await measured()).pages[0].slots[0].frame).toEqual(accepts === "image"
    ? { x: 300.25, y: 400.125, w: 64.25, h: 64.25 }
    : { x: 0, y: 0, w: 1280, h: 720 });
  expect(append).toHaveBeenCalledTimes(accepts === "image" ? 0 : 1);
  expect(slide.innerHTML).toBe(before);
});

it.each([false, true])("measures a centred flex slot frame with stretch=%s", async (stretched) => {
  const browser = layout();
  const slide = fixture('<div class="fx-body"><div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<p data-peitho-frag="body:0">Text.</p></div></div>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const parent = slide.querySelector(".fx-body")!;
  browser.boxes.set(parent, rect(120, 230, 684, 200));
  browser.styles.set(parent, { display: "flex", flexDirection: "column", alignItems: "center",
    borderLeftWidth: "2px", borderRightWidth: "2px", borderTopWidth: "2px", borderBottomWidth: "2px",
    paddingLeft: "40px", paddingRight: "40px", paddingTop: "20px", paddingBottom: "20px" });
  const slot = parent.firstElementChild!;
  browser.boxes.set(slot, stretched ? rect(162, 252, 600, 60) : rect(362, 252, 100, 60));
  browser.probedWidths.set(slot, 600);
  const p = slot.firstElementChild!;
  browser.boxes.set(p, rect(362, 252, 100, 30));
  browser.lines.set(p.firstChild!, [rect(362, 252, 100, 30)]);
  const append = vi.spyOn(slot, "append");
  const before = slide.innerHTML;
  const result = (await measured()).pages[0].slots[0];
  expect(result.frame).toEqual({ x: 62, y: 52, w: 600, h: stretched ? 60 : 156 });
  expect(result.fragments[0].content).toMatchObject({
    paragraphs: [{ marginLeftPx: 200, marginRightPx: 300, softWrapped: false }]
  });
  expect(append).toHaveBeenCalledTimes(1);
  expect((append.mock.calls[0][0] as HTMLElement).style.width).toBe("1280px");
  expect(slide.innerHTML).toBe(before);
  expect(slide.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it("uses the parent frame for a content-sized heading around an inline slot and caches its decision", async () => {
  const browser = layout();
  const slide = fixture('<div class="fx"><h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->Title<!--peitho-frag--></span></h1></div>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const parent = slide.querySelector(".fx")!;
  browser.boxes.set(parent, rect(120, 230, 680, 200));
  browser.styles.set(parent, { display: "flex", flexDirection: "column", alignItems: "center",
    paddingLeft: "40px", paddingRight: "40px", paddingTop: "20px", paddingBottom: "20px" });
  const heading = parent.firstElementChild!;
  browser.boxes.set(heading, rect(360, 250, 100, 60));
  browser.probedWidths.set(heading, 600);
  const slot = heading.firstElementChild!;
  browser.boxes.set(slot, rect(360, 250, 100, 30));
  browser.lines.set(slot.firstChild!, [rect(360, 250, 100, 30)]);
  browser.lines.set(slot.childNodes[1], [rect(360, 250, 100, 30)]);
  browser.probeBoxes.set(slot, { top: 250, bottom: 280 });
  const headingAppend = vi.spyOn(heading, "append");
  const slotAppend = vi.spyOn(slot, "append");
  const before = slide.innerHTML;
  const result = (await measured()).pages[0].slots[0];
  expect(result.frame).toEqual({ x: 60, y: 50, w: 600, h: 160 });
  expect(result.fragments[0].content).toMatchObject({
    paragraphs: [{ marginLeftPx: 200, marginRightPx: 300, softWrapped: false }]
  });
  expect(headingAppend).toHaveBeenCalledTimes(1);
  expect((headingAppend.mock.calls[0][0] as HTMLElement).style.width).toBe("1280px");
  expect(slotAppend).not.toHaveBeenCalled();
  expect(slide.innerHTML).toBe(before);
  expect(slide.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it("walks two content-sized candidates using the definite slide content width", async () => {
  const browser = layout();
  const slide = fixture('<div class="frame"><div class="intrinsic"><div data-peitho-slot="body" '
    + 'data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Text.</p></div></div></div>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const parent = slide.querySelector(".frame")!;
  browser.boxes.set(parent, rect(120, 230, 680, 200));
  browser.styles.set(parent, { paddingLeft: "40px", paddingRight: "40px", paddingTop: "20px", paddingBottom: "20px" });
  const ancestor = parent.firstElementChild!;
  browser.boxes.set(ancestor, rect(260, 250, 300, 60));
  browser.probedWidths.set(ancestor, 600);
  const slot = ancestor.firstElementChild!;
  browser.boxes.set(slot, rect(360, 250, 100, 60));
  browser.probedWidths.set(slot, 300);
  const p = slot.firstElementChild!;
  browser.boxes.set(p, rect(360, 250, 100, 30));
  browser.lines.set(p.firstChild!, [rect(360, 250, 100, 30)]);
  const slotAppend = vi.spyOn(slot, "append");
  const ancestorAppend = vi.spyOn(ancestor, "append");
  const before = slide.innerHTML;
  const result = (await measured()).pages[0].slots[0];
  expect(result.frame).toEqual({ x: 60, y: 50, w: 600, h: 160 });
  expect(result.fragments[0].content).toMatchObject({
    paragraphs: [{ marginLeftPx: 200, marginRightPx: 300, softWrapped: false }]
  });
  expect(slotAppend).toHaveBeenCalledTimes(1);
  expect((slotAppend.mock.calls[0][0] as HTMLElement).style.width).toBe("1280px");
  expect(ancestorAppend).toHaveBeenCalledTimes(1);
  expect((ancestorAppend.mock.calls[0][0] as HTMLElement).style.width).toBe("1280px");
  expect(slide.innerHTML).toBe(before);
  expect(slide.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it("uses a definite slide-width probe below a boxless parent", async () => {
  const browser = layout();
  const slide = fixture('<div class="frame"><div class="boxless"><div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Text</p></div></div></div>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const frame = slide.querySelector(".frame")!;
  browser.boxes.set(frame, rect(120, 240, 600, 200));
  const boxless = slide.querySelector(".boxless")!;
  browser.styles.set(boxless, { display: "contents" });
  browser.boxes.set(boxless, rect(0, 0, 0, 0));
  const slot = boxless.firstElementChild!;
  browser.boxes.set(slot, rect(320, 240, 100, 30));
  browser.probedWidths.set(slot, 1280);
  const p = slot.firstElementChild!;
  browser.boxes.set(p, rect(320, 240, 100, 30));
  browser.lines.set(p.firstChild!, [rect(320, 240, 100, 20)]);
  const append = vi.spyOn(slot, "append");
  const result = (await measured()).pages[0].slots[0];
  expect(result.frame).toEqual({ x: 20, y: 40, w: 600, h: 200 });
  expect((append.mock.calls[0][0] as HTMLElement).style.width).toBe("1280px");
  expect(result.fragments[0].content).toMatchObject({ paragraphs: [{ marginLeftPx: 200, marginRightPx: 300 }] });
});

it("never inserts a slot width probe into a table cell", async () => {
  const browser = layout();
  const slide = fixture('<table><tbody><tr><td data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Text</p></td></tr></tbody></table>');
  const cell = slide.querySelector("td")!;
  const append = vi.spyOn(cell, "append");
  await measured();
  expect(append).not.toHaveBeenCalled();
});

it.each(["blocks", "inline"])("stops a content-sized %s frame chain at the slide without probing it", async (accepts) => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="${accepts}"></span></h1>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.styles.set(slide, { paddingLeft: "20px", paddingRight: "40px", paddingTop: "30px", paddingBottom: "50px" });
  browser.probedWidths.set(slide, 2000);
  const heading = slide.querySelector("h1")!;
  browser.boxes.set(heading, rect(220, 230, 200, 60));
  browser.probedWidths.set(heading, 1220);
  const slot = heading.firstElementChild!;
  browser.boxes.set(slot, rect(270, 230, 100, 30));
  browser.probedWidths.set(slot, 200);
  const append = vi.spyOn(slide, "append");
  expect((await measured()).pages[0].slots[0].frame).toEqual({ x: 20, y: 30, w: 1220, h: 640 });
  expect(append).not.toHaveBeenCalled();
  expect(slide.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it.each(["blocks", "inline"])("removes a %s frame's sizing probe when a geometry read throws", async (accepts) => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="${accepts}"></span></h1>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const candidate = slide.querySelector(accepts === "inline" ? "h1" : "span")!;
  const original = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  Object.defineProperty(candidate, "getBoundingClientRect", { configurable: true, value: () => {
    if (candidate.querySelector(":scope > [data-peitho-measure-probe=slot-frame]")) throw new Error("frame geometry failed");
    return original.call(candidate);
  } });
  const before = slide.innerHTML;
  await expect(measured()).rejects.toThrow("export measurement page intro step 3 slot title: frame geometry failed");
  expect(slide.innerHTML).toBe(before);
  expect(slide.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it("checks the layout guard after removing a slot-frame sizing probe", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"></div>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const slot = slide.firstElementChild!;
  const original = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  let changed = false;
  Object.defineProperty(slot, "getBoundingClientRect", { configurable: true, value: () => {
    changed ||= !!slot.querySelector(":scope > [data-peitho-measure-probe=slot-frame]");
    const box = original.call(slot);
    return rect(box.x, box.y, box.width, changed ? box.height + 1 : box.height);
  } });
  await expect(measured()).rejects.toThrow("export measurement page intro step 3 slot body: measurement probe changed layout");
  expect(slide.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it("retains the layout frame when a contents slot has only reveal-hidden fragments", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<p data-peitho-frag="body:0" data-reveal-hidden>Future</p></div>');
  browser.styles.set(slide.querySelector("div")!, { display: "contents" });
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  expect((await measured()).pages[0].slots[0]).toMatchObject({ frame: { x: 0, y: 0, w: 1280, h: 720 }, fragments: [] });
});

it("uses the ancestor content box for an auto-height image slot with an absolute inset image", async () => {
  const browser = layout();
  const slide = fixture('<div class="frame"><div class="slot-image" data-peitho-slot="image" '
    + 'data-peitho-accepts="image"><img src="assets/image.png" data-peitho-frag="image:0"></div></div>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const ancestor = slide.querySelector(".frame")!;
  browser.boxes.set(ancestor, rect(130, 240, 900, 200));
  browser.styles.set(ancestor, { position: "relative", borderLeftWidth: "2px", paddingLeft: "10px",
    paddingRight: "20px", paddingTop: "15px", paddingBottom: "25px" });
  browser.boxes.set(slide.querySelector(".slot-image")!, rect(142, 255, 868, 0));
  const image = slide.querySelector("img")!;
  browser.styles.set(image, { position: "absolute", inset: "0px" });
  browser.boxes.set(image, rect(132, 240, 898, 200));
  browser.image(image, true);
  const slot = (await measured()).pages[0].slots[0];
  expect(slot.frame).toEqual({ x: 42, y: 55, w: 868, h: 160 });
  expect(slot.fragments[0].rect).toEqual({ x: 32, y: 40, w: 898, h: 200 });
});

it.each(["blocks", "inline"])("skips zero-extent boxes and content boxes for a %s slot", async (accepts) => {
  const browser = layout();
  const slide = fixture(`<div class="zero-content"><div class="zero-height"><div class="zero-width">
    <div data-peitho-slot="body" data-peitho-accepts="${accepts}"></div></div></div></div>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.styles.set(slide, { paddingLeft: "20px", paddingTop: "30px", paddingRight: "40px", paddingBottom: "50px" });
  const contentless = slide.querySelector(".zero-content")!;
  browser.boxes.set(contentless, rect(120, 230, 20, 30));
  browser.styles.set(contentless, { paddingLeft: "20px" });
  browser.boxes.set(slide.querySelector(".zero-height")!, rect(120, 230, 100, 0));
  browser.boxes.set(slide.querySelector(".zero-width")!, rect(120, 230, 0, 30));
  browser.boxes.set(slide.querySelector("[data-peitho-slot]")!, rect(120, 230, 100, 0));
  expect((await measured()).pages[0].slots[0].frame).toEqual({ x: 20, y: 30, w: 1220, h: 640 });
});

it.each([[0, 720], [1280, 0], [0, 0]])("rejects a last-resort slide box with extent %s by %s", async (w, h) => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"></div>');
  browser.boxes.set(slide, rect(100, 200, w, h));
  browser.boxes.set(slide.firstElementChild!, rect(100, 200, 100, 0));
  await expect(measured()).rejects.toThrow(/slot body: Slot has no frame ancestor inside its slide/);
});

it.each(["blocks", "inline"])("walks nested contents ancestors for a %s contents slot", async (accepts) => {
  const browser = layout();
  const content = accepts === "inline" ? "<!--peitho-frag body:0--><!--peitho-frag-->"
    : '<p data-peitho-frag="body:0"></p>';
  const slide = fixture(`<div class="wrapper"><h1><span class="contents"><span data-peitho-slot="body"
    data-peitho-accepts="${accepts}">${content}</span></span></h1></div>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const wrapper = slide.querySelector(".wrapper")!;
  browser.boxes.set(wrapper, rect(130, 240, 900, 200));
  browser.styles.set(wrapper, { borderLeftWidth: "2px", paddingLeft: "10px", paddingTop: "15px",
    paddingRight: "20px", paddingBottom: "25px" });
  for (const element of slide.querySelectorAll("h1,span")) {
    browser.styles.set(element, { display: "contents" });
    browser.boxes.set(element, rect(0, 0, 0, 0));
  }
  expect((await measured()).pages[0].slots[0].frame).toEqual({ x: 42, y: 55, w: 868, h: 160 });
});

it("uses the block content box for an inline contents slot without testing the span's box", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->Title<!--peitho-frag--></span></h1>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.boxes.set(slide.querySelector("h1")!, rect(120, 230, 1000, 60));
  browser.styles.set(slide.querySelector("h1")!, { paddingLeft: "11px", paddingRight: "13px", paddingTop: "5px" });
  const span = slide.querySelector("span")!;
  browser.styles.set(span, { display: "contents" });
  browser.boxes.set(span, rect(0, 0, 0, 0));
  browser.lines.set(span.firstChild!, [rect(140, 235, 120, 30)]);
  browser.lines.set(span.childNodes[1], [rect(140, 235, 120, 30)]);
  browser.probeBoxes.set(span, { top: 235, bottom: 265 });
  const slot = (await measured()).pages[0].slots[0];
  expect(slot.frame).toEqual({ x: 31, y: 35, w: 976, h: 55 });
  expect(slot.fragments[0].rect).toEqual({ x: 40, y: 35, w: 120, h: 30 });
});

it("uses null for a fragment root that generates no box", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<blockquote data-peitho-frag="body:0"></blockquote></div>');
  const quote = slide.querySelector("blockquote")!;
  browser.styles.set(quote, { display: "contents" });
  // A bounding-rect stub cannot stand in for the browser's box existence check.
  browser.boxes.set(quote, rect(110, 220, 200, 30));
  expect((await measured()).pages[0].slots[0].fragments[0].rect).toBeNull();
});

it.each(["none", "hidden", "transparent"])(
  "a null-rect fragment transfers no box or decoration paint: %s", async (reason) => {
    const browser = layout();
    const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
      + '<blockquote data-peitho-frag="body:0"><p></p></blockquote></div>');
    const quote = slide.querySelector<HTMLElement>("blockquote")!;
    const child = quote.querySelector("p")!;
    browser.styles.set(quote, {
      backgroundColor: "rgb(255, 255, 0)", borderLeftStyle: "solid", borderLeftWidth: "3px",
      ...(reason === "contents" || reason === "none" ? { display: reason } : {}),
      ...(reason === "hidden" ? { visibility: "hidden" } : {}),
      ...(reason === "transparent" ? { opacity: "0" } : {})
    });
    browser.styles.set(child, { backgroundColor: "rgb(255, 255, 0)", ...(reason === "hidden" ? { visibility: "hidden" } : {}) });
    if (reason.startsWith("zero-")) browser.boxes.set(quote,
      rect(110, 220, reason === "zero-width" ? 0 : 200, reason === "zero-height" ? 0 : 30));
    const api = await captureApi();
    const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(result.pages[0].slots[0].fragments[0]).toMatchObject({ rect: null,
      box: { fill: null, border: null, radiusPx: 0, ownership: "shape" }, decorations: [] });
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    expect(quote.style.backgroundColor).not.toBe("transparent");
    expect(quote.style.borderLeftColor).not.toBe("transparent");
    expect(child.style.backgroundColor).not.toBe("transparent");
  });

it("refuses raster isolation for a fragment without a measured box", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<div data-peitho-frag="body:0" data-peitho-export-raster></div></div>');
  browser.styles.set(slide.querySelector("[data-peitho-frag]")!, { display: "none" });
  const api = await captureApi();
  const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(result.pages[0].slots[0].fragments[0].rect).toBeNull();
  expect(() => api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }))
    .toThrow(/fragment body:0: no measured fragment/);
});

it.each(["", "https://x/?a|b", "mailto:a b@example.com?subject=x y", "tel:+1 234"])("reports the raw inline href verbatim: %s", async href => {
  layout(); fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" '
    + `data-peitho-frag="body:0"><a href="${href}">text</a></p>`);
  expect(paragraphs(await measured())[0].runs[0].href).toBe(href);
});

it("bounds inline highlight backgrounds at the paragraph block", async () => {
  const browser = layout();
  const slide = fixture('<span class="layout"><p data-peitho-slot="body" '
    + 'data-peitho-accepts="blocks" data-peitho-frag="body:0">Plain '
    + '<code>highlight</code></p></span>');
  browser.styles.set(slide.querySelector(".layout")!, { display: "inline", backgroundColor: "rgb(255, 255, 0)" });
  browser.styles.set(slide.querySelector("code")!, { backgroundColor: "rgb(255, 255, 0)" });
  expect(paragraphs(await measured())[0].runs.map(({ style }) => style.highlight)).toEqual([null, { r: 255,
    g: 255, b: 0, a: 1 }]);
});

it("groups joined list roots without renumbering identities and retains unsupported ordinals and jumps", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><ol start="32768">
    <li data-peitho-frag="body:0"><p>First.</p><p>More.</p><ul><li>Nested.</li></ul><p>After child.</p></li>
    <li data-peitho-frag="body:0">Second.</li>
    <li data-peitho-frag="body:2" value="42">Joined fragment.</li></ol>
    <ul><li data-peitho-frag="body:3"></li></ul></div>`);
  stackParagraphs(browser, slide.querySelectorAll("li > p, li:not(:has(p, ul, ol))"));
  const result = await measured();
  expect(result.pages[0].slots[0].fragments.map(({ id }) => id)).toEqual(["body:0", "body:2", "body:3"]);
  expect(paragraphs(result).map((paragraph) => ({ level: paragraph.level, list: paragraph.list }))).toEqual([
    { level: 0, list: { marker: markerPaint("none"), start: null, continuation: false, hangingPx: 0 } },
    { level: 0, list: { marker: markerPaint("none"), start: null, continuation: true, hangingPx: 0 } },
    { level: 1, list: { marker: markerPaint("disc"), start: null, continuation: false, hangingPx: 0 } },
    { level: 0, list: { marker: markerPaint("none"), start: null, continuation: true, hangingPx: 0 } },
    { level: 0, list: { marker: markerPaint("none"), start: null, continuation: false, hangingPx: 0 } }
  ]);
  expect(paragraphs(result, 1)[0].list).toEqual({ marker: markerPaint("none"), start: null, continuation: false, hangingPx: 0 });
  expect(paragraphs(result, 2)).toMatchObject([{ linePitchPx: 30, runs: [], list: { continuation: false } }]);
});

it.each(["ul", "ol"])("reports the %s marker's hanging room even for a single-level "
  + "fragment at the text edge", async (tag) => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><${tag}>
    <li data-peitho-frag="body:0">First</li><li data-peitho-frag="body:0">Second</li></${tag}></div>`);
  const list = slide.querySelector(tag)!;
  browser.styles.set(list, { paddingLeft: "28.5px", paddingInlineStart: "28.5px" });
  Array.from(list.children).forEach((item, index) => browser.boxes.set(item, rect(138.5, 220 + index * 30, 200, 30)));
  expect(paragraphs(await measured())).toMatchObject([
    { level: 0, marginLeftPx: 28.5, list: { hangingPx: 28.5, continuation: false } },
    { level: 0, marginLeftPx: 28.5, list: { hangingPx: 28.5, continuation: false } }
  ]);
});

it("repeats the owning list's hanging room for continuations before and after a nested list", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><ol>
    <li data-peitho-frag="body:0"><p>First</p><p>More</p><ul>`
      + `<li><p>Nested</p><p>More nested</p></li></ul><p>After `
      + `child</p></li></ol></div>`);
  stackParagraphs(browser, slide.querySelectorAll("p"));
  browser.styles.set(slide.querySelector("ol")!, { paddingInlineStart: "24.5px" });
  browser.styles.set(slide.querySelector("ul")!, { paddingLeft: "17.25px", paddingInlineStart: "17.25px" });
  for (const paragraph of slide.querySelectorAll("p")) browser.styles.set(paragraph, { paddingInlineStart: "99px" });
  expect(paragraphs(await measured()).map(({ level, list }) => ({ level, hanging: list?.hangingPx,
    continuation: list?.continuation }))).toEqual([
    { level: 0, hanging: 24.5, continuation: false }, { level: 0, hanging: 24.5, continuation: true },
    { level: 1, hanging: 17.25, continuation: false }, { level: 1, hanging: 17.25, continuation: true },
    { level: 0, hanging: 24.5, continuation: true }
  ]);
});

it("reports only shared revealed footnotes, with the first visible rendered ordinal", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><div `
    + `class="peitho-footnotes" data-peitho-frag="body:4"><ol>
    <li data-reveal-hidden>Future.</li>
    <li><p>Visible.</p><p>Continued.</p></li>
    <li>Next.</li></ol></div></div>`);
  stackParagraphs(browser, slide.querySelectorAll("li > p, li:not(:has(p))"));
  browser.styles.set(slide.querySelector("ol")!, { paddingInlineStart: "31.25px" });
  const result = await measured();
  expect(paragraphs(result).map(({ list }) => list)).toEqual([
    { marker: markerPaint("decimal"), start: 2, continuation: false, hangingPx: 31.25 },
    { marker: markerPaint("decimal"), start: null, continuation: true, hangingPx: 31.25 },
    { marker: markerPaint("decimal"), start: null, continuation: false, hangingPx: 31.25 }
  ]);
  expect(JSON.stringify(result)).not.toContain("Future.");
});

it("bounds inline-slot list ownership at the fragment inside a layout li", async () => {
  layout();
  fixture(`<ul><li><span data-peitho-slot="title" data-peitho-accepts="inline">
    <!--peitho-frag title:0-->Title<!--peitho-frag--></span></li></ul>`);
  expect(paragraphs(await measured())).toMatchObject([{ level: 0, list: null, runs: [{ text: "Title" }] }]);
});

it("counts joined-list levels from their fragment roots inside a layout list", async () => {
  const browser = layout();
  const slide = fixture(`<ul><li><div data-peitho-slot="body" data-peitho-accepts="blocks"><ol start="4">
    <li data-peitho-frag="body:0">Outer<ul><li>Inner</li></ul></li></ol></div></li></ul>`);
  stackParagraphs(browser, slide.querySelectorAll("[data-peitho-frag], [data-peitho-frag] li"));
  expect(paragraphs(await measured()).map(({ level, list }) => ({ level, list }))).toEqual([
    { level: 0, list: { marker: markerPaint("decimal"), start: 4, continuation: false, hangingPx: 0 } },
    { level: 1, list: { marker: markerPaint("disc"), start: null, continuation: false, hangingPx: 0 } }
  ]);
});

it("does not let a layout li own block fragments or increase their list levels", async () => {
  const browser = layout();
  const slide = fixture(`<ol><li><div data-peitho-slot="body" data-peitho-accepts="blocks">
    <div data-peitho-frag="body:0"><p>Plain</p><ul><li>Item</li></ul></div></div></li></ol>`);
  stackParagraphs(browser, slide.querySelectorAll("[data-peitho-frag] p, [data-peitho-frag] li"));
  expect(paragraphs(await measured()).map(({ level, list }) => ({ level, list }))).toEqual([
    { level: 0, list: null },
    { level: 0, list: { marker: markerPaint("disc"), start: null, continuation: false, hangingPx: 0 } }
  ]);
});

it("takes an inline frame from the block ancestor beyond inline-level wrappers", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span class="inline-wrapper"><span data-peitho-slot="title" `
    + `data-peitho-accepts="inline"><!--peitho-frag `
    + `title:0-->Title<!--peitho-frag--></span></span></h1>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.boxes.set(slide.querySelector("h1")!, rect(120, 230, 1000, 60));
  browser.styles.set(slide.querySelector(".inline-wrapper")!, { display: "inline-block" });
  expect((await measured()).pages[0].slots[0].frame).toEqual({ x: 20, y: 30, w: 1000, h: 60 });
});

it("keeps one code paragraph, a leading title, blank lines, syntax colors and counted breaks", async () => {
  const browser = layout();
  const slide = fixture(`<figure data-peitho-slot="code" data-peitho-accepts="code" `
    + `data-peitho-frag="code:0" class="code-block">`
    + `<figcaption class="code-title">Example <em>title</em></figcaption>`
    + `<pre><code><span class="hl-keyword">let</span> x = 1;\n\n\tlast();</code></pre></figure>`);
  stackParagraphs(browser, slide.querySelectorAll("figcaption, pre"));
  browser.styles.set(slide.querySelector(".hl-keyword")!, { color: "color(display-p3 1 0 0)" });
  browser.styles.set(slide.querySelector("em")!, { fontStyle: "italic" });
  const result = await measured();
  expect(paragraphs(result)).toHaveLength(2);
  expect(paragraphs(result)[0].runs).toMatchObject([{ text: "Example " }, { text: "title", style: { italic: true } }]);
  expect(paragraphs(result)[1].runs).toMatchObject([
    { text: "let", style: { color: { r: 255, g: 0, b: 0, a: 1 } }, breakBefore: 0 },
    { text: " x = 1;", breakBefore: 0 }, { text: "\tlast();", breakBefore: 2 }
  ]);
  expect(paragraphs(result)[1].runs.every(({ text }) => !/[\r\n]/.test(text))).toBe(true);
});

it("rasterizes non-stacked nested table paragraphs in a list or blockquote", async () => {
  layout();
  fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <ul><li data-peitho-frag="body:0"><p>Lead.</p><table><tr>`
      + `<th>A</th><th></th></tr><tr><td>C</td><td>D</td></tr></table>`
      + `<p>Tail.</p></li></ul>
    <blockquote data-peitho-frag="body:1"><p>Lead.</p><table><tr><td>Q</td><td></td></tr></table></blockquote>
    <blockquote data-peitho-frag="body:2"></blockquote></div>`);
  const result = await measured();
  for (const fragment of result.pages[0].slots[0].fragments.slice(0, 2)) expect(fragment.content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "nonStackedParagraphs" } } });
  expect(paragraphs(result, 2)).toEqual([]);
});

it("flattens stacked nested table cells, including empty cells, under the owning list or blockquote", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <ul><li data-peitho-frag="body:0"><p>Lead.</p><table><tr><th>A</th></tr>`
      + `<tr><th></th></tr><tr><td>C</td></tr><tr><td>D</td></tr></table><p>Tail.</p></li></ul>
    <blockquote data-peitho-frag="body:1"><p>Lead.</p><table><tr><td>Q</td></tr><tr><td></td></tr></table></blockquote>
    <blockquote data-peitho-frag="body:2"></blockquote></div>`);
  stackParagraphs(browser, slide.querySelectorAll("p, th, td"));
  browser.boxes.set(slide.querySelector("[data-peitho-slot]")!, rect(110, 220, 200, 300));
  for (const element of slide.querySelectorAll("ul, li")) browser.boxes.set(element, rect(110, 220, 200, 180));
  const [quote, empty] = slide.querySelectorAll("blockquote");
  browser.boxes.set(quote, rect(110, 400, 200, 90));
  browser.boxes.set(empty, rect(110, 490, 200, 30));
  const result = await measured();
  expect(paragraphs(result).map(({ runs }) => runs.map(({ text }) => text).join("")))
    .toEqual(["Lead.", "A", "", "C", "D", "Tail."]);
  expect(paragraphs(result).map(({ list }) => list?.continuation))
    .toEqual([false, true, true, true, true, true]);
  expect(paragraphs(result, 1).map(({ runs }) => runs.map(({ text }) => text).join("")))
    .toEqual(["Lead.", "Q", ""]);
  expect(paragraphs(result, 1).every(({ list, level }) => list === null && level === 0)).toBe(true);
  expect([...paragraphs(result), ...paragraphs(result, 1)].every(({ spaceBeforePx }) => spaceBeforePx >= 0)).toBe(true);
  expect(paragraphs(result, 2)).toEqual([]);
});

it("measures each fragment's first content offset including its own padding", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p `
    + `data-peitho-frag="body:0">First</p><p `
    + `data-peitho-frag="body:1">Second</p></div>`);
  const [first, second] = slide.querySelectorAll("p");
  browser.styles.set(first, { paddingTop: "7px" });
  browser.styles.set(second, { paddingTop: "17px" });
  const result = await measured();
  expect(paragraphs(result, 0)[0].spaceBeforePx).toBe(7);
  expect(paragraphs(result, 1)[0].spaceBeforePx).toBe(17);
});

it("counts overlapping glyph lines without using their tops or heights as paragraph positions", async () => {
  const browser = layout();
  const slide = fixture(`<blockquote data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><p>three `
    + `lines</p><p>Next</p></blockquote>`);
  const [first, next] = slide.querySelectorAll("p");
  browser.boxes.set(first, rect(110, 220, 200, 90));
  browser.styles.set(first, { lineHeight: "32px", textAlign: "start" });
  browser.lines.set(first.firstChild!, [rect(110, 217.5, 100, 35), rect(110, 247.5, 100, 35), rect(110, 277.5,
    100, 35)]);
  browser.boxes.set(next, rect(110, 320, 200, 30));
  browser.styles.set(next, { textAlign: "end" });
  expect(paragraphs(await measured())).toMatchObject([
    { align: "left", spaceBeforePx: 0, linePitchPx: 30 }, { align: "right", spaceBeforePx: 10, linePitchPx: 30 }
  ]);
});

it("measures a titled code block's CSS gaps from exact paragraph ends", async () => {
  const browser = layout();
  const slide = fixture(`<figure data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0">`
    + `<figcaption>Title</figcaption><pre><code>first\nsecond</code></pre><p>After</p></figure>`);
  const title = slide.querySelector("figcaption")!;
  const pre = slide.querySelector("pre")!;
  const after = slide.querySelector("p")!;
  browser.boxes.set(title, rect(110, 220, 200, 28));
  browser.lines.set(title.firstChild!, [rect(110, 225, 100, 18)]);
  browser.boxes.set(pre, rect(110, 254, 200, 60));
  browser.lines.set(pre.querySelector("code")!.firstChild!, [rect(110, 257, 100, 24), rect(110, 287, 100, 24)]);
  browser.boxes.set(after, rect(110, 324, 200, 20));
  expect(paragraphs(await measured())).toMatchObject([
    { spaceBeforePx: 0, linePitchPx: 28 }, { spaceBeforePx: 6, linePitchPx: 30 }, { spaceBeforePx: 10, linePitchPx: 20 }
  ]);
});

it("reports padded blockquote origins from line-box content for centered text", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <blockquote data-peitho-frag="body:0"><p>Centered</p><p>Next</p></blockquote></div>`);
  const quote = slide.querySelector("blockquote")!;
  const [first, second] = slide.querySelectorAll("p");
  browser.boxes.set(quote, rect(110, 220, 500, 100));
  browser.styles.set(quote, { borderLeftWidth: "4px", paddingLeft: "18px", borderTopWidth: "2px", paddingTop: "12px" });
  browser.boxes.set(first, rect(132, 234, 478, 30));
  browser.styles.set(first, { textAlign: "center" });
  browser.lines.set(first.firstChild!, [rect(240, 237, 100, 24)]);
  browser.boxes.set(second, rect(140, 284, 470, 30));
  browser.lines.set(second.firstChild!, [rect(140, 287, 100, 24)]);
  expect(paragraphs(await measured())).toMatchObject([
    { marginLeftPx: 22, spaceBeforePx: 14 }, { marginLeftPx: 30, spaceBeforePx: 20 }
  ]);
});

it("preserves footnote top padding and list text indentation at adjacent levels", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <div class="peitho-footnotes" `
      + `data-peitho-frag="body:0"><ol><li>Note<ul><li>Nested</li></ul>`
      + `</li></ol></div></div>`);
  const footnotes = slide.querySelector(".peitho-footnotes")!;
  const [first, nested] = slide.querySelectorAll("li");
  browser.boxes.set(footnotes, rect(110, 220, 500, 100));
  browser.styles.set(footnotes, { paddingTop: "14px" });
  browser.styles.set(slide.querySelector("ol")!, { paddingLeft: "28px" });
  browser.styles.set(slide.querySelector("ul")!, { paddingLeft: "24px" });
  browser.boxes.set(first, rect(138, 234, 472, 60));
  browser.boxes.set(nested, rect(162, 264, 448, 30));
  browser.probeBoxes.set(first, { top: 234, bottom: 264 });
  browser.lines.set(first.firstChild!, [rect(138, 237, 100, 24)]);
  browser.lines.set(nested.firstChild!, [rect(162, 267, 100, 24)]);
  expect(paragraphs(await measured())).toMatchObject([
    { level: 0, marginLeftPx: 28, spaceBeforePx: 14 }, { level: 1, marginLeftPx: 52, spaceBeforePx: 0 }
  ]);
});

it("uses the shared body origin for joined roots and zero indentation for inline ranges", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><ol>
    <li data-peitho-frag="body:0">First</li><li data-peitho-frag="body:0">Second</li></ol></div>
    <h1><span data-peitho-slot="title" `
      + `data-peitho-accepts="inline"><!--peitho-frag `
      + `title:0-->Title<!--peitho-frag--></span></h1>`);
  const [first, second] = slide.querySelectorAll("li");
  browser.boxes.set(first, rect(130, 230, 500, 30));
  browser.boxes.set(second, rect(145, 270, 485, 30));
  browser.lines.set(first.firstChild!, [rect(130, 233, 100, 24)]);
  browser.lines.set(second.firstChild!, [rect(145, 273, 100, 24)]);
  const slot = slide.querySelector("h1 > span")!;
  browser.lines.set(slot.firstChild!, [rect(250, 300, 100, 24)]);
  browser.lines.set(slot.childNodes[1], [rect(250, 300, 100, 24)]);
  const result = await measured();
  expect(paragraphs(result)).toMatchObject([
    { marginLeftPx: 20, spaceBeforePx: 0 }, { marginLeftPx: 35, spaceBeforePx: 10 }
  ]);
  const inline = result.pages[0].slots[1].fragments[0].content;
  expect(inline).toMatchObject({ paragraphs: [{ marginLeftPx: 0, spaceBeforePx: 0 }] });
});

it.each([{ pitch: 84, height: 66, count: 1 }, { pitch: 84, height: 66, count: 2 }, { pitch: 30, height: 35,
  count: 2 }])(
  "uses probes for Range vertical extents and glyphs for width "
    + "($pitch/$height, $count lines)", async ({ pitch, height, count }) => {
    const browser = layout();
    const text = Array.from({ length: count }, () => "Line").join("<br>");
    const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline">`
      + `<!--peitho-frag title:0-->${text}<!--peitho-frag--></span></h1>`);
    browser.boxes.set(slide, rect(100, 200, 1280, 720));
    browser.boxes.set(slide.querySelector("h1")!, rect(120, 248, 800, 200));
    const slot = slide.querySelector("span")!;
    browser.probeBoxes.set(slot, { top: 248, bottom: 248 + pitch * count });
    const glyphs = Array.from({ length: count }, (_, index) => rect(140, 250 + index * pitch, 160, height));
    browser.lines.set(slot.firstChild!, glyphs);
    for (let index = 0; index < count; index += 1) {
      browser.lines.set(slot.childNodes[index * 2 + 1], [glyphs[index]]);
      if (index) browser.lines.set(slot.childNodes[index * 2], [rect(300, glyphs[index - 1].top, 0, height)]);
    }
    const fragment = (await measured()).pages[0].slots[0].fragments[0];
    expect(fragment.rect).toEqual({ x: 40, y: 48, w: 160, h: pitch * count });
    expect(fragment.content).toMatchObject({ paragraphs: [{ spaceBeforePx: 0, linePitchPx: pitch }] });
  }
);

it("uses null for an empty Range fragment without a box", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" `
    + `data-peitho-accepts="inline"><!--peitho-frag `
    + `title:0--><!--peitho-frag--></span></h1>`);
  browser.lines.set(slide.querySelector("span")!.firstChild!, []);
  expect((await measured()).pages[0].slots[0].fragments[0].rect).toBeNull();
});

it.each([
  { html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" '
    + 'data-peitho-frag="body:0">Text</p>', selector: "p", id: "body:0" },
  { html: '<h1><span data-peitho-slot="title" '
    + 'data-peitho-accepts="inline"><!--peitho-frag '
    + 'title:2-->Text<!--peitho-frag--></span></h1>', selector: "span", id: "title:2" },
  { html: '<table data-peitho-slot="body" data-peitho-accepts="blocks" '
    + 'data-peitho-frag="body:3"><tr><td>Text</td></tr></table>', selector: "td", id: "body:3" }
])("rasterizes an RTL paragraph with its fragment identity ($selector)", async ({ html, selector, id }) => {
  const browser = layout();
  const slide = fixture(html);
  browser.styles.set(slide.querySelector(selector)!, { direction: "rtl" });
  const slot = (await measured()).pages[0].slots[0];
  const fragment = slot.fragments[0];
  expect(fragment.id).toBe(id);
  if (selector === "span") {
    expect(fragment.content).toEqual({ kind: "slotRaster" });
    expect(slot.raster?.reasons).toEqual([{ fragment: id, reason: { kind: "rightToLeft" } }]);
  } else expect(fragment.content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "rightToLeft" } } });
});

it.each(["left", "right", "center", "justify", "start", "end"])(
  "rasterizes text-align-last: %s with its fragment identity", async (textAlignLast) => {
    const browser = layout();
    const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">One line</p>');
    browser.styles.set(slide.querySelector("p")!, { textAlignLast });
    expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
      reason: { kind: "fragment", reason: { kind: "textAlignLast", value: textAlignLast } } });
  });

it("uses the content-box top as an empty paragraph's line-box fallback", async () => {
  const browser = layout();
  const slide = fixture(`<blockquote data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><p></p></blockquote>`);
  const empty = slide.querySelector("p")!;
  browser.boxes.set(empty, rect(120, 230, 100, 0));
  browser.styles.set(empty, { borderTopWidth: "2px", paddingTop: "5px", paddingLeft: "4px" });
  expect(paragraphs(await measured())[0]).toMatchObject({ marginLeftPx: 14, spaceBeforePx: 17, linePitchPx: 30,
    runs: [] });
});

it("counts br blank lines inside the probed line extent", async () => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0">first<br><br>after</p>`);
  const paragraph = slide.querySelector("p")!;
  browser.boxes.set(paragraph, rect(110, 220, 200, 90));
  browser.lines.set(paragraph.childNodes[0], [rect(110, 220, 100, 24)]);
  browser.lines.set(paragraph.childNodes[1], [rect(210, 220, 0, 24)]);
  browser.lines.set(paragraph.childNodes[2], [rect(110, 250, 0, 24)]);
  browser.lines.set(paragraph.childNodes[3], [rect(110, 280, 100, 24)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ linePitchPx: 30, runs: [{ text: "first" }, {
    text: "after", breakBefore: 2 }] });
});

it("excludes superscripts from glyph line counting while probing vertical extents", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" `
    + `data-peitho-accepts="inline"><!--peitho-frag `
    + `title:0-->line<sup>1</sup><br>next<!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide.querySelector("h1")!, rect(110, 220, 200, 60));
  const slot = slide.querySelector("h1 > span")!;
  browser.lines.set(slot.firstChild!, [rect(110, 215, 100, 12), rect(110, 220, 100, 24), rect(110, 250, 100, 24)]);
  browser.lines.set(slot.childNodes[1], [rect(110, 220, 100, 24)]);
  browser.lines.set(slot.querySelector("br")!, [rect(210, 220, 0, 24)]);
  browser.lines.set(slot.childNodes[4], [rect(110, 250, 100, 24)]);
  browser.styles.set(slot.querySelector("sup")!, { verticalAlign: "super" });
  expect(paragraphs(await measured())[0].linePitchPx).toBe(30);
});

it("does not create a line for the terminal pre newline retained inside a syntax span", async () => {
  layout();
  fixture(`<pre data-peitho-slot="code" data-peitho-accepts="code" `
    + `data-peitho-frag="code:0"><code><span>first\n\n</span></code>`
    + `</pre>`);
  expect(paragraphs(await measured())[0].runs).toMatchObject([{ text: "first" }, { text: "", breakBefore: 1 }]);
});

it("ignores comments between blocks instead of inventing an empty paragraph", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <blockquote data-peitho-frag="body:0"><p>First</p><!-- editorial note --><p>Next</p></blockquote></div>`);
  stackParagraphs(browser, slide.querySelectorAll("p"));
  expect(paragraphs(await measured()).map(({ runs }) => runs.map(({ text }) => text).join(""))).toEqual(
    ["First", "Next"]);
});

it.each([
  { collapse: "collapse", text: " first\n  next ", expected: [{ text: "first next", breakBefore: 0 }] },
  { collapse: "preserve-breaks", text: " first\n  next ", expected: [
    { text: "first", breakBefore: 0 }, { text: "next", breakBefore: 1 }
  ] },
  { collapse: "preserve", text: " first\n  next ", expected: [
    { text: " first", breakBefore: 0 }, { text: "  next ", breakBefore: 1 }
  ] },
  { collapse: "break-spaces", text: " first\n  next ", expected: [
    { text: " first", breakBefore: 0 }, { text: "  next ", breakBefore: 1 }
  ] },
  { collapse: "preserve-spaces", text: " first\n\tnext ", expected: [{ text: " first  next ", breakBefore: 0 }] }
])("uses whiteSpaceCollapse=$collapse regardless of the whiteSpace shorthand", async ({ collapse, text, expected }) => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"></p>`);
  const paragraph = slide.querySelector("p")!;
  paragraph.textContent = text;
  browser.styles.set(paragraph, { whiteSpace: "normal", whiteSpaceCollapse: collapse });
  expect(paragraphs(await measured())[0].runs).toMatchObject(expected);
  expect(paragraphs(await measured())[0].runs).toHaveLength(expected.length);
});

it.each([1, 2, 3])("ignores one terminal br while retaining preceding blank lines (%s breaks)", async (count) => {
  layout();
  fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0">Text${"<br>".repeat(count)}</p>`);
  const runs = paragraphs(await measured())[0].runs;
  expect(runs.map(({ text, breakBefore }) => ({ text, breakBefore }))).toEqual([
    { text: "Text", breakBefore: 0 }, ...(count > 1 ? [{ text: "", breakBefore: count - 1 }] : [])
  ]);
});

it("caches the normal line-height strut for zero-glyph paragraphs by the complete font key", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <div data-peitho-frag="body:0"><p>First</p><p>Second</p><p>Bold</p></div></div>`);
  for (const [index, paragraph] of Array.from(slide.querySelectorAll("p")).entries()) {
    paragraph.textContent = "";
    browser.boxes.set(paragraph, rect(110, 220, 200, 0));
    browser.styles.set(paragraph, { lineHeight: "normal", fontWeight: index === 2 ? "700" : "400" });
  }
  const append = vi.spyOn(document.body, "append");
  expect(paragraphs(await measured()).map(({ linePitchPx }) => linePitchPx)).toEqual([30, 30, 30]);
  expect(append).toHaveBeenCalledTimes(2);
  expect(document.body.children).toHaveLength(2);
});

it("measures native table dimensions, editable cell runs, padding, fill and independent solid borders", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><table data-peitho-frag="body:0">`
    + `<thead><tr><th>Head</th><th>Other</th></tr></thead>`
    + `<tbody><tr><td><a href="relative"><b>Cell</b><sub>2</sub></a></td><td></td></tr></tbody></table></div>`);
  const table = slide.querySelector("table")!;
  const [row1, row2] = Array.from(table.rows);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.boxes.set(row1, rect(110, 220, 600, 35.5));
  browser.boxes.set(row2, rect(110, 255.5, 600, 42.25));
  browser.boxes.set(row1.cells[0], rect(110, 220, 280.25, 35.5));
  browser.boxes.set(row1.cells[1], rect(390.25, 220, 319.75, 35.5));
  const cell = row2.cells[0];
  browser.styles.set(cell, { paddingLeft: "1.25px", paddingTop: "2.5px", paddingRight: "3.75px", paddingBottom: "4px",
    backgroundColor: "rgb(255, 255, 0)", borderTopStyle: "solid", borderTopWidth: "1.5px",
      borderLeftStyle: "solid", borderLeftWidth: "2px" });
  browser.styles.set(cell.querySelector("b")!, { fontWeight: "700" });
  browser.styles.set(cell.querySelector("sub")!, { verticalAlign: "sub" });
  const result = (await measured()).pages[0].slots[0].fragments[0].content;
  expect(result.kind).toBe("table");
  if (result.kind !== "table") return;
  expect(result.columns).toEqual([280.25, 319.75]);
  expect(result.rows.map(({ heightPx }) => heightPx)).toEqual([35.5, 42.25]);
  expect(result.rows[1].cells[0]).toMatchObject({ padding: { l: 1.25, t: 2.5, r: 3.75, b: 4 }, fill: { r: 255,
    g: 255, b: 0, a: 1 },
    borders: [{ widthPx: 2 }, { widthPx: 1.5 }, null, null], paragraphs: [{ level: 0, list: null, runs: [
      { text: "Cell", href: "relative", style: { bold: true } }, { text: "2", style: { baselineShift: "sub" } }
    ] }] });
  expect(result.rows[1].cells[1].paragraphs).toMatchObject([{ runs: [] }]);
});

it("measures each table paragraph from its own cell's padding origin", async () => {
  const browser = layout();
  const slide = fixture(`<table data-peitho-slot="body" data-peitho-accepts="blocks" `
    + `data-peitho-frag="body:0"><tr><td>First</td><td>Second</td></tr>`
    + `</table>`);
  const [first, second] = slide.querySelectorAll("td");
  browser.boxes.set(first, rect(110, 220, 200, 60));
  browser.styles.set(first, { paddingLeft: "8px", paddingRight: "10px", paddingTop: "10px", textAlign: "center" });
  browser.lines.set(first.firstChild!, [rect(150, 241, 100, 24)]);
  browser.boxes.set(second, rect(310, 220, 200, 60));
  browser.styles.set(second, { paddingLeft: "6px", paddingRight: "8px", paddingTop: "4px", borderLeftWidth: "2px", borderRightWidth: "3px" });
  browser.lines.set(second.firstChild!, [rect(318, 227, 100, 24)]);
  const content = (await measured()).pages[0].slots[0].fragments[0].content;
  expect(content).toMatchObject({ kind: "table", rows: [{ cells: [
    { paragraphs: [{ marginLeftPx: 0, marginRightPx: 0, spaceBeforePx: 0, linePitchPx: 50 }] },
    { paragraphs: [{ marginLeftPx: 2, marginRightPx: 3, spaceBeforePx: 0, linePitchPx: 56 }] }
  ] }] });
});

it("reports the exact picture src attribute and explicitly marked rasters without image data", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="image" data-peitho-accepts="image">`
    + `<img data-peitho-frag="image:0" src="assets/0123456789abcdef-native.png">`
    + `<img data-peitho-frag="image:1" data-peitho-export-raster src="assets/0123456789abcdef-converted.svg">`
    + `<div data-peitho-frag="image:2" data-peitho-export-raster>Math DOM is not editable text</div></div>`);
  for (const image of slide.querySelectorAll("img")) browser.image(image, true);
  browser.styles.set(slide, { opacity: "0.5" });
  browser.styles.set(slide.querySelector("img")!, { opacity: "0.666666" });
  const result = await measured();
  expect(result.pages[0].slots[0].fragments.map(({ content }) => content)).toEqual([
    { kind: "picture", src: "assets/0123456789abcdef-native.png", opacity: 0.333333, crop: null, cornerRadius: { px: 0 } }, { kind: "raster" }, { kind: "raster" }
  ]);
});

it.each([
  { fit: "fill", box: { x: 20, y: 30, w: 100, h: 100 }, crop: null },
  { fit: "contain", box: { x: 20, y: 67.5, w: 100, h: 50 }, crop: null },
  { fit: "cover", box: { x: 20, y: 30, w: 100, h: 100 }, crop: { l: 0.125, t: 0, r: 0.375, b: 0 } },
  { fit: "none", box: { x: 20, y: 30, w: 100, h: 100 }, crop: { l: 0.1875, t: 0.375, r: 0.5625, b: 0.125 } },
  { fit: "scale-down", box: { x: 20, y: 67.5, w: 100, h: 50 }, crop: null }
])("reports the painted replaced content for bordered padded object-fit $fit", async ({ fit, box, crop }) => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true, 400, 200);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.boxes.set(image, rect(110, 220, 120, 120));
  browser.styles.set(image, { objectFit: fit, objectPosition: "25% 75%",
    ...Object.fromEntries(["Left", "Top", "Right", "Bottom"].flatMap(side =>
      [[`border${side}Width`, "2px"], [`padding${side}`, "8px"]])) });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.rect).toEqual(box);
  expect(fragment.content).toMatchObject({ kind: "picture", crop, cornerRadius: { px: 0 } });
  expect(fragment.box.ownership).toBe("background");
});

it.each(["contain", "cover"])("keeps the tour's fractional bordered rounded %s image native without a tiny crop", async (fit) => {
  const browser = layout();
  const slide = fixture('<img src="tour.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true, 2880, 1620);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(image, rect(300.828125, 13242.578125, 678.328125, 382.421875));
  browser.styles.set(image, { maxWidth: "100%", maxHeight: "100%", objectFit: fit,
    boxShadow: "0px 2px 8px black",
    ...Object.fromEntries(["Left", "Top", "Right", "Bottom"].flatMap(side =>
      [[`border${side}Width`, "1px"], [`border${side}Style`, "solid"]])),
    ...Object.fromEntries(["TopLeft", "TopRight", "BottomRight", "BottomLeft"].map(corner =>
      [`border${corner}Radius`, "10px"])) });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content).toMatchObject({ kind: "picture", crop: null, cornerRadius: { px: 9 } });
  expect(fragment.rect).toEqual({ x: 301.828125, y: 13243.578125, w: 676.328125, h: 380.421875 });
});

it.each([0, 10])("ignores pure floating-point noise in a fitted picture with radius %spx", async (radius) => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true, 2880, 1620);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(image, rect(300.828125, 13242.578125, 102.1, 58.30625));
  browser.styles.set(image, { objectFit: "contain",
    ...Object.fromEntries(["Left", "Top", "Right", "Bottom"].map(side => [`border${side}Width`, "1px"])),
    ...Object.fromEntries(["TopLeft", "TopRight", "BottomRight", "BottomLeft"].map(corner =>
      [`border${corner}Radius`, `${radius}px`])) });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content).toMatchObject({ kind: "picture", crop: null, cornerRadius: { px: Math.max(0, radius - 1) } });
  expect(fragment.rect).toEqual({ x: 301.828125, y: 13243.578125, w: 100.1, h: 56.30625 });
});

it("rasterizes a rounded contain image with a real 5px letterbox", async () => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true, 100, 100);
  browser.boxes.set(image, rect(110, 220, 112, 102));
  browser.styles.set(image, { objectFit: "contain",
    ...Object.fromEntries(["Left", "Top", "Right", "Bottom"].map(side => [`border${side}Width`, "1px"])),
    ...Object.fromEntries(["TopLeft", "TopRight", "BottomRight", "BottomLeft"].map(corner =>
      [`border${corner}Radius`, "10px"])) });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("raster");
});

it.each([
  { radii: ["30px", "30px", "30px", "30px"], kind: "picture", radius: 20 },
  { radii: ["30px", "20px", "30px", "30px"], kind: "raster", radius: null },
  { radii: ["30px 20px", "30px 20px", "30px 20px", "30px 20px"], kind: "raster", radius: null }
])("classifies the image clip once: $radii", async ({ radii, kind, radius }) => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.boxes.set(image, rect(110, 220, 120, 120));
  browser.styles.set(image, { paddingLeft: "8px", paddingTop: "8px", paddingRight: "8px", paddingBottom: "8px",
    borderLeftWidth: "2px", borderTopWidth: "2px", borderRightWidth: "2px", borderBottomWidth: "2px",
    ...Object.fromEntries(["TopLeft", "TopRight", "BottomRight", "BottomLeft"].map((corner, i) => [`border${corner}Radius`, radii[i]])) });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe(kind);
  if (radius !== null) expect(fragment.content).toMatchObject({ cornerRadius: { px: radius } });
});

it.each(["spacing", "table-border"])("rasterizes a table whose cells do not tile its frame: %s", async (reason) => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>Cell</td></tr></table>');
  const table = slide.querySelector("table")!;
  browser.boxes.set(table, rect(110, 220, 204, 34));
  browser.boxes.set(table.rows[0], rect(112, 222, 200, 30));
  browser.boxes.set(table.rows[0].cells[0], rect(112, 222, 200, 30));
  browser.styles.set(table, reason === "spacing" ? { borderSpacing: "2px" } : { borderLeftWidth: "2px", borderTopWidth: "2px", borderRightWidth: "2px", borderBottomWidth: "2px" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("raster");
});

const roundedDescendantStyle = {
  backgroundColor: "rgb(255, 255, 0)",
  ...Object.fromEntries(["Left", "Top", "Right", "Bottom"].flatMap(side => [
    [`border${side}Width`, "4px"], [`border${side}Style`, "solid"], [`border${side}Color`, "rgb(17, 34, 51)"]
  ])),
  ...Object.fromEntries(["TopLeft", "TopRight", "BottomRight", "BottomLeft"].map(corner =>
    [`border${corner}Radius`, "12px"]))
};

it("transfers a rounded descendant box and clears only its owned paint without diagnostics", async () => {
  const browser = layout();
  const slide = fixture('<figure data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0">'
    + '<figcaption>Title</figcaption><pre><code>code</code></pre></figure>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const pre = slide.querySelector("pre")!;
  browser.boxes.set(pre, rect(120, 300, 600, 100));
  browser.styles.set(pre, roundedDescendantStyle);
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  const fragment = measurement.pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe("text");
  expect(fragment.decorations).toEqual([{
    rect: { x: 20, y: 100, w: 600, h: 100 }, fill: { r: 255, g: 255, b: 0, a: 1 },
    border: { color: { r: 17, g: 34, b: 51, a: 1 }, widthPx: 4 }, radiusPx: 12
  }]);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.diagnostics).toEqual([]);
  expect(pre.style.backgroundColor).toBe("transparent");
  for (const side of ["left", "top", "right", "bottom"]) {
    expect(pre.style.getPropertyValue(`border-${side}-color`)).toBe("transparent");
  }
  expect(pre.style.borderRadius).toBe("");
});

it.each<{ name: string; style: Record<string, string>; diagnostic: string }>([
  { name: "non-uniform radii", style: { borderTopRightRadius: "8px" }, diagnostic: "border" },
  { name: "gradient", style: { backgroundImage: "linear-gradient(red, blue)" }, diagnostic: "gradient" },
  { name: "shadow", style: { boxShadow: "rgb(0, 0, 0) 2px 2px 4px 0px" }, diagnostic: "shadow" }
])("retains a rounded descendant with $name in the background", async ({ style, diagnostic }) => {
  const browser = layout();
  const slide = fixture('<figure data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0">'
    + '<figcaption>Title</figcaption><pre><code>code</code></pre></figure>');
  stackParagraphs(browser, slide.querySelectorAll("figcaption, pre"));
  const pre = slide.querySelector("pre")!;
  browser.styles.set(pre, { ...roundedDescendantStyle, ...style });
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(measurement.pages[0].slots[0].fragments[0].decorations).toEqual([]);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.diagnostics).toContainEqual({ key: "intro", step: 3, slot: "code", fragment: "code:0", kind: diagnostic });
  expect(pre.style.backgroundColor).toBe("rgb(255, 255, 0)");
  expect(pre.style.borderLeftColor).toBe("rgb(17, 34, 51)");
});

it.each(["inline", "inline-block"])("keeps rounded %s boxes out of decorations", async display => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<code>inline</code></p>');
  browser.styles.set(slide.querySelector("code")!, { ...roundedDescendantStyle, display });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe("text");
  expect(fragment.decorations).toEqual([]);
});

it.each(["td", "th"])("keeps rounded %s boxes out of decorations", async tag => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + `<tr><${tag}>Cell</${tag}></tr></table>`);
  const cell = slide.querySelector(tag)!;
  browser.boxes.set(cell, rect(110, 220, 200, 60));
  browser.styles.set(cell, { ...roundedDescendantStyle, fontSize: "12px", lineHeight: "18px" });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe("table");
  expect(fragment.decorations).toEqual([]);
});

const descendantFillStyle = (radius: number): Record<string, string> => ({
  backgroundColor: "rgb(255, 255, 0)",
  ...Object.fromEntries(["TopLeft", "TopRight", "BottomRight", "BottomLeft"].map(corner =>
    [`border${corner}Radius`, `${radius}px`]))
});

type DescendantDisplayCase = {
  name: string; display: string; rounded: boolean; square?: boolean;
  context?: "row" | "list"; codeLine?: boolean; style?: Record<string, string>;
};
const descendantDisplayCases: DescendantDisplayCase[] = [
  { name: "block", display: "block", rounded: true },
  { name: "flow-root", display: "flow-root", rounded: true },
  { name: "list-item", display: "list-item", rounded: true },
  { name: "flex", display: "flex", rounded: true },
  { name: "grid", display: "grid", rounded: true },
  { name: "inline", display: "inline", rounded: false, square: false },
  { name: "inline-block", display: "inline-block", rounded: false, square: false },
  { name: "inline-flex", display: "inline-flex", rounded: false },
  { name: "inline-grid", display: "inline-grid", rounded: false },
  { name: "inline-table", display: "inline-table", rounded: false },
  { name: "ruby", display: "ruby", rounded: false },
  { name: "ruby-base", display: "ruby-base", rounded: false },
  { name: "ruby-text", display: "ruby-text", rounded: false },
  { name: "ruby-base-container", display: "ruby-base-container", rounded: false },
  { name: "ruby-text-container", display: "ruby-text-container", rounded: false },
  { name: "code-line inline-block", display: "inline-block", codeLine: true, rounded: false },
  { name: "collapsed table", display: "table", style: { borderCollapse: "collapse" }, rounded: false },
  { name: "table-cell", display: "table-cell", rounded: false },
  { name: "table-caption", display: "table-caption", rounded: false },
  { name: "table-row", display: "table-row", rounded: false },
  { name: "table-row-group", display: "table-row-group", rounded: false },
  { name: "table-header-group", display: "table-header-group", rounded: false },
  { name: "table-footer-group", display: "table-footer-group", rounded: false },
  { name: "table-column", display: "table-column", rounded: false },
  { name: "table-column-group", display: "table-column-group", rounded: false },
  { name: "tr table-row", display: "table-row", context: "row", rounded: false },
  { name: "li list-item", display: "list-item", context: "list", rounded: true },
];

it.each(descendantDisplayCases.flatMap(input => [0, 12].map(radius => ({ ...input, radius }))))(
  "keeps the scoped decoration ownership for $name with radius $radius", async input => {
    const browser = layout();
    const html = input.context === "row"
      ? '<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
        + '<tbody><tr class="paint"><td>Cell</td></tr></tbody></table>'
      : input.context === "list"
        ? '<ul data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><li class="paint">Item</li></ul>'
        : '<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
          + '<div class="paint"></div><p>Text</p></div>';
    const slide = fixture(html);
    browser.boxes.set(slide, rect(100, 200, 1280, 720));
    const paint = slide.querySelector<HTMLElement>(".paint")!;
    if (input.codeLine) paint.classList.add("code-line");
    browser.styles.set(paint, { ...descendantFillStyle(input.radius), display: input.display,
      listStyleType: "none", ...input.style });
    if (!input.context) browser.boxes.set(slide.querySelector("p")!, rect(110, 250, 200, 30));
    const api = await captureApi();
    const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
    const fragment = measurement.pages[0].slots[0].fragments[0];
    const native = input.radius === 0 ? input.square !== false : input.rounded;
    expect(fragment.content.kind).toBe(input.context === "row" ? "table" : "text");
    expect(fragment.decorations).toEqual(native ? [{
      rect: { x: 10, y: 20, w: 200, h: 30 }, fill: { r: 255, g: 255, b: 0, a: 1 }, border: null, radiusPx: input.radius
    }] : []);
    const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
    expect(background.diagnostics).toEqual(native ? [] : [{
      key: "intro", step: 3, slot: "body", fragment: "body:0", kind: input.radius === 0 ? "fill" : "radius"
    }]);
    expect(paint.style.backgroundColor).toBe(native ? "transparent" : "rgb(255, 255, 0)");
  }
);

it.each([0, 12])("transfers each painted root of a multi-root fragment with radius %spx", async radius => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<p data-peitho-frag="body:0">First</p><p data-peitho-frag="body:0">Second</p></div>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  for (const [index, root] of Array.from(slide.querySelectorAll("p")).entries()) {
    browser.boxes.set(root, rect(110, 220 + index * 40, 200, 30));
    browser.styles.set(root, { ...descendantFillStyle(radius), display: "block" });
  }
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  const fragments = measurement.pages[0].slots[0].fragments;
  expect(fragments).toHaveLength(1);
  expect(fragments[0].content.kind).toBe("text");
  expect(fragments[0].decorations).toEqual([20, 60].map(y => ({
    rect: { x: 10, y, w: 200, h: 30 }, fill: { r: 255, g: 255, b: 0, a: 1 }, border: null, radiusPx: radius
  })));
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.diagnostics).toEqual([]);
});

it("transfers solid blockquote bars and code-line bands separately from the fragment box", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">`
    + `<blockquote data-peitho-frag="body:0"><p>Quote.</p></blockquote>`
    + `<pre data-peitho-frag="body:1"><code><span class="code-line">first();</span>\n`
    + `<span class="code-line">second();</span></code></pre></div>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.styles.set(slide.querySelector("blockquote")!, { borderLeftWidth: "4px", borderLeftStyle: "solid" });
  const line = slide.querySelector(".code-line")!;
  browser.boxes.set(line, rect(120, 300, 600, 30));
  browser.styles.set(line, { display: "inline-block", backgroundColor: "rgb(255, 255, 0)" });
  const result = (await measured()).pages[0].slots[0].fragments;
  expect(result[0].box.border).toBeNull();
  expect(result[0].decorations).toEqual([{ rect: { x: 10, y: 20, w: 4, h: 30 }, fill: { r: 0, g: 0, b: 0,
    a: 1 }, border: null, radiusPx: 0 }]);
  expect(result[1].decorations).toContainEqual({ rect: { x: 20, y: 100, w: 600, h: 30 }, fill: { r: 255, g: 255,
    b: 0, a: 1 }, border: null, radiusPx: 0 });
  expect(paragraphs(await measured(), 1)[0].runs[0].style.highlight).toBeNull();
});

it("measures the existing code-emphasis inset marker and its solid band as rectangles", async () => {
  const browser = layout();
  const slide = fixture(`<pre data-peitho-slot="code" data-peitho-accepts="code" `
    + `data-peitho-frag="code:0"><code><span `
    + `class="code-line">first();</span></code></pre>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const line = slide.querySelector(".code-line")!;
  browser.boxes.set(line, rect(120, 300, 600, 30));
  browser.styles.set(line, { display: "inline-block", backgroundColor: "rgb(255, 255, 0)",
    boxShadow: "rgb(0, 0, 0) 3px 0px 0px 0px inset" });
  expect((await measured()).pages[0].slots[0].fragments[0].decorations).toEqual([
    { rect: { x: 20, y: 100, w: 600, h: 30 }, fill: { r: 255, g: 255, b: 0, a: 1 }, border: null, radiusPx: 0 },
    { rect: { x: 20, y: 100, w: 3, h: 30 }, fill: { r: 0, g: 0, b: 0, a: 1 }, border: null, radiusPx: 0 }
  ]);
});

it.each([[600, 0], [0, 30], [-1, 30], [600, -1]])(
  "skips code bands, markers and border strips without positive extents (%s x %s)", async (width, height) => {
    const browser = layout();
    const slide = fixture(`<pre data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0">
      <code><span class="code-line code-line-emphasis"></span><span class="border-strip"></span></code></pre>`);
    const line = slide.querySelector(".code-line")!;
    const strip = slide.querySelector(".border-strip")!;
    browser.boxes.set(line, rect(120, 300, width, height));
    browser.boxes.set(strip, rect(120, 300, width, height));
    browser.styles.set(line, { display: "inline-block", backgroundColor: "rgb(255, 255, 0)",
      boxShadow: "rgb(0, 0, 0) 3px 0px 0px 0px inset" });
    browser.styles.set(strip, width <= 0
      ? { borderTopStyle: "solid", borderTopWidth: "2px" }
      : { borderLeftStyle: "solid", borderLeftWidth: "2px" });
    expect((await measured()).pages[0].slots[0].fragments[0].decorations).toEqual([]);
  }
);

it.each(["rgb(17 34 51 / 0.01)", "rgb(17 34 51 / 0)"])(
  "normalizes opaque channels separately from alpha for %s", async (color) => {
    const browser = layout();
    const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>`);
    browser.styles.set(slide.querySelector("p")!, { color });
    expect(paragraphs(await measured())[0].runs[0].style.color).toEqual({
      r: 17, g: 34, b: 51, a: color.endsWith("0)") ? 0 : 3 / 255
    });
  }
);

it("preserves effective opacity, inherited decoration, full font stacks and inline highlights", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p `
    + `data-peitho-frag="body:0"><a `
    + `href="https://example.com"><code>styled</code></a></p></div>`);
  browser.styles.set(slide, { opacity: "0.5" });
  browser.styles.set(slide.querySelector("a")!, { opacity: "0.5", textDecorationLine: "underline line-through" });
  browser.styles.set(slide.querySelector("code")!, { display: "inline", color: "oklch(0.5 0.1 250 / 0.5)",
    backgroundColor: "rgb(255, 255, 0)", letterSpacing: "-0.75px" });
  expect(paragraphs(await measured())[0].runs[0].style).toEqual({
    fontFamily: 'Inter, "Noto Sans JP", sans-serif', sizePx: 24,
    color: { r: 49, g: 102, b: 154, a: 128 / 255 * 0.25 }, bold: false, italic: false, underline: true, strike: true,
    letterSpacingPx: -0.75, baselineShift: "none", highlight: { r: 255, g: 255, b: 0, a: 0.25 } });
});

const numberStyle = { position: "absolute", left: "1150.25px", top: "680.5px", width: "80px", height: "22.5px",
  content: 'attr(data-peitho-page-number) " / " "12"',
  fontSize: "18px", color: "oklch(0.5 0.1 250 / 0.5)" };

/** Model the used width only for fresh computed styles under the probe rule. */
function pageNumberWidthProbe(slide: Element, pseudo: string, width: string | Error) {
  const reads = vi.fn();
  const readStyle = vi.mocked(window.getComputedStyle).getMockImplementation()!;
  vi.spyOn(window, "getComputedStyle").mockImplementation((element, selector) => {
    const base = readStyle(element, selector);
    const injected = document.head.querySelector<HTMLStyleElement>("style[data-peitho-export-capture]");
    const layer = injected?.sheet?.cssRules[0] as CSSGroupingRule | undefined;
    const rule = Array.from(layer?.cssRules ?? []).find(candidate => "style" in candidate
      && (candidate as CSSStyleRule).style.getPropertyValue("width") === "max-content") as CSSStyleRule | undefined;
    if (element !== slide || selector !== pseudo || !rule) return base;
    reads();
    expect(document.head.firstChild).toBe(injected);
    expect(injected!.textContent!.trimStart()).toMatch(/^@layer peitho-export-capture/);
    expect(captureRules()).toContain("transition: none !important");
    expect(rule.selectorText.endsWith(pseudo)).toBe(true);
    const target = rule.selectorText.slice(0, -pseudo.length);
    expect(Array.from(document.querySelectorAll(target))).toEqual([slide]);
    expect(rule.style.getPropertyValue("white-space")).toBe("");
    for (const [property, value] of Object.entries({ "text-wrap-mode": "nowrap", width: "max-content", "min-width": "0px", "max-width": "none" })) {
      expect(rule.style.getPropertyValue(property)).toBe(value);
      expect(rule.style.getPropertyPriority(property)).toBe("important");
    }
    if (width instanceof Error) throw width;
    return new Proxy(base, { get(target, property) {
      return property === "width" ? width : Reflect.get(target, property);
    } });
  });
  return reads;
}

it.each([
  { whiteSpace: "nowrap", textWrapMode: undefined, softWrapped: false },
  { whiteSpace: "pre", textWrapMode: undefined, softWrapped: false },
  { whiteSpace: "nowrap", textWrapMode: "", softWrapped: false },
  { whiteSpace: "pre", textWrapMode: "", softWrapped: false },
  { whiteSpace: "normal", textWrapMode: "nowrap", softWrapped: false },
  // These combinations cannot come from a browser; they pin that the longhand decides when it is present.
  { whiteSpace: "nowrap", textWrapMode: "wrap", softWrapped: true },
  { whiteSpace: "pre-wrap", textWrapMode: "nowrap", softWrapped: false },
  { whiteSpace: "normal", textWrapMode: undefined, softWrapped: true },
  { whiteSpace: "normal", textWrapMode: "", softWrapped: true },
  { whiteSpace: "pre-wrap", textWrapMode: "wrap", softWrapped: true }
])("page-number soft wrapping respects the theme's computed wrap mode: %j", async ({ whiteSpace, textWrapMode, softWrapped }) => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::after": { ...numberStyle, whiteSpace,
    ...(textWrapMode === undefined ? {} : { textWrapMode }) } });
  expect(window.getComputedStyle(slide, "::after").textWrapMode).toBe(textWrapMode);
  const reads = pageNumberWidthProbe(slide, "::after", "160px");
  expect((await measured()).pages[0].pageNumber).toMatchObject({ softWrapped });
  if (softWrapped) expect(reads).toHaveBeenCalledTimes(1);
  else expect(reads).not.toHaveBeenCalled();
  expectEmptyCaptureSheet();
});

it.each(["content-box", "border-box"].flatMap(boxSizing => ["::before", "::after"].flatMap(pseudo => [
  { difference: 0, softWrapped: false },
  { difference: 10, softWrapped: true },
  { difference: 1 / 128, softWrapped: false },
  { difference: 1 / 64, softWrapped: false },
  { difference: 1 / 64 + 1 / 128, softWrapped: true }
].map(test => ({ boxSizing, pseudo, ...test })))))(
  "page-number soft wrapping compares unwrapped content width: %j", async ({ boxSizing, pseudo, difference, softWrapped }) => {
    const browser = layout();
    const slide = fixture("", [{ key: "intro", step: 3 }, { key: "intro", step: 4 }]);
    const copy = slide.cloneNode(true) as Element;
    copy.setAttribute("data-peitho-step", "4");
    slide.after(copy);
    slide.setAttribute("data-peitho-page-number", "3");
    const style = { ...numberStyle, boxSizing, paddingLeft: "11px", paddingRight: "17px",
      borderLeftWidth: "2px", borderRightWidth: "4px" };
    browser.pseudos.set(slide, { [pseudo]: style });
    const originalStyle = slide.getAttribute("style");
    const reads = pageNumberWidthProbe(slide, pseudo, `${80 + difference}px`);
    const result = (await measured()).pages[0].pageNumber;
    expect(result).toMatchObject({ softWrapped, text: { prefix: "", number: "3", suffix: " / 12" },
      rect: { x: 1163.25, y: 680.5, w: boxSizing === "border-box" ? 46 : 80, h: 22.5 } });
    expect(reads).toHaveBeenCalledTimes(1);
    expectEmptyCaptureSheet();
    expect(slide.getAttribute("data-peitho-page-number")).toBe("3");
    expect(slide.getAttribute("style")).toBe(originalStyle);
    expect(window.getComputedStyle(slide, pseudo).width).toBe("80px");
  });

it.each(["auto", "max-content", "50%"])("omits a page number with a non-pixel probe width: %s", async width => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::after": numberStyle });
  const reads = pageNumberWidthProbe(slide, "::after", width);
  expect((await measured()).pages[0].pageNumber).toBeNull();
  expect(reads).toHaveBeenCalledTimes(1);
  expectEmptyCaptureSheet();
  expect(slide.getAttribute("data-peitho-page-number")).toBe("3");
});

it("removes the page-number probe rules when a computed-style read throws", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::after": numberStyle });
  pageNumberWidthProbe(slide, "::after", new Error("probe read failed"));
  await expect(measured()).rejects.toThrow("probe read failed");
  expectEmptyCaptureSheet();
  expect(slide.getAttribute("data-peitho-page-number")).toBe("3");
});

it("does not probe a page-number candidate that failed an earlier check", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::after": { ...numberStyle, width: "auto" } });
  const reads = pageNumberWidthProbe(slide, "::after", new Error("must not probe"));
  expect((await measured()).pages[0].pageNumber).toBeNull();
  expect(reads).not.toHaveBeenCalled();
});

it.each([false, true])("sentinel suppresses transitions across value-specific rules and flushes the restored attribute (inline important: %s)", async inlineImportant => {
  const browser = layout();
  const slide = fixture("", [{ key: "intro", step: 3 }]);
  slide.setAttribute("data-peitho-page-number", "1");
  if (inlineImportant) slide.style.setProperty("transition", "all 1s", "important");
  const originalStyle = slide.getAttribute("style");
  const theme = document.createElement("style");
  theme.textContent = `
    .peitho-slide { color: rgb(255, 0, 0); transition: all 1s; }
    .peitho-slide::after { content: attr(data-peitho-page-number); color: rgb(255, 0, 0);
      position: absolute; left: 0px; top: 0px; width: 40px; height: 20px; margin-left: 0px; transition: all 1s; }
    [data-peitho-page-number="1"] { color: rgb(17, 34, 51); }
    [data-peitho-page-number="1"]::after { color: rgb(17, 34, 51); left: 100px; width: 80px; margin-left: 8px; }
  `;
  document.head.append(theme);
  // jsdom does not implement pseudo layout or transitions. Model a style flush
  // starting a transition after either attribute change, unless the cascade
  // disables it. Cached computed styles remain live, as they do in Chromium.
  const actual = { color: "rgb(17, 34, 51)", left: "100px", width: "80px", marginLeft: "8px" };
  const alternate = { color: "rgb(255, 0, 0)", left: "0px", width: "40px", marginLeft: "0px" };
  browser.pseudos.set(slide, { "::after": { ...numberStyle, ...actual,
    content: "attr(data-peitho-page-number)", top: "0px", height: "20px", transition: "all 1s" } });
  let lastAttribute = "1";
  let transitioning = false;
  let restoredFlushes = 0;
  const transitionDisabled = (): boolean => (!inlineImportant || slide.style.transition === "none")
    && captureRules().includes("transition: none !important");
  const flush = (): void => {
    const attribute = slide.getAttribute("data-peitho-page-number")!;
    if (attribute !== lastAttribute) {
      transitioning ||= !transitionDisabled();
      if (attribute === "1" && transitionDisabled()) restoredFlushes++;
      lastAttribute = attribute;
    }
  };
  const readStyle = vi.mocked(window.getComputedStyle).getMockImplementation()!;
  vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => {
    flush();
    const base = readStyle(element, pseudo);
    if (element !== slide || (pseudo && pseudo !== "::after")) return base;
    return new Proxy(base, { get(target, property: string) {
      flush();
      const values = transitioning || slide.getAttribute("data-peitho-page-number") !== "1" ? alternate : actual;
      if (property === "color" || (pseudo && ["left", "width", "marginLeft"].includes(property))) return values[property as keyof typeof values];
      return Reflect.get(target, property);
    } });
  });
  const readRect = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    flush();
    const box = readRect.call(this);
    return transitioning && this === slide ? rect(box.x, box.y, box.width / 2, box.height) : box;
  });
  const mutations: MutationRecord[] = [];
  const observer = new MutationObserver(records => mutations.push(...records));
  observer.observe(slide, { attributes: true, attributeFilter: ["data-peitho-page-number"], attributeOldValue: true });
  try {
    const api = await captureApi();
    const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(result.pages[0].rootStyle.style.color).toEqual({ r: 17, g: 34, b: 51, a: 1 });
    expect(result.pages[0].pageNumber).toMatchObject({ text: { prefix: "", number: "1", suffix: "" },
      style: { color: { r: 17, g: 34, b: 51, a: 1 } }, rect: { x: 108, y: 0, w: 80, h: 20 }, softWrapped: false });
    expect(transitioning).toBe(false);
    expect(restoredFlushes).toBe(1);
    expect(slide.getAttribute("data-peitho-page-number")).toBe("1");
    expect(slide.getAttribute("style")).toBe(originalStyle);
    mutations.push(...observer.takeRecords());
    expect(mutations.map(record => record.oldValue)).toEqual(["1", expect.stringContaining("peitho-page-number")]);
    expectEmptyCaptureSheet();
    // Guard rects must still match after the suppression rules are gone.
    api.prepareExportBackground(document, { key: "intro", step: 3 });
  } finally {
    observer.disconnect();
    theme.remove();
  }
});

it.each([
  { number: "2", total: "3", content: '"Day 2 · " attr(data-peitho-page-number)',
    text: { prefix: "Day 2 · ", number: "2", suffix: "" } },
  { number: "3", total: "3", content: 'attr(data-peitho-page-number) " / " attr(data-peitho-page-total)',
    text: { prefix: "", number: "3", suffix: " / 3" } },
  { number: "3", total: "3", content: '"3 of 3: " attr(data-peitho-page-number) " / " attr(data-peitho-page-total)',
    text: { prefix: "3 of 3: ", number: "3", suffix: " / 3" } }
])("sentinel identifies the exact attr boundary across step copies: $content", async ({ number, total, content, text }) => {
  const browser = layout();
  const slide = fixture("", [{ key: "intro", step: 3 }, { key: "intro", step: 4 }]);
  slide.setAttribute("data-peitho-page-number", number);
  slide.setAttribute("data-peitho-page-total", total);
  const copy = slide.cloneNode(true) as HTMLElement;
  copy.setAttribute("data-peitho-step", "4");
  slide.after(copy);
  for (const element of [slide, copy]) browser.pseudos.set(element, { "::after": { ...numberStyle, content } });
  const swaps = [vi.spyOn(slide, "setAttribute"), vi.spyOn(copy, "setAttribute")];
  const readRect = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    for (const element of [slide, copy]) expect(element.getAttribute("data-peitho-page-number")).toBe(number);
    return readRect.call(this);
  });
  const api = await captureApi();
  const result: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(result.pages.map(page => page.pageNumber?.text)).toEqual([text, text]);
  for (const swap of swaps) expect(swap.mock.calls.some(([name, value]) =>
    name === "data-peitho-page-number" && value !== number)).toBe(true);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(copy.getAttribute("data-peitho-page-number")).toBe(number);
});

it.each([
  'attr(data-peitho-page-number) " + " attr(data-peitho-page-number)',
  '"3 / 3"',
  'counter(page)',
  'attr(data-peitho-page-number) " / " counter(pages)'
])("sentinel leaves ambiguous or unevaluable page numbers in the background: %s", async content => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::after": { ...numberStyle, content } });
  const api = await captureApi();
  expect(JSON.parse(await api.measureExport(document)).pages[0].pageNumber).toBeNull();
  expect(slide.getAttribute("data-peitho-page-number")).toBe("3");
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(pseudoRule(slide, "::after")).toBeUndefined();
});

it("sentinel restores the attribute when the fresh computed-content read throws", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::after": { ...numberStyle, content: 'attr(data-peitho-page-number)' } });
  const readStyle = vi.mocked(window.getComputedStyle).getMockImplementation()!;
  vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => {
    if (pseudo && element === slide && slide.getAttribute("data-peitho-page-number") !== "3") {
      throw new Error("sentinel read failed");
    }
    return readStyle(element, pseudo);
  });
  await expect(measureExport(document)).rejects.toThrow("sentinel read failed");
  expect(slide.getAttribute("data-peitho-page-number")).toBe("3");
  expectEmptyCaptureSheet();
});

it.each([
  { position: "static", transform: "matrix(1, 0, 0, 1, 0, 0)", measurable: true },
  { position: "static", transform: "none", measurable: false },
  { position: "relative", transform: "none", measurable: true }
])("page-number measurement requires the root to establish an absolute containing block: %j", async ({ position, transform, measurable }) => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.styles.set(slide, { position, transform });
  browser.pseudos.set(slide, { "::after": numberStyle });
  const number = (await measured()).pages[0].pageNumber;
  if (measurable) {
    expect(number).toMatchObject({ text: { prefix: "", number: "3", suffix: " / 12" }, rect: { x: 1150.25, y: 680.5, w: 80, h: 22.5 }, softWrapped: false });
  } else {
    expect(number).toBeNull();
  }
});

it("measures only root page-number pseudo-elements in the supported used-pixel quoted-string shape", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.styles.set(slide, { borderLeftWidth: "2px", borderTopWidth: "3px", opacity: "0.5" });
  browser.pseudos.set(slide, { "::before": { ...numberStyle, position: "static" }, "::after": { ...numberStyle,
    opacity: "0.5" } });
  expect((await measured()).pages[0].pageNumber).toMatchObject({ text: { prefix: "", number: "3", suffix: " / 12" }, rect: { x: 1152.25, y: 683.5,
    w: 80, h: 22.5 }, softWrapped: false,
    style: { sizePx: 18, color: { r: 49, g: 102, b: 154, a: 128 / 255 * 0.25 }, highlight: null } });
  slide.removeAttribute("data-peitho-page-number");
  expect((await measured()).pages[0].pageNumber).toBeNull();
});

it("omits fixed page-number pseudos regardless of the slide's viewport position", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.boxes.set(slide, rect(100, 900, 1280, 720));
  browser.pseudos.set(slide, { "::after": { ...numberStyle, position: "fixed" } });
  expect((await measured()).pages[0].pageNumber).toBeNull();
});

it("selects the unique measurable pseudo containing the root page number", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, {
    "::before": { ...numberStyle, content: '"Decoration"' }, "::after": numberStyle
  });
  expect((await measured()).pages[0].pageNumber?.text).toEqual({ prefix: "", number: "3", suffix: " / 12" });
});

it("reports null for ambiguous measurable page-number pseudos", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::before": numberStyle, "::after": numberStyle });
  expect((await measured()).pages[0].pageNumber).toBeNull();
  expect(document.documentElement.getAttribute("data-peitho-export-measured")).toBe("true");
});

it.each([2, 6, 20, 26])("selects page %s by its attr dependency alongside a literal year footer", async (number) => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", String(number));
  browser.pseudos.set(slide, {
    "::before": { ...numberStyle, content: '"RubyKaigi 2026"' },
    "::after": { ...numberStyle, content: 'attr(data-peitho-page-number) " / 30"' }
  });
  expect((await measured()).pages[0].pageNumber?.text).toEqual({ prefix: "", number: String(number), suffix: " / 30" });
});

it.each(["23", "32", "1234"])("does not infer a page-number attribute from literal digits: %s", async (text) => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, { "::after": { ...numberStyle, content: `"${text}"` } });
  expect((await measured()).pages[0].pageNumber).toBeNull();
});

it("distinguishes an attr number from literal current and total numbers", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  slide.setAttribute("data-peitho-page-total", "12");
  browser.pseudos.set(slide, {
    "::before": { ...numberStyle, content: '"3 / 123"' }, "::after": numberStyle
  });
  expect((await measured()).pages[0].pageNumber?.text).toEqual({ prefix: "", number: "3", suffix: " / 12" });
});

it.each(["", " / 123", " / 112", " / 9"])("keeps the total attribute literal and permits theme suffixes: %s", async (suffix) => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  slide.setAttribute("data-peitho-page-total", "12");
  browser.pseudos.set(slide, { "::after": { ...numberStyle,
    content: `attr(data-peitho-page-number) "${suffix}"` } });
  expect((await measured()).pages[0].pageNumber?.text).toEqual({ prefix: "", number: "3", suffix });
});

it("includes only measurable matching pseudos in the page-number ambiguity check", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.pseudos.set(slide, {
    "::before": { ...numberStyle, transform: "matrix(1, 0, 0, 1, 10, 0)" }, "::after": numberStyle
  });
  expect((await measured()).pages[0].pageNumber?.text).toEqual({ prefix: "", number: "3", suffix: " / 12" });
});

it.each([
  { content: "counter(page)" }, { content: "none" }, { content: '"Other text"' },
  { left: "auto" }, { position: "relative" }, { transform: "matrix(1, 0, 0, 1, 10, 0)" },
  { translate: "10px" }, { rotate: "0deg" }, { scale: "1" },
  ...["flex", "grid", "inline-flex", "inline-grid", "table", "inline", "contents", "list-item"]
    .map((display) => ({ display })),
  { direction: "rtl" }, { textAlign: "-webkit-center" },
  { width: "0px" }, { height: "0px" }, { width: "-1px" }, { height: "-1px" },
  { lineHeight: "0px" }, { lineHeight: "-1px" },
  { boxSizing: "border-box", width: "10px", paddingLeft: "10px" },
  { boxSizing: "border-box", height: "10px", paddingTop: "11px" }
] as Array<Record<string, string>>)(
  "omits unmeasurable page-number pseudo-elements: %j", async (override) => {
    const browser = layout();
    const slide = fixture("");
    slide.setAttribute("data-peitho-page-number", "3");
    browser.pseudos.set(slide, { "::after": { ...numberStyle, ...override } });
    expect((await measured()).pages[0].pageNumber).toBeNull();
  }
);

it.each([{ direction: "rtl" }, { textAlign: "-webkit-center" }, { display: "flex" },
  { width: "0px" }, { lineHeight: "0px" }] as Array<Record<string, string>>)(
  "an unsupported page-number candidate stays painted and does not prevent a supported candidate: %j", async (override) => {
    const browser = layout();
    const slide = fixture("");
    slide.setAttribute("data-peitho-page-number", "3");
    browser.pseudos.set(slide, { "::before": { ...numberStyle, ...override }, "::after": numberStyle });
    const api = await captureApi();
    expect(JSON.parse(await api.measureExport(document)).pages[0].pageNumber.text).toEqual({ prefix: "", number: "3", suffix: " / 12" });
    api.prepareExportBackground(document, { key: "intro", step: 3 });
    expect(captureRules()).not.toMatch(/::before\s*\{/);
    expect(captureRules()).toMatch(/::after\s*\{/);
  }
);

it("allows an rtl root on an image-only page", async () => {
  const browser = layout();
  const slide = fixture('<img src="assets/image.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  browser.styles.set(slide, { direction: "rtl", textAlign: "start" });
  browser.image(slide.querySelector("img")!, true);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("picture");
});

it("uses embedded record order and exact steps even when sections have a different DOM order", async () => {
  layout();
  fixture("", [{ key: "second", step: 7 }, { key: "intro", step: 3 }]);
  const second = document.createElement("section");
  second.className = "peitho-slide";
  second.dataset.slideKey = "second";
  second.dataset.peithoStep = "7";
  document.body.append(second);
  expect((await measured()).pages.map(({ key, step }) => ({ key, step }))).toEqual([{ key: "second", step: 7 },
    { key: "intro", step: 3 }]);
});

it.each([{ display: "none" }, { visibility: "hidden" }, { opacity: "0" }] as Array<Record<string, string>>)(
  "keeps CSS-hidden fragment identity in an explicit hidden state: %j", async (style) => {
    const browser = layout();
    const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p `
      + `data-peitho-frag="body:0">Hidden.</p><p `
      + `data-peitho-frag="body:1" data-reveal-hidden>Future.</p></div>`);
    browser.styles.set(slide.querySelector("p")!, style);
    const result = await measured();
    expect(result.pages[0].slots[0].fragments).toMatchObject([{ id: "body:0", rect: null, content: { kind: "hidden" } }]);
    expect(result.pages[0].slots[0].fragments).toHaveLength(1);
  }
);

it("rasterizes a partially CSS-hidden paragraph", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p `
    + `data-peitho-frag="body:0">Visible <span>hidden</span></p></div>`);
  browser.styles.set(slide.querySelector("span")!, { visibility: "hidden" });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
});

it("excludes reveal-hidden ranges from inline geometry and runs", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" `
    + `data-peitho-accepts="inline"><!--peitho-frag `
    + `title:0-->visible<span `
    + `data-reveal-hidden>future</span><!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const slot = slide.querySelector("h1 > span")!;
  browser.lines.set(slot.firstChild!, [rect(110, 220, 100, 24), rect(210, 220, 500, 24)]);
  browser.lines.set(slot.childNodes[1], [rect(110, 220, 100, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0]).toMatchObject({ rect: { x: 10, y: 20, w: 100,
    h: 30 }, content: { paragraphs: [{ runs: [{ text: "visible" }] }] } });
});

it("settles after exactly one quiet period without counting its own measurement mutations", async () => {
  vi.useFakeTimers();
  layout(); fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Title</p>');
  const observe = vi.spyOn(MutationObserver.prototype, "observe");
  const disconnect = vi.spyOn(MutationObserver.prototype, "disconnect");
  const result = measured();
  await vi.advanceTimersByTimeAsync(499);
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  expect((await result).pages[0].slots[0].fragments[0].content).toMatchObject({
    paragraphs: [{ runs: [{ text: "Title" }] }]
  });
  expect(observe).toHaveBeenCalledWith(document, {
    childList: true, attributes: true, characterData: true, subtree: true
  });
  expect(disconnect).toHaveBeenCalledOnce();
  expect(vi.getTimerCount()).toBe(0);
});

it.each(["attributes", "characterData", "childList", "outside-slide"])(
  "restarts the quiet period on a %s mutation", async (kind) => {
    vi.useFakeTimers();
    layout();
    const slide = fixture("<p>Title</p>");
    const paragraph = slide.querySelector("p")!;
    const outside = document.createElement("style");
    const disconnect = vi.spyOn(MutationObserver.prototype, "disconnect");
    const result = measured();
    await vi.advanceTimersByTimeAsync(200);
    if (kind === "attributes") paragraph.setAttribute("class", "mounted");
    else if (kind === "characterData") paragraph.firstChild!.nodeValue = "Mounted";
    else if (kind === "childList") paragraph.append("Mounted");
    else document.head.append(outside);
    await vi.advanceTimersByTimeAsync(499);
    expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    await result;
    outside.remove();
    expect(disconnect).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  }
);

it.each(["image", "font"])("awaits a late %s and starts another quiet period", async (kind) => {
  vi.useFakeTimers();
  const browser = layout();
  const slide = fixture("");
  const disconnect = vi.spyOn(MutationObserver.prototype, "disconnect");
  let finish!: () => void;
  const fonts = { status: "loaded", ready: Promise.resolve() };
  Object.defineProperty(document, "fonts", { configurable: true, value: fonts });
  const result = measured();
  await vi.advanceTimersByTimeAsync(200);
  if (kind === "image") {
    const image = document.createElement("img");
    image.src = "assets/late.png";
    browser.image(image, false);
    slide.append(image);
    finish = () => { browser.image(image, true); image.dispatchEvent(new Event("load")); };
  } else {
    slide.append("Mounted");
    fonts.status = "loading";
    fonts.ready = new Promise<void>(resolve => { finish = () => { fonts.status = "loaded"; resolve(); }; });
  }
  await vi.advanceTimersByTimeAsync(700);
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  finish();
  await vi.advanceTimersByTimeAsync(499);
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  await result;
  expect(disconnect).toHaveBeenCalledOnce();
  expect(vi.getTimerCount()).toBe(0);
});

it.each(["interval", "animation-frame", "promise"])("rejects a never-settling %s page within the budget with its last slide and tag", async (driver) => {
  vi.useFakeTimers();
  layout();
  const slide = fixture("<p>Tick</p>");
  const paragraph = slide.querySelector("p")!;
  const disconnect = vi.spyOn(MutationObserver.prototype, "disconnect");
  const result = measureExport(document, { timeoutMs: 1200 }).catch((error: unknown) => error);
  let active = true;
  const tick = (): void => { paragraph.textContent = String(Date.now()); };
  const frame = (): void => { if (active) { tick(); window.requestAnimationFrame(frame); } };
  // A yielding promise chain keeps microtask-authored mutations running while
  // allowing readiness's timers to fire, like an async layout/fetch loop.
  const promise = async (): Promise<void> => {
    while (active) {
      await new Promise(resolve => window.setTimeout(resolve, 10));
      await Promise.resolve();
      if (active) tick();
    }
  };
  const ticking = driver === "interval" ? window.setInterval(tick, 50) : undefined;
  if (driver === "animation-frame") window.requestAnimationFrame(frame);
  if (driver === "promise") void promise();
  await vi.advanceTimersByTimeAsync(1699);
  expect(document.documentElement.hasAttribute("data-peitho-export-measure-error")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  expect(await result).toMatchObject({
    name: "ExportPageUnsettledError",
    message: expect.stringMatching(/ExportPageUnsettledError:.*was still changing when the 1.2 second readiness budget plus 500ms quiet period ended; observed \d+ DOM changes during the last 1700ms; last change \d+ms ago at slide 'intro' <p>/)
  });
  active = false;
  window.clearInterval(ticking);
  await vi.advanceTimersByTimeAsync(50);
  expect(disconnect).toHaveBeenCalledOnce();
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  expect(vi.getTimerCount()).toBe(0);
});

it("reports one late change accurately after resources use most of the budget", async () => {
  vi.useFakeTimers();
  layout();
  const slide = fixture("<p>Before</p>");
  let finish!: () => void;
  Object.defineProperty(document, "fonts", { configurable: true, value: {
    ready: new Promise<void>(resolve => { finish = resolve; })
  } });
  const result = measureExport(document, { timeoutMs: 1000 }).catch((error: unknown) => error);
  await vi.advanceTimersByTimeAsync(900);
  finish();
  await vi.advanceTimersByTimeAsync(450);
  slide.querySelector("p")!.firstChild!.nodeValue = "After";
  await vi.advanceTimersByTimeAsync(150);
  expect(await result).toMatchObject({
    name: "ExportPageUnsettledError",
    message: "ExportPageUnsettledError: page was still changing when the 1 second readiness budget plus 500ms quiet period ended; observed 1 DOM change during the last 600ms; last change 150ms ago at slide 'intro' <p>"
  });
  expect(vi.getTimerCount()).toBe(0);
});

it.each(["font", "image"].flatMap(kind => [600, 999].map(readyAt => ({ kind, readyAt }))))(
  "allows $kind ready at $readyAt ms without mutations a full quiet period", async ({ kind, readyAt }) => {
  vi.useFakeTimers();
  const browser = layout();
  const slide = fixture(kind === "image" ? '<img src="assets/pending.png">' : "");
  let finish!: () => void;
  if (kind === "font") {
    Object.defineProperty(document, "fonts", { configurable: true, value: {
      ready: new Promise<void>(resolve => { finish = resolve; })
    } });
  } else {
    const image = slide.querySelector("img")!;
    browser.image(image, false);
    finish = () => { browser.image(image, true); image.dispatchEvent(new Event("load")); };
  }
  const disconnect = vi.spyOn(MutationObserver.prototype, "disconnect");
  const result = measured({ timeoutMs: 1000 });
  void result.catch(() => {});
  await vi.advanceTimersByTimeAsync(readyAt);
  finish();
  await vi.advanceTimersByTimeAsync(499);
  expect(document.documentElement.hasAttribute("data-peitho-export-measure-error")).toBe(false);
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  expect((await result).pages).toHaveLength(1);
  expect(disconnect).toHaveBeenCalledOnce();
  expect(vi.getTimerCount()).toBe(0);
});

it("uses the supplied quiet period for a static page", async () => {
  vi.useFakeTimers();
  layout(); fixture("");
  const result = measureExport(document, { quietPeriodMs: 75 });
  await vi.advanceTimersByTimeAsync(74);
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  await result;
  expect(vi.getTimerCount()).toBe(0);
});

it("accepts a final mutation whose quiet window ends exactly at the combined deadline", async () => {
  vi.useFakeTimers();
  layout();
  const slide = fixture("<p>Before</p>");
  const result = measured({ timeoutMs: 1000 });
  // Keep mutating until the resource deadline, then stop for the full 500ms.
  const ticking = window.setInterval(() => { slide.querySelector("p")!.textContent = String(Date.now()); }, 50);
  await vi.advanceTimersByTimeAsync(1000);
  window.clearInterval(ticking);
  await vi.advanceTimersByTimeAsync(499);
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  await result;
  expect(vi.getTimerCount()).toBe(0);
});

it.each([undefined, 0, -1, Number.NaN, Number.POSITIVE_INFINITY, "500"])(
  "rejects a missing or invalid quietPeriodMs before waiting: %s", async (quietPeriodMs) => {
    vi.useFakeTimers();
    layout(); fixture("");
    await expect(measureExport(document, { quietPeriodMs: quietPeriodMs as number })).rejects.toThrow(
      "Invalid export measurement quietPeriodMs: expected a finite number greater than 0");
    expect(vi.getTimerCount()).toBe(0);
  });

it("preserves the Error subclass name in the committed measurement bundle", async () => {
  vi.useFakeTimers();
  layout();
  const slide = fixture("<p>Tick</p>");
  const source = readFileSync("dist/export-measure.js", "utf8");
  const api = new Function(`${source}; return PeithoExportMeasure;`)() as {
    measureExport: typeof import("../src/exportMeasure")["measureExport"]
  };
  const result = withMeasurementTimers(api.measureExport)(document, { timeoutMs: 150, quietPeriodMs: 75 })
    .catch((error: unknown) => error);
  const ticking = window.setInterval(() => { slide.querySelector("p")!.textContent = String(Date.now()); }, 10);
  await vi.advanceTimersByTimeAsync(225);
  window.clearInterval(ticking);
  const error = await result;
  expect(error).toBeInstanceOf(Error);
  expect(error).toMatchObject({ name: "ExportPageUnsettledError" });
  expect((error as Error).constructor.name).toBe("ExportPageUnsettledError");
  expect(vi.getTimerCount()).toBe(0);
});

it.each(["error", "timeout"])("disconnects and removes late image listeners on %s", async (kind) => {
  vi.useFakeTimers();
  const browser = layout();
  const slide = fixture("");
  const disconnect = vi.spyOn(MutationObserver.prototype, "disconnect");
  const result = measureExport(document, { timeoutMs: 1200 }).catch((error: unknown) => error);
  await vi.advanceTimersByTimeAsync(200);
  const image = document.createElement("img");
  image.src = "assets/late.png";
  browser.image(image, false);
  const remove = vi.spyOn(image, "removeEventListener");
  slide.append(image);
  await vi.advanceTimersByTimeAsync(500);
  if (kind === "error") image.dispatchEvent(new Event("error"));
  else await vi.advanceTimersByTimeAsync(500);
  expect(await result).toMatchObject({ message: expect.stringContaining(
    kind === "error" ? "Unable to load image" : `Image ${image.src} timed out after 1200ms`) });
  expect(remove).toHaveBeenCalledWith("load", expect.any(Function));
  expect(remove).toHaveBeenCalledWith("error", expect.any(Function));
  expect(disconnect).toHaveBeenCalledOnce();
  expect(vi.getTimerCount()).toBe(0);
});

it("makes a late lazy image eager without adding a page mutation or another quiet period", async () => {
  vi.useFakeTimers();
  const browser = layout();
  const slide = fixture("");
  const result = measured({ timeoutMs: 1000 });
  void result.catch(() => {});
  await vi.advanceTimersByTimeAsync(100);
  const image = document.createElement("img");
  image.src = "assets/below-viewport.png";
  image.setAttribute("loading", "lazy");
  browser.image(image, false);
  browser.boxes.set(image, rect(0, 10000, 100, 100));
  slide.append(image);
  await vi.advanceTimersByTimeAsync(500);
  expect(image.getAttribute("loading")).toBe("eager");
  browser.image(image, true);
  image.dispatchEvent(new Event("load"));
  await vi.advanceTimersByTimeAsync(500);
  await result;
  expect(vi.getTimerCount()).toBe(0);
});

it("does not restart settling for its own eager write on an already loaded late image", async () => {
  vi.useFakeTimers();
  const browser = layout();
  const slide = fixture("");
  const result = measured({ timeoutMs: 1000 });
  await vi.advanceTimersByTimeAsync(100);
  const image = document.createElement("img");
  image.src = "assets/cached.png";
  image.setAttribute("loading", "lazy");
  browser.image(image, true);
  slide.append(image);
  await vi.advanceTimersByTimeAsync(499);
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  expect(image.getAttribute("loading")).toBe("eager");
  await result;
  expect(vi.getTimerCount()).toBe(0);
});

it("names a late font that never becomes ready instead of blaming page mutations", async () => {
  vi.useFakeTimers();
  layout();
  const slide = fixture("");
  const fonts = { status: "loaded", ready: Promise.resolve() };
  Object.defineProperty(document, "fonts", { configurable: true, value: fonts });
  const result = measureExport(document, { timeoutMs: 1200 }).catch((error: unknown) => error);
  await vi.advanceTimersByTimeAsync(200);
  fonts.status = "loading";
  fonts.ready = new Promise(() => {});
  slide.append("Mount starts a font load");
  await vi.advanceTimersByTimeAsync(1000);
  expect(await result).toMatchObject({ name: "Error", message: "document.fonts.ready timed out after 1200ms" });
  expect(vi.getTimerCount()).toBe(0);
});

it.each(["font", "image"])("reports an unloaded late %s even while mutations prevent every quiet window", async (kind) => {
  vi.useFakeTimers();
  const browser = layout();
  const slide = fixture("<p>Tick</p>");
  const fonts = { status: "loaded", ready: Promise.resolve() };
  Object.defineProperty(document, "fonts", { configurable: true, value: fonts });
  const result = measureExport(document, { timeoutMs: 1200 }).catch((error: unknown) => error);
  const ticking = window.setInterval(() => { slide.querySelector("p")!.textContent = String(Date.now()); }, 50);
  await vi.advanceTimersByTimeAsync(200);
  let expected: string;
  if (kind === "image") {
    const image = document.createElement("img");
    image.src = "assets/never.png";
    browser.image(image, false);
    slide.append(image);
    expected = `Image ${image.src} timed out after 1200ms`;
  } else {
    fonts.status = "loading";
    fonts.ready = new Promise(() => {});
    expected = "document.fonts.ready timed out after 1200ms";
  }
  await vi.advanceTimersByTimeAsync(1001);
  window.clearInterval(ticking);
  expect(await result).toMatchObject({ name: "Error", message: expected });
  expect(vi.getTimerCount()).toBe(0);
});

it("disconnects before measurement reads, including a failed measurement", async () => {
  vi.useFakeTimers();
  layout(); fixture("");
  const disconnect = vi.spyOn(MutationObserver.prototype, "disconnect");
  vi.mocked(window.getComputedStyle).mockImplementation(() => {
    expect(disconnect).toHaveBeenCalledOnce();
    throw new Error("measurement read failed");
  });
  const result = measureExport(document).catch((error: unknown) => error);
  await vi.advanceTimersByTimeAsync(500);
  expect(await result).toMatchObject({ message: expect.stringContaining("measurement read failed") });
  expect(disconnect).toHaveBeenCalledOnce();
  expect(vi.getTimerCount()).toBe(0);
});

it.each(["loading", "interactive"] as const)(
  "waits for the document to finish loading before fonts and geometry (%s)", async (initialState) => {
    vi.useFakeTimers();
    layout(); fixture("");
    const state = vi.spyOn(document, "readyState", "get").mockReturnValue(initialState);
    const fontReady = vi.fn(() => Promise.resolve());
    Object.defineProperty(document, "fonts", { configurable: true, value: { get ready() { return fontReady(); } } });
    const remove = vi.spyOn(window, "removeEventListener");
    const bounds = vi.mocked(Element.prototype.getBoundingClientRect);
    const result = measured();
    await vi.advanceTimersByTimeAsync(0);
    // A load event alone must not admit a document that is still incomplete.
    window.dispatchEvent(new Event("load"));
    await vi.advanceTimersByTimeAsync(0);
    const beforeLoad = {
      fonts: fontReady.mock.calls.length,
      geometry: bounds.mock.calls.length,
      measured: document.documentElement.hasAttribute("data-peitho-export-measured")
    };
    state.mockReturnValue("complete");
    window.dispatchEvent(new Event("load"));
    await vi.advanceTimersByTimeAsync(500);
    await result;

    expect(beforeLoad).toEqual({ fonts: 0, geometry: 0, measured: false });
    expect(fontReady).toHaveBeenCalledTimes(2);
    expect(document.documentElement.getAttribute("data-peitho-export-measured")).toBe("true");
    expect(remove).toHaveBeenCalledWith("load", expect.any(Function));
    expect(vi.getTimerCount()).toBe(0);
  }
);

it("does not wait for another load event when the document is already complete", async () => {
  vi.useFakeTimers();
  layout(); fixture("");
  vi.spyOn(document, "readyState", "get").mockReturnValue("complete");
  const add = vi.spyOn(window, "addEventListener");
  const result = measured();
  await vi.advanceTimersByTimeAsync(500);
  await result;
  expect(add.mock.calls.some(([event]) => event === "load")).toBe(false);
  expect(vi.getTimerCount()).toBe(0);
});

it("rechecks document completion after installing the load listener", async () => {
  vi.useFakeTimers();
  layout(); fixture("");
  const state = vi.spyOn(document, "readyState", "get").mockReturnValue("interactive");
  const add = window.addEventListener.bind(window);
  vi.spyOn(window, "addEventListener").mockImplementation((...args) => {
    add(...args);
    if (args[0] === "load") state.mockReturnValue("complete");
  });
  const result = measured();
  await vi.advanceTimersByTimeAsync(500);
  await result;
  expect(state).toHaveReturnedWith("complete");
  expect(vi.getTimerCount()).toBe(0);
});

it.each([undefined, 42])("times out document loading with the configured deadline (%s)", async (timeoutMs) => {
  vi.useFakeTimers();
  layout(); fixture("");
  const state = vi.spyOn(document, "readyState", "get").mockReturnValue("interactive");
  const remove = vi.spyOn(window, "removeEventListener");
  const result = measureExport(document, { timeoutMs }).then(() => null, (error: unknown) => error);
  const error = "export measurement timed out waiting for the document to finish loading";
  await vi.advanceTimersByTimeAsync((timeoutMs ?? 30000) - 1);
  expect(document.documentElement.hasAttribute("data-peitho-export-measure-error")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  expect(await result).toMatchObject({ message: error });
  expect(document.documentElement.getAttribute("data-peitho-export-measure-error")).toBe(error);
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  expect(remove).toHaveBeenCalledWith("load", expect.any(Function));
  expect(vi.getTimerCount()).toBe(0);
  state.mockReturnValue("complete");
  window.dispatchEvent(new Event("load"));
  await fails(error);
});

it("awaits document.fonts.ready and image load events, with no "
  + "decode call and no lingering image listeners", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="image" data-peitho-accepts="image"><img `
    + `data-peitho-frag="image:0" src="assets/photo.png"></div>`);
  const image = slide.querySelector("img")!;
  browser.image(image, false);
  const decode = vi.fn(() => new Promise(() => {}));
  Object.defineProperty(image, "decode", { value: decode });
  let fontsReady!: () => void;
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready: new Promise<void>((resolve) =>
    { fontsReady = resolve; }) } });
  const remove = vi.spyOn(image, "removeEventListener");
  const result = measured();
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  fontsReady();
  await Promise.resolve();
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
  browser.image(image, true);
  image.dispatchEvent(new Event("load"));
  await result;
  expect(decode).not.toHaveBeenCalled();
  expect(remove.mock.calls.map(([event]) => event)).toContain("load");
  expect(remove.mock.calls.map(([event]) => event)).toContain("error");
});

async function fails(reason: string | RegExp, options?: { timeoutMs?: number }): Promise<void> {
  await expect(measureExport(document, options)).rejects.toThrow(reason);
  expect(document.documentElement.getAttribute("data-peitho-export-measure-error")).toEqual(expect.stringMatching(
    reason));
  expect(document.documentElement.hasAttribute("data-peitho-export-measured")).toBe(false);
}

it("fails explicitly when document.fonts is unavailable", async () => {
  layout(); fixture("");
  Object.defineProperty(document, "fonts", { configurable: true, value: undefined });
  await fails("export measurement requires document.fonts");
});

it.each([0, -1, Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY])(
  "rejects invalid timeoutMs before starting readiness timers: %s", async (timeoutMs) => {
    vi.useFakeTimers();
    layout(); fixture("");
    await fails("Invalid export measurement timeoutMs: expected a finite number greater than 0", { timeoutMs });
    expect(vi.getTimerCount()).toBe(0);
  }
);

it.each(["unknown", "Inline", "inline|blocks", "text "])(
  "rejects data-peitho-accepts outside the closed list: %s", async (accepts) => {
  layout(); fixture(`<div data-peitho-slot="body" data-peitho-accepts="${accepts}"></div>`);
  await fails(`export measurement page intro step 3 slot body: unsupported data-peitho-accepts ${JSON.stringify(accepts)}`);
});

it.each(["inline", "blocks", "text", "list", "code", "image"])("accepts the declared slot kind %s", async (accepts) => {
  layout(); fixture(`<div data-peitho-slot="body" data-peitho-accepts="${accepts}"></div>`);
  expect((await measured()).pages[0].slots[0].fragments).toEqual([]);
});

it.each(["already broken", "error event"])("fails the entire measurement on a broken image (%s)", async (mode) => {
  const browser = layout();
  const slide = fixture(`<img src="assets/broken.png"><img src="assets/pending.png">`);
  const [broken, pending] = slide.querySelectorAll("img");
  browser.image(broken, mode === "already broken", 0);
  browser.image(pending, false);
  const remove = vi.spyOn(pending, "removeEventListener");
  const result = fails(`Unable to load image ${broken.src}`);
  if (mode === "error event") broken.dispatchEvent(new Event("error"));
  await result;
  expect(remove).toHaveBeenCalledWith("load", expect.any(Function));
  expect(remove).toHaveBeenCalledWith("error", expect.any(Function));
});

it.each(["not json", '[{"key":"intro"}]', '[{"key":"intro","step":-1}]'])(
  "fails on unparseable Rust page records: %s", async (records) => {
  layout(); fixture("");
  document.getElementById("peitho-export-pages")!.textContent = records;
  await fails(/Rust export measurement page records/);
});

it("fails on missing page records or missing slide sections without publishing an empty payload", async () => {
  layout(); fixture("");
  document.querySelector("section")!.remove();
  await fails(/slide section count.*expected 1.*found 0/);
});

it("rejects extra slide sections instead of silently ignoring them", async () => {
  layout();
  const slide = fixture("");
  const extra = slide.cloneNode(true) as Element;
  extra.setAttribute("data-slide-key", "extra");
  slide.after(extra);
  await fails(/slide section count.*expected 1.*found 2/);
});

it("rejects slide sections matching no record even when the counts agree", async () => {
  layout();
  const slide = fixture("", [{ key: "intro", step: 3 }, { key: "second", step: 0 }]);
  const extra = slide.cloneNode(true) as Element;
  extra.setAttribute("data-slide-key", "unrecorded");
  slide.after(extra);
  await fails(/slide section.*unrecorded.*matches no.*record/);
});

it.each([
  '<p data-peitho-frag="body:0">Orphan</p>',
  '<span><!--peitho-frag title:0-->Orphan<!--peitho-frag--></span>',
  '<!--peitho-frag-->'
])("rejects non-hidden fragment annotations outside every slot: %s", async (html) => {
  layout(); fixture(html);
  await fails(/Uncollected fragment/);
});

it("allows reveal-hidden orphan annotations and ordinary comments", async () => {
  layout();
  fixture(`<div data-reveal-hidden><p data-peitho-frag="body:0">Future</p>
    <!--peitho-frag title:0-->Future<!--peitho-frag--></div><!-- layout note -->`);
  expect((await measured()).pages[0].slots).toEqual([]);
});

it.each(["peitho-frag title:0 extra", "peitho-fragment title:0", "peitho-frag "])(
  "rejects malformed fragment comments inside and outside slots: %s", async (comment) => {
    layout();
    fixture(`<span data-peitho-slot="title" data-peitho-accepts="inline"><!--${comment}--></span>`);
    await fails(/Malformed fragment comment/);
  }
);

it("rejects malformed fragment comments even outside slots", async () => {
  layout(); fixture("<!--peitho-frag title:0 extra-->");
  await fails(/Malformed fragment comment/);
});

it("sets an error for unnormalizable colors instead of retaining a canvas sentinel", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p `
    + `data-peitho-frag="body:0">Text.</p></div>`);
  browser.styles.set(slide.querySelector("p")!, { color: "invalid-color" });
  await fails(/Unable to normalize color.*invalid-color/);
});

it("preserves prior initialization errors and never marks the failed document measured", async () => {
  layout(); fixture("");
  document.documentElement.setAttribute("data-peitho-export-error", "Layout script failed: boom");
  await fails("Layout script failed: boom");
  await fails("Layout script failed: boom");
});

it.each([undefined, 42])("times out font readiness with the configured deadline (%s)", async (timeoutMs) => {
  vi.useFakeTimers();
  layout(); fixture("");
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready: new Promise(() => {}) } });
  const delay = timeoutMs ?? 30000;
  const result = fails(`document.fonts.ready timed out after ${delay}ms`, { timeoutMs });
  await vi.advanceTimersByTimeAsync(delay - 1);
  expect(document.documentElement.hasAttribute("data-peitho-export-measure-error")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  await result;
  expect(vi.getTimerCount()).toBe(0);
});

it.each([undefined, 42])("times out image readiness with the configured deadline and src (%s)", async (timeoutMs) => {
  vi.useFakeTimers();
  const browser = layout();
  const slide = fixture('<img src="assets/pending.png" loading="lazy">');
  const image = slide.querySelector("img")!;
  browser.image(image, false);
  const remove = vi.spyOn(image, "removeEventListener");
  const delay = timeoutMs ?? 30000;
  const result = fails(`Image ${image.src} timed out after ${delay}ms`, { timeoutMs });
  await vi.advanceTimersByTimeAsync(delay - 1);
  expect(document.documentElement.hasAttribute("data-peitho-export-measure-error")).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  await result;
  expect(remove).toHaveBeenCalledWith("load", expect.any(Function));
  expect(remove).toHaveBeenCalledWith("error", expect.any(Function));
  expect(vi.getTimerCount()).toBe(0);
});

it("starts every slide image eagerly before waiting and ignores images outside measured slides", async () => {
  const browser = layout();
  const slide = fixture('<img src="assets/pending.png" loading="lazy"><img src="assets/other.png" loading="lazy">');
  const images = slide.querySelectorAll("img");
  for (const image of images) browser.image(image, false);
  const outside = document.createElement("img");
  outside.src = "assets/unmeasured.png";
  outside.setAttribute("loading", "lazy");
  browser.image(outside, false);
  slide.after(outside);
  const result = measured();
  expect(Array.from(images, (image) => image.getAttribute("loading"))).toEqual(["eager", "eager"]);
  expect(outside.getAttribute("loading")).toBe("lazy");
  for (const image of images) {
    browser.image(image, true);
    image.dispatchEvent(new Event("load"));
  }
  await result;
});

it("treats rejected font readiness as a terminal measurement error", async () => {
  layout(); fixture("");
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready: Promise.reject(new Error(
    "Font readiness failed")) } });
  await fails("Font readiness failed");
});

it("does not invent positive geometry for empty title, quote or code fragments", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" `
    + `data-peitho-accepts="inline"><!--peitho-frag `
    + `title:0--><!--peitho-frag--></span></h1>
    <div data-peitho-slot="body" `
      + `data-peitho-accepts="blocks"><blockquote `
      + `data-peitho-frag="body:0"></blockquote><pre `
      + `data-peitho-frag="body:1"><code></code></pre></div>`);
  for (const element of slide.querySelectorAll("[data-peitho-frag],[data-peitho-slot=title]")) {
    browser.boxes.set(element, rect(110, 220, element.matches("span") ? 0 : 500, 0));
  }
  const result = await measured();
  expect(result.pages[0].slots.flatMap(({ fragments }) => fragments).every(({ rect }) => rect === null)).toBe(true);
  expect(paragraphs({ ...result, pages: [{ ...result.pages[0], slots: [result.pages[0].slots[1]] }] }, 1))
    .toEqual([]);
});


it("uses Rust slot order and null frames for deleted slots without adding DOM", async () => {
  layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Body</p>'
    + '<p data-peitho-slot="title" data-peitho-accepts="blocks" data-peitho-frag="title:0">Title</p>',
    [{ key: "intro", step: 3, slots: [
      { name: "subtitle", empty: true }, { name: "title", empty: false },
      { name: "image", empty: true }, { name: "body", empty: false }
    ] }]);
  const html = slide.innerHTML;
  const slots = (await measured()).pages[0].slots;
  expect(slots.map(({ name }) => name)).toEqual(["subtitle", "title", "image", "body"]);
  for (const index of [0, 2]) expect(slots[index]).toEqual({
    name: index === 0 ? "subtitle" : "image", frame: null, fragments: []
  });
  expect(slide.innerHTML).toBe(html);
});

it("rejects a DOM root for a slot Rust declares deleted", async () => {
  layout();
  fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"></div>',
    [{ key: "intro", step: 3, slots: [{ name: "body", empty: true }] }]);
  await fails(/page intro step 3 slot body: .*empty.*DOM element/);
});

it("rejects a missing DOM root for a nonempty declared slot", async () => {
  layout(); fixture("", [{ key: "intro", step: 3, slots: [{ name: "body", empty: false }] }]);
  await fails(/page intro step 3 slot body: .*missing.*element/);
});

it("rejects roots whose slot name Rust did not declare", async () => {
  layout(); fixture('<div data-peitho-slot="unknown" data-peitho-accepts="blocks"></div>',
    [{ key: "intro", step: 3, slots: [] }]);
  await fails(/page intro step 3 slot unknown: .*undeclared/);
});

it("rejects duplicate Rust slot declarations", async () => {
  layout(); fixture("", [{ key: "intro", step: 3, slots: [{ name: "body", empty: true }, { name: "body", empty: true }] }]);
  await fails(/page intro step 3 slot body: .*duplicate/);
});

it("retains a nonempty slot root when all its fragments are reveal-hidden", async () => {
  layout(); fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0" data-reveal-hidden>Future</p></div>',
    [{ key: "intro", step: 3, slots: [{ name: "body", empty: false }] }]);
  const slot = (await measured()).pages[0].slots[0];
  expect(slot.fragments).toEqual([]);
  expect(slot.frame?.w).toBeGreaterThan(0);
});

it("permits the identity transform on the slide root for line-box measurement", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>');
  browser.styles.set(slide, { transform: "matrix(1, 0, 0, 1, 0, 0)" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it.each([
  '[{"key":"intro","step":3}]',
  '[{"key":"intro","step":3,"slots":[{"name":"body"}]}]',
  '[{"key":"intro","step":3,"slots":[{"name":"body","empty":"false"}]}]'
])("rejects missing or invalid Rust slot metadata: %s", async (record) => {
  layout(); fixture("");
  document.getElementById("peitho-export-pages")!.textContent = record;
  await fails(/Invalid Rust export measurement page records/);
});


it("uses the slot content box and fragment-relative text end", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Text</p></div>`);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const slot = slide.querySelector("div")!;
  const p = slide.querySelector("p")!;
  browser.boxes.set(slot, rect(10, 20, 600, 200));
  browser.styles.set(slot, { borderLeftWidth: "2px", borderTopWidth: "2px", borderRightWidth: "2px", borderBottomWidth: "2px",
    paddingLeft: "10px", paddingTop: "15px", paddingRight: "20px", paddingBottom: "25px" });
  browser.boxes.set(p, rect(22, 70, 400, 80));
  browser.probeBoxes.set(p, { top: 77, bottom: 137 });
  browser.lines.set(p.firstChild!, [rect(22, 77, 200, 30), rect(22, 107, 200, 30)]);
  const measuredSlot = (await measured()).pages[0].slots[0];
  expect(measuredSlot.frame).toEqual({ x: 22, y: 37, w: 566, h: 156 });
  expect(measuredSlot.fragments[0].content).toMatchObject({ kind: "text", textEndPx: 67,
    paragraphs: [{ spaceBeforePx: 7, marginLeftPx: 0, marginRightPx: 166, linePitchPx: 30 }] });
});

it.each(["left", "center", "right"])("measures an inline title's wrap column for %s alignment", async (textAlign) => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->Title<!--peitho-frag--></span></h1>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const heading = slide.querySelector("h1")!;
  const slot = heading.querySelector("span")!;
  browser.boxes.set(heading, rect(120, 240, 640, 100));
  browser.styles.set(heading, { textAlign, paddingLeft: "20px", paddingRight: "20px" });
  browser.styles.set(slot, { textAlign });
  const x = textAlign === "left" ? 140 : textAlign === "center" ? 390 : 640;
  browser.lines.set(slot.firstChild!, [rect(x, 240, 100, 30)]);
  browser.lines.set(slot.childNodes[1], [rect(x, 240, 100, 30)]);
  const result = (await measured()).pages[0].slots[0];
  expect(result.frame).toEqual({ x: 40, y: 40, w: 600, h: 100 });
  expect(result.fragments[0].rect).toEqual({ x: x - 100, y: 40, w: 100, h: 100 });
  expect(result.fragments[0].content).toMatchObject({ paragraphs: [{ marginLeftPx: 0, marginRightPx: 0 }] });
});

function generatedTitle(options: { align?: string; wrapped?: boolean; selector?: "::before" | "::after";
  position?: string; x?: number } = {}) {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First second<!--peitho-frag--></span></h1>');
  const heading = slide.querySelector("h1")!, slot = slide.querySelector("span")!;
  const height = options.wrapped ? 60 : 30;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(heading, rect(100, 100, 600, height));
  browser.boxes.set(slot, rect(100, 100, 600, height));
  browser.styles.set(heading, { textAlign: options.align ?? "left" });
  browser.styles.set(slot, { textAlign: options.align ?? "left" });
  browser.pseudos.set(slot, { [options.selector ?? "::before"]: {
    content: '"// "', display: "inline", position: options.position ?? "static"
  } });
  browser.probeBoxes.set(heading, { top: 100, bottom: 100 + height,
    startBottom: options.selector !== "::after" && !["absolute", "fixed"].includes(options.position ?? "static") ? 130 : 100 });
  const boxes = [rect(options.x ?? 140, 103, 100, 24),
    ...(options.wrapped ? [rect(100, 133, 180, 24)] : [])];
  browser.lines.set(slot.childNodes[0], boxes);
  browser.lines.set(slot.childNodes[1], boxes);
  return { browser, slide, heading, slot };
}

it.each([false, true])("measures leading inline content as only a first-line indent (wrapped: %s)", async wrapped => {
  generatedTitle({ wrapped });
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 },
    marginLeftPx: 0, marginRightPx: 0, softWrapped: wrapped });
});

it.each(["text-indent", "leading padded code", "measured origin only"])(
  "measures every left paragraph without a cause detector: %s", async kind => {
    const browser = layout();
    const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
      + '<code>First second third</code></p>');
    const paragraph = slide.querySelector("p")!, code = slide.querySelector("code")!;
    if (kind === "text-indent") browser.styles.set(paragraph, { textIndent: "2em" });
    if (kind === "leading padded code") browser.styles.set(code, { paddingLeft: "48px" });
    browser.boxes.set(paragraph, rect(110, 220, 200, 60));
    browser.boxes.set(code, rect(110, 220, 200, 60));
    browser.lines.set(code.firstChild!, [rect(158, 223, 150, 24), rect(110, 253, 160, 24)]);
    expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 48 },
      marginLeftPx: 0, marginRightPx: 0, softWrapped: true });
  });

it("uses the first exported glyph rather than the union of overlapping runs for a left start", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<code>First</code><em>second</em></p>');
  browser.lines.set(slide.querySelector("code")!.firstChild!, [rect(150, 223, 80, 24)]);
  browser.lines.set(slide.querySelector("em")!.firstChild!, [rect(130, 223, 80, 24)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 } });
});

it.each(["empty inline box", "retained layout text", "hidden retained inline box"])("measures the same first-line offset for %s", async kind => {
  const { browser, heading, slot } = generatedTitle();
  browser.pseudos.delete(slot);
  const decoration = document.createElement("span");
  if (kind !== "empty inline box") {
    if (kind === "retained layout text") decoration.textContent = "// ";
    else browser.styles.set(decoration, { display: "inline-block", visibility: "hidden" });
    heading.prepend(decoration);
  } else {
    slot.insertBefore(decoration, slot.childNodes[1]);
    browser.styles.set(decoration, { display: "inline-block" });
  }
  browser.boxes.set(decoration, rect(100, 100, 40, 30));
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 }, marginLeftPx: 0, marginRightPx: 0 });
});

it.each([0, 1 / 64, -1 / 64])("omits a first-line offset within the shared text tolerance: %s", async offset => {
  generatedTitle({ x: 100 + offset });
  expect(paragraphs(await measured())[0]).not.toHaveProperty("displacement");
});

it("keeps a wrapped zero-advance inline prefix native while omitting zero from the wire", async () => {
  const { browser, slot } = generatedTitle({ wrapped: true, x: 100 });
  browser.pseudos.set(slot, { "::before": { content: '"\u200b"', display: "inline" } });
  browser.probeBoxes.set(slot, { top: 100, bottom: 160 });
  const result = paragraphs(await measured())[0];
  expect(result.softWrapped).toBe(true);
  expect(result).not.toHaveProperty("displacement");
});

it("ignores collapsed whitespace before leading generated content when finding the first glyph", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">\n <em>Title</em></p>');
  const paragraph = slide.querySelector("p")!, text = slide.querySelector("em")!;
  browser.pseudos.set(text, { "::before": { content: '"// "', display: "inline" } });
  browser.lines.set(paragraph.firstChild!, [rect(110, 223, 0, 24)]);
  browser.lines.set(text.firstChild!, [rect(150, 223, 80, 24)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 } });
});

it("measures the first-line offset in slide coordinates against the body, independently of ink", async () => {
  const { browser, slide, heading, slot } = generatedTitle();
  browser.boxes.set(slide, rect(200, 70, 1280, 720));
  browser.boxes.set(heading, rect(300, 170, 600, 30));
  browser.probeBoxes.set(heading, { top: 170, bottom: 200, startBottom: 200 });
  browser.boxes.set(slot, rect(340, 170, 100, 30));
  for (const node of [slot.childNodes[0], slot.childNodes[1]]) browser.lines.set(node, [rect(340, 173, 100, 24)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 }, marginLeftPx: 0, marginRightPx: 0 });
});

it.each(["absolute", "fixed"])("keeps an out-of-flow %s pseudo out of first-line geometry", async position => {
  generatedTitle({ position, x: 100 });
  expect(paragraphs(await measured())[0]).not.toHaveProperty("displacement");
});

it.each([
  { align: "center", selector: "::before" as const, x: 370, shift: 20 },
  { align: "center", selector: "::after" as const, x: 330, shift: -20 },
  { align: "right", selector: "::before" as const, x: 600, shift: 0 },
  { align: "right", selector: "::after" as const, x: 560, shift: -40 },
])("preserves the measured anchor in an explicit field: $align $selector", async ({ align, selector, x, shift }) => {
  generatedTitle({ align, selector, x });
  const paragraph = paragraphs(await measured())[0];
  expect(paragraph).toMatchObject({ marginLeftPx: 0, marginRightPx: 0, softWrapped: false });
  if (shift) expect(paragraph).toMatchObject({ displacement: { kind: "alignmentShift", px: shift, lineWidthPx: 100 } });
  else expect(paragraph).not.toHaveProperty("displacement");
  if (paragraph.displacement) expect(paragraph.displacement.kind).toBe("alignmentShift");
});

it("keeps left-aligned trailing inline content native without changing its column", async () => {
  generatedTitle({ selector: "::after", x: 100, wrapped: true });
  expect(paragraphs(await measured())[0]).toMatchObject({ marginLeftPx: 0, marginRightPx: 0, softWrapped: true });
  expect(paragraphs(await measured())[0]).not.toHaveProperty("displacement");
});

it.each(["center", "right"])("preserves main's inlineMidLineWrap reason before retained %s content", async align => {
  generatedTitle({ align, wrapped: true });
  expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "inlineMidLineWrap" });
});

it.each(["img", "svg", "empty span"])("rasterizes a wrapping centered singleton after a retained %s box", async tag => {
  const { browser, heading, slot } = generatedTitle({ align: "center", wrapped: true, x: 150 });
  browser.pseudos.delete(slot);
  browser.probeBoxes.set(heading, { top: 100, startBottom: 100, bottom: 160 });
  const box = document.createElement(tag === "empty span" ? "span" : tag);
  heading.prepend(box);
  browser.styles.set(box, { display: "inline-block" });
  browser.boxes.set(box, rect(100, 100, 40, 30));
  if (box instanceof HTMLImageElement) browser.image(box, true);
  expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "unrepresentableInlineContent" });
});

it.each(["img", "svg"])("rasterizes a multi-fragment inline slot after a retained %s box", async tag => {
  const browser = layout();
  const slide = fixture(`<h1><${tag} class="logo"></${tag}><span data-peitho-slot="title" data-peitho-accepts="inline">`
    + '<!--peitho-frag title:0-->First<!--peitho-frag--> <!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>');
  const logo = slide.querySelector(".logo")!, slot = slide.querySelector("[data-peitho-slot]")!;
  browser.styles.set(logo, { display: "inline" });
  browser.boxes.set(logo, rect(110, 220, 40, 30));
  if (logo instanceof HTMLImageElement) browser.image(logo, true);
  browser.lines.set(slot.childNodes[1], [rect(150, 223, 50, 24)]);
  browser.lines.set(slot.childNodes[5], [rect(206, 223, 70, 24)]);
  const measuredSlot = (await measured()).pages[0].slots[0];
  expect(measuredSlot.raster?.reasons.some(entry => entry.reason.kind === "unrepresentableInlineContent")).toBe(true);
  expect(measuredSlot.fragments.every(fragment => fragment.content.kind === "slotRaster")).toBe(true);
});

it("rasterizes a native-marker item whose exported text follows a retained image", async () => {
  const browser = layout();
  const slide = fixture('<ul><li data-peitho-slot="body" data-peitho-accepts="inline"><img>'
    + '<!--peitho-frag body:0-->Item<!--peitho-frag--></li></ul>');
  const image = slide.querySelector("img")!, item = slide.querySelector("li")!;
  browser.image(image, true);
  browser.styles.set(image, { display: "inline" });
  browser.boxes.set(image, rect(110, 220, 40, 30));
  browser.lines.set(item.childNodes[2], [rect(150, 223, 80, 24)]);
  expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "unrepresentableInlineContent" });
});

it("rasterizes justified text after an inline generated box", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">First second</p>');
  const p = slide.querySelector("p")!;
  browser.styles.set(p, { textAlign: "justify" });
  browser.pseudos.set(p, { "::before": { content: '\"// \"', display: "inline" } });
  browser.lines.set(p.firstChild!, [rect(150, 223, 100, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toMatchObject({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each<Record<string, string>>([{ visibility: "hidden" }, { opacity: "0" }, { display: "none" }, { contentVisibility: "hidden" }])(
  "keeps main's native wrapping geometry after an empty spacer hidden by paint: %j", async hidden => {
    const { browser, heading, slot } = generatedTitle({ align: "center", wrapped: true, x: 150 });
    browser.pseudos.delete(slot);
    browser.probeBoxes.set(heading, { top: 100, startBottom: 100, bottom: 160 });
    const spacer = document.createElement("span");
    heading.prepend(spacer);
    browser.styles.set(spacer, { display: "inline-block", ...hidden });
    browser.boxes.set(spacer, rect(100, 100, 40, 30));
    expect(paragraphs(await measured())[0]).toMatchObject({ softWrapped: true });
  });

it.each(["static", "absolute", "fixed"])("counts generated boxes in a measured gap only when they participate in inline flow: %s", async position => {
  const { browser, heading, slot } = generatedTitle({ align: "center", wrapped: true, x: 150 });
  browser.probeBoxes.set(heading, { top: 100, startBottom: 100, bottom: 160 });
  browser.pseudos.set(slot, { "::before": { content: '\"\"', display: "inline-block", position,
    width: "40px", height: "30px" } });
  const result = await measured();
  if (position === "static") expect(result.pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "unrepresentableInlineContent" });
  else expect(paragraphs(result)[0]).toMatchObject({ softWrapped: true });
});

it("exports a superscript whose midpoint equals the ordinary line anchor's bottom", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><span>Text</span><sup>1</sup></p>');
  const sup = slide.querySelector("sup")!;
  browser.styles.set(sup, { verticalAlign: "super" });
  browser.lines.set(slide.querySelector("span")!.firstChild!, [rect(110, 223, 50, 24)]);
  // Main includes a glyph at the ordinary anchor's bottom in that line.
  browser.lines.set(sup.firstChild!, [rect(160, 243, 10, 8)]);
  const result = await measured();
  expect(result).toEqual(mainMeasurements.measurements["superscript-midpoint-at-line-bottom"]);
  expect(paragraphs(result)[0]).toMatchObject({ linePitchPx: 30, softWrapped: false });
  const { textLineGeometry } = await import("../src/exportLineBoxes");
  expect(textLineGeometry([rect(110, 223, 50, 24)], [rect(160, 243, 10, 8)]))
    .toMatchObject({ count: 1, ambiguous: false });
});

it.each(["::before", "::after"])("#904 rasterizes a mid-line %s between exported text runs", async selector => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + 'First <em>second</em> last</p>');
  const paragraph = slide.querySelector("p")!;
  browser.lines.set(paragraph.firstChild!, [rect(110, 223, 50, 24)]);
  browser.lines.set(slide.querySelector("em")!.firstChild!, [rect(190, 223, 50, 24)]);
  browser.lines.set(paragraph.lastChild!, [rect(240, 223, 50, 24)]);
  browser.pseudos.set(slide.querySelector("em")!, { [selector]: { content: '"// "', display: "inline" } });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it("#904 rasterizes a mid-line empty sized span with the one updated recording", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text <span class="icon"></span> more</p>');
  const p = slide.querySelector("p")!, icon = slide.querySelector(".icon")!;
  browser.styles.set(icon, { display: "inline-block", width: "30px", height: "24px" });
  browser.boxes.set(icon, rect(160, 223, 30, 24));
  browser.lines.set(p.firstChild!, [rect(110, 223, 50, 24)]);
  browser.lines.set(p.lastChild!, [rect(190, 223, 50, 24)]);
  const result = await measured();
  expect(result).toEqual(mainMeasurements.measurements["mid-line-empty-sized-span"]);
  expect(result.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each([
  { name: "annotation wider than its base at the column edge", baseX: 120, baseWidth: 20, rtX: 110, rtWidth: 40, tailX: 150 },
  { name: "the wider annotation offset +10", baseX: 120, baseWidth: 20, rtX: 120, rtWidth: 40, tailX: 150 },
  { name: "the existing narrower annotation offset +10", baseX: 110, baseWidth: 50, rtX: 120, rtWidth: 30, tailX: 160 },
])("omits displacement when the first ruby line skips $name", async ({ baseX, baseWidth, rtX, rtWidth, tailX }) => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><ruby>字<rt>よみがな</rt></ruby><span> text</span></p>');
  const ruby = slide.querySelector("ruby")!, rt = slide.querySelector("rt")!;
  browser.styles.set(ruby, { display: "ruby" });
  browser.styles.set(rt, { display: "ruby-text", fontSize: "12px" });
  browser.lines.set(ruby.firstChild!, [rect(baseX, 223, baseWidth, 24)]);
  browser.lines.set(rt.firstChild!, [rect(rtX, 201, rtWidth, 12)]);
  browser.lines.set(slide.querySelector("span")!.firstChild!, [rect(tailX, 223, 50, 24)]);
  const paragraph = paragraphs(await measured())[0];
  // The annotation is still an exported run, so omitting its separate anchor
  // from the boundary line cannot establish an additional first-line advance.
  expect(paragraph).not.toHaveProperty("displacement");
});

it.each(["left", "justify"])("counts a display:contents pseudo at the start of a %s paragraph", async align => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>');
  const p = slide.querySelector("p")!;
  browser.styles.set(p, { textAlign: align });
  browser.pseudos.set(p, { "::before": { content: '"// "', display: "contents" } });
  browser.lines.set(p.firstChild!, [rect(150, 223, 100, 24)]);
  const result = await measured();
  if (align === "left") expect(paragraphs(result)[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 } });
  else expect(result.pages[0].slots[0].fragments[0].content).toMatchObject({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it("assigns a midpoint shared by two anchors to the upper line", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<sup>1</sup><span>Text</span><em>Next</em></p>');
  const p = slide.querySelector("p")!, sup = slide.querySelector("sup")!;
  browser.boxes.set(p, rect(110, 220, 200, 60));
  browser.styles.set(sup, { verticalAlign: "super" });
  browser.lines.set(sup.firstChild!, [rect(150, 243, 10, 8)]);
  browser.lines.set(slide.querySelector("span")!.firstChild!, [rect(160, 223, 50, 24)]);
  browser.lines.set(slide.querySelector("em")!.firstChild!, [rect(110, 247, 50, 24)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 },
    linePitchPx: 30, softWrapped: true });
});

it.each(["::before", "::after"])("keeps main's native boundary line for %s beside a skipped exported glyph", async selector => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<span>Text</span><sup>1</sup><em>tail</em></p>');
  const p = slide.querySelector("p")!, sup = slide.querySelector("sup")!;
  browser.styles.set(p, { textAlign: selector === "::before" ? "justify" : "right" });
  browser.styles.set(sup, { position: "relative", verticalAlign: "super" });
  browser.lines.set(slide.querySelector("span")!.firstChild!, [rect(150, 223, 50, 24)]);
  browser.lines.set(sup.firstChild!, [rect(200, selector === "::before" ? 201 : 263, 10, 8)]);
  browser.lines.set(slide.querySelector("em")!.firstChild!, [rect(210, 223, 60, 24)]);
  browser.pseudos.set(p, { [selector]: { content: '\"// \"', display: "inline" } });
  const paragraph = paragraphs(await measured())[0];
  expect(paragraph).not.toHaveProperty("displacement");
  expect(paragraph.runs.map(run => run.text).join("")).toBe("Text1tail");
});

it("keeps the first-line measurement when only a middle line skips an exported glyph", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<span>First</span><em>Middle</em><sup>1</sup><i>tail</i><strong>Last</strong></p>');
  browser.boxes.set(slide.querySelector("p")!, rect(110, 220, 200, 90));
  browser.styles.set(slide.querySelector("sup")!, { position: "relative", verticalAlign: "super" });
  for (const [selector, box] of [
    ["span", rect(150, 223, 80, 24)], ["em", rect(110, 253, 80, 24)], ["sup", rect(190, 246, 10, 8)],
    ["i", rect(200, 253, 30, 24)], ["strong", rect(110, 283, 80, 24)]
  ] as const) browser.lines.set(slide.querySelector(selector)!.firstChild!, [box]);
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 } });
});

it.each(["::before", "::after"].flatMap(selector => ["p", "pre"].map(tag => ({ selector, tag }))))(
  "does not attach a container's $selector to the wrong inline segment beside a nested $tag", async ({ selector, tag }) => {
  const browser = layout();
  const nested = `<${tag}>${tag === "pre" ? "  " : "Block"}</${tag}>`;
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="list"><li data-peitho-frag="body:0">'
    + (selector === "::before" ? nested + 'Tail' : 'First' + nested) + '</li></ul>');
  const li = slide.querySelector("li")!, p = slide.querySelector(tag)!;
  browser.styles.set(li, { listStyleType: "none", textAlign: selector === "::before" ? "justify" : "right" });
  browser.styles.set(p, { textAlign: selector === "::before" ? "justify" : "right" });
  browser.boxes.set(li, rect(110, 220, 200, 60));
  browser.boxes.set(p, rect(110, selector === "::before" ? 220 : 250, 200, 30));
  const tail = selector === "::before" ? li.lastChild! : li.firstChild!;
  browser.lines.set(p.firstChild!, [rect(selector === "::before" ? 110 : 260,
    selector === "::before" ? 223 : 253, 50, 24)]);
  browser.lines.set(tail, [rect(150, selector === "::before" ? 253 : 223, 100, 24)]);
  browser.probeBoxes.set(tail, { top: selector === "::before" ? 250 : 220,
    bottom: selector === "::before" ? 280 : 250 });
  const before = await measured();
  browser.pseudos.set(li, { [selector]: { content: '\"// \"', display: "inline" } });
  expect(await measured()).toEqual(before);
});

it("rasterizes a native list marker plus leading inline content without double-counting indent", async () => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="list">'
    + '<li data-peitho-frag="body:0">Item</li></ul>');
  const item = slide.querySelector("li")!;
  browser.pseudos.set(item, { "::before": { content: '"// "', display: "inline" } });
  browser.lines.set(item.firstChild!, [rect(150, 223, 80, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toMatchObject({
    kind: "raster", reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } }
  });
});

it("measures the advance of an inside marker retained in the background by the same first-line rule", async () => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="list"><li data-peitho-frag="body:0">Item</li></ul>');
  const item = slide.querySelector("li")!;
  browser.styles.set(item, { listStylePosition: "inside" });
  browser.lines.set(item.firstChild!, [rect(150, 223, 80, 24)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 }, list: { marker: { style: "none" } } });
});

it.each(["center", "right"])("measures a single %s line without generated content or a sibling", async align => {
  const { browser, slot } = generatedTitle({ align, x: align === "center" ? 370 : 560 });
  browser.pseudos.delete(slot);
  expect(paragraphs(await measured())[0]).toMatchObject({ marginLeftPx: 0, marginRightPx: 0,
    displacement: { kind: "alignmentShift", px: align === "center" ? 20 : -40, lineWidthPx: 100 } });
});

it.each(["center", "right"])("omits a zero %s shift within the shared tolerance", async align => {
  const { browser, slot } = generatedTitle({ align, x: (align === "center" ? 350 : 600) + 1 / 64 });
  browser.pseudos.delete(slot);
  const p = paragraphs(await measured())[0];
  expect(p).not.toHaveProperty("displacement");
});

it.each(["center", "right"].flatMap(align => [0, 1 / 128, 1 / 64].map(overflow => ({ align, overflow }))))(
  "leaves validator rounding slack at the start of a $align line (overflow: $overflow)", async ({ align, overflow }) => {
    const { browser, slot } = generatedTitle({ align, x: 100 - overflow });
    browser.pseudos.delete(slot);
    const paragraph = paragraphs(await measured())[0];
    if (overflow) expect(paragraph).not.toHaveProperty("displacement");
    else expect(paragraph).toMatchObject({ displacement: { kind: "alignmentShift",
      px: align === "center" ? -250 : -500, lineWidthPx: 100 } });
  });

it.each([0, 1 / 128, 1 / 64])("leaves validator rounding slack at the end of a centered line (overflow: %s)", async overflow => {
  const { browser, slot } = generatedTitle({ align: "center", x: 600 + overflow });
  browser.pseudos.delete(slot);
  const paragraph = paragraphs(await measured())[0];
  if (overflow) expect(paragraph).not.toHaveProperty("displacement");
  else expect(paragraph).toMatchObject({ displacement: { kind: "alignmentShift", px: 250, lineWidthPx: 100 } });
});

it.each(["center", "right"])("keeps main's wrapped %s result for spacing without retained ink", async align => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><code>First second third</code></p>');
  const paragraph = slide.querySelector("p")!, code = slide.querySelector("code")!;
  browser.styles.set(paragraph, { textAlign: align });
  browser.styles.set(code, { textAlign: align, paddingLeft: "40px" });
  browser.boxes.set(paragraph, rect(110, 220, 200, 60));
  browser.lines.set(code.firstChild!, [rect(150, 223, 160, 24), rect(110, 253, 100, 24)]);
  const p = paragraphs(await measured())[0];
  expect(p).toMatchObject({ softWrapped: true, marginLeftPx: 0, marginRightPx: 0 });
  expect(p).not.toHaveProperty("displacement");
});

it.each(["text", "painted box", "empty unpainted box", "spacing", "zero advance"])("#904 rasterizes a mid-line pseudo with space, paint or unresolved height: %s", async kind => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<span>First</span><em>second</em></p>');
  const second = slide.querySelector("em")!;
  browser.pseudos.set(second, { "::before": { display: "inline-block",
    content: kind === "text" ? '\"// \"' : '\"\"', width: kind === "zero advance" ? "0px" : "30px",
    ...(kind === "painted box" ? { backgroundColor: "rgb(0, 0, 0)", height: "20px" } : {}) } });
  if (kind === "empty unpainted box") browser.pseudos.set(second, { "::before": { content: '\"\"',
    display: "inline-block", width: "0px", height: "0px", marginLeft: "30px", backgroundColor: "rgb(0, 0, 0)" } });
  browser.lines.set(slide.querySelector("span")!.firstChild!, [rect(110, 223, 50, 24)]);
  browser.lines.set(second.firstChild!, [rect(kind === "zero advance" ? 160 : 190, 223, 50, 24)]);
  const content = (await measured()).pages[0].slots[0].fragments[0].content;
  expect(content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each([false, true])("#904 rasterizes mid-line retained ink even with zero measured advance (space: %s)", async space => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + `<span>First</span>${space ? " " : ""}<em>second</em></p>`);
  browser.pseudos.set(slide.querySelector("em")!, { "::before": { content: '\"x\"', display: "inline-block", width: "0px" } });
  browser.lines.set(slide.querySelector("span")!.firstChild!, [rect(110, 223, 50, 24)]);
  if (space) browser.lines.set(slide.querySelector("p")!.childNodes[1], [rect(160, 223, 6, 24)]);
  browser.lines.set(slide.querySelector("em")!.firstChild!, [rect(space ? 166 : 160, 223, 50, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each(["left", "center", "right"])("does not attribute a later spacing displacement to zero-advance leading ink: %s", async align => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">First second third</p>');
  const p = slide.querySelector("p")!;
  browser.styles.set(p, { textAlign: align });
  browser.pseudos.set(p, { "::before": { content: '\"x\"', display: "inline-block", width: "0px" } });
  browser.boxes.set(p, rect(110, 220, 200, 60));
  browser.lines.set(p.firstChild!, [rect(align === "left" ? 110 : align === "center" ? 160 : 210, 223, 100, 24),
    rect(150, 253, 100, 24)]);
  const paragraph = paragraphs(await measured())[0];
  expect(paragraph).not.toHaveProperty("displacement");
});

it.each(["center", "right"])("rasterizes a displaced last %s line beside retained trailing ink", async align => {
  const { browser, heading, slot } = generatedTitle({ align, wrapped: true, selector: "::after" });
  browser.probeBoxes.set(heading, { top: 100, bottom: 160 });
  const boxes = [rect(100, 103, 600, 24),
    rect(align === "center" ? 290 : 480, 133, 180, 24)];
  browser.lines.set(slot.childNodes[0], boxes);
  browser.lines.set(slot.childNodes[1], boxes);
  expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "unrepresentableInlineContent" });
});

it("keeps a native marker's margins and negative hanging indent when extra displacement is spacing only", async () => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="list"><li data-peitho-frag="body:0">'
    + '<code>Item</code></li></ul>');
  browser.styles.set(slide.querySelector("ul")!, { paddingInlineStart: "24px" });
  browser.styles.set(slide.querySelector("code")!, { paddingLeft: "40px" });
  browser.lines.set(slide.querySelector("code")!.firstChild!, [rect(150, 223, 80, 24)]);
  const p = paragraphs(await measured())[0];
  expect(p).toMatchObject({ marginLeftPx: 0, marginRightPx: 0, list: { hangingPx: 24, marker: { style: "disc" } } });
  expect(p).not.toHaveProperty("displacement");
});

it("measures a retained inside marker's first-line advance while wrapped later lines return to the column", async () => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="list"><li data-peitho-frag="body:0">First second third</li></ul>');
  const item = slide.querySelector("li")!;
  browser.styles.set(item, { listStylePosition: "inside" });
  browser.boxes.set(item, rect(110, 220, 200, 60));
  browser.lines.set(item.firstChild!, [rect(150, 223, 120, 24), rect(110, 253, 180, 24)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 40 }, softWrapped: true,
    marginLeftPx: 0, marginRightPx: 0, list: { marker: { style: "none" } } });
});

it("keeps later inline fragments' mid-line starts out of first-line indent geometry", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag--> <!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>');
  const slot = slide.querySelector("span")!;
  browser.lines.set(slot.childNodes[1], [rect(110, 223, 50, 24)]);
  browser.lines.set(slot.childNodes[5], [rect(170, 223, 70, 24)]);
  const result = await measured();
  expect(paragraphs(result, 0)[0]).not.toHaveProperty("displacement");
  expect(paragraphs(result, 1)[0]).not.toHaveProperty("displacement");
});

it.each(["left", "center", "right"])("keeps a production two-heading %s slot native beside an absolute after accent", async align => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag--> <!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>');
  const heading = slide.querySelector("h1")!, slot = slide.querySelector("span")!;
  browser.styles.set(heading, { textAlign: align });
  browser.styles.set(slot, { textAlign: align });
  browser.boxes.set(heading, rect(110, 220, 600, 30));
  const x = align === "left" ? 110 : align === "center" ? 347 : 584;
  browser.lines.set(slot.childNodes[1], [rect(x, 223, 50, 24)]);
  browser.lines.set(slot.childNodes[5], [rect(x + 56, 223, 70, 24)]);
  const separator = document.createRange();
  separator.selectNodeContents(slot.childNodes[3]);
  expect(Array.from(separator.getClientRects())).toEqual([rect(x + 50, 223, 6, 24)]);
  const before = await measured();
  browser.pseudos.set(heading, { "::after": { content: '\"\"', display: "block", position: "absolute",
    bottom: "0px", left: "0px", width: "60px", height: "4px", backgroundColor: "rgb(255, 0, 0)" } });
  const result = await measured();
  expect(result).toEqual(before);
  const measuredSlot = result.pages[0].slots[0];
  expect(measuredSlot).not.toHaveProperty("raster");
  expect(measuredSlot.fragments.map(fragment => fragment.content.kind)).toEqual(["text", "text"]);
  for (const paragraph of [paragraphs(result, 0)[0], paragraphs(result, 1)[0]]) expect(paragraph).not.toHaveProperty("displacement");
});

it.each(["absolute", "fixed", "block before", "inline after"])("keeps justified text-indent geometry native beside %s content", async shape => {
  const { browser, heading, slot } = generatedTitle({ align: "justify", x: 120 });
  browser.styles.set(heading, { textAlign: "justify", textIndent: "20px" });
  browser.pseudos.delete(slot);
  const before = await measured();
  const selector = shape === "block before" ? "::before" : "::after";
  browser.pseudos.set(heading, { [selector]: { content: '\"\"', display: shape === "inline after" ? "inline-block" : "block",
    position: shape === "absolute" || shape === "fixed" ? shape : "static",
    bottom: "0px", left: "0px", width: "60px", height: "4px", backgroundColor: "rgb(255, 0, 0)" } });
  const result = await measured();
  expect(result).toEqual(before);
  expect(result.pages[0].slots[0]).not.toHaveProperty("raster");
  expect(paragraphs(result)[0]).not.toHaveProperty("displacement");
});

it("ignores retained leading and trailing whitespace with positive-width rects in the same inline context", async () => {
  const { browser, heading, slot } = generatedTitle({ align: "justify", x: 120 });
  browser.pseudos.delete(slot);
  heading.prepend(" \n");
  heading.append("\t ");
  browser.lines.set(heading.firstChild!, [rect(100, 103, 20, 24)]);
  browser.lines.set(heading.lastChild!, [rect(220, 103, 20, 24)]);
  const result = await measured();
  expect(result.pages[0].slots[0]).not.toHaveProperty("raster");
  expect(paragraphs(result)[0]).not.toHaveProperty("displacement");
});

it.each(["left", "center", "right"])("uses the whole %s slot line when an in-flow before advances no exported glyph", async align => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag--> <!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>');
  const heading = slide.querySelector("h1")!, slot = slide.querySelector("span")!;
  browser.styles.set(heading, { textAlign: align });
  browser.styles.set(slot, { textAlign: align });
  browser.boxes.set(heading, rect(100, 100, 600, 30));
  browser.probeBoxes.set(heading, { top: 100, bottom: 130 });
  browser.pseudos.set(heading, { "::before": { content: '\"\"', display: "inline" } });
  const x = align === "left" ? 100 : align === "center" ? 337 : 574;
  browser.lines.set(slot.childNodes[1], [rect(x, 103, 50, 24)]);
  browser.lines.set(slot.childNodes[5], [rect(x + 56, 103, 70, 24)]);
  const result = await measured();
  expect(result.pages[0].slots[0]).not.toHaveProperty("raster");
  expect(result.pages[0].slots[0].fragments.map(fragment => fragment.content.kind)).toEqual(["text", "text"]);
});

it.each(["inline", "float"])("rasterizes a production two-heading slot behind an in-flow h1 before: %s", async shape => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag--> <!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>');
  const heading = slide.querySelector("h1")!, slot = slide.querySelector("span")!;
  browser.pseudos.set(heading, { "::before": { content: '\"// \"', display: shape === "inline" ? "inline" : "block",
    cssFloat: shape === "float" ? "left" : "none" } });
  browser.lines.set(slot.childNodes[1], [rect(150, 223, 50, 24)]);
  browser.lines.set(slot.childNodes[5], [rect(206, 223, 70, 24)]);
  const measuredSlot = (await measured()).pages[0].slots[0];
  expect(measuredSlot.raster?.reasons[0].reason).toEqual({ kind: "unrepresentableInlineContent" });
  expect(measuredSlot.fragments.map(fragment => fragment.content.kind)).toEqual(["slotRaster", "slotRaster"]);
});

it.each(["flex", "grid"])("preserves the earlier flex/grid reason for a direct %s paragraph with a block pseudo", async display => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">First second</p>');
  const p = slide.querySelector("p")!;
  browser.styles.set(p, { display, textAlign: "justify" });
  browser.pseudos.set(p, { "::before": { content: '\"// \"', display: "block" } });
  browser.lines.set(p.firstChild!, [rect(150, 223, 100, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toMatchObject({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "flexOrGrid" } } });
});

it.each(["before sibling", "after sibling"])("does not assign an empty %s pseudo to the paragraph's start", async shape => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><em></em>Text</p>');
  const p = slide.querySelector("p")!, empty = slide.querySelector("em")!;
  browser.styles.set(p, { textAlign: "justify" });
  browser.boxes.set(empty, rect(110, 223, 0, 24));
  browser.pseudos.set(empty, { [shape === "before sibling" ? "::before" : "::after"]: { content: '\"// \"', display: "inline" } });
  browser.lines.set(p.lastChild!, [rect(150, 223, 100, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it.each(["font-size-zero", "empty clip"])("reuses the #808 hidden decision for a retained %s box", async shape => {
  const { browser, heading, slot } = generatedTitle({ align: "center", wrapped: true, x: 150 });
  browser.pseudos.delete(slot);
  browser.probeBoxes.set(heading, { top: 100, startBottom: 100, bottom: 160 });
  const spacer = document.createElement("span");
  spacer.textContent = "Hidden";
  heading.prepend(spacer);
  browser.boxes.set(spacer, rect(100, 100, 40, shape === "empty clip" ? 0 : 30));
  browser.styles.set(spacer, { display: "inline-block", ...(shape === "font-size-zero"
    ? { fontSize: "0px" } : { overflowX: "hidden", overflowY: "hidden" }) });
  browser.lines.set(spacer.firstChild!, [rect(100, 100, 40, 30)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ softWrapped: true });
});

it("#904 rasterizes the whole multi-fragment inline slot around retained layout ink", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag--> <span class="layout">// </span>'
    + '<!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>');
  const slot = slide.querySelector("[data-peitho-slot]")!;
  browser.lines.set(slot.childNodes[1], [rect(110, 223, 50, 24)]);
  browser.lines.set(slot.childNodes[6], [rect(190, 223, 70, 24)]);
  const measuredSlot = (await measured()).pages[0].slots[0];
  expect(measuredSlot.raster?.reasons[0].reason).toEqual({ kind: "unrepresentableInlineContent" });
  expect(measuredSlot.fragments.map(fragment => fragment.content.kind)).toEqual(["slotRaster", "slotRaster"]);
});

it.each([false, true])("#904 rasterizes a comma pseudo between raised footnote marks across a wrap: %s", async wrapped => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + 'Claim<sup>1</sup><sup>2</sup></p>');
  const p = slide.querySelector("p")!, [first, second] = slide.querySelectorAll("sup");
  browser.boxes.set(p, rect(110, 220, 200, wrapped ? 60 : 30));
  browser.lines.set(p.firstChild!, [rect(110, 223, 100, 24)]);
  for (const mark of [first, second]) browser.styles.set(mark, { verticalAlign: "super", fontSize: "12px" });
  browser.lines.set(first.firstChild!, [rect(210, 211, 10, 12)]);
  browser.lines.set(second.firstChild!, [rect(wrapped ? 110 : 225, wrapped ? 241 : 211, 10, 12)]);
  browser.pseudos.set(second, { "::before": { content: '\",\"', display: "inline" } });
  const result = await measured();
  expect(result.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
  const api = await import("../src/exportMeasure");
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  api.restoreExportRaster(document);
  expect(JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 })).diagnostics).toEqual([]);
});

function linkIcon(pseudo: Record<string, string>, leading = false) {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + (leading ? '' : 'Before ') + '<a href="https://example.com">Link</a></p>');
  const p = slide.querySelector("p")!, link = slide.querySelector("a")!;
  if (!leading) browser.lines.set(p.firstChild!, [rect(110, 223, 60, 24)]);
  browser.lines.set(link.firstChild!, [rect(leading ? 146 : 206, 223, 50, 24)]);
  browser.pseudos.set(link, { "::before": { content: '\"\"', display: "inline-block",
    width: "26px", height: "26px", minWidth: "0px", minHeight: "0px", marginRight: "10px", ...pseudo } });
  return { browser, slide, p, link };
}

it.each(["::before", "::after"] as const)("#904 rasterizes a sized empty mid-line %s pseudo", async selector => {
  const { browser, p, link } = linkIcon({});
  if (selector === "::after") {
    browser.pseudos.set(link, { "::after": browser.pseudos.get(link)!["::before"] });
    p.append(" after");
    browser.lines.set(p.lastChild!, [rect(292, 223, 50, 24)]);
  }
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it("#904 preserves #810 first-line indentation for the same icon only at the start", async () => {
  linkIcon({}, true);
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 36 } });
});

it.each(["inline", "inline-block"])("#904 keeps an empty unpainted zero-size %s pseudo native", async display => {
  const { browser, link } = linkIcon({ display, width: "0px", height: "0px", marginRight: "0px" });
  browser.lines.set(link.firstChild!, [rect(170, 223, 50, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it.each<Record<string, string>>([
  { width: "auto" }, { minWidth: "2px" }, { paddingLeft: "2px" }, { marginRight: "2px" },
  { borderLeftWidth: "2px", borderLeftStyle: "solid" }, { backgroundImage: "linear-gradient(red, blue)" },
  { backgroundColor: "rgb(255, 0, 0)" }, { boxShadow: "0 0 2px red" }, { outlineStyle: "solid", outlineWidth: "1px" },
  { filter: "url(#paint)" }, { backdropFilter: "blur(2px)" },
])("#904 retains an empty pseudo with space, paint or unresolved size: %j", async extra => {
  linkIcon({ width: "0px", height: "0px", marginRight: "0px", ...extra });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toMatchObject({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it("#904 rasterizes a retained element between exported glyphs", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + 'Before<span class="icon"></span>After</p>');
  const p = slide.querySelector("p")!, icon = slide.querySelector(".icon")!;
  browser.styles.set(icon, { display: "inline-block" });
  browser.boxes.set(icon, rect(170, 223, 26, 26));
  browser.lines.set(p.firstChild!, [rect(110, 223, 60, 24)]);
  browser.lines.set(p.lastChild!, [rect(196, 223, 50, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toMatchObject({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it("#904 review keeps a sized blank code line native on its own line", async () => {
  const browser = layout();
  const slide = fixture('<pre data-peitho-slot="body" data-peitho-accepts="code" data-peitho-frag="body:0"><code>'
    + '<span class="code-line">First</span>\n<span class="code-line"></span>\n'
    + '<span class="code-line code-emphasized">Third</span></code></pre>');
  const pre = slide.querySelector("pre")!, code = slide.querySelector("code")!;
  browser.boxes.set(pre, rect(110, 220, 200, 90));
  browser.styles.set(pre, { whiteSpace: "pre", whiteSpaceCollapse: "preserve" });
  browser.styles.set(code, { whiteSpace: "pre", whiteSpaceCollapse: "preserve" });
  const lines = slide.querySelectorAll(".code-line");
  for (const [index, line] of lines.entries()) {
    browser.styles.set(line, { display: "inline-block", width: "200px", minHeight: "30px" });
    browser.boxes.set(line, rect(110, 220 + index * 30, 200, 30));
  }
  browser.styles.set(lines[2], { display: "inline-block", fontWeight: "700" });
  browser.lines.set(lines[0].firstChild!, [rect(110, 223, 60, 24)]);
  browser.lines.set(code.childNodes[1], [rect(170, 223, 0, 24)]);
  browser.lines.set(code.childNodes[3], [rect(110, 253, 0, 24)]);
  browser.lines.set(lines[2].firstChild!, [rect(110, 283, 60, 24)]);
  const paragraph = paragraphs(await measured())[0];
  expect(paragraph.runs.map(run => [run.text, run.breakBefore])).toEqual([["First", 0], ["Third", 2]]);
  expect(paragraph.softWrapped).toBe(false);
});

it("#904 review rasterizes a sized box at the inked end of a wrapped line", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + 'Before<span class="icon"></span><em>After</em></p>');
  const p = slide.querySelector("p")!, icon = slide.querySelector(".icon")!;
  browser.boxes.set(p, rect(110, 220, 200, 60));
  browser.styles.set(icon, { display: "inline-block" });
  browser.boxes.set(icon, rect(170, 223, 26, 24));
  browser.lines.set(p.firstChild!, [rect(110, 223, 60, 24)]);
  browser.lines.set(slide.querySelector("em")!.firstChild!, [rect(110, 253, 50, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each(["absolute", "fixed"])("#904 review keeps an out-of-flow %s element native", async position => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + 'Before<span class="badge"></span>After</p>');
  const p = slide.querySelector("p")!, badge = slide.querySelector(".badge")!;
  browser.styles.set(badge, { position, width: "20px", height: "20px", backgroundColor: "rgb(255, 0, 0)" });
  browser.boxes.set(badge, rect(170, 223, 20, 20));
  browser.lines.set(p.firstChild!, [rect(110, 223, 60, 24)]);
  browser.lines.set(p.lastChild!, [rect(170, 223, 50, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it.each(["img", "svg"])("#904 review preserves main's #810 reasons for a sibling %s at a displaced line start", async tag => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag--> '
    + `<!--peitho-frag title:1--><${tag}></${tag}>Second<!--peitho-frag--></span></h1>`);
  const heading = slide.querySelector("h1")!, slot = slide.querySelector("span")!;
  const image = slide.querySelector(tag)!;
  browser.boxes.set(heading, rect(110, 220, 200, 60));
  browser.styles.set(image, { display: "inline" });
  browser.boxes.set(image, rect(110, 250, 40, 30));
  if (image instanceof HTMLImageElement) browser.image(image, true);
  browser.lines.set(slot.childNodes[1], [rect(110, 223, 50, 24)]);
  browser.lines.set(image.nextSibling!, [rect(150, 253, 70, 24)]);
  // Main kept the shared walk's image box for #810, even though its own
  // fragment already had the embedded-element reason.
  const measuredSlot = (await measured()).pages[0].slots[0];
  expect(measuredSlot.raster?.reasons).toEqual([
    { fragment: "title:0", reason: { kind: "unrepresentableInlineContent" } },
    { fragment: "title:1", reason: { kind: "embeddedElement", tag } },
  ]);
  expect(measuredSlot.fragments.map(fragment => fragment.content.kind)).toEqual(["slotRaster", "slotRaster"]);
});

it("#904 keeps sibling inline fragments and their joining space native", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0--><em>First</em><!--peitho-frag--> '
    + '<!--peitho-frag title:1--><strong>Second</strong><!--peitho-frag--></span></h1>');
  browser.lines.set(slide.querySelector("em")!.firstChild!, [rect(110, 223, 50, 24)]);
  browser.lines.set(slide.querySelector("strong")!.firstChild!, [rect(166, 223, 70, 24)]);
  const slot = (await measured()).pages[0].slots[0];
  expect(slot).not.toHaveProperty("raster");
  expect(slot.fragments.map(fragment => fragment.content.kind)).toEqual(["text", "text"]);
});

it("#904 keeps the existing non-stacked paragraph reason before mid-line retained content", async () => {
  const { browser, p, slide } = linkIcon({});
  const quote = document.createElement("blockquote");
  quote.setAttribute("data-peitho-slot", "body");
  quote.setAttribute("data-peitho-accepts", "blocks");
  quote.setAttribute("data-peitho-frag", "body:0");
  for (const name of ["data-peitho-slot", "data-peitho-accepts", "data-peitho-frag"]) p.removeAttribute(name);
  p.replaceWith(quote);
  const other = document.createElement("p");
  other.textContent = "Overlapping paragraph";
  quote.append(p, other);
  browser.boxes.set(quote, rect(110, 220, 600, 30));
  browser.boxes.set(other, rect(300, 220, 200, 30));
  browser.lines.set(other.firstChild!, [rect(300, 223, 180, 24)]);
  expect(slide.querySelectorAll("[data-peitho-slot]")).toHaveLength(1);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toMatchObject({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "nonStackedParagraphs" } } });
});

function ancestorFloatParagraph(options: { fragmentRoot?: boolean; wrapped?: boolean; displaced?: boolean } = {}) {
  const browser = layout();
  const attributes = 'data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"';
  const slide = fixture(options.fragmentRoot
    ? `<blockquote ${attributes}><p>First second third</p></blockquote>`
    : `<blockquote><p ${attributes}>First second third</p></blockquote>`);
  const quote = slide.querySelector("blockquote")!, p = slide.querySelector("p")!;
  const height = options.wrapped === false ? 30 : 90;
  const x = options.displaced === false ? 110 : 132;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(quote, rect(110, 220, 200, height));
  browser.boxes.set(p, rect(110, 220, 200, height));
  browser.lines.set(p.firstChild!, [rect(x, 223, 150, 24),
    ...(options.wrapped === false ? [] : [rect(x, 253, 150, 24), rect(x, 283, 100, 24)])]);
  return { browser, slide, quote, p };
}

const leftFloatBefore = { content: '"“"', display: "block", cssFloat: "left" };

it.each([false, true].flatMap(fragmentRoot => ["left", "inline-start"].map(cssFloat => ({ fragmentRoot, cssFloat }))))(
  "#814 uses #810 for a wrapped paragraph beside an ancestor $cssFloat float (fragment root: $fragmentRoot)", async ({ fragmentRoot, cssFloat }) => {
    const { browser, quote } = ancestorFloatParagraph({ fragmentRoot });
    browser.pseudos.set(quote, { "::before": { ...leftFloatBefore, cssFloat } });
    expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
      reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
  });

it.each([false, true])("#814 keeps a one-line paragraph native with its indent (fragment root: %s)", async fragmentRoot => {
  const { browser, quote } = ancestorFloatParagraph({ fragmentRoot, wrapped: false });
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 22 } });
});

it.each([false, true])("#814 keeps an undisplaced paragraph below an ancestor float native (fragment root: %s)", async fragmentRoot => {
  const { browser, quote } = ancestorFloatParagraph({ fragmentRoot, displaced: false });
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  const paragraph = paragraphs(await measured())[0];
  expect(paragraph).not.toHaveProperty("displacement");
});

it("#814 keeps a centred one-line paragraph native with its alignment shift", async () => {
  const { browser, quote, p } = ancestorFloatParagraph({ wrapped: false });
  browser.styles.set(p, { textAlign: "center" });
  browser.lines.set(p.firstChild!, [rect(150, 223, 140, 24)]);
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect(paragraphs(await measured())[0]).toMatchObject({ softWrapped: false,
    displacement: { kind: "alignmentShift", px: 10, lineWidthPx: 140 } });
});

it("#814 rasterizes a wrapped centred paragraph beside an ancestor float", async () => {
  const { browser, quote, p } = ancestorFloatParagraph();
  browser.styles.set(p, { textAlign: "center" });
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it("#814 rasterizes a native-marker item beside an ancestor float", async () => {
  const browser = layout();
  const slide = fixture('<blockquote><ul><li data-peitho-slot="body" data-peitho-accepts="blocks"'
    + ' data-peitho-frag="body:0">Item</li></ul></blockquote>');
  const quote = slide.querySelector("blockquote")!, item = slide.querySelector("li")!;
  browser.styles.set(item, { display: "list-item", listStyleType: "disc" });
  browser.lines.set(item.firstChild!, [rect(132, 223, 150, 24)]);
  const before = paragraphs(await measured())[0];
  expect(before.list).toMatchObject({ marker: { style: "disc" }, continuation: false });
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it("#814 rasterizes the whole multi-fragment inline slot beside an ancestor float", async () => {
  const browser = layout();
  const slide = fixture('<blockquote><h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag--> <!--peitho-frag title:1-->Second<!--peitho-frag-->'
    + '</span></h1></blockquote>');
  const quote = slide.querySelector("blockquote")!, slot = slide.querySelector("[data-peitho-slot]")!;
  browser.lines.set(slot.childNodes[1], [rect(132, 223, 50, 24)]);
  browser.lines.set(slot.childNodes[5], [rect(188, 223, 70, 24)]);
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  const measuredSlot = (await measured()).pages[0].slots[0];
  expect(measuredSlot.raster?.reasons.map(entry => entry.reason)).toEqual([
    { kind: "unrepresentableInlineContent" }, { kind: "unrepresentableInlineContent" }]);
  expect(measuredSlot.fragments.map(fragment => fragment.content.kind)).toEqual(["slotRaster", "slotRaster"]);
});

it("#814 leaves a representable first-line gap out of #904's between-glyphs rule", async () => {
  const { browser, quote, p } = ancestorFloatParagraph();
  p.innerHTML = 'First <em>second third</em>';
  browser.boxes.set(quote, rect(110, 220, 200, 60));
  browser.boxes.set(p, rect(110, 220, 200, 60));
  browser.lines.set(p.firstChild!, [rect(132, 223, 150, 24)]);
  browser.lines.set(p.querySelector("em")!.firstChild!, [rect(110, 253, 150, 24)]);
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect(paragraphs(await measured())[0]).toMatchObject({ displacement: { kind: "firstLineIndent", px: 22 }, softWrapped: true });
});

type FloatContextBoundary = { name: string; css: Record<string, string>; parentDisplay?: string; reason?: string; hidden?: boolean };
const floatContextBoundaries: FloatContextBoundary[] = [
  { name: "left float", css: { cssFloat: "left" } },
  { name: "right float", css: { cssFloat: "right" } },
  { name: "absolute", css: { position: "absolute" } },
  { name: "fixed", css: { position: "fixed" } },
  ...["hidden", "auto", "scroll"].map(overflow => ({ name: `overflow ${overflow}`,
    css: { overflowX: overflow, overflowY: overflow } })),
  { name: "horizontal overflow", css: { overflowX: "hidden", overflowY: "visible" } },
  { name: "vertical overflow", css: { overflowX: "visible", overflowY: "hidden" } },
  ...["flow-root", "inline-block", "table", "inline-table", "table-cell", "table-caption", "flex", "inline-flex", "grid", "inline-grid"]
    .map(display => ({ name: display, css: { display } })),
  ...["flex", "inline-flex", "grid", "inline-grid"].map(parentDisplay => ({ name: `${parentDisplay} item`, css: {}, parentDisplay })),
  ...["layout", "paint", "strict", "content"].map(contain => ({ name: `contain ${contain}`, css: { contain } })),
  ...["size", "inline-size"].map(containerType => ({ name: `container-type ${containerType}`, css: { containerType } })),
  ...["auto", "hidden"].map(contentVisibility => ({ name: `content-visibility ${contentVisibility}`,
    css: { contentVisibility }, hidden: contentVisibility === "hidden" })),
  { name: "column-span all", css: { columnSpan: "all" } },
  { name: "one column", css: { columnCount: "1" }, reason: "multiColumn" },
  { name: "multiple columns", css: { columnCount: "2" }, reason: "multiColumn" },
  { name: "column width", css: { columnWidth: "160px" }, reason: "multiColumn" },
];

it.each(floatContextBoundaries)("#814 preserves the existing outcome across a $name boundary", async ({ css, parentDisplay, reason, hidden }) => {
  const { browser, quote, p } = ancestorFloatParagraph();
  const boundary = document.createElement("div");
  p.replaceWith(boundary);
  boundary.append(p);
  browser.boxes.set(boundary, rect(110, 220, 200, 90));
  browser.styles.set(boundary, css);
  if (parentDisplay) {
    const parent = document.createElement("div");
    boundary.replaceWith(parent);
    parent.append(boundary);
    browser.styles.set(parent, { display: parentDisplay });
    browser.boxes.set(parent, rect(110, 220, 200, 90));
  }
  // The synthetic offset can come from exported spacing; an outside float
  // must not explain it across an independent formatting context.
  const before = await measured();
  if (reason) expect(before.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: reason } } });
  else if (hidden) expect(before.pages[0].slots[0].fragments[0].content.kind).toBe("hidden");
  else expect(before.pages[0].slots[0].fragments[0].content.kind).toBe("text");
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect(await measured()).toEqual(before);
});

it.each<FloatContextBoundary>([
  { name: "float", css: { cssFloat: "left" } },
  { name: "absolute", css: { position: "absolute" } },
  { name: "overflow", css: { overflowX: "hidden", overflowY: "hidden" } },
  { name: "flow-root", css: { display: "flow-root" } },
  { name: "containment", css: { contain: "layout" } },
  { name: "columns", css: { columnCount: "2" }, reason: "multiColumn" },
  { name: "flex", css: { display: "flex" }, reason: "flexOrGrid" },
  { name: "grid", css: { display: "grid" }, reason: "flexOrGrid" },
])("#814 checks the paragraph's own $name boundary", async ({ css, reason }) => {
  const { browser, quote, p } = ancestorFloatParagraph();
  browser.styles.set(p, css);
  const before = await measured();
  if (reason) expect(before.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: reason } } });
  else expect(before.pages[0].slots[0].fragments[0].content.kind).toBe("text");
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect(await measured()).toEqual(before);
});

it.each(["flex", "inline-flex", "grid", "inline-grid"])("#814 ignores floats declared by a %s ancestor", async display => {
  const { browser, quote } = ancestorFloatParagraph();
  browser.styles.set(quote, { display });
  const before = await measured();
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect(await measured()).toEqual(before);
});

it.each(["flex", "grid"])("#814 ignores the %s slide root's float across its item", async display => {
  const { browser, slide } = ancestorFloatParagraph();
  browser.styles.set(slide, { display });
  const before = await measured();
  browser.pseudos.set(slide, { "::before": leftFloatBefore });
  expect(await measured()).toEqual(before);
});

it.each(["flow-root", "inline-block", "table-cell", "table-caption"])("#814 includes a %s ancestor's float inside its own context", async display => {
  const { browser, quote } = ancestorFloatParagraph();
  browser.styles.set(quote, { display });
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it("#814 passes through a display:contents ancestor", async () => {
  const { browser, quote, p } = ancestorFloatParagraph();
  const contents = document.createElement("div");
  p.replaceWith(contents);
  contents.append(p);
  browser.styles.set(contents, { display: "contents" });
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each(["pseudo", "element"])("#814 includes a display:contents ancestor's %s float", async contributor => {
  const { browser, p } = ancestorFloatParagraph();
  const contents = document.createElement("div");
  contents.className = "slot-body";
  for (const attribute of ["data-peitho-slot", "data-peitho-accepts"]) {
    contents.setAttribute(attribute, p.getAttribute(attribute)!);
    p.removeAttribute(attribute);
  }
  p.replaceWith(contents);
  contents.append(p);
  browser.styles.set(contents, { display: "contents" });
  if (contributor === "pseudo") browser.pseudos.set(contents, { "::before": leftFloatBefore });
  else {
    const floating = document.createElement("span");
    contents.prepend(floating);
    browser.styles.set(floating, { display: "block", cssFloat: "left" });
    browser.boxes.set(floating, rect(110, 223, 22, 24));
  }
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it("#814 collects floats above an overflow:clip wrapper in the same context", async () => {
  const { browser, quote, p } = ancestorFloatParagraph();
  const wrapper = document.createElement("div");
  p.replaceWith(wrapper);
  wrapper.append(p);
  browser.boxes.set(wrapper, rect(110, 220, 200, 90));
  browser.styles.set(wrapper, { overflow: "clip", overflowX: "clip", overflowY: "clip" });
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each(["left", "right"])("#814 ignores an ancestor ::after %s float", async cssFloat => {
  const { browser, quote } = ancestorFloatParagraph();
  browser.pseudos.set(quote, { "::after": { ...leftFloatBefore, cssFloat } });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it.each(["right", "inline-end"])("#814 leaves ancestor %s pseudo floats uncovered despite displaced lines", async cssFloat => {
  const { browser, quote } = ancestorFloatParagraph();
  browser.pseudos.set(quote, { "::before": { ...leftFloatBefore, cssFloat } });
  expect(paragraphs(await measured())[0]).not.toHaveProperty("displacement");
});

it.each([
  { x: 110, y: 223, h: 24, raster: true },
  { x: 132, y: 223, h: 24, raster: false }, // Touches the gap but only occupies exported ink.
  { x: 110, y: 199, h: 24, raster: false }, // Touches the ink's top edge.
  { x: 110, y: 247, h: 6, raster: false }, // Between the inked lines.
  { x: 110, y: 400, h: 24, raster: false },
])("#814 uses #810's two-dimensional gap test for an element float: %j", async ({ x, y, h, raster }) => {
  const { browser, quote } = ancestorFloatParagraph();
  const floating = document.createElement("span");
  quote.prepend(floating);
  browser.styles.set(floating, { display: "block", cssFloat: "left" });
  browser.boxes.set(floating, rect(x, y, 22, h));
  const content = (await measured()).pages[0].slots[0].fragments[0].content;
  if (raster) expect(content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
  else expect(content.kind).toBe("text");
});

it("#814 includes another exported fragment's floated picture in the gap", async () => {
  const browser = layout();
  const slide = fixture('<blockquote><img data-peitho-slot="picture" data-peitho-accepts="image" data-peitho-frag="picture:0" src="float.png">'
    + '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">First second third</p></blockquote>');
  const image = slide.querySelector("img")!, p = slide.querySelector("p")!, quote = slide.querySelector("blockquote")!;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(quote, rect(110, 220, 200, 90));
  browser.boxes.set(p, rect(110, 220, 200, 90));
  browser.boxes.set(image, rect(110, 220, 22, 90));
  browser.styles.set(image, { display: "block", cssFloat: "left" });
  browser.image(image, true);
  browser.lines.set(p.firstChild!, [rect(132, 223, 150, 24), rect(132, 253, 150, 24), rect(132, 283, 100, 24)]);
  const slots = (await measured()).pages[0].slots;
  expect(slots.find(slot => slot.name === "picture")!.fragments[0].content.kind).toBe("picture");
  expect(slots.find(slot => slot.name === "body")!.fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each([false, true])("#814 keeps the ancestor float for later paragraphs without forcing fallback below it (beside: %s)", async beside => {
  const { browser, quote, p } = ancestorFloatParagraph({ fragmentRoot: true, wrapped: false });
  const later = document.createElement("p");
  later.textContent = "Later paragraph";
  quote.append(later);
  browser.boxes.set(quote, rect(110, 220, 200, 90));
  browser.boxes.set(p, rect(110, 220, 200, 30));
  browser.boxes.set(later, rect(110, 250, 200, 60));
  browser.lines.set(later.firstChild!, [rect(beside ? 132 : 110, 253, 150, 24), rect(beside ? 132 : 110, 283, 100, 24)]);
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  if (beside) expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
  else {
    const measuredParagraphs = paragraphs(await measured());
    expect(measuredParagraphs[0]).toHaveProperty("displacement", { kind: "firstLineIndent", px: 22 });
    expect(measuredParagraphs[1]).not.toHaveProperty("displacement");
  }
});

it("#814 keeps an undisplaced fragment native under the same ancestor as a displaced fragment", async () => {
  const { browser, quote, p } = ancestorFloatParagraph();
  const later = document.createElement("p");
  later.setAttribute("data-peitho-frag", "body:1");
  later.textContent = "Below the float";
  const slot = document.createElement("div");
  for (const attribute of ["data-peitho-slot", "data-peitho-accepts"]) {
    slot.setAttribute(attribute, p.getAttribute(attribute)!);
    p.removeAttribute(attribute);
  }
  p.replaceWith(slot);
  slot.append(p, later);
  browser.boxes.set(quote, rect(110, 220, 200, 150));
  browser.boxes.set(slot, rect(110, 220, 200, 150));
  browser.boxes.set(later, rect(110, 310, 200, 60));
  browser.lines.set(later.firstChild!, [rect(110, 313, 150, 24), rect(110, 343, 100, 24)]);
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  const result = await measured();
  expect(result.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
  expect(paragraphs(result, 1)[0]).not.toHaveProperty("displacement");
});

it("#814 uses a reveal-hidden float's layout rects on every step copy", async () => {
  const { browser, slide, quote } = ancestorFloatParagraph();
  const floating = document.createElement("span");
  floating.setAttribute("data-reveal-hidden", "");
  quote.prepend(floating);
  browser.styles.set(floating, { display: "block", cssFloat: "left", visibility: "hidden" });
  browser.boxes.set(floating, rect(110, 223, 22, 90));
  const next = slide.cloneNode(true) as HTMLElement;
  next.setAttribute("data-peitho-step", "4");
  slide.after(next);
  const records = document.getElementById(protocol.pagesId)!;
  const pages = JSON.parse(records.textContent!);
  records.textContent = JSON.stringify([...pages, { ...pages[0], step: 4 }]);
  const nextQuote = next.querySelector("blockquote")!, nextParagraph = next.querySelector("p")!;
  const nextFloat = next.querySelector("span")!;
  nextFloat.removeAttribute("data-reveal-hidden");
  browser.styles.set(nextFloat, { display: "block", cssFloat: "left" });
  browser.boxes.set(next, rect(0, 0, 1280, 720));
  browser.boxes.set(nextQuote, rect(110, 220, 200, 90));
  browser.boxes.set(nextParagraph, rect(110, 220, 200, 90));
  browser.boxes.set(nextFloat, rect(110, 223, 22, 90));
  browser.lines.set(nextParagraph.firstChild!, [rect(132, 223, 150, 24), rect(132, 253, 150, 24), rect(132, 283, 100, 24)]);
  expect((await measured()).pages.map(page => page.slots[0].fragments[0].content)).toEqual([
    { kind: "raster", reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } },
    { kind: "raster", reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } },
  ]);
});

it("#814 preserves nonStackedParagraphs when the float belongs to the same fragment", async () => {
  const { browser, quote, p } = ancestorFloatParagraph({ fragmentRoot: true });
  browser.styles.set(p, { cssFloat: "left" });
  browser.boxes.set(p, rect(110, 220, 22, 90));
  browser.lines.set(p.firstChild!, [rect(110, 223, 18, 24)]);
  const beside = document.createElement("p");
  beside.textContent = "Wrapped beside the exported float";
  quote.append(beside);
  browser.boxes.set(beside, rect(110, 220, 200, 90));
  browser.lines.set(beside.firstChild!, [rect(132, 223, 150, 24), rect(132, 253, 150, 24), rect(132, 283, 100, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "nonStackedParagraphs" } } });
});

it("#814 defers a contents ancestor's float until its flex parent is known", async () => {
  const { browser, quote, p } = ancestorFloatParagraph();
  const contents = document.createElement("div");
  p.replaceWith(contents);
  contents.append(p);
  browser.styles.set(contents, { display: "contents" });
  browser.styles.set(quote, { display: "flex" });
  const before = await measured();
  expect(before.pages[0].slots[0].fragments[0].content.kind).toBe("text");
  browser.pseudos.set(contents, { "::before": leftFloatBefore });
  expect(await measured()).toEqual(before);
});

it("#814 finds a floated element through a contents sibling", async () => {
  const { browser, quote } = ancestorFloatParagraph();
  const contents = document.createElement("div"), image = document.createElement("img");
  image.src = "float.png";
  contents.append(image);
  quote.prepend(contents);
  browser.styles.set(contents, { display: "contents" });
  browser.styles.set(image, { display: "block", cssFloat: "left" });
  browser.boxes.set(image, rect(110, 223, 22, 90));
  browser.image(image, true);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each(["block flow-root", "table-row"])("#814 stops at a computed %s formatting context", async display => {
  const { browser, quote, p } = ancestorFloatParagraph();
  const wrapper = document.createElement("div");
  p.replaceWith(wrapper);
  wrapper.append(p);
  browser.styles.set(wrapper, { display });
  browser.boxes.set(wrapper, rect(110, 220, 200, 90));
  const before = await measured();
  expect(before.pages[0].slots[0].fragments[0].content.kind).toBe("text");
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect(await measured()).toEqual(before);
});

it("#814 collects floats above a one-axis clip with a two-value overflow shorthand", async () => {
  const { browser, quote, p } = ancestorFloatParagraph();
  const wrapper = document.createElement("div");
  p.replaceWith(wrapper);
  wrapper.append(p);
  browser.boxes.set(wrapper, rect(110, 220, 200, 90));
  browser.styles.set(wrapper, { overflowX: "clip", overflowY: "visible", overflow: "clip visible" });
  browser.pseudos.set(quote, { "::before": leftFloatBefore });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unrepresentableInlineContent" } } });
});

it.each(["right", "inline-end"])("#814 excludes a computed %s element float regardless of its rects", async cssFloat => {
  const { browser, quote } = ancestorFloatParagraph();
  const before = await measured();
  expect(before.pages[0].slots[0].fragments[0].content.kind).toBe("text");
  const floating = document.createElement("span");
  quote.prepend(floating);
  browser.styles.set(floating, { display: "block", cssFloat });
  // Put its synthetic rect in the gap so geometry cannot mask a missing
  // computed-float filter. Right floats are outside the collected set.
  browser.boxes.set(floating, rect(110, 223, 22, 90));
  expect(await measured()).toEqual(before);
});

it.each([{ x: 110, w: 600, left: 32, right: 32 }, { x: 90, w: 600, left: -20, right: 20 },
  { x: 110, w: 640, left: 0, right: -40 }])(
  "measures both paragraph column edges against the body box ($left/$right)", async ({ x, w, left, right }) => {
    const browser = layout();
    const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
      + '<blockquote data-peitho-frag="body:0">Text</blockquote></div>');
    browser.boxes.set(slide.querySelector("div")!, rect(110, 220, 600, 200));
    const quote = slide.querySelector("blockquote")!;
    browser.boxes.set(quote, rect(x, 240, w, 60));
    if (left === 32) browser.styles.set(quote, { paddingLeft: "32px", paddingRight: "32px" });
    expect(paragraphs(await measured())[0]).toMatchObject({ marginLeftPx: left, marginRightPx: right });
  }
);

it("reports no paragraph positions for a frameless empty fragment", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<pre data-peitho-frag="body:0"><code></code></pre></div>');
  browser.boxes.set(slide.querySelector("pre")!, rect(110, 220, 0, 0));
  expect((await measured()).pages[0].slots[0].fragments[0]).toMatchObject({
    rect: null, content: { kind: "text", paragraphs: [], textEndPx: 0 }
  });
});


it.each(["element", "range"])("%s paragraphs always report measured container edges without a width probe", async (path) => {
  const browser = layout();
  const slide = fixture(path === "range"
    ? '<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->Title<!--peitho-frag--></span></h1>'
    : '<div data-peitho-slot="title" data-peitho-accepts="blocks"><p data-peitho-frag="title:0">Title</p></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const body = slide.firstElementChild!;
  const container = body.firstElementChild!;
  browser.boxes.set(body, rect(20, 40, 600, 100));
  browser.styles.set(body, { display: "flex" });
  browser.styles.set(container, { display: "block" });
  browser.boxes.set(container, rect(220, 40, 100, 30));
  browser.lines.set(container.childNodes[path === "range" ? 1 : 0], [rect(220, 40, 100, 30)]);
  const append = vi.spyOn(container, "append");
  const before = slide.innerHTML;
  const result = (await measured()).pages[0].slots[0];
  expect(result.fragments[0].content).toMatchObject({ paragraphs: [{ marginLeftPx: 200, marginRightPx: 300, softWrapped: false }] });
  expect(append).not.toHaveBeenCalled();
  expect(slide.innerHTML).toBe(before);
  expect(slide.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it.each([
  { name: "one line", html: "First", positions: [0], wrapped: false },
  { name: "soft wrap", html: "First second", positions: [0, 1], wrapped: true },
  { name: "forced br", html: "First<br>Second", positions: [0, 0, 1], wrapped: false },
  { name: "br and soft wrap", html: "First<br>Second third", positions: [0, 0, 1, 2], wrapped: true },
  { name: "pre newlines", html: "First\nSecond\nThird\n", positions: [0, 1, 2], wrapped: false, pre: true },
  { name: "pre containing only newlines", html: "\n\n", positions: [0, 1], wrapped: false, pre: true }
])("softWrapped uses Range lines and run breaks: $name", async ({ html, positions, wrapped, pre }) => {
  const browser = layout();
  const tag = pre ? "pre" : "p";
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><${tag} data-peitho-frag="body:0">${pre ? `<code>${html}</code>` : html}</${tag}></div>`);
  const paragraph = slide.querySelector(tag)!;
  const lines = positions.map((line) => rect(110, 220 + line * 40, 80, line === 1 ? 24 : 18));
  browser.boxes.set(paragraph, rect(110, 220, 160, (Math.max(...positions) + 1) * 40));
  if (pre) browser.styles.set(paragraph, { whiteSpaceCollapse: "preserve" });
  let offset = 0;
  const nodes = (pre ? paragraph.firstElementChild! : paragraph).childNodes;
  for (const node of nodes) {
    const count = nodes.length === 1 ? positions.length
      : node === nodes[nodes.length - 1] && wrapped ? 2 : 1;
    browser.lines.set(node, lines.slice(offset, offset + count));
    offset += count;
  }
  const result = paragraphs(await measured())[0];
  expect(result.softWrapped).toBe(wrapped);
  expect(result.runs.reduce((total, run) => total + run.breakBefore, 0)).toBe(pre ? positions.length - 1
    : html.includes("<br>") ? 1 : 0);
});

it("reports softWrapped when forced-break Range geometry is incomplete", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"><pre data-peitho-frag="body:0"><code>\n\n</code></pre></div>');
  browser.lines.set(slide.querySelector("code")!.firstChild!, []);
  const result = paragraphs(await measured())[0];
  expect(result.runs).toMatchObject([{ text: "", breakBefore: 1 }]);
  expect(result.softWrapped).toBe(true);
});

it.each([
  { whiteSpace: "pre", collapse: "preserve" },
  { whiteSpace: "pre-wrap", collapse: "preserve" },
  { whiteSpace: "pre-line", collapse: "preserve-breaks" },
  { whiteSpace: "break-spaces", collapse: "break-spaces" }
].flatMap((mode) => (mode.whiteSpace === "pre" ? [false] : [false, true]).map((wrapped) => ({ ...mode, wrapped }))))(
  "drops the terminal preserved newline for $whiteSpace (soft wrap: $wrapped)", async ({ whiteSpace, collapse, wrapped }) => {
    const browser = layout();
    const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><span>First\nSecond third\n</span></p>');
    const paragraph = slide.querySelector("p")!;
    const span = paragraph.querySelector("span")!;
    for (const element of [paragraph, span]) browser.styles.set(element, { whiteSpace, whiteSpaceCollapse: collapse });
    const positions = wrapped ? [0, 1, 2] : [0, 1];
    browser.boxes.set(paragraph, rect(110, 220, 160, positions.length * 40));
    browser.lines.set(span.firstChild!, positions.map((line) => rect(110, 220 + line * 40, 80, 18)));
    const result = paragraphs(await measured())[0];
    expect(result.runs).toMatchObject([{ text: "First", breakBefore: 0 }, { text: "Second third", breakBefore: 1 }]);
    expect(result.runs).toHaveLength(2);
    expect(result.softWrapped).toBe(wrapped);
  });

it.each([false, true])("a boxless br emits no forced break (soft wrap: %s)", async (wrapped) => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">First<br>Second third</p>');
  const paragraph = slide.querySelector("p")!;
  const br = paragraph.querySelector("br")!;
  browser.styles.set(br, { display: "none" });
  browser.lines.set(br, []);
  browser.lines.set(paragraph.firstChild!, [rect(110, 220, 80, 18)]);
  browser.lines.set(paragraph.lastChild!, [rect(190, 220, 80, 18), ...(wrapped ? [rect(110, 260, 80, 18)] : [])]);
  browser.boxes.set(paragraph, rect(110, 220, 160, wrapped ? 80 : 40));
  const result = paragraphs(await measured())[0];
  expect(result.runs).toMatchObject([{ text: "FirstSecond third", breakBefore: 0 }]);
  expect(result.runs).toHaveLength(1);
  expect(result.softWrapped).toBe(wrapped);
});

it("reports softWrapped when an oversized inline makes line grouping ambiguous", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><span>Big</span> first second</p>');
  const paragraph = slide.querySelector("p")!;
  browser.styles.set(paragraph, { lineHeight: "40px" });
  browser.styles.set(paragraph.querySelector("span")!, { fontSize: "100px", lineHeight: "40px" });
  browser.boxes.set(paragraph, rect(110, 220, 160, 80));
  browser.lines.set(paragraph.querySelector("span")!.firstChild!, [rect(110, 200, 100, 100)]);
  browser.lines.set(paragraph.lastChild!, [rect(210, 220, 40, 18), rect(110, 260, 80, 18)]);
  expect(paragraphs(await measured())[0].softWrapped).toBe(true);
});

const unsupportedImageClips: Array<Record<string, string>> = [
  { clipPath: "inset(5px)" }, { maskImage: "linear-gradient(black, transparent)" },
  { filter: "blur(2px)" }, { transform: "matrix(1, 0, 0, 1, 1, 0)" }, { scale: "2" },
  { translate: "1px 0px" }, { rotate: "10deg" }, { webkitMaskImage: "url(mask.png)" }
];
it.each(unsupportedImageClips)("uses the existing raster path for unsupported image clips/effects: %o", async (css) => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.styles.set(image, css);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("raster");
});

it("scale-down preserves a smaller natural image at a non-default object-position", async () => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true, 40, 20);
  browser.boxes.set(slide, rect(100,200,1280,720));
  browser.boxes.set(image, rect(110,220,100,100));
  browser.styles.set(image, { objectFit:"scale-down", objectPosition:"25% 75%" });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.rect).toEqual({ x:25, y:80, w:40, h:20 });
  expect(fragment.content).toMatchObject({ crop:null });
});

it("a native image's pixels disappear from the background while its box paint stays", async () => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image,true);
  const css = { borderLeftWidth:"2px",borderLeftStyle:"solid",borderLeftColor:"rgb(17, 34, 51)",
    backgroundColor:"rgb(20, 40, 60)",boxShadow:"0px 0px 4px black" };
  browser.styles.set(image,css);
  image.style.cssText = 'border-left:2px solid rgb(17,34,51);background-color:rgb(20,40,60);box-shadow:0px 0px 4px black';
  const api = await captureApi();
  await api.measureExport(document);
  api.prepareExportBackground(document,{key:"intro",step:3});
  expect(image.style.objectPosition).toBe("1000000000px 1000000000px");
  expect(image.style.borderLeftColor).toBe("rgb(17, 34, 51)");
  expect(image.style.backgroundColor).toBe("rgb(20, 40, 60)");
  expect(image.style.boxShadow).toBe("0px 0px 4px black");
});

it.each(["none", "scale-down"].flatMap(fit => ["calc(100% - 10px) calc(100% - 20px)"].map(position => ({fit,position}))))("resolves image edge offsets and overflowing $fit: $position", async ({fit,position}) => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image,true,200,200);
  browser.boxes.set(slide,rect(100,200,1280,720));
  browser.boxes.set(image,rect(110,220,100,100));
  browser.styles.set(image,{objectFit:fit,objectPosition:position});
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.rect).toEqual({x:10,y:20,w:90,h:80});
  expect(fragment.content).toMatchObject({crop:fit === "none" ? {l:0.55,t:0.6,r:0,b:0} : {l:0.1,t:0.2,r:0,b:0}});
});

it.each([{delta:1/64,kind:"table"},{delta:1/64+0.001,kind:"raster"}])("table tiling uses the shared Chrome layout tolerance: $delta", async ({delta,kind}) => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>Cell</td></tr></table>');
  const table = slide.querySelector("table")!;
  browser.boxes.set(table,rect(110,220,200+delta,30));
  browser.boxes.set(table.rows[0],rect(110,220,200,30));
  browser.boxes.set(table.rows[0].cells[0],rect(110,220,200,30));
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe(kind);
});

it("keeps existing raster card box ownership when the card contains an img", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster><img src="card.png"></div>');
  const card = slide.querySelector("div")!;
  browser.image(slide.querySelector("img")!,true);
  browser.styles.set(card,{backgroundColor:"rgb(17, 34, 51)"});
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe("raster");
  expect(fragment.box.ownership).toBe("shape");
});


const unsupportedImagePainting: Array<Record<string, string>> = [
  { overflowX: "visible", overflowY: "visible" }, { objectViewBox: "inset(10%)" },
  { content: 'url("other.png")' }, { content: '"replacement"' }, { content: "none" }
];
it.each(unsupportedImagePainting)("rasterizes unsupported replaced-image painting: %o", async css => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.styles.set(image, css);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("raster");
});

it.each(["mystery", "Contain", ""])("classifies unsupported computed object-fit %s", async objectFit => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.styles.set(image, { objectFit });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unsupportedPictureGeometry", property: "object-fit", value: objectFit } } });
});

// Authored keywords are resolved by Chrome, which jsdom cannot emulate.
it.each(["center", "left top", "right 10px bottom 20px", "10px 20px 30px", "10px", ""])("classifies unsupported computed object-position %s", async objectPosition => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.styles.set(image, { objectPosition });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unsupportedPictureGeometry", property: "object-position", value: objectPosition } } });
});

type AncestorImageClip = { css: Record<string, string>; box: number[]; kind: string };
const ancestorImageClips: AncestorImageClip[] = [
  ...["hidden", "clip", "scroll", "auto"].flatMap((overflow): AncestorImageClip[] => [
    { css: { overflowX: overflow }, box: [110, 220, 80, 100], kind: "raster" },
    { css: { overflowY: overflow }, box: [110, 220, 100, 80], kind: "raster" },
    { css: { overflowX: overflow, overflowY: overflow }, box: [100, 210, 120, 120], kind: "picture" },
    { css: { overflowX: overflow, borderTopLeftRadius: "16px" }, box: [100, 210, 120, 120], kind: "raster" }
  ]),
  ...["paint", "layout paint", "strict", "content"].map(contain =>
    ({ css: { contain }, box: [110, 220, 80, 100], kind: "raster" })),
  { css: { contain: "paint" }, box: [100, 210, 120, 120], kind: "picture" },
  { css: { contain: "layout" }, box: [110, 220, 80, 100], kind: "picture" },
  { css: { contentVisibility: "auto" }, box: [110, 220, 80, 100], kind: "raster" },
  { css: { contentVisibility: "hidden" }, box: [110, 220, 80, 100], kind: "hidden" },
  { css: { contentVisibility: "auto" }, box: [100, 210, 120, 120], kind: "picture" },
  { css: { contentVisibility: "visible" }, box: [110, 220, 80, 100], kind: "picture" },
  { css: { overflowX: "hidden", borderLeftWidth: "5px" }, box: [110, 220, 110, 100], kind: "raster" },
  // The clip uses the padding box, including padding rather than subtracting it.
  { css: { overflowX: "hidden", paddingLeft: "20px", paddingRight: "20px" }, box: [110, 220, 100, 100], kind: "picture" },
  { css: { overflowX: "hidden" }, box: [110, 200, 100, 80], kind: "picture" },
  { css: { borderTopLeftRadius: "16px" }, box: [100, 210, 120, 120], kind: "picture" },
  ...unsupportedImageClips.map(css => ({ css, box: [100, 210, 120, 120], kind: "raster" }))
];
it.each(ancestorImageClips)("classifies ancestor clips once: %o", async ({css, box, kind}) => {
  const browser = layout();
  const slide = fixture('<div class="outer"><div class="frame"><img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0"></div></div>');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.boxes.set(image, rect(110, 220, 100, 100));
  const frame = slide.querySelector(".outer")!;
  browser.boxes.set(frame, rect(box[0], box[1], box[2], box[3]));
  browser.styles.set(frame, css);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe(kind);
});

it("checks clip effects on the slide root too", async () => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  browser.image(slide.querySelector("img")!, true);
  browser.styles.set(slide, { clipPath: "inset(1px)" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("raster");
});


it("checks the painted image rect rather than the larger replaced element against ancestor clips", async () => {
  const browser = layout();
  const slide = fixture('<div class="frame"><img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0"></div>');
  const image = slide.querySelector("img")!;
  const frame = slide.querySelector(".frame")!;
  browser.image(image, true, 400, 200);
  browser.boxes.set(image, rect(110, 220, 100, 100));
  browser.styles.set(image, { objectFit: "contain" });
  browser.boxes.set(frame, rect(110, 245, 100, 50));
  browser.styles.set(frame, { overflowX: "hidden", overflowY: "hidden" });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe("picture");
  expect(fragment.rect).toMatchObject({ w: 100, h: 50 });
});


const identityImageTransforms: Array<Record<string, string>> = [
  { transform: "matrix(1, 0, 0, 1, 0, 0)" },
  { transform: "matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)" },
  { translate: "0px 0%" }, { rotate: "x 0deg" }, { scale: "1 1 1" }
];
it.each(["image", "ancestor"].flatMap(target => identityImageTransforms.map(css => ({target, css}))))("keeps identity picture transforms native on the $target: $css", async ({target, css}) => {
  const browser = layout();
  const slide = fixture('<div class="frame"><img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0"></div>');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.styles.set(target === "image" ? image : slide.querySelector(".frame")!, css);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("picture");
});

it.each(["10px", "10px 20px 30px", ""])("records the unsupported computed image position: %s", async objectPosition => {
  const browser = layout();
  const slide = fixture('<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.styles.set(image, { objectPosition });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unsupportedPictureGeometry", property: "object-position", value: objectPosition } } });
});

const unsupportedTableEffects: Array<Record<string, string>> = [
  { overflowX: "hidden", overflowY: "hidden", borderTopLeftRadius: "12px" },
  { clipPath: "inset(1px)" }, { maskImage: "linear-gradient(black, transparent)" },
  { webkitMaskImage: "url(mask.png)" }, { filter: "blur(1px)" },
  { transform: "matrix(0.8, 0, 0, 0.8, 0, 0)" }, { scale: "0.8" },
  { rotate: "5deg" }, { translate: "1px" }
];
it.each(["table", "wrapper", "slide"].flatMap(target => unsupportedTableEffects.map(css => ({ target, css }))))(
  "rasterizes table CSS effects on the $target: $css", async ({ target, css }) => {
    const browser = layout();
    const slide = fixture('<div class="frame"><table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><th>Head</th></tr></table></div>');
    const element = target === "slide" ? slide : slide.querySelector(target === "table" ? "table" : ".frame")!;
    browser.boxes.set(element, rect(110, 220, 200, 30));
    browser.styles.set(element, css);
    expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster", reason: { kind: "table", reason: "clippedOrTransformed" } });
  }
);

it.each(["horizontal", "vertical"].flatMap(axis => [
  { collapse: "collapse", change: {}, kind: "table", reason: undefined },
  { collapse: "separate", change: {}, kind: "raster", reason: "separateCellBorders" },
  ...["collapse", "separate"].flatMap(collapse => [
    { collapse, change: { Width: "3px" }, kind: "raster", reason: "conflictingCellBorders" },
    { collapse, change: { Color: "rgb(20, 40, 60)" }, kind: "raster", reason: "conflictingCellBorders" },
    { collapse, change: { Color: "rgb(17 34 51 / 0.01)" }, kind: "raster", reason: "conflictingCellBorders" },
    { collapse, change: { Style: "dashed" }, kind: "raster", reason: "unsupportedCellBorders" },
    { collapse, change: { Style: "none" }, kind: "table", reason: undefined },
    { collapse, change: { Style: "hidden" }, kind: collapse === "collapse" ? "raster" : "table",
      reason: collapse === "collapse" ? "unsupportedCellBorders" : undefined },
    { collapse, change: { Width: "0px" }, kind: "table", reason: undefined },
    { collapse, change: { Color: "rgb(17 34 51 / 0)" }, kind: "table", reason: undefined }
  ])
].map(test => ({ axis, ...test }))))("classifies shared $axis borders: $collapse $change", async ({ axis, collapse, change, kind, reason }) => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><th>A</th><th>B</th></tr><tr><td>C</td><td>D</td></tr></table>');
  const table = slide.querySelector("table")!;
  browser.styles.set(table, { borderCollapse: collapse });
  const first = table.rows[0].cells[0];
  const second = axis === "horizontal" ? table.rows[0].cells[1] : table.rows[1].cells[0];
  const firstSide = axis === "horizontal" ? "Right" : "Bottom";
  const secondSide = axis === "horizontal" ? "Left" : "Top";
  const line = { Width: "2px", Style: "solid", Color: "rgb(17, 34, 51)" };
  browser.styles.set(first, Object.fromEntries(Object.entries(line).map(([key, value]) => [`border${firstSide}${key}`, value])));
  browser.styles.set(second, Object.fromEntries(Object.entries({ ...line, ...change }).map(([key, value]) => [`border${secondSide}${key}`, value])));
  const content = (await measured()).pages[0].slots[0].fragments[0].content;
  expect(content.kind).toBe(kind);
  if (reason) expect(content).toEqual({ kind: "raster", reason: { kind: "table", reason: reason } });
});

it.each(["dashed", "dotted", "double", "groove", "ridge", "inset", "outset"].flatMap(style =>
  ["collapse", "separate"].map(collapse => ({ style, collapse }))))(
  "rasterizes filled cells with $style borders in $collapse mode", async ({ style, collapse }) => {
    const browser = layout();
    const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>A</td><td>B</td></tr></table>');
    browser.styles.set(slide.querySelector("table")!, { borderCollapse: collapse });
    for (const cell of slide.querySelectorAll("td")) browser.styles.set(cell, {
      backgroundColor: "rgb(238, 243, 248)",
      ...Object.fromEntries(["Left", "Top", "Right", "Bottom"].flatMap(side => [
        [`border${side}Style`, style], [`border${side}Width`, "2px"], [`border${side}Color`, "rgb(69, 103, 137)"]
      ]))
    });
    const api = await captureApi();
    const content = JSON.parse(await api.measureExport(document)).pages[0].slots[0].fragments[0].content;
    expect(content).toEqual({ kind: "raster", reason: { kind: "table", reason: "unsupportedCellBorders" } });
    api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
    api.restoreExportRaster(document);
    const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
    expect(background.diagnostics).toEqual([]);
  }
);

const unsupportedCellPaint: Array<Record<string, string>> = [
  { boxShadow: "inset 0px 0px 4px black" },
  { boxShadow: "0px 1px 2px black, rgb(0, 0, 0) 0px 0px 4px inset" },
  { outlineStyle: "solid", outlineWidth: "2px" },
  { backgroundImage: "linear-gradient(white, black)" },
  { backgroundImage: "url(cell.png)" },
  { borderImageSource: "url(border.png)" }
];
it.each(unsupportedCellPaint)("rasterizes cell paint that native fills would cover: %o", async css => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>A</td></tr></table>');
  browser.styles.set(slide.querySelector("td")!, { backgroundColor: "rgb(255, 255, 255)", ...css });
  expect((await measured()).pages[0].slots[0].fragments[0].content)
    .toEqual({ kind: "raster", reason: { kind: "table", reason: "unsupportedCellBorders" } });
});

it.each(["table", "tr", "thead", "tbody", "tfoot", "col", "colgroup"].flatMap(target =>
  ["collapse", "separate"].map(collapse => ({ target, collapse }))))(
  "classifies borders on $target in $collapse mode", async ({ target, collapse }) => {
    const browser = layout();
    const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
      + '<colgroup><col><col></colgroup><thead><tr><th>A</th><th>B</th></tr></thead>'
      + '<tbody><tr><td>C</td><td>D</td></tr></tbody><tfoot><tr><td>E</td><td>F</td></tr></tfoot></table>');
    const table = slide.querySelector("table")!;
    browser.styles.set(table, { borderCollapse: collapse });
    const element = slide.querySelector(target)!;
    browser.styles.set(element, { ...browser.styles.get(element), borderBottomStyle: "solid",
      borderBottomWidth: target === "table" ? "3px" : "1px", borderBottomColor: "rgb(20, 40, 60)" });
    for (const cell of table.querySelectorAll("th,td")) browser.styles.set(cell, { backgroundColor: "rgb(255, 255, 255)",
      ...(target === "table" ? { borderBottomStyle: "solid", borderBottomWidth: "1px" } : {}) });
    const content = (await measured()).pages[0].slots[0].fragments[0].content;
    if (collapse === "collapse") expect(content).toEqual({ kind: "raster", reason: { kind: "table", reason: "unsupportedCellBorders" } });
    else expect(content.kind).toBe("table");
  }
);

it.each(["table", "tr", "thead", "tbody", "tfoot", "col", "colgroup"])(
  "rasterizes a collapsed cell line suppressed by hidden on %s", async target => {
    const browser = layout();
    const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
      + '<colgroup><col><col></colgroup><thead><tr><th>A</th><th>B</th></tr></thead>'
      + '<tbody><tr><td>C</td><td>D</td></tr></tbody><tfoot><tr><td>E</td><td>F</td></tr></tfoot></table>');
    const table = slide.querySelector("table")!;
    browser.styles.set(table, { borderCollapse: "collapse" });
    const element = slide.querySelector(target)!;
    const column = ["col", "colgroup"].includes(target);
    const side = column ? "Right" : "Bottom";
    if (column) browser.boxes.set(element, rect(110, 220, target === "col" ? 200 : 400, 90));
    else if (["thead", "tbody", "tfoot"].includes(target)) {
      browser.boxes.set(element, rect(110, 220 + ["thead", "tbody", "tfoot"].indexOf(target) * 30, 400, 30));
    }
    browser.styles.set(element, { ...browser.styles.get(element), [`border${side}Style`]: "hidden" });
    const r = target === "table" || target === "tfoot" ? 2 : target === "tbody" ? 1 : 0;
    const c = target === "colgroup" ? 1 : 0;
    browser.styles.set(table.rows[r].cells[c], { [`border${side}Style`]: "solid", [`border${side}Width`]: "1px" });
    expect((await measured()).pages[0].slots[0].fragments[0].content)
      .toEqual({ kind: "raster", reason: { kind: "table", reason: "unsupportedCellBorders" } });
  }
);

/** Chrome's default-theme 3x3 table: collapsed outer paint extends 0.5px past the grid. */
function collapsedGridFixture(left = 1, bottom = 1) {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<tr><th>A</th><th>B</th><th>C</th></tr><tr><td>D</td><td>E</td><td>F</td></tr>'
    + '<tr><td>G</td><td>H</td><td>I</td></tr></table>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const table = slide.querySelector("table")!;
  browser.styles.set(table, { borderCollapse: "collapse" });
  const grid = { x: 72.5, y: 155.297, w: 1135, h: 172.5 };
  browser.boxes.set(table, rect(grid.x-left/2, grid.y-0.5, grid.w+left/2+0.5, grid.h+0.5+bottom/2));
  const widths = [362.031, 340.094, 432.875];
  for (const [r, row] of Array.from(table.rows).entries()) {
    let x = grid.x;
    const y = grid.y + r*57.5;
    browser.boxes.set(row, rect(x, y, grid.w, 57.5));
    for (const [c, cell] of Array.from(row.cells).entries()) {
      browser.boxes.set(cell, rect(x, y, widths[c], 57.5));
      browser.lines.set(cell.firstChild!, [rect(x+13, y+9, 30, 30)]);
      browser.styles.set(cell, {
        backgroundColor: r === 0 ? "rgb(238, 243, 248)" : "rgba(0, 0, 0, 0)",
        paddingLeft: "12px", paddingRight: "12px", paddingTop: "8px", paddingBottom: "8px",
        ...Object.fromEntries(["Left", "Top", "Right", "Bottom"].flatMap(side => [
          [`border${side}Style`, "solid"],
          [`border${side}Width`, `${side === "Left" && c === 0 ? left : side === "Bottom" && r === 2 ? bottom : 1}px`],
          [`border${side}Color`, "rgb(69, 103, 137)"]
        ]))
      });
      x += widths[c];
    }
  }
  return { browser, table, grid };
}

it("uses the Chrome-measured default-theme cell grid as the native table frame", async () => {
  const { grid } = collapsedGridFixture();
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe("table");
  expect(fragment.rect).toEqual({ ...grid, h: expect.closeTo(grid.h, 10) });
  if (fragment.content.kind !== "table") throw new Error("native table required");
  expect(fragment.content.columns.reduce((a, b) => a+b, 0)).toBe(grid.w);
  expect(fragment.content.rows.reduce((a, b) => a+b.heightPx, 0)).toBe(grid.h);
});

it("allows each collapsed outer side half of its own widest border", async () => {
  const { browser, table, grid } = collapsedGridFixture(2, 4);
  // The widest outer line need not be on the first cell of that side.
  for (const cell of [table.rows[0].cells[0], table.rows[2].cells[0]]) {
    browser.styles.set(cell, { ...browser.styles.get(cell), borderLeftWidth: "1px" });
  }
  for (const cell of [table.rows[2].cells[0], table.rows[2].cells[1]]) {
    browser.styles.set(cell, { ...browser.styles.get(cell), borderBottomWidth: "1px" });
  }
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe("table");
  expect(fragment.rect).toEqual({ ...grid, h: expect.closeTo(grid.h, 10) });
});

it.each([1/64, 1/64+0.001])("shares one tolerance for the collapsed outer slack: %s", async extra => {
  const { browser, table } = collapsedGridFixture(2, 4);
  const box = table.getBoundingClientRect();
  browser.boxes.set(table, rect(box.x-extra, box.y, box.width+extra, box.height));
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind)
    .toBe(extra <= 1/64 ? "table" : "raster");
});

it.each(["left", "top", "right", "bottom"])("rasterizes table padding beyond the collapsed %s border slack", async side => {
  const { browser, table } = collapsedGridFixture(2, 4);
  const box = table.getBoundingClientRect();
  browser.styles.set(table, { borderCollapse: "collapse", [`padding${side[0].toUpperCase()}${side.slice(1)}`]: "1px" });
  browser.boxes.set(table, rect(box.x-(side === "left" ? 1 : 0), box.y-(side === "top" ? 1 : 0),
    box.width+(["left", "right"].includes(side) ? 1 : 0), box.height+(["top", "bottom"].includes(side) ? 1 : 0)));
  expect((await measured()).pages[0].slots[0].fragments[0].content)
    .toEqual({ kind: "raster", reason: { kind: "table", reason: "nonTilingCells" } });
});

it("hides all native collapsed cell paint while retaining layout and the grid frame", async () => {
  const { table, grid } = collapsedGridFixture();
  const api = await captureApi();
  const value: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(value.pages[0].slots[0].fragments[0].rect).toEqual({ ...grid, h: expect.closeTo(grid.h, 10) });
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  for (const cell of table.querySelectorAll<HTMLElement>("th,td")) {
    for (const side of ["left", "top", "right", "bottom"]) {
      expect(cell.style.getPropertyValue(`border-${side}-color`)).toBe("transparent");
      expect(cell.style.getPropertyValue(`border-${side}-width`)).toBe("");
    }
  }
  for (const cell of table.querySelectorAll<HTMLElement>("th")) expect(cell.style.backgroundColor).toBe("transparent");
});

it("guards the native cell grid even when the table border box is unchanged", async () => {
  const { browser, table } = collapsedGridFixture();
  const api = await captureApi();
  await api.measureExport(document);
  const cell = table.rows[0].cells[0];
  const box = cell.getBoundingClientRect();
  browser.boxes.set(cell, rect(box.x-0.25, box.y, box.width+0.25, box.height));
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow(/ExportCaptureLayoutError.*fragment body:0.*layout/);
});

it("keeps each native grid guard in its own page's coordinates after measuring later pages", async () => {
  const { browser, grid } = collapsedGridFixture();
  const records = document.querySelector("#peitho-export-pages")!;
  records.textContent = JSON.stringify([...JSON.parse(records.textContent!), { key: "closing", step: 0, slots: [] }]);
  const later = document.createElement("section");
  later.className = "peitho-slide";
  later.setAttribute("data-slide-key", "closing");
  later.setAttribute("data-peitho-step", "0");
  document.body.append(later);
  browser.boxes.set(later, rect(20, 900, 1280, 720));
  const api = await captureApi();
  const value: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(value.pages[0].slots[0].fragments[0].rect).toEqual({ ...grid, h: expect.closeTo(grid.h, 10) });
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 })).not.toThrow();
  expect(() => api.prepareExportBackground(document, { key: "closing", step: 0 })).not.toThrow();
});

it("reports a non-finite native grid as a located capture layout change", async () => {
  const { browser, table } = collapsedGridFixture();
  const api = await captureApi();
  await api.measureExport(document);
  const cell = table.rows[0].cells[0];
  const box = cell.getBoundingClientRect();
  browser.boxes.set(cell, rect(Number.NaN, box.y, box.width, box.height));
  expect(() => api.prepareExportBackground(document, { key: "intro", step: 3 }))
    .toThrow(/ExportCaptureLayoutError.*fragment body:0/);
});

it("keeps identical solid collapsed cell borders native when the table and grid boxes coincide", async () => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><th>A</th><th>B</th></tr><tr><td>C</td><td>D</td></tr></table>');
  browser.styles.set(slide.querySelector("table")!, { borderCollapse: "collapse" });
  for (const cell of slide.querySelectorAll("th,td")) browser.styles.set(cell, {
    backgroundColor: "rgb(255, 255, 255)",
    ...Object.fromEntries(["Left", "Top", "Right", "Bottom"].flatMap(side => [
      [`border${side}Style`, "solid"], [`border${side}Width`, "1px"]
    ]))
  });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("table");
});

it("rasterizes a collapsed red table border outside solid gray cell borders", async () => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>A</td><td>B</td></tr></table>');
  const table = slide.querySelector("table")!;
  const borders = (width: string, color: string): Record<string, string> => Object.fromEntries(
    ["Left", "Top", "Right", "Bottom"].flatMap(side => [
      [`border${side}Style`, "solid"], [`border${side}Width`, width], [`border${side}Color`, color]
    ]));
  browser.styles.set(table, { borderCollapse: "collapse", ...borders("3px", "rgb(255, 0, 0)") });
  for (const cell of table.querySelectorAll("td")) browser.styles.set(cell, borders("1px", "rgb(153, 153, 153)"));
  expect((await measured()).pages[0].slots[0].fragments[0].content)
    .toEqual({ kind: "raster", reason: { kind: "table", reason: "unsupportedCellBorders" } });
});

it("keeps hidden and invisible borders native when no carried line is suppressed", async () => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>A</td><td>B</td></tr></table>');
  const table = slide.querySelector("table")!;
  browser.styles.set(table, { borderCollapse: "collapse", borderTopStyle: "hidden" });
  browser.styles.set(table.rows[0].cells[0], { borderRightStyle: "hidden", borderLeftStyle: "dashed", borderLeftWidth: "0px" });
  browser.styles.set(table.rows[0].cells[1], { borderLeftStyle: "hidden", borderRightStyle: "dotted",
    borderRightWidth: "2px", borderRightColor: "rgba(0, 0, 0, 0)", borderBottomStyle: "solid", borderBottomWidth: "1px" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("table");
});

it.each<{ css: Record<string, string>; reason: { kind: string; value?: string } }>([
  { css: { direction: "rtl" }, reason: { kind: "rightToLeft" } },
  { css: { textAlign: "match-parent" }, reason: { kind: "unsupportedAlignment", value: "match-parent" } },
  { css: { textAlignLast: "center" }, reason: { kind: "textAlignLast", value: "center" } },
  { css: { display: "flex" }, reason: { kind: "flexOrGrid" } },
  { css: { columnCount: "2" }, reason: { kind: "multiColumn" } },
])("classifies unsupported text before native measurement: $reason.kind", async ({ css, reason }) => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<p data-peitho-frag="body:0">Fallback</p><p data-peitho-frag="body:1">Editable</p></div>');
  browser.styles.set(slide.querySelector("p")!, css);
  const fragments = (await measured()).pages[0].slots[0].fragments;
  expect(fragments[0].content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: reason } });
  expect(fragments[0].rect).not.toBeNull();
  expect(fragments[1].content.kind).toBe("text");
});

it.each([
  { root: "ul", child: "li", display: "flex", x: 310, y: 220 },
  { root: "ol", child: "li", display: "grid", x: 310, y: 220 },
  { root: "blockquote", child: "p", display: "flex", x: 310, y: 220 },
  { root: "blockquote", child: "p", display: "grid", x: 310, y: 220 },
  { root: "blockquote", child: "p", display: "block", x: 110, y: 190 },
  { root: "blockquote", child: "p", display: "block", x: 110, y: 250 - 1 / 64 },
  { root: "li", child: "p", display: "list-item", x: 310, y: 220 },
])("rasterizes non-stacked paragraphs in $root ($display, $x, $y)", async ({ root, child, display, x, y }) => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">`
    + `<${root} data-peitho-frag="body:0"><${child}>One</${child}><${child}>Two</${child}></${root}>`
    + '<p data-peitho-frag="body:1">Editable</p></div>');
  browser.styles.set(slide.querySelector(root)!, { display });
  browser.boxes.set(slide.querySelector(`${root} > ${child}:last-child`)!, rect(x, y, 200, 30));
  const fragments = (await measured()).pages[0].slots[0].fragments;
  expect(fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "nonStackedParagraphs" } } });
  expect(fragments[1].content.kind).toBe("text");
  expect(document.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it.each([0, 1 / 64, 30])("keeps vertically stacked flex list paragraphs native with a %spx gap", async gap => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<li data-peitho-frag="body:0">One</li><li data-peitho-frag="body:0">Two</li></ul>');
  browser.styles.set(slide.querySelector("ul")!, { display: "flex" });
  browser.boxes.set(slide.querySelector("li:last-child")!, rect(110, 250 + gap, 200, 30));
  const content = (await measured()).pages[0].slots[0].fragments[0].content;
  expect(content.kind).toBe("text");
  if (content.kind === "text") expect(content.paragraphs.map(p => p.spaceBeforePx)).toEqual([0, gap]);
});

it("does not compare paragraphs in separate fragments or table cells", async () => {
  layout();
  fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">'
    + '<p data-peitho-frag="body:0">One</p><p data-peitho-frag="body:1">Two</p>'
    + '<table data-peitho-frag="body:2"><tr><td>Left</td><td>Right</td></tr></table></div>');
  expect((await measured()).pages[0].slots[0].fragments.map(f => f.content.kind)).toEqual(["text", "text", "table"]);
});

it("preserves the CSS-column reason on a multi-paragraph blockquote", async () => {
  const browser = layout();
  const slide = fixture('<blockquote data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<p>One</p><p>Two</p></blockquote>');
  browser.styles.set(slide.querySelector("blockquote")!, { columnCount: "2" });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "multiColumn" } } });
});

it("preserves the multiple-cell-paragraph reason for side-by-side cell paragraphs", async () => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<tr><td><p>One</p><p>Two</p></td></tr></table>');
  browser.styles.set(slide.querySelector("td")!, { display: "flex" });
  browser.boxes.set(slide.querySelector("p:last-child")!, rect(210, 220, 100, 30));
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "multipleCellParagraphs" } } });
});

it.each(["svg", "canvas", "video", "audio", "iframe", "object", "embed", "input", "select",
  "textarea", "button", "progress", "meter", "img", "picture"])(
  "classifies an embedded %s in editable text as raster", async tag => {
    const browser = layout();
    const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" '
      + `data-peitho-frag="body:0">Text <${tag}></${tag}></p>`);
    for (const image of slide.querySelectorAll("img")) browser.image(image, true);
    expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
      reason: { kind: "fragment", reason: { kind: "embeddedElement", tag } } });
  });

it.each(["none", "hidden", "zero-opacity", "zero-width", "zero-height"])(
  "classifies a present CSS-hidden code fragment without probing it: %s", async hidden => {
    const browser = layout();
    const slide = fixture('<div data-peitho-slot="code" data-peitho-accepts="code">'
      + '<pre data-peitho-frag="code:0"><code>Hidden</code></pre></div>');
    const code = slide.querySelector("pre")!;
    browser.styles.set(code, { ...(hidden === "none" ? { display: "none" } : {}),
      ...(hidden === "hidden" ? { visibility: "hidden" } : {}),
      ...(hidden === "zero-opacity" ? { opacity: "0" } : {}),
      ...(hidden === "zero-width" || hidden === "zero-height" ? { overflowX: "hidden", overflowY: "hidden" } : {}) });
    if (hidden.startsWith("zero-") && hidden !== "zero-opacity") browser.boxes.set(code,
      rect(110, 220, hidden === "zero-width" ? 0 : 200, hidden === "zero-height" ? 0 : 30));
    if (hidden === "hidden") browser.styles.set(code.querySelector("code")!, { visibility: "hidden" });
    if (hidden === "zero-width" || hidden === "zero-height") {
      // Chrome still reports glyph rects beneath zero-size overflow clips.
      browser.boxes.set(code.querySelector("code")!, rect(110, 220, 100, 24));
      browser.lines.set(code.querySelector("code")!.firstChild!, [rect(110, 220, 100, 24)]);
    }
    const fragment = (await measured()).pages[0].slots[0].fragments[0];
    expect(fragment).toMatchObject({ id: "code:0", rect: null, content: { kind: "hidden" }, decorations: [] });
    expect(browser.probeReads.filter(read => read.align !== "slot-frame")).toEqual([]);
  });

it("captures only visible text when a fragment is partially hidden", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" '
    + 'data-peitho-frag="body:0">Visible <span>Hidden</span></p>');
  browser.styles.set(slide.querySelector("span")!, { visibility: "hidden" });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.rect).not.toBeNull();
  expect(fragment.content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
});

it.each(["li", "td"])("rasterizes a visible fragment with a CSS-hidden %s", async tag => {
  const browser = layout();
  const html = tag === "li" ? '<ul data-peitho-frag="body:0"><li>Visible</li><li>Hidden</li></ul>'
    : '<table data-peitho-frag="body:0"><tr><td>Visible</td><td>Hidden</td></tr></table>';
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">' + html + '</div>');
  browser.styles.set(slide.querySelectorAll(tag)[1], { visibility: "hidden" });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.rect).not.toBeNull();
  expect(fragment.content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
});

it("classifies a zero-size picture inside a positive figure as hidden", async () => {
  const browser = layout();
  const slide = fixture('<figure data-peitho-slot="image" data-peitho-accepts="image" '
    + 'data-peitho-frag="image:0"><img src="assets/picture.png"></figure>');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.boxes.set(image, rect(110, 220, 0, 0));
  expect((await measured()).pages[0].slots[0].fragments[0]).toMatchObject({ rect: null, content: { kind: "hidden" } });
});

it("classifies a visible list with one zero-size item as partially hidden", async () => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="list">'
    + '<li data-peitho-frag="body:0">Visible</li><li data-peitho-frag="body:0">Zero</li></ul>');
  browser.boxes.set(slide.querySelectorAll("li")[1], rect(110, 220, 0, 0));
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
});

it("retains main's page-level refusal for a legacy root alignment", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Centered</p>');
  browser.styles.set(slide, { textAlign: "-webkit-center" });
  await expect(measureExport(document)).rejects.toThrow('Unsupported computed text-align: "-webkit-center"');
});

it("rasterizes a table injected into an existing text fragment", async () => {
  layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>');
  const table = document.createElement("table");
  table.innerHTML = '<tr><td>Injected</td></tr>';
  slide.querySelector("p")!.append(table);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "embeddedElement", tag: "table" } } });
});

it.each(["flex", "grid"])("classifies whitespace-only code in a %s container as raster", async display => {
  const browser = layout();
  const slide = fixture('<pre data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0">   </pre>');
  browser.styles.set(slide.querySelector("pre")!, { display });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "flexOrGrid" } } });
});

it.each<{ css: Record<string, string>; property: string; value: string }>([
  { css: { objectPosition: "min(10px, 20%) 50%" }, property: "object-position", value: "min(10px, 20%) 50%" },
  { css: { borderTopLeftRadius: "clamp(2px, 10%, 20px)" }, property: "border-top-left-radius", value: "clamp(2px, 10%, 20px)" },
])("rasterizes valid computed picture math at $property", async ({ css, property, value }) => {
  const browser = layout();
  // render.rs::render_image_fragment_inner emits a bare img fragment root.
  const slide = fixture('<figure data-peitho-slot="image" data-peitho-accepts="image">'
    + '<img data-peitho-frag="image:0" src="assets/native.png"></figure>');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.styles.set(image, css);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unsupportedPictureGeometry", property, value } } });
});

it("keeps a visible caption when a table's cell grid has zero size", async () => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<caption>Visible caption</caption><tr><td>Cell</td></tr></table>');
  const table = slide.querySelector("table")!;
  browser.boxes.set(table, rect(110, 220, 200, 60));
  browser.boxes.set(table.rows[0].cells[0], rect(110, 250, 0, 0));
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster", reason: { kind: "table", reason: "nonTilingCells" } });
});

// Generated by importing the recorded main revision from a small git archive, using the same
// layout stubs and the inputs in exportMainCases.ts. These are persisted main
// measurements, never an expectation measured by the implementation under test.
// Issue #886 adds the required decoration radius and transfers the rounded
// descendant in tour-container-code-border; other recorded values stay frozen.
// The transparent-hr case was recorded from main 811e15f; the single revision
// field continues to identify the original cohort (see the #906 design record).
const mainMeasurements = JSON.parse(readFileSync("test/fixtures/export-main-measurements.json", "utf8")) as {
  revision: string; measurements: Record<string, ExportMeasurement>;
};
const recordedMain: Record<string, ExportMeasurement> = {};
afterAll(() => {
  const output = process.env.EXPORT_MAIN_MEASURE_OUTPUT;
  if (mainSource && (output || Object.keys(recordedMain).length === mainMeasurementCases.length)) {
    writeFileSync(output ?? "test/fixtures/export-main-measurements.json", JSON.stringify({
      revision: mainMeasurements.revision, measurements: recordedMain
    }, null, 2) + "\n");
  }
});
it.each(mainMeasurementCases)("matches recorded main measurement: $name", async input => {
  const browser = layout();
  const slide = fixture(input.html);
  if (input.slideRect) browser.boxes.set(slide, rect(...input.slideRect));
  if (input.slideStyle) browser.styles.set(slide, input.slideStyle);
  for (const image of slide.querySelectorAll("img")) browser.image(image, true);
  for (const [selector, box] of input.boxes ?? []) for (const element of slide.querySelectorAll(selector)) browser.boxes.set(element, rect(...box));
  for (const [selector, boxes] of input.lines ?? []) for (const element of slide.querySelectorAll(selector)) browser.lines.set(element.firstChild!, boxes.map(box => rect(...box)));
  for (const [selector, child, boxes] of input.childLines ?? []) for (const element of slide.querySelectorAll(selector)) {
    browser.lines.set(element.childNodes[child], boxes.map(box => rect(...box)));
  }
  for (const [selector, extent] of input.probeBoxes ?? []) for (const element of slide.querySelectorAll(selector)) browser.probeBoxes.set(element, extent);
  for (const [selector, top] of input.scroll ?? []) for (const element of slide.querySelectorAll(selector)) element.scrollTop = top;
  if (input.zeroAdvance) browser.lines.set(slide.querySelector("p")!.firstChild!, [rect(110, 220, 0, 30)]);
  for (const [selector, css] of input.styles ?? []) for (const element of slide.querySelectorAll(selector)) browser.styles.set(element, css);
  for (const [selector, pseudos] of input.pseudos ?? []) for (const element of slide.querySelectorAll(selector)) browser.pseudos.set(element, pseudos);
  if (input.probeRewrap) {
    const original = browser.rangeRects.getMockImplementation()!;
    browser.rangeRects.mockImplementation(function (this: Range) {
      const boxes = original.call(this);
      return document.querySelector('[data-peitho-measure-probe="start-top"]')
        ? boxes.map(box => rect(box.x, box.y + 30, box.width, box.height)) : boxes;
    });
  }
  expect(mainMeasurements.revision).toBe("80eb2118e61fc8d60184e31d78142997ffce1013");
  if (mainSource) {
    recordedMain[input.name] = await measured();
    return;
  }
  const expected = structuredClone(mainMeasurements.measurements[input.name]);
  const result = await measured();
  // These three frozen synthetic cases already emitted negative gaps, so they
  // never passed Rust validation. Keep the recording intact and pin only this
  // intentional change to their invalid geometry, including decoration ownership.
  if (["ordinary-list", "emphasized-code-flex", "emphasized-code-grid"].includes(input.name)) {
    const fragment = expected.pages[0].slots[0].fragments[0];
    expect(fragment.content.kind).toBe("text");
    if (fragment.content.kind === "text") {
      expect(fragment.content.paragraphs.map(p => p.spaceBeforePx)).toEqual(
        input.name === "ordinary-list" ? [0, -30, -30] : [0, -30]);
    }
    fragment.content = { kind: "raster", reason: { kind: "fragment", reason: { kind: "nonStackedParagraphs" } } };
    fragment.decorations = [];
  }
  expect(result).toEqual(expected);
  if (input.name.startsWith("skipped-")) {
    const paragraph = paragraphs(result)[0];
    expect(paragraph).not.toHaveProperty("displacement");
    expect(paragraph.runs.some(run => run.text === "1")).toBe(true);
  }
  if (input.name.startsWith("two-heading-inline-slot-")) {
    const slot = result.pages[0].slots[0];
    expect(slot).not.toHaveProperty("raster");
    expect(slot.fragments).toHaveLength(2);
    for (const fragment of slot.fragments) {
      expect(fragment.content).not.toHaveProperty("reason");
      expect(fragment.content.kind).toBe("text");
      if (fragment.content.kind === "text") expect(fragment.content.paragraphs[0]).not.toHaveProperty("displacement");
    }
  }
  const frozenReason: Record<string, string> = {
    "retained-prefix-main-inline-mid-line-wrap": "inlineMidLineWrap",
    "retained-prefix-main-ambiguous-inline-start": "ambiguousInlineStart",
    "retained-prefix-main-inline-probe-rewrap": "inlineProbeRewrap",
  };
  if (frozenReason[input.name]) expect(result.pages[0].slots[0].raster?.reasons[0].reason.kind).toBe(frozenReason[input.name]);
  if (input.name === "tour-container-code-border") {
    expect(window.getComputedStyle(slide.querySelector("pre")!).display).toBe("block");
    expect(result.pages[0].slots[0].fragments[1].decorations).toHaveLength(1);
    expect(result.pages[0].slots[0].fragments[1].decorations[0].radiusPx).toBe(12);
    const api = await import("../src/exportMeasure");
    const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
    expect(background.diagnostics).toEqual([]);
  }
});

it("throws when a non-empty native decision loses its rect instead of turning it into hidden text", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->Visible<!--peitho-frag--></span></h1>');
  const slot = slide.querySelector("span")!;
  const original = browser.rangeRects.getMockImplementation()!;
  let reads = 0;
  browser.rangeRects.mockImplementation(function (this: Range) {
    if (this.startContainer === slot && this.startOffset === 1 && ++reads > 1) return [];
    return original.call(this);
  });
  await expect(measured()).rejects.toThrow(/native text classifier invariant: non-empty fragment has no rect/);
});

it.each(["contents", "zero-height", "float"])("does not call painted descendants hidden under a %s root", async shape => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"><div data-peitho-frag="body:0"><p>Visible child</p></div></div>');
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const root = slide.querySelector("[data-peitho-frag]")!;
  browser.boxes.set(root, rect(110, 220, shape === "contents" ? 0 : 200, 0));
  browser.styles.set(root, { display: shape === "contents" ? "contents" : "block", overflowY: "visible",
    backgroundColor: "rgb(255, 0, 0)" });
  if (shape === "float") browser.styles.set(root.firstElementChild!, { float: "left" });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "boxlessRoot" } } });
  expect(fragment.rect).toEqual({ x: 10, y: 20, w: 200, h: 30 });
  expect(fragment.box).toEqual({ fill: null, border: null, radiusPx: 0, ownership: "shape" });
});

it.each([false, true])("classifies zero-font text by actual ink, including box-only paint: %s", async boxPaint => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">x</p>');
  const p = slide.querySelector("p")!;
  browser.styles.set(p, { fontSize: "0px", ...(boxPaint ? { backgroundColor: "rgb(255, 0, 0)" } : {}) });
  browser.lines.set(p.firstChild!, [rect(110, 220, 0, 0)]);
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content).toEqual({ kind: "hidden" });
  expect(fragment.rect).toBeNull();
  const api = await import("../src/exportCapture");
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(p.style.getPropertyValue("-webkit-text-fill-color")).toBe("");
});

it.each(["flex", "grid"])("inspects a %s inline slot with only element children without throwing", async display => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0--><strong>Bold</strong><!--peitho-frag--></span></h1>');
  browser.styles.set(slide.querySelector("span")!, { display });
  expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "flexOrGrid" });
});

it.each(["figure", "div"])("classifies an injected table below a %s fragment as embedded content", async tag => {
  layout();
  fixture(`<${tag} class="code-block" data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><table><tr><td>Injected</td></tr></table></${tag}>`);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "embeddedElement", tag: "table" } } });
});

it("rasterizes zero-height inline line boxes using their glyph area", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->Visible<!--peitho-frag--></span></h1>');
  const span = slide.querySelector("span")!;
  browser.styles.set(span, { lineHeight: "0px" });
  browser.probeBoxes.set(span.childNodes[1], { top: 220, bottom: 220 });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content).toEqual({ kind: "slotRaster" });
  expect(fragment.rect).toBeNull();
});

it("keeps main's non-tiling table reason ahead of paragraph RTL inspection", async () => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>RTL</td><td>Table</td></tr></table>');
  const table = slide.querySelector("table")!;
  browser.styles.set(table, { direction: "rtl" });
  browser.boxes.set(table.rows[0].cells[0], rect(310, 220, 200, 30));
  browser.boxes.set(table.rows[0].cells[1], rect(110, 220, 200, 30));
  browser.boxes.set(table, rect(110, 220, 400, 30));
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster", reason: { kind: "table", reason: "nonTilingCells" } });
});

it("captures Chrome's wrapping inline geometry in a canvas-sized slide section", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->First<!--peitho-frag title:1-->Long second heading wraps<!--peitho-frag--></span></h1>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const wrap = document.createElement("div");
  wrap.className = "peitho-slide-wrap";
  slide.replaceWith(wrap);
  wrap.append(slide);
  browser.boxes.set(wrap, rect(0, 0, 1280, 720));
  browser.boxes.set(slide.querySelector("h1")!, rect(100, 100, 300, 120));
  const slot = slide.querySelector("span")!;
  browser.boxes.set(slot, rect(100, 109, 270, 101));
  // Chrome's inline span has three line boxes, not the h1's block frame.
  const lineBoxes = [rect(100, 109, 270, 21), rect(100, 149, 264, 21), rect(100, 189, 192, 21)];
  browser.lines.set(slot, lineBoxes);
  Object.defineProperty(slot, "getClientRects", { configurable: true, value: () => lineBoxes as unknown as DOMRectList });
  browser.styles.set(slot, { backgroundColor: "rgb(255, 255, 0)", borderBottomWidth: "2px", borderBottomStyle: "solid" });
  const first = slot.childNodes[1] as Text, second = slot.childNodes[3] as Text;
  browser.lines.set(first, [rect(100, 109, 60, 21)]);
  browser.lines.set(slot.childNodes[0], browser.lines.get(first)!);
  browser.lines.set(second, [rect(172, 109, 198, 21), ...lineBoxes.slice(1)]);
  browser.lines.set(slot.childNodes[2], browser.lines.get(second)!);
  browser.probeBoxes.set(first, { top: 100, bottom: 140 });
  browser.probeBoxes.set(second, { top: 100, startBottom: 140, bottom: 220 });
  const api = await captureApi();
  const result = JSON.parse(await api.measureExport(document)) as ExportMeasurement;
  expect(result.pages[0].slots[0]).toMatchObject({
    frame: { x: 100, y: 100, w: 300, h: 120 },
    raster: { reasons: [{ fragment: "title:1", reason: { kind: "inlineMidLineWrap" } }] },
    fragments: [{ content: { kind: "slotRaster" }, rect: null }, { content: { kind: "slotRaster" }, rect: null }],
  });
  const before = textNodes(slot);
  const ranges = [...new Set(browser.rangeRects.mock.contexts)];
  const boundaries = () => ranges.map(range => [range.startContainer, range.startOffset, range.endContainer, range.endOffset]);
  const beforeBoundaries = boundaries();
  const children = [...slot.childNodes];
  const capture = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "title" }));
  expect(result.pages[0].slots[0].raster).not.toHaveProperty("box");
  expect(capture.rect).toEqual({ x: 100, y: 109, width: 270, height: 101 });
  expect(capture.clip).toEqual(capture.rect);
  expect([...slot.childNodes]).toEqual(children);
  expect(first.parentElement).toBe(slot);
  expect(boundaries()).toEqual(beforeBoundaries);
  expect(second.parentElement).toBe(slot);
  expect(slot.style.visibility).toBe("visible");
  expect(slot.style.backgroundColor).not.toBe("transparent");
  api.restoreExportRaster(document);
  expect(boundaries()).toEqual(beforeBoundaries);
  expect([...slot.childNodes]).toEqual(children);
  expect(textNodes(slot)).toEqual(before);
  expect(first.parentElement).toBe(slot);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.clip).toEqual({ x: 0, y: 0, width: 1280, height: 720 });
  expect(slot.style.backgroundColor).toBe("transparent");
  expect(slot.style.borderBottomColor).toBe("transparent");
  expect(slot.style.getPropertyValue("-webkit-text-fill-color")).toBe("transparent");
});

it("keeps a layout ancestor's text-clipped gradient in the slot raster alone", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->Title <em>em</em><!--peitho-frag--></span></h1>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const heading = slide.querySelector("h1")!;
  const slot = slide.querySelector("span")!;
  browser.styles.set(heading, { backgroundClip: "text", color: "rgba(0, 0, 0, 0)",
    backgroundImage: "linear-gradient(red, blue)" });
  browser.styles.set(slot, { color: "rgba(0, 0, 0, 0)", textAlignLast: "center" });
  browser.styles.set(slot.querySelector("em")!, { color: "rgba(0, 0, 0, 0)" });
  const api = await captureApi();
  const result = JSON.parse(await api.measureExport(document)) as ExportMeasurement;
  expect(result.pages[0].slots[0].raster).toBeDefined();
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "title" });
  expect(heading.style.visibility).toBe("visible");
  expect(heading.style.backgroundImage).not.toBe("none");
  api.restoreExportRaster(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(slot.style.visibility).toBe("hidden");
});

it.each([
  '<canvas></canvas>', '<img src="a.png"><img src="b.png">',
])("rasterizes an image slot after a script replaces or duplicates its image: %s", async html => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">${html}</div>`);
  for (const image of slide.querySelectorAll("img")) browser.image(image, true);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "embeddedElement", tag: html.includes("canvas") ? "canvas" : "img" } } });
});

it("a script-injected table in a text fragment remains an embedded-element raster", async () => {
  layout();
  fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><table><tr><td>Injected</td></tr></table></div>');
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "embeddedElement", tag: "table" } } });
});

it.each(["multiple", "left", "left-layout-unit", "top", "bottom"])("classifies table cell text before derivation rejects it: %s", async failure => {
  const browser = layout();
  const slide = fixture(`<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td><p>One</p>${failure === "multiple" ? "<p>Two</p>" : ""}</td></tr></table>`);
  const p = slide.querySelector("p")!;
  if (failure === "left") browser.boxes.set(p, rect(90, 220, 200, 30));
  if (failure === "left-layout-unit") browser.boxes.set(p, rect(110 - 1 / 64, 220, 200, 30));
  if (failure === "top") browser.boxes.set(p, rect(110, 190, 200, 30));
  if (failure === "bottom") browser.boxes.set(p, rect(110, 250, 200, 30));
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: failure === "multiple" ? "multipleCellParagraphs" : "textLeavingCell" } } });
});

it("classifies a paragraph whose alignment differs from its native li marker", async () => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="blocks"><li data-peitho-frag="body:0"><p>Centered</p></li></ul>');
  browser.styles.set(slide.querySelector("p")!, { textAlign: "center" });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "nonLeftListMarker" } } });
});

it.each(["outside", "inside"].flatMap(position =>
  ["decimal-leading-zero", "lower-greek", "cjk-decimal", '"wide marker"', "custom-counter", "image"].map(type => ({ position, type }))))(
  "captures an unmeasurable raster marker conservatively and requires trimming: $position $type", async ({ position, type }) => {
    const browser = layout();
    const slide = fixture(`<ol data-peitho-slot="body" data-peitho-accepts="blocks">${Array.from({ length: 12 }, (_, i) =>
      `<li data-peitho-frag="body:0">Item ${i + 1}${i === 0 ? "<svg></svg>" : ""}</li>`).join("")}</ol>`);
    browser.boxes.set(slide, rect(0, 0, 1280, 720));
    const list = slide.querySelector("ol")!;
    browser.boxes.set(list, rect(120, 140, 300, 460));
    browser.boxes.set(list.querySelector("svg")!, rect(200, 140, 20, 20));
    for (const [i, li] of Array.from(list.children).entries()) {
      browser.boxes.set(li, rect(120, 140 + i * 40, 300, 20));
      browser.styles.set(li, { listStyleType: type, listStylePosition: position, lineHeight: "40px", paddingLeft: "0px",
        ...(type === "image" ? { listStyleImage: 'url("marker.png")' } : {}) });
    }
    const api = await captureApi();
    await api.measureExport(document);
    const capture = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
    expect(capture.trim).toBe(true);
    expect(capture.clip).toEqual({ x: 0, y: 100, width: 1280, height: 540 });
  });

it("isolates all list-item roots of one fallback without native sibling text or duplicated root paint", async () => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="list"><li data-peitho-frag="body:0">One <svg></svg></li><li data-peitho-frag="body:0">Two</li><li data-peitho-frag="body:1">Native</li></ul>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const items = Array.from(slide.querySelectorAll("li"));
  items.forEach((li, i) => {
    browser.boxes.set(li, rect(100, 100 + i * 40, 200, 30));
    browser.styles.set(li, { backgroundColor: "rgb(255, 255, 0)" });
  });
  const api = await captureApi();
  const result = JSON.parse(await api.measureExport(document)) as ExportMeasurement;
  expect(result.pages[0].slots[0].fragments.map(f => f.content.kind)).toEqual(["raster", "text"]);
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  expect(items.map(li => li.style.visibility)).toEqual(["visible", "visible", "hidden"]);
  expect(items[0].style.backgroundColor).not.toBe("transparent");
  api.restoreExportRaster(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(items[0].style.backgroundColor).toBe("transparent");
  expect(items[1].style.backgroundColor).toBe("transparent");
});

it("uses one native rect collector for displaced brs and hidden whitespace in a Range", async () => {
  const browser = layout();
  // Guard snapshots now read text nodes too. Count native collector reads separately.
  const snapshots = new Set<Range>();
  const snapshot = <T>(read: () => T): T => {
    const start = browser.rangeRects.mock.contexts.length;
    try { return read(); }
    finally { browser.rangeRects.mock.contexts.slice(start).forEach(range => snapshots.add(range)); }
  };
  const lineBoxes = await import("../src/exportLineBoxes");
  const capture = await import("../src/exportCapture");
  const guardMeasurementProbes = lineBoxes.guardMeasurementProbes;
  const inspectLineBoxes = lineBoxes.inspectLineBoxes;
  const recordCaptureGuard = capture.recordCaptureGuard;
  vi.spyOn(lineBoxes, "guardMeasurementProbes").mockImplementation((...args) => snapshot(() => guardMeasurementProbes(...args)));
  vi.spyOn(lineBoxes, "inspectLineBoxes").mockImplementation((...args) => snapshot(() => inspectLineBoxes(...args)));
  vi.spyOn(capture, "recordCaptureGuard").mockImplementation((...args) => snapshot(() => recordCaptureGuard(...args)));
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->Start<sup><br>up</sup><em> </em>end<!--peitho-frag--></span></h1>');
  const slot = slide.querySelector("span")!, sup = slide.querySelector("sup")!, br = slide.querySelector("br")!;
  const first = slot.childNodes[1], up = sup.childNodes[1], hidden = slide.querySelector("em")!.firstChild!;
  const end = slot.childNodes[4];
  browser.styles.set(sup, { verticalAlign: "super" });
  browser.styles.set(hidden.parentElement!, { visibility: "hidden" });
  browser.lines.set(first, [rect(110, 220, 60, 30)]);
  browser.lines.set(br, [rect(170, 220, 0, 30)]);
  browser.lines.set(up, [rect(170, 215, 20, 12)]);
  browser.lines.set(hidden, [rect(0, 400, 500, 30)]);
  browser.lines.set(end, [rect(110, 250, 60, 30)]);
  browser.lines.set(slot.childNodes[0], [rect(110, 220, 80, 30), rect(110, 250, 60, 30)]);
  browser.probeBoxes.set(first, { top: 220, bottom: 280 });
  browser.probeBoxes.set(end, { top: 220, bottom: 280 });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content).toMatchObject({ kind: "text", paragraphs: [{ linePitchPx: 30,
    runs: [{ text: "Start" }, { text: "up", breakBefore: 1 }, { text: "end" }] }] });
  const nativeRanges = browser.rangeRects.mock.contexts.filter(range => !snapshots.has(range));
  for (const node of [first, up, end]) expect(nativeRanges.filter(range =>
    range.startContainer === node)).toHaveLength(1);
  expect(nativeRanges.filter(range => range.startContainer === hidden)).toHaveLength(0);
  expect(nativeRanges.filter(range => range.startContainer === sup
    && range.startOffset === 0 && range.endOffset === 1)).toHaveLength(1);
});



it.each([1, 2].flatMap(count => ["none", "url(marker.png)"].map(listStyleImage => ({ count, listStyleImage }))))(
  "keeps all $count raster list-item markers in capture and out of the background: $listStyleImage", async ({ count, listStyleImage }) => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="list">'
    + Array.from({ length: count }, (_, i) => `<li data-peitho-frag="body:0">Item ${i}<svg></svg></li>`).join("") + '</ul>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const items = [...slide.querySelectorAll("li")];
  items.forEach(item => browser.styles.set(item, { listStyleImage, backgroundColor: "rgb(255, 255, 0)" }));
  const api = await captureApi();
  await api.measureExport(document);
  const capture = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  expect(capture.clip.x).toBeLessThan(110);
  // Creating a ::marker override changes Chrome's built-in marker painting.
  // A raster item keeps the original marker cascade, including font and shadow.
  for (const item of items) expect(pseudoRule(item, "::marker")).toBeUndefined();
  expect(capture.trim).toBe(true);
  expect(capture.clip.width).toBe(1280);
  expect(capture.clip.height).toBeLessThan(200);
  for (const item of items) expect(item.style.backgroundColor).not.toBe("transparent");
  api.restoreExportRaster(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  for (const item of items) expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe("transparent");
  for (const item of items) expect(item.style.visibility).toBe("hidden");
});

it.each(["\u200b", "\u2060", "\u00ad"])("keeps zero-advance-only text native: %j", async zero => {
  const browser = layout();
  const slide = fixture(`<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Hello <em>${zero}</em></p>`);
  browser.lines.set(slide.querySelector("em")!.firstChild!, [rect(180, 220, 0, 30)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it.each<{ css: Record<string, string>; property: string; value: string }>([
  { css: { objectFit: "unexpected" }, property: "object-fit", value: "unexpected" },
  { css: { objectPosition: "left 10px top 20px" }, property: "object-position", value: "left 10px top 20px" },
  { css: { objectPosition: "calc(50% * 2) 50%" }, property: "object-position", value: "calc(50% * 2) 50%" },
  { css: { borderBottomLeftRadius: "2em" }, property: "border-bottom-left-radius", value: "2em" },
])("classifies every unsupported native image parser input at $property", async ({ css, property, value }) => {
  const browser = layout();
  const slide = fixture('<img data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0" src="image.png">');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.styles.set(image, css);
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unsupportedPictureGeometry", property, value } } });
});

it("rasterizes inline probe-induced rewrapping with a typed reason and removes its probes", async () => {
  const browser = layout();
  fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->Tight edge<!--peitho-frag--></span></h1>');
  const original = browser.rangeRects.getMockImplementation()!;
  browser.rangeRects.mockImplementation(function (this: Range) {
    const boxes = original.call(this);
    return document.querySelector('[data-peitho-measure-probe="start-top"]')
      ? boxes.map(box => rect(box.x, box.y + 30, box.width, box.height)) : boxes;
  });
  expect((await measured()).pages[0].slots[0].raster?.reasons[0].reason).toEqual({ kind: "inlineProbeRewrap" });
  expect(document.querySelector("[data-peitho-measure-probe]")).toBeNull();
});

it("rasterizes a nested table whose flattened cell would contain multiple paragraphs", async () => {
  layout();
  fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>Outer<table><tr><td>Inner</td></tr></table></td></tr></table>');
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "multipleCellParagraphs" } } });
});

it.each<Record<string, string>>([
  {}, { webkitTextFillColor: "rgb(255, 0, 0)" }, { webkitTextStrokeWidth: "1px" },
  { textShadow: "rgb(255, 0, 0) 2px 2px 0px" },
])("captures an inline slot once with its real reason and unchanged text nodes: %o", async css => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->First<!--peitho-frag title:1--><svg></svg>Second<!--peitho-frag title:2--><em>Hidden</em><!--peitho-frag--></span></h1>');
  const slot = slide.querySelector("span")!;
  browser.styles.set(slot, css);
  browser.styles.set(slot.querySelector("em")!, { display: "none" });
  const api = await captureApi();
  const measured = JSON.parse(await api.measureExport(document)) as ExportMeasurement;
  expect(measured.pages[0].slots[0]).toMatchObject({
    raster: { reasons: [{ fragment: "title:1", reason: { kind: "embeddedElement", tag: "svg" } }] },
    fragments: [{ content: { kind: "slotRaster" } }, { content: { kind: "slotRaster" } }, { content: { kind: "hidden" } }],
  });
  const children = [...slot.childNodes];
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "title" });
  expect(slot.style.visibility).toBe("visible");
  expect(slot.querySelector("svg")!.style.visibility).toBe("visible");
  expect(slot.querySelector("em")!.style.visibility).toBe("visible"); // display:none is unchanged
  api.restoreExportRaster(document);
  expect([...slot.childNodes]).toEqual(children);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
});


it.each([
  [160, 40, 960, 540], [160, 40, 960, 0], [0, 0, 1280, 0]
])("keeps a non-canvas section (%s, %s, %s, %s) measurable for Rust's located canvas error", async (x, y, width, height) => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text</p>');
  const wrap = document.createElement("div");
  wrap.className = "peitho-slide-wrap";
  slide.replaceWith(wrap);
  wrap.append(slide);
  browser.boxes.set(wrap, rect(0, 0, 1280, 720));
  browser.boxes.set(slide, rect(x, y, width, height));
  const api = await captureApi();
  await api.measureExport(document);
  const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
  expect(background.clip).toEqual({ x, y, width, height });
});

it.each([
  { edge: "top outside", top: 220 - 1 / 32 - 1 / 64, bottom: 250, raster: true },
  { edge: "top equal", top: 220 - 1 / 32, bottom: 250, raster: true },
  { edge: "top inside", top: 220 - 1 / 64, bottom: 250, raster: false },
  { edge: "line bottom inside", top: 220, bottom: 250 - 1 / 64, raster: false },
  { edge: "line bottom equal", top: 220, bottom: 250, raster: false },
  { edge: "line bottom outside (native on main)", top: 220, bottom: 280, raster: false },
  { edge: "body bottom inside", top: 240 - 1 / 64, bottom: 270, raster: false, paddingBottom: "10px" },
  { edge: "body bottom equal", top: 240, bottom: 270, raster: true, paddingBottom: "10px" },
  { edge: "body bottom outside", top: 240 + 1 / 64, bottom: 270, raster: true, paddingBottom: "10px" },
])("uses Rust's native cell geometry boundary: $edge", async ({ top, bottom, raster, paddingBottom }) => {
  const browser = layout();
  const slide = fixture('<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td><p>One</p></td></tr></table>');
  const cell = slide.querySelector("td")!, p = slide.querySelector("p")!;
  browser.styles.set(cell, { paddingBottom: paddingBottom ?? "0px" });
  browser.probeBoxes.set(p, { top, bottom });
  const content = (await measured()).pages[0].slots[0].fragments[0].content;
  if (raster) expect(content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "textLeavingCell" } } });
  else expect(content.kind).toBe("table");
});

it.each(["root", "ancestor"])("keeps main's native text classification for glyph rects partially clipped by their %s", async clip => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Clipped</p></div>');
  const p = slide.querySelector("p")!;
  const box = clip === "root" ? p : p.parentElement!;
  browser.boxes.set(box, rect(110, 220, 200, 10));
  browser.styles.set(box, { overflowY: "hidden" });
  browser.lines.set(p.firstChild!, [rect(110, 220, 100, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it("keeps main's partial-visibility decision when one clipped line is outside but another still paints", async () => {
  const browser = layout();
  const slide = fixture('<pre data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0"><code><span>Inside</span>\n<span>Outside</span></code></pre>');
  const pre = slide.querySelector("pre")!;
  browser.styles.set(pre, { overflowX: "hidden", overflowY: "hidden" });
  browser.styles.set(slide.querySelector("code")!, { whiteSpaceCollapse: "preserve" });
  const spans = slide.querySelectorAll("span");
  browser.lines.set(spans[0].firstChild!, [rect(110, 220, 100, 24)]);
  browser.lines.set(spans[1].firstChild!, [rect(110, 260, 100, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it("discards ancestor text decorators when a whole inline slot becomes one raster", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Earlier editable</p><h1>Static <span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->First<!--peitho-frag title:1--><em>Raster<svg></svg></em><!--peitho-frag--></span></h1>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const heading = slide.querySelector("h1")!;
  browser.styles.set(heading, { textDecorationLine: "underline" });
  const earlier = slide.querySelector("p")!;
  browser.styles.set(earlier, { textDecorationLine: "underline" });
  const api = await captureApi();
  const result = JSON.parse(await api.measureExport(document)) as ExportMeasurement;
  expect(result.pages[0].slots[1].raster?.reasons).toEqual([
    { fragment: "title:1", reason: { kind: "embeddedElement", tag: "svg" } }
  ]);
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "title" });
  api.restoreExportRaster(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(heading.style.textDecorationLine).toBe("");
  expect(heading.style.textDecorationColor).toBe("");
  expect(earlier.style.textDecorationColor).toBe("transparent");
});


it("carries a picture reason for main's native-extension image raster with a CSS clip", async () => {
  const browser = layout();
  const slide = fixture('<img data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0" src="assets/native.png">');
  const image = slide.querySelector("img")!;
  browser.image(image, true);
  browser.styles.set(image, { clipPath: "inset(10px)" });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "unsupportedPicturePainting" } } });
});


it.each(["absolute", "fixed"])("keeps %s text outside a static zero-height overflow ancestor editable", async position => {
  const browser = layout();
  const slide = fixture('<div class="stage"><div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Visible outside stage</p></div></div>');
  const stage = slide.querySelector(".stage")!, slot = slide.querySelector("[data-peitho-slot]")!, p = slide.querySelector("p")!;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(stage, rect(0, 0, 1280, 0));
  browser.boxes.set(slot, rect(80, 200, 1120, 100));
  browser.boxes.set(p, rect(80, 200, 1120, 30));
  browser.lines.set(p.firstChild!, [rect(80, 203, 260, 24)]);
  browser.styles.set(stage, { overflowX: "hidden", overflowY: "hidden", borderTopLeftRadius: "24px",
    borderTopRightRadius: "24px", borderBottomLeftRadius: "24px", borderBottomRightRadius: "24px" });
  browser.styles.set(slot, { position });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it.each(["contents", "inline"])("keeps text editable under a non-clipping display:%s overflow ancestor", async display => {
  const browser = layout();
  const slide = fixture('<div class="wrapper"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Visible without a clipping box</p></div>');
  const wrapper = slide.querySelector(".wrapper")!, p = slide.querySelector("p")!;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(wrapper, rect(0, 0, display === "contents" ? 0 : 80, display === "contents" ? 0 : 30));
  browser.boxes.set(p, rect(80, 200, 1120, 30));
  browser.lines.set(p.firstChild!, [rect(80, 203, 300, 24)]);
  browser.styles.set(wrapper, { display, overflowX: "hidden", overflowY: "hidden" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it("keeps viewport-fixed text visible through an absolute ancestor and a positioned clipper", async () => {
  const browser = layout();
  const slide = fixture('<div class="clip"><div class="absolute"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Viewport fixed</p></div></div>');
  const clip = slide.querySelector(".clip")!, absolute = slide.querySelector(".absolute")!, p = slide.querySelector("p")!;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(clip, rect(0, 0, 1280, 0));
  browser.boxes.set(absolute, rect(80, 100, 400, 0));
  browser.boxes.set(p, rect(80, 200, 400, 30));
  browser.lines.set(p.firstChild!, [rect(80, 203, 200, 24)]);
  browser.styles.set(clip, { position: "relative", overflowY: "hidden" });
  browser.styles.set(absolute, { position: "absolute" });
  browser.styles.set(p, { position: "fixed" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it("keeps text inside overflow-clip-margin editable", async () => {
  const browser = layout();
  const slide = fixture('<div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Visible in clip margin</p></div>');
  const clip = slide.querySelector(".clip")!, p = slide.querySelector("p")!;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(clip, rect(80, 200, 400, 40));
  browser.boxes.set(p, rect(80, 245, 400, 30));
  browser.lines.set(p.firstChild!, [rect(80, 248, 250, 24)]);
  browser.styles.set(clip, { overflowX: "clip", overflowY: "clip", overflowClipMargin: "40px" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it.each<{ position: string; container: Record<string, string>; kind: "hidden" | "text" }>([
  { position: "absolute", container: { position: "relative" }, kind: "hidden" },
  { position: "fixed", container: { position: "relative" }, kind: "text" },
  { position: "absolute", container: { contain: "layout" }, kind: "hidden" },
  { position: "fixed", container: { contain: "layout" }, kind: "hidden" },
  { position: "fixed", container: { willChange: "transform" }, kind: "hidden" },
  { position: "absolute", container: { willChange: "contain" }, kind: "text" },
  { position: "fixed", container: { willChange: "contain" }, kind: "text" },
  { position: "absolute", container: { display: "contents", position: "relative" }, kind: "text" },
])("checks whether $container establishes a containing block for $position content", async ({ position, container, kind }) => {
  const browser = layout();
  const slide = fixture('<div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Positioned text</p></div>');
  const clip = slide.querySelector(".clip")!, p = slide.querySelector("p")!;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(clip, rect(0, 0, 1280, 0));
  browser.boxes.set(p, rect(80, 200, 400, 30));
  browser.lines.set(p.firstChild!, [rect(80, 203, 200, 24)]);
  browser.styles.set(clip, { ...container, overflowX: "hidden", overflowY: "hidden" });
  browser.styles.set(p, { position });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe(kind);
});

it.each([
  { margin: "padding-box 40px", top: 245, kind: "text" },
  { margin: "content-box 40px", top: 245, kind: "text" },
  { margin: "border-box 40px", top: 274, kind: "text" },
  { margin: "padding-box 40px", top: 274, kind: "text" },
  { margin: "40px", top: 281, kind: "text" },
  { margin: "calc(20px + 1em)", top: 281, kind: "text" },
  { margin: "content-box 0px", top: 281, height: 24, kind: "hidden" },
  { margin: "content-box 1px", top: 281, height: 24, kind: "text" },
  { margin: "padding-box 0px", top: 281, height: 8, kind: "hidden" },
  { margin: "padding-box 1px", top: 281, height: 8, kind: "text" },
])("resolves clip margin $margin at y=$top conservatively", async ({ margin, top, height, kind }) => {
  const browser = layout();
  const slide = fixture('<div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Clip edge text</p></div>');
  const clip = slide.querySelector(".clip")!, p = slide.querySelector("p")!;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(clip, rect(80, 200, 400, height ?? 40));
  browser.boxes.set(p, rect(84, top, 392, 30));
  browser.lines.set(p.firstChild!, [rect(84, top + 3, 200, 24)]);
  browser.styles.set(clip, { overflowY: "clip", overflowClipMargin: margin,
    borderTopWidth: "4px", borderBottomWidth: "4px", paddingTop: "8px", paddingBottom: "8px" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe(kind);
});

it("requires a frozen measurement for every main case and a case for every frozen measurement", () => {
  const names = mainMeasurementCases.map(input => input.name);
  expect(new Set(names).size).toBe(names.length);
  expect(Object.keys(mainMeasurements.measurements).sort()).toEqual(names.sort());
});

it.each(["zero-height", "zero-width", "outside", "disjoint-chain"])("hides glyph paint only when a clipper itself has an empty clipped axis: %s", async clip => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="code" data-peitho-accepts="code"><div class="clip"><pre data-peitho-frag="code:0"><code>Hidden</code></pre></div></div>');
  const slot = slide.querySelector("[data-peitho-slot]")!, code = slide.querySelector("code")!;
  browser.boxes.set(slot, rect(110, 220, clip === "zero-width" ? 0 : 200, clip === "zero-height" ? 0 : 30));
  browser.styles.set(slot, { overflowX: "hidden", overflowY: "hidden" });
  browser.lines.set(code.firstChild!, [rect(110, clip === "outside" ? 260 : 220, 100, clip === "disjoint-chain" ? 70 : 24)]);
  if (clip === "disjoint-chain") {
    const inner = slide.querySelector(".clip")!;
    browser.boxes.set(inner, rect(110, 260, 200, 30));
    browser.styles.set(inner, { overflowY: "hidden" });
  }
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  if (clip === "zero-height" || clip === "zero-width") {
    expect(fragment).toMatchObject({ rect: null, content: { kind: "hidden" } });
    expect(browser.probeReads.filter(read => read.align !== "slot-frame")).toEqual([]);
  } else expect(fragment.content.kind).toBe("text");
});

it.each(["hr", "div"])("keeps a zero-content-height %s's own border paint outside its own overflow clip", async tag => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"></div>');
  const bar = document.createElement(tag);
  bar.setAttribute("data-peitho-frag", "body:0");
  slide.querySelector("[data-peitho-slot]")!.append(bar);
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(bar, rect(110, 220, 200, tag === "hr" ? 2 : 4));
  browser.styles.set(bar, { height: "0px", overflowX: "hidden", overflowY: "hidden",
    borderTopStyle: "solid", borderTopWidth: tag === "hr" ? "1px" : "4px",
    ...(tag === "hr" ? { borderBottomStyle: "solid", borderBottomWidth: "1px" } : {}) });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe("text");
  expect(fragment.rect).toEqual({ x: 110, y: 220, w: 200, h: tag === "hr" ? 2 : 4 });
});

it("keeps the remaining clip chain undecidable when will-change:contain could change an out-of-flow ancestor's containing block", async () => {
  const browser = layout();
  const slide = fixture('<div class="clip"><div class="absolute"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Conservatively visible</p></div></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const clip = slide.querySelector(".clip")!, absolute = slide.querySelector(".absolute")!, p = slide.querySelector("p")!;
  browser.boxes.set(clip, rect(0, 0, 1280, 0));
  browser.styles.set(clip, { transform: "matrix(1, 0, 0, 1, 0, 0)", overflowY: "hidden" });
  browser.styles.set(absolute, { position: "absolute", willChange: "contain" });
  browser.styles.set(p, { position: "fixed" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

it.each([":modal", ":popover-open"].flatMap(selector => ["self", "ancestor"].map(target => ({ selector, target }))))(
  "keeps $selector paint visible through ancestor clips ($target)", async ({ selector, target }) => {
    const browser = layout();
    const tag = selector === ":modal" ? "dialog" : "div";
    const slot = 'data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"';
    const slide = fixture(`<div class="clip"><${tag} class="layer" ${target === "self" ? slot : ""}>`
      + (target === "self" ? "Top layer" : `<p ${slot}>Top layer</p>`) + `</${tag}></div>`);
    const layer = slide.querySelector(".layer")!;
    browser.boxes.set(slide, rect(0, 0, 1280, 720));
    const clip = slide.querySelector(".clip")!;
    browser.boxes.set(clip, rect(0, 0, 1280, 0));
    browser.styles.set(clip, { position: "relative", overflowY: "hidden" });
    // jsdom recognizes the selectors but cannot open a modal/popover. Supply
    // only that browser state; ancestry and containing-block logic stay real.
    const matches = layer.matches.bind(layer);
    vi.spyOn(layer, "matches").mockImplementation(query => query.split(/\s*,\s*/).includes(selector) || matches(query));
    expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
  }
);

it("matches main's zero-height theme failure", async () => {
  const browser = layout();
  const slide = fixture('<div class="slot-body" data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Body.</p></div>');
  const slot = slide.querySelector(".slot-body")!;
  browser.boxes.set(slide, rect(0, 0, 1280, 0));
  browser.boxes.set(slot, rect(80, 200, 60, 30));
  browser.styles.set(slot, { position: "absolute" });
  // The width:auto absolute slot grows under main's definite-width frame probe.
  browser.probedWidths.set(slot, 1280);
  await expect(measured()).rejects.toThrow(`${protocol.context} page intro step 3 slot body: Slot has no frame ancestor inside its slide`);
  expect(document.documentElement.hasAttribute(protocol.measuredAttribute)).toBe(false);
});

it("proves clipping with the identity transform installed by the real measurement document", async () => {
  const browser = layout();
  const slide = fixture('<div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Actually clipped</p></div>');
  const clip = slide.querySelector(".clip")!, p = slide.querySelector("p")!;
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.styles.set(slide, { transform: "matrix(1, 0, 0, 1, 0, 0)" });
  browser.boxes.set(clip, rect(80, 200, 400, 0));
  browser.boxes.set(p, rect(80, 200, 400, 30));
  browser.lines.set(p.firstChild!, [rect(80, 203, 200, 24)]);
  browser.styles.set(clip, { overflowY: "hidden" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("hidden");
});

it.each([
  ["inset(50%)", "hidden"],
  ["inset(0px)", "text"],
  ["inset(15px 0px)", "hidden"],
  ["inset(0px 100px)", "hidden"],
  ["inset(10px 20px 20px 30px round 8px)", "hidden"],
  ["inset(calc(50% - 1px) 0px calc(50% + 1px))", "hidden"],
  ["inset(49%)", "text"],
  ["inset(-10px)", "text"],
  ["circle(0px at 50% 50%)", "hidden"],
  ["ellipse(0% 10px at center)", "hidden"],
  ["ellipse(20px 0px)", "hidden"],
  ["circle(10px)", "text"],
  ["ellipse(20px 10px)", "text"],
  ["circle(closest-side)", "text"],
  ["polygon(0px 0px, 0px 0px, 0px 0px)", "text"],
  ["path('M 0 0')", "text"],
  ["url(#empty-clip)", "text"],
  ["inset(min(50%, 20px))", "text"],
  ["rect(15px auto 15px 0px)", "hidden"],
  ["rect(0px 100% 100% 0px round 8px)", "text"],
  ["xywh(0px 0px 0% 100%)", "hidden"],
  ["xywh(0px 0px 100% 100%)", "text"],
])("decides clip-path %s by geometry: %s", async (clipPath, kind) => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Clipped text</p>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const p = slide.querySelector("p")!;
  browser.boxes.set(p, rect(110, 220, 200, 30));
  browser.styles.set(p, { clipPath });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe(kind);
  if (kind === "hidden") expect(fragment).toMatchObject({ rect: null, decorations: [] });
});

it.each([
  ["border-box", "text"], ["padding-box", "hidden"], ["content-box", "hidden"],
  ["margin-box", "text"], ["fill-box", "text"],
])("resolves clip-path offsets against %s", async (reference, kind) => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Reference box</p>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const p = slide.querySelector("p")!;
  browser.boxes.set(p, rect(110, 220, 200, 30));
  browser.styles.set(p, { clipPath: `inset(13px 0px) ${reference}`,
    borderTopWidth: "2px", borderBottomWidth: "2px", paddingTop: "1px", paddingBottom: "1px",
    marginTop: "2px", marginBottom: "2px" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe(kind);
});

it.each(["static", "absolute", "fixed"])("applies an ancestor clip-path to %s descendants without overflow", async position => {
  const browser = layout();
  const slide = fixture('<div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Descendant</p></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const clip = slide.querySelector(".clip")!, p = slide.querySelector("p")!;
  browser.boxes.set(clip, rect(0, 0, 400, 30));
  browser.styles.set(clip, { clipPath: "inset(50%)", overflowX: "visible", overflowY: "visible" });
  browser.styles.set(p, { position });
  expect((await measured()).pages[0].slots[0].fragments[0]).toMatchObject({ rect: null, content: { kind: "hidden" } });
});

it.each([true, false])("keeps the inline 1x1 title hidden only with an empty clip-path: %s", async clipped => {
  const browser = layout();
  const slide = fixture('<h1 class="section-title"><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->Hidden title<!--peitho-frag--></span></h1>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const heading = slide.querySelector("h1")!;
  browser.boxes.set(heading, rect(80, 60, 1, 1));
  browser.styles.set(heading, { position: "absolute", overflowX: "hidden", overflowY: "hidden",
    ...(clipped ? { clipPath: "inset(50%)" } : {}) });
  const slot = (await measured()).pages[0].slots[0];
  expect(slot.fragments[0].content.kind).toBe(clipped ? "hidden" : "text");
  expect(slot.raster).toBeUndefined();
  if (clipped) expect(slot.fragments[0].rect).toBeNull();
});

it("intersects a clip-path with the same box's overflow clip", async () => {
  const browser = layout();
  const slide = fixture('<div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Intersection</p></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const clip = slide.querySelector(".clip")!;
  browser.boxes.set(clip, rect(0, 0, 200, 30));
  // The inset alone leaves the bottom border strip, outside the overflow padding box.
  browser.styles.set(clip, { clipPath: "inset(26px 0px 0px)", overflowY: "hidden", borderBottomWidth: "4px" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("hidden");
});

it("applies an empty clip-path to a fragment's own box decoration", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"><hr data-peitho-frag="body:0"></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.styles.set(slide.querySelector("hr")!, { clipPath: "inset(50%)",
    borderTopStyle: "solid", borderTopWidth: "2px" });
  expect((await measured()).pages[0].slots[0].fragments[0]).toMatchObject({ rect: null, content: { kind: "hidden" } });
});

it.each(["self", "ancestor"])("keeps clip-path geometry undecidable through CSS zoom on %s", async target => {
  const browser = layout();
  const slide = fixture('<div class="zoom"><div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Visible under zoom</p></div></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const clip = slide.querySelector(".clip")!;
  browser.boxes.set(clip, rect(0, 0, 200, 15));
  // The unzoomed reference height is 30px: two 8px insets leave paint.
  browser.styles.set(clip, { clipPath: "inset(8px 0px)", zoom: target === "self" ? "0.5" : "1" });
  if (target === "ancestor") browser.styles.set(slide.querySelector(".zoom")!, { zoom: "0.5" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});

// #906: legacy clip and per-node empty-clip survival share #889's paint seam.
it.each([
  ["rect(0px, 0px, 0px, 0px)", "absolute", "hidden"],
  ["rect(0px, 0px, 30px, 0px)", "fixed", "hidden"],
  ["rect(15px, 200px, 15px, 0px)", "absolute", "hidden"],
  ["rect(auto, 0px, auto, auto)", "absolute", "hidden"],
  ["rect(0px, auto, 0px, auto)", "absolute", "hidden"],
  ["rect(40px, auto, auto, 0px)", "absolute", "hidden"],
  ["rect(auto, auto, auto, auto)", "absolute", "text"],
  ["rect(auto, 40px, auto, 0px)", "absolute", "text"],
  ["rect(0px, 40px, 200px, 0px)", "absolute", "text"],
  ["auto", "absolute", "text"],
  ["rect(0px, 0px, 0px, 0px)", "static", "text"],
  ["rect(0px, 0px, 0px, 0px)", "relative", "text"],
  ["rect(0px, 0px, 0px, 0px)", "sticky", "text"],
  ["rect(0%, 0%, 0%, 0%)", "absolute", "text"],
  ["rect(0em, 0em, 0em, 0em)", "absolute", "text"],
  ["rect(0px 0px 0px 0px)", "absolute", "text"],
])("decides legacy clip %s at position %s: %s", async (clip, position, kind) => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Legacy clipped text</p>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const p = slide.querySelector("p")!;
  browser.boxes.set(p, rect(110, 220, 200, 30));
  browser.styles.set(p, { clip, position });
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content.kind).toBe(kind);
  if (kind === "hidden") expect(fragment).toMatchObject({ rect: null, decorations: [] });
});

it.each(["static", "absolute", "fixed"].flatMap(position => [false, true].map(overflow => ({ position, overflow }))))(
  "applies an empty legacy clip to $position descendants with overflow=$overflow", async ({ position, overflow }) => {
    const browser = layout();
    const slide = fixture('<h1 class="section-title"><span data-peitho-slot="title" data-peitho-accepts="inline">'
      + '<!--peitho-frag title:0-->Hidden title<!--peitho-frag--></span></h1>');
    browser.boxes.set(slide, rect(0, 0, 1280, 720));
    const heading = slide.querySelector("h1")!;
    browser.boxes.set(heading, rect(80, 60, overflow ? 1 : 200, overflow ? 1 : 30));
    browser.styles.set(heading, { position: "absolute", clip: "rect(0px, 0px, 0px, 0px)",
      ...(overflow ? { overflowX: "hidden", overflowY: "hidden" } : {}) });
    browser.styles.set(slide.querySelector("span")!, { position });
    const slot = (await measured()).pages[0].slots[0];
    expect(slot.fragments[0]).toMatchObject({ rect: null, content: { kind: "hidden" } });
    expect(slot.raster).toBeUndefined();
  }
);

it.each([
  { clip: "rect(26px, auto, auto, auto)", overflowY: "hidden", borderBottomWidth: "4px" },
  { clip: "rect(0px, auto, 15px, auto)", clipPath: "inset(15px 0px 0px)" },
] as Array<Record<string, string>>)("intersects a legacy clip with the same box's other clips: %o", async css => {
  const browser = layout();
  const slide = fixture('<div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Intersection</p></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const clip = slide.querySelector(".clip")!;
  browser.boxes.set(clip, rect(110, 220, 200, 30));
  browser.styles.set(clip, { position: "absolute", ...css });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("hidden");
});

it.each(["transform", "zoom", "columns", "fragmented", "contents", "svg"])(
  "keeps legacy clip geometry undecidable for %s", async shape => {
    const browser = layout();
    const slide = fixture('<div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Conservatively visible</p></div>');
    browser.boxes.set(slide, rect(0, 0, 1280, 720));
    const clip = slide.querySelector(".clip")!;
    browser.styles.set(clip, { position: "absolute", clip: "rect(0px, 0px, 0px, 0px)",
      ...(shape === "contents" ? { display: "contents" } : {}) });
    if (shape === "transform") browser.styles.set(slide, { transform: "matrix(2, 0, 0, 2, 0, 0)" });
    if (shape === "zoom") browser.styles.set(slide, { zoom: "0.5" });
    if (shape === "columns") browser.styles.set(slide, { columnCount: "2" });
    if (shape === "fragmented") Object.defineProperty(clip, "getClientRects", { configurable: true,
      value: () => [rect(110, 220, 100, 30), rect(210, 220, 100, 30)] as unknown as DOMRectList });
    if (shape === "svg") vi.spyOn(clip, "namespaceURI", "get").mockReturnValue("http://www.w3.org/2000/svg");
    expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
  }
);

it.each([false, true])("applies legacy clip to decoration-only fragments: clipped=%s", async clipped => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks"><hr data-peitho-frag="body:0"></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.styles.set(slide.querySelector("hr")!, { position: "absolute",
    clip: clipped ? "rect(0px, 0px, 0px, 0px)" : "rect(auto, auto, auto, auto)",
    borderTopStyle: "solid", borderTopWidth: "2px" });
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe(clipped ? "hidden" : "text");
});

const emptyContentClips: Array<Record<string, string>> = [
  { clipPath: "inset(50%)" },
  { position: "absolute", clip: "rect(0px, 0px, 0px, 0px)" },
];

it.each([{ visibility: "hidden" }, ...emptyContentClips,
  { height: "0px", overflowX: "hidden", overflowY: "hidden" }])(
  "omits generated decoration notes when the pseudo cannot paint: %o", async css => {
    const browser = layout();
    const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Visible<span></span></p>');
    const span = slide.querySelector("span")!;
    browser.styles.set(span, { ...css, ...(css.height === "0px" ? { display: "inline-block" } : {}) });
    if (css.height === "0px") browser.boxes.set(span, rect(160, 220, 200, 0));
    browser.pseudos.set(span, { "::before": { content: '"x"', display: "inline",
      visibility: css.visibility ?? "visible" } });
    const api = await captureApi();
    const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(measurement.pages[0].slots[0].fragments[0].content.kind).toBe("text");
    const background = JSON.parse(api.prepareExportBackground(document, { key: "intro", step: 3 }));
    expect(background.diagnostics).toEqual([]);
  }
);

it.each(emptyContentClips)("hides one whole inline fragment while its siblings stay native: %o", async css => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0--><em>First</em><!--peitho-frag--> '
    + '<!--peitho-frag title:1--><strong>Hidden</strong><!--peitho-frag--> '
    + '<!--peitho-frag title:2--><em>Third</em><!--peitho-frag--></span></h1>');
  browser.styles.set(slide.querySelector("strong")!, css);
  const slot = (await measured()).pages[0].slots[0];
  expect(slot.raster).toBeUndefined();
  expect(slot.fragments.map(fragment => fragment.content.kind)).toEqual(["text", "hidden", "text"]);
  expect(slot.fragments[1]).toMatchObject({ rect: null, decorations: [] });
  for (const [index, text] of [[0, "First"], [2, "Third"]] as const) {
    expect(slot.fragments[index].content).toMatchObject({ paragraphs: [{ runs: [{ text }] }] });
  }
});

it.each(["absolute", "fixed"])("keeps %s text native when it escapes a block's empty overflow", async position => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + '<div class="collapsed"><p>Escaped text</p></div></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  browser.boxes.set(slide.querySelector('[data-peitho-frag]')!, rect(100, 100, 300, 100));
  const collapsed = slide.querySelector(".collapsed")!;
  browser.boxes.set(collapsed, rect(100, 100, 300, 0));
  browser.styles.set(collapsed, { height: "0px", overflowX: "hidden", overflowY: "hidden" });
  browser.styles.set(slide.querySelector("p")!, { position });
  browser.boxes.set(slide.querySelector("p")!, rect(100, 100, 150, 30));
  const fragment = (await measured()).pages[0].slots[0].fragments[0];
  expect(fragment.content).toMatchObject({ kind: "text", paragraphs: [{ runs: [{ text: "Escaped text" }] }] });
});

it.each([{ visibility: "hidden" }, ...emptyContentClips])(
  "preserves main's hidden default-ignorable ordering for %o", async css => {
    const browser = layout();
    const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
      + 'Visible<strong>\u200b</strong></p>');
    const strong = slide.querySelector("strong")!;
    browser.styles.set(strong, css);
    browser.lines.set(strong.firstChild!, []);
    expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
      reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
  }
);

it.each([...emptyContentClips, { display: "inline-block", width: "0px", overflowX: "hidden", overflowY: "hidden" }])(
  "rasterizes an inner clipped run among visible runs: %o", async css => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Visible start <strong>clipped words</strong> visible end.</p>');
  const strong = slide.querySelector("strong")!;
  browser.styles.set(strong, css);
  if (css.width === "0px") browser.boxes.set(strong, rect(160, 220, 0, 30));
  const api = await captureApi();
  const fragment = (JSON.parse(await api.measureExport(document)) as ExportMeasurement).pages[0].slots[0].fragments[0];
  expect(fragment.content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
  api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
  expect(strong.style.visibility).toBe("visible");
  api.restoreExportRaster(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(slide.querySelector("p")!.style.getPropertyValue("-webkit-text-fill-color")).toBe("transparent");
});

it.each(["slide corner", "sr-only nowrap"])("excludes empty-clipped boxes and glyphs from the raster clip: %s", async input => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Visible <strong>hidden</strong> text</p>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const strong = slide.querySelector("strong")!;
  const css: Record<string, string> = { position: "absolute", left: "0px", top: "0px",
    ...(input === "sr-only nowrap" ? { width: "1px", height: "1px", whiteSpace: "nowrap",
      overflowX: "hidden", overflowY: "hidden" } : {}) };
  browser.boxes.set(strong, input === "slide corner" ? rect(0, 0, 200, 30) : rect(0, 0, 1, 1));
  // Chrome reports the overflowing text range even when the 1px box clips it.
  browser.lines.set(strong.firstChild!, [rect(0, 0, input === "sr-only nowrap" ? 1600 : 200, 30)]);
  const api = await captureApi();
  const captures = [];
  for (const hidden of [{ visibility: "hidden" }, { clip: "rect(0px, 0px, 0px, 0px)" }] as Array<Record<string, string>>) {
    browser.styles.set(strong, { ...css, ...hidden });
    const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
    expect(measurement.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
      reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
    vi.mocked(window.getComputedStyle).mockClear();
    const capture = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
    expect(capture.clip).toEqual({ x: 110, y: 220, width: 200, height: 30 });
    expect(capture.overflow[0].descendantsRect).toEqual(capture.clip);
    expect(vi.mocked(window.getComputedStyle).mock.calls.some(([element]) => element === strong)).toBe(false);
    captures.push(JSON.stringify(capture.clip));
    api.restoreExportRaster(document);
  }
  expect(captures[1]).toBe(captures[0]);
});

it("excludes KaTeX's clipped MathML subtree from a required raster's clip without changing its classification", async () => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>'
    + '<span class="katex-html">Visible math</span>'
    + '<span class="katex-mathml"><span><span class="mathml-content">Hidden MathML</span></span></span></div>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const root = slide.querySelector("[data-peitho-export-raster]")!;
  const visible = slide.querySelector(".katex-html")!;
  const mathml = slide.querySelector(".katex-mathml")!;
  browser.boxes.set(root, rect(100, 200, 300, 40));
  browser.boxes.set(visible, rect(100, 200, 300, 40));
  browser.boxes.set(mathml, rect(100, 200, 1, 1));
  browser.styles.set(mathml, { position: "absolute", clip: "rect(1px, 1px, 1px, 1px)" });
  for (const descendant of mathml.querySelectorAll("*")) {
    browser.boxes.set(descendant, rect(50, 150, 600, 200));
  }
  browser.lines.set(mathml.querySelector(".mathml-content")!.firstChild!, [rect(0, 100, 800, 300)]);
  const api = await captureApi();
  const measurement: ExportMeasurement = JSON.parse(await api.measureExport(document));
  expect(measurement.pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster" });
  vi.mocked(window.getComputedStyle).mockClear();
  const capture = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  expect(capture.clip).toEqual({ x: 100, y: 200, width: 300, height: 40 });
  expect(capture.overflow[0].descendantsRect).toEqual(capture.clip);
  expect(window.getComputedStyle).not.toHaveBeenCalled();
  api.restoreExportRaster(document);
});

it("remeasures changed clips after restoring raster capture", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Visible <strong>clipped words</strong></p>');
  const strong = slide.querySelector("strong")!;
  const api = await captureApi();
  for (const clipPath of ["inset(50%)", "none", "inset(50%)"]) {
    browser.styles.set(strong, { clipPath });
    const fragment = (JSON.parse(await api.measureExport(document)) as ExportMeasurement).pages[0].slots[0].fragments[0];
    if (clipPath === "none") {
      expect(fragment.content.kind).toBe("text");
    } else {
      expect(fragment.content).toEqual({ kind: "raster", reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
      api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
      api.restoreExportRaster(document);
    }
  }
});

it.each(emptyContentClips)("hides all clipped inner runs even with an unclipped root decoration: %o", async css => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><strong>Hidden</strong><em> too</em></p>');
  browser.styles.set(slide.querySelector("p")!, { backgroundColor: "rgb(255, 0, 0)" });
  for (const element of slide.querySelectorAll("strong,em")) browser.styles.set(element, css);
  expect((await measured()).pages[0].slots[0].fragments[0]).toMatchObject({ rect: null, content: { kind: "hidden" }, decorations: [] });
});

it.each(["li", "td"])("rasterizes a fragment with a clipped %s among painting siblings", async tag => {
  const browser = layout();
  const html = tag === "li" ? '<ul data-peitho-frag="body:0"><li>First</li><li>Hidden</li><li>Third</li></ul>'
    : '<table data-peitho-frag="body:0"><tr><td>Visible</td><td>Hidden</td></tr></table>';
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks">' + html + '</div>');
  browser.styles.set(slide.querySelectorAll(tag)[1], { clipPath: "inset(50%)" });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
});

it("keeps the marker with a list item rasterized for an inner clipped run", async () => {
  const browser = layout();
  const slide = fixture('<ul data-peitho-slot="body" data-peitho-accepts="list"><li data-peitho-frag="body:0">Visible <strong>Hidden</strong></li></ul>');
  browser.styles.set(slide.querySelector("strong")!, { clipPath: "inset(50%)" });
  const api = await captureApi();
  const fragment = JSON.parse(await api.measureExport(document)).pages[0].slots[0].fragments[0];
  expect(fragment.content.reason.reason.kind).toBe("partiallyHidden");
  const item = slide.querySelector("li")!;
  const capture = JSON.parse(api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" }));
  expect(pseudoRule(item, "::marker")).toBeUndefined();
  expect(capture.trim).toBe(true);
  api.restoreExportRaster(document);
  api.prepareExportBackground(document, { key: "intro", step: 3 });
  expect(pseudoRule(item, "::marker")!.getPropertyValue("color")).toBe("transparent");
  expect(item.style.visibility).toBe("hidden");
});

it.each(["img", "div"])("rasterizes a fragment with a clipped embedded/empty %s", async tag => {
  const browser = layout();
  const slide = fixture('<div data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
    + `Visible<${tag} class="clipped"></${tag}></div>`);
  browser.styles.set(slide.querySelector(".clipped")!, { clipPath: "inset(50%)" });
  expect((await measured()).pages[0].slots[0].fragments[0].content).toEqual({ kind: "raster",
    reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } });
});

it("uses a whole inline-slot picture when one fragment has a clipped inner run", async () => {
  const browser = layout();
  const slide = fixture('<h1><span data-peitho-slot="title" data-peitho-accepts="inline">'
    + '<!--peitho-frag title:0-->First<!--peitho-frag--> <!--peitho-frag title:1-->Visible <strong>Hidden</strong><!--peitho-frag-->'
    + '</span></h1>');
  browser.styles.set(slide.querySelector("strong")!, { clipPath: "inset(50%)" });
  const slot = (await measured()).pages[0].slots[0];
  expect(slot.raster?.reasons).toEqual([{ fragment: "title:1", reason: { kind: "partiallyHidden" } }]);
  expect(slot.fragments.map(fragment => fragment.content)).toEqual([{ kind: "slotRaster" }, { kind: "slotRaster" }]);
});

it("leaves unclipped legacy-clip fragments byte-identical to ordinary fragments", async () => {
  const browser = layout();
  const slide = fixture('<div class="clip"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Unchanged text</p></div>');
  const ordinary = JSON.stringify(await measured());
  browser.styles.set(slide.querySelector(".clip")!, { position: "absolute", clip: "rect(auto, auto, auto, auto)" });
  expect(JSON.stringify(await measured())).toBe(ordinary);
});

it("keeps unclipped raster capture bytes unchanged, including overhanging glyph bounds", async () => {
  const browser = layout();
  const slide = fixture('<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0" data-peitho-export-raster>Visible <strong>overhang</strong></p>');
  browser.boxes.set(slide, rect(0, 0, 1280, 720));
  const strong = slide.querySelector("strong")!;
  browser.boxes.set(strong, rect(300, 210, 20, 30));
  browser.lines.set(strong.firstChild!, [rect(290, 205, 80, 50)]);
  const api = await captureApi();
  const captures: string[] = [];
  for (const clip of ["auto", "rect(auto, auto, auto, auto)"]) {
    browser.styles.set(strong, { position: "absolute", clip });
    await api.measureExport(document);
    const capture = api.isolateExportRaster(document, { key: "intro", step: 3, fragment: "body:0" });
    expect(JSON.parse(capture).clip).toEqual({ x: 110, y: 205, width: 260, height: 50 });
    captures.push(capture);
    api.restoreExportRaster(document);
  }
  expect(captures[1]).toBe(captures[0]);
});

it.each(["image", "table"])("preserves main's native %s eligibility under a nonempty legacy clip", async kind => {
  const browser = layout();
  const slide = fixture('<div class="clip">' + (kind === "image"
    ? '<img src="a.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">'
    : '<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>Native</td></tr></table>') + '</div>');
  if (kind === "image") browser.image(slide.querySelector("img")!, true);
  const ordinary = JSON.stringify(await measured());
  browser.styles.set(slide.querySelector(".clip")!, { position: "absolute", clip: "rect(0px, 1px, 1px, 0px)" });
  expect(JSON.stringify(await measured())).toBe(ordinary);
});

it.each([":modal", ":popover-open"])("keeps %s paint outside an ancestor legacy clip", async selector => {
  const browser = layout();
  const slide = fixture('<div class="clip"><div class="layer"><p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Top layer</p></div></div>');
  browser.styles.set(slide.querySelector(".clip")!, { position: "absolute", clip: "rect(0px, 0px, 0px, 0px)" });
  const layer = slide.querySelector(".layer")!;
  const matches = layer.matches.bind(layer);
  vi.spyOn(layer, "matches").mockImplementation(query => query.split(/\s*,\s*/).includes(selector) || matches(query));
  expect((await measured()).pages[0].slots[0].fragments[0].content.kind).toBe("text");
});
