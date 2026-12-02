import { afterEach, expect, it, vi } from "vitest";
import type { PptxMeasurement } from "../../../bindings/PptxMeasurement";
import { measurePptx } from "../src/pptxMeasure";

const fontsDescriptor = Object.getOwnPropertyDescriptor(document, "fonts");
const rangeDescriptor = Object.getOwnPropertyDescriptor(Range.prototype, "getClientRects");

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
  document.body.replaceChildren();
  for (const name of Array.from(document.documentElement.attributes, (attribute) => attribute.name)) {
    document.documentElement.removeAttribute(name);
  }
  if (fontsDescriptor) Object.defineProperty(document, "fonts", fontsDescriptor);
  else Reflect.deleteProperty(document, "fonts");
  if (rangeDescriptor) Object.defineProperty(Range.prototype, "getClientRects", rangeDescriptor);
  else Reflect.deleteProperty(Range.prototype, "getClientRects");
});

const rect = (x: number, y: number, w: number, h: number): DOMRect => new DOMRect(x, y, w, h);

/** jsdom has no layout or canvas: every browser measurement stub lives here. */
function layout() {
  const boxes = new Map<Element, DOMRect>();
  const lines = new Map<Node, DOMRect[]>();
  const styles = new Map<Element, Record<string, string>>();
  const pseudos = new Map<Element, Record<string, Record<string, string>>>();
  const defaults: Record<string, string> = {
    display: "block", visibility: "visible", opacity: "1", direction: "ltr", textAlign: "start",
    fontFamily: 'Inter, "Noto Sans JP", sans-serif', fontSize: "24px", lineHeight: "30px",
    fontWeight: "400", fontStyle: "normal", color: "rgb(17, 34, 51)", letterSpacing: "normal",
    textDecorationLine: "none", verticalAlign: "baseline", whiteSpace: "normal",
    backgroundColor: "rgba(0, 0, 0, 0)", backgroundImage: "none", boxShadow: "none",
    borderLeftStyle: "none", borderTopStyle: "none", borderRightStyle: "none", borderBottomStyle: "none",
    borderLeftWidth: "0px", borderTopWidth: "0px", borderRightWidth: "0px", borderBottomWidth: "0px",
    borderLeftColor: "rgb(0, 0, 0)", borderTopColor: "rgb(0, 0, 0)",
    borderRightColor: "rgb(0, 0, 0)", borderBottomColor: "rgb(0, 0, 0)",
    borderTopLeftRadius: "0px", borderTopRightRadius: "0px", borderBottomLeftRadius: "0px", borderBottomRightRadius: "0px",
    paddingLeft: "0px", paddingTop: "0px", paddingRight: "0px", paddingBottom: "0px",
    marginLeft: "0px", marginTop: "0px", marginRight: "0px", marginBottom: "0px",
    "--peitho-canvas-width": "1280px", "--peitho-canvas-height": "720px"
  };
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    return boxes.get(this) ?? rect(110, 220, 200, 30);
  });
  const rangeRects = vi.fn(function (this: Range) {
    const previous = this.startContainer.childNodes[this.startOffset - 1];
    if (previous?.nodeType === Node.COMMENT_NODE && lines.has(previous)) return lines.get(previous)!;
    if (this.startContainer === this.endContainer && this.endOffset === this.startOffset + 1) {
      const selected = this.startContainer.childNodes[this.startOffset];
      if (lines.has(selected)) return lines.get(selected)!;
    }
    if (lines.has(this.startContainer)) return lines.get(this.startContainer)!;
    const element = this.startContainer.nodeType === Node.ELEMENT_NODE
      ? this.startContainer as Element : this.startContainer.parentElement!;
    return [element.getBoundingClientRect()];
  });
  Object.defineProperty(Range.prototype, "getClientRects", { configurable: true, value: rangeRects });
  vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => {
    const values: Record<string, string> = { ...defaults, ...(pseudo ? { content: "none", ...pseudos.get(element)?.[pseudo] } : styles.get(element)) };
    return new Proxy(values, { get(target, key: string) {
      if (key === "getPropertyValue") return (property: string) => target[property] ?? target[property.replace(/-([a-z])/g, (_, c: string) => c.toUpperCase())] ?? "";
      return target[key] ?? "";
    } }) as unknown as CSSStyleDeclaration;
  });
  const colors: Record<string, number[]> = {
    "rgb(17, 34, 51)": [17, 34, 51, 255], "rgb(0, 0, 0)": [0, 0, 0, 255],
    "rgba(0, 0, 0, 0)": [0, 0, 0, 0], "oklch(0.5 0.1 250 / 0.5)": [49, 102, 154, 128],
    "color(display-p3 1 0 0)": [255, 0, 0, 255], "rgb(255, 255, 0)": [255, 255, 0, 255]
  };
  let paint = "#000000";
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
    get fillStyle() { return paint; },
    set fillStyle(value: string) { if (value in colors || /^#[\da-f]{6}$/i.test(value)) paint = value; },
    clearRect: vi.fn(), fillRect: vi.fn(),
    getImageData: () => ({ data: new Uint8ClampedArray(colors[paint] ?? [0, 0, 0, 255]) })
  } as unknown as CanvasRenderingContext2D);
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready: Promise.resolve(), forEach() {} } });
  const image = (element: HTMLImageElement, complete: boolean, width = 100): void => {
    Object.defineProperties(element, { complete: { configurable: true, value: complete }, naturalWidth: { configurable: true, value: width } });
  };
  return { boxes, lines, styles, pseudos, rangeRects, image };
}

function fixture(html: string, pages = [{ key: "intro", step: 3 }]): HTMLElement {
  document.body.innerHTML = `<script id="peitho-pptx-pages" type="application/json">${JSON.stringify(pages)}</script>
    <section class="peitho-slide" data-slide-key="intro" data-peitho-step="3">${html}</section>`;
  return document.querySelector("section")!;
}

async function measured(): Promise<PptxMeasurement> {
  return JSON.parse(await measurePptx(document));
}

it("pptx measurement preserves fragment identity and editable runs", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->A <b>bold</b><!--peitho-frag title:1-->second<!--peitho-frag--></span></h1>
    <div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Before <a href="#part"><code>code</code></a><br><br>after<sup>1</sup></p></div>
    <div data-peitho-slot="empty" data-peitho-accepts="image"></div>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const heading = slide.querySelector("h1")!;
  browser.boxes.set(heading, rect(120, 230, 1000, 60));
  browser.styles.set(heading, { paddingLeft: "10px", paddingTop: "5px", paddingRight: "20px", paddingBottom: "5px" });
  const slot = heading.querySelector("span")!;
  const comments = Array.from(slot.childNodes).filter((node) => node.nodeType === Node.COMMENT_NODE);
  browser.lines.set(comments[0], [rect(130, 235, 50, 24), rect(130, 266.25, 70, 24)]);
  browser.lines.set(comments[1], [rect(205, 266.25, 75, 24)]);
  browser.lines.set(slot.childNodes[1], [rect(130, 235, 50, 24)]);
  browser.lines.set(slot.querySelector("b")!.firstChild!, [rect(130, 266.25, 70, 24)]);
  browser.styles.set(slide.querySelector("b")!, { fontWeight: "700" });
  browser.styles.set(slide.querySelector("code")!, { color: "oklch(0.5 0.1 250 / 0.5)", letterSpacing: "1.25px", backgroundColor: "rgb(255, 255, 0)", display: "inline" });
  browser.styles.set(slide.querySelector("sup")!, { verticalAlign: "super", display: "inline" });

  const result = await measured();
  expect(result.canvas).toEqual({ w: 1280, h: 720 });
  expect(result.pages[0]).toMatchObject({ key: "intro", step: 3, pageNumber: null });
  const [title, body, empty] = result.pages[0].slots;
  expect(title.frame).toEqual({ x: 30, y: 35, w: 970, h: 50 });
  expect(title.fragments.map(({ id }) => id)).toEqual(["title:0", "title:1"]);
  expect(title.fragments[0].rect).toEqual({ x: 30, y: 35, w: 70, h: 55.25 });
  expect(title.fragments[0].content).toMatchObject({ kind: "text", paragraphs: [{ linePitchPx: 31.25, runs: [{ text: "A " }, { text: "bold", style: { bold: true } }] }] });
  expect(browser.rangeRects).toHaveBeenCalled();
  expect(body.fragments[0].content).toMatchObject({ kind: "text", paragraphs: [{ runs: [
    { text: "Before ", href: null, breakBefore: 0 },
    { text: "code", href: "#part", style: { color: { r: 49, g: 102, b: 154, a: 128 / 255 }, letterSpacingPx: 1.25, highlight: { r: 255, g: 255, b: 0, a: 1 } } },
    { text: "after", breakBefore: 2 }, { text: "1", style: { baselineShift: "super" } }
  ] }] });
  expect(empty.fragments).toEqual([]);
  expect(result).not.toHaveProperty("fonts");
  expect(document.documentElement.getAttribute("data-peitho-pptx-measured")).toBe("true");
  expect(document.documentElement.hasAttribute("data-peitho-pptx-measure-error")).toBe(false);
});

function paragraphs(result: PptxMeasurement, fragmentIndex = 0) {
  const content = result.pages[0].slots[0].fragments[fragmentIndex].content;
  if (content.kind !== "text") throw new Error("Expected text fixture");
  return content.paragraphs;
}

it("groups joined list roots without renumbering fragment identities or clamping ordinals", async () => {
  layout();
  fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><ol start="32768">
    <li data-peitho-frag="body:0"><p>First.</p><p>More.</p><ul><li>Nested.</li></ul><p>After child.</p></li>
    <li data-peitho-frag="body:0">Second.</li>
    <li data-peitho-frag="body:2" value="42">Joined fragment.</li></ol>
    <ul><li data-peitho-frag="body:3"></li></ul></div>`);
  const result = await measured();
  expect(result.pages[0].slots[0].fragments.map(({ id }) => id)).toEqual(["body:0", "body:2", "body:3"]);
  expect(paragraphs(result).map((paragraph) => ({ level: paragraph.level, list: paragraph.list }))).toEqual([
    { level: 0, list: { ordered: true, start: 32768, continuation: false } },
    { level: 0, list: { ordered: true, start: null, continuation: true } },
    { level: 1, list: { ordered: false, start: null, continuation: false } },
    { level: 0, list: { ordered: true, start: null, continuation: true } },
    { level: 0, list: { ordered: true, start: null, continuation: false } }
  ]);
  expect(paragraphs(result, 1)[0].list).toEqual({ ordered: true, start: 42, continuation: false });
  expect(paragraphs(result, 2)).toMatchObject([{ linePitchPx: 30, runs: [], list: { continuation: false } }]);
});

it("reports only shared revealed footnotes, with the first visible rendered ordinal", async () => {
  layout();
  fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><div class="peitho-footnotes" data-peitho-frag="body:4"><ol>
    <li data-reveal-hidden>Future.</li>
    <li><p>Visible.</p><p>Continued.</p></li>
    <li>Next.</li></ol></div></div>`);
  const result = await measured();
  expect(paragraphs(result).map(({ list }) => list)).toEqual([
    { ordered: true, start: 2, continuation: false },
    { ordered: true, start: null, continuation: true },
    { ordered: true, start: null, continuation: false }
  ]);
  expect(JSON.stringify(result)).not.toContain("Future.");
});

it("takes an inline frame from the block ancestor beyond inline-level wrappers", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span class="inline-wrapper"><span data-peitho-slot="title" data-peitho-accepts="inline" data-peitho-frag="title:0">Title</span></span></h1>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.boxes.set(slide.querySelector("h1")!, rect(120, 230, 1000, 60));
  browser.styles.set(slide.querySelector(".inline-wrapper")!, { display: "inline-block" });
  expect((await measured()).pages[0].slots[0].frame).toEqual({ x: 20, y: 30, w: 1000, h: 60 });
});

it("keeps one code paragraph, a leading title, blank lines, syntax colors and counted breaks", async () => {
  const browser = layout();
  const slide = fixture(`<figure data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0" class="code-block"><figcaption class="code-title">Example <em>title</em></figcaption><pre><code><span class="hl-keyword">let</span> x = 1;\n\n\tlast();</code></pre></figure>`);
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

it("flattens nested table cells, including empty cells, under the owning list or blockquote", async () => {
  layout();
  fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks">
    <ul><li data-peitho-frag="body:0"><p>Lead.</p><table><tr><th>A</th><th></th></tr><tr><td>C</td><td>D</td></tr></table><p>Tail.</p></li></ul>
    <blockquote data-peitho-frag="body:1"><p>Lead.</p><table><tr><td>Q</td><td></td></tr></table></blockquote>
    <blockquote data-peitho-frag="body:2"></blockquote></div>`);
  const result = await measured();
  expect(paragraphs(result).map(({ runs }) => runs.map(({ text }) => text).join(""))).toEqual(["Lead.", "A", "", "C", "D", "Tail."]);
  expect(paragraphs(result).map(({ list }) => list?.continuation)).toEqual([false, true, true, true, true, true]);
  expect(paragraphs(result, 1)).toHaveLength(3);
  expect(paragraphs(result, 1).every(({ list, level }) => list === null && level === 0)).toBe(true);
  expect(paragraphs(result, 2)).toEqual([]);
});

it("measures consecutive line pitch, paragraph gaps, empty paragraphs and physical alignment", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><blockquote data-peitho-frag="body:0"><p>two lines</p><p>next</p><p></p></blockquote></div>`);
  const [first, second, empty] = slide.querySelectorAll("p");
  browser.lines.set(first.firstChild!, [rect(110, 220, 100, 24), rect(110, 251.375, 70, 24)]);
  browser.lines.set(second.firstChild!, [rect(110, 288.375, 50, 24)]);
  browser.styles.set(first, { textAlign: "start", direction: "rtl" });
  browser.styles.set(second, { textAlign: "end", direction: "rtl", lineHeight: "40px" });
  browser.styles.set(empty, { lineHeight: "33.25px" });
  const result = paragraphs(await measured());
  expect(result[0]).toMatchObject({ align: "right", linePitchPx: 31.375, spaceBeforePx: 0 });
  expect(result[1]).toMatchObject({ align: "left", linePitchPx: 40, spaceBeforePx: 13 });
  expect(result[2]).toMatchObject({ linePitchPx: 33.25, runs: [] });
});

it("preserves paragraph gaps between consecutive text fragments in a slot", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">First.</p><p data-peitho-frag="body:1">Next.</p></div>`);
  const [first, second] = slide.querySelectorAll("p");
  browser.lines.set(first.firstChild!, [rect(110, 220, 100, 24)]);
  browser.lines.set(second.firstChild!, [rect(110, 260, 100, 24)]);
  const result = await measured();
  expect(paragraphs(result, 0)[0].spaceBeforePx).toBe(0);
  expect(paragraphs(result, 1)[0].spaceBeforePx).toBe(16);
});

it("uses the blank line box from consecutive br elements to measure line pitch", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">first<br><br>after</p></div>`);
  const paragraph = slide.querySelector("p")!;
  browser.lines.set(paragraph.childNodes[0], [rect(110, 220, 100, 24)]);
  browser.lines.set(paragraph.childNodes[1], [rect(210, 220, 0, 24)]);
  browser.lines.set(paragraph.childNodes[2], [rect(110, 250, 0, 24)]);
  browser.lines.set(paragraph.childNodes[3], [rect(110, 280, 100, 24)]);
  expect(paragraphs(await measured())[0]).toMatchObject({ linePitchPx: 30, runs: [{ text: "first" }, { text: "after", breakBefore: 2 }] });
});

it("uses unshifted text line boxes for line pitch in a comment-delimited fragment with superscripts", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->line<sup>1</sup><br>next<!--peitho-frag--></span></h1>`);
  const slot = slide.querySelector("h1 > span")!;
  browser.lines.set(slot.firstChild!, [rect(110, 215, 100, 12), rect(110, 220, 100, 24), rect(110, 250, 100, 24)]);
  browser.lines.set(slot.childNodes[1], [rect(110, 220, 100, 24)]);
  browser.lines.set(slot.childNodes[4], [rect(110, 250, 100, 24)]);
  browser.styles.set(slot.querySelector("sup")!, { verticalAlign: "super" });
  expect(paragraphs(await measured())[0].linePitchPx).toBe(30);
});

it("does not create a line for the terminal pre newline retained inside a syntax span", async () => {
  layout();
  fixture(`<pre data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0"><code><span>first\n\n</span></code></pre>`);
  expect(paragraphs(await measured())[0].runs).toMatchObject([{ text: "first" }, { text: "", breakBefore: 1 }]);
});

it("measures native table dimensions, editable cell runs, padding, fill and independent solid borders", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><table data-peitho-frag="body:0"><thead><tr><th>Head</th><th>Other</th></tr></thead><tbody><tr><td><a href="relative"><b>Cell</b><sub>2</sub></a></td><td></td></tr></tbody></table></div>`);
  const table = slide.querySelector("table")!;
  const [row1, row2] = Array.from(table.rows);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.boxes.set(row1, rect(110, 220, 600, 35.5));
  browser.boxes.set(row2, rect(110, 255.5, 600, 42.25));
  browser.boxes.set(row1.cells[0], rect(110, 220, 280.25, 35.5));
  browser.boxes.set(row1.cells[1], rect(390.25, 220, 319.75, 35.5));
  const cell = row2.cells[0];
  browser.styles.set(cell, { paddingLeft: "1.25px", paddingTop: "2.5px", paddingRight: "3.75px", paddingBottom: "4px",
    backgroundColor: "rgb(255, 255, 0)", borderTopStyle: "solid", borderTopWidth: "1.5px", borderLeftStyle: "dashed", borderLeftWidth: "2px" });
  browser.styles.set(cell.querySelector("b")!, { fontWeight: "700" });
  browser.styles.set(cell.querySelector("sub")!, { verticalAlign: "sub" });
  const result = (await measured()).pages[0].slots[0].fragments[0].content;
  expect(result.kind).toBe("table");
  if (result.kind !== "table") return;
  expect(result.columns).toEqual([280.25, 319.75]);
  expect(result.rows.map(({ heightPx }) => heightPx)).toEqual([35.5, 42.25]);
  expect(result.rows[1].cells[0]).toMatchObject({ padding: { l: 1.25, t: 2.5, r: 3.75, b: 4 }, fill: { r: 255, g: 255, b: 0, a: 1 },
    borders: [null, { widthPx: 1.5 }, null, null], paragraphs: [{ level: 0, list: null, runs: [
      { text: "Cell", href: "relative", style: { bold: true } }, { text: "2", style: { baselineShift: "sub" } }
    ] }] });
  expect(result.rows[1].cells[1].paragraphs).toMatchObject([{ runs: [] }]);
});

it("reports the exact picture src attribute and explicitly marked rasters without image data", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="image" data-peitho-accepts="image"><img data-peitho-frag="image:0" src="assets/0123456789abcdef-native.png"><img data-peitho-frag="image:1" data-peitho-pptx-raster src="assets/0123456789abcdef-converted.svg"><div data-peitho-frag="image:2" data-peitho-pptx-raster>Math DOM is not editable text</div></div>`);
  for (const image of slide.querySelectorAll("img")) browser.image(image, true);
  const result = await measured();
  expect(result.pages[0].slots[0].fragments.map(({ content }) => content)).toEqual([
    { kind: "picture", src: "assets/0123456789abcdef-native.png" }, { kind: "raster" }, { kind: "raster" }
  ]);
});

it("transfers solid blockquote bars and code-line bands separately from the fragment box", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><blockquote data-peitho-frag="body:0"><p>Quote.</p></blockquote><pre data-peitho-frag="body:1"><code><span class="code-line">first();</span>\n<span class="code-line">second();</span></code></pre></div>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  browser.styles.set(slide.querySelector("blockquote")!, { borderLeftWidth: "4px", borderLeftStyle: "solid" });
  const line = slide.querySelector(".code-line")!;
  browser.boxes.set(line, rect(120, 300, 600, 30));
  browser.styles.set(line, { display: "inline-block", backgroundColor: "rgb(255, 255, 0)" });
  const result = (await measured()).pages[0].slots[0].fragments;
  expect(result[0].box.border).toBeNull();
  expect(result[0].decorations).toEqual([{ rect: { x: 10, y: 20, w: 4, h: 30 }, fill: { r: 0, g: 0, b: 0, a: 1 }, border: null }]);
  expect(result[1].decorations).toContainEqual({ rect: { x: 20, y: 100, w: 600, h: 30 }, fill: { r: 255, g: 255, b: 0, a: 1 }, border: null });
  expect(paragraphs(await measured(), 1)[0].runs[0].style.highlight).toBeNull();
});

it("measures the existing code-emphasis inset marker and its solid band as rectangles", async () => {
  const browser = layout();
  const slide = fixture(`<pre data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0"><code><span class="code-line">first();</span></code></pre>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const line = slide.querySelector(".code-line")!;
  browser.boxes.set(line, rect(120, 300, 600, 30));
  browser.styles.set(line, { display: "inline-block", backgroundColor: "rgb(255, 255, 0)", boxShadow: "rgb(0, 0, 0) 3px 0px 0px 0px inset" });
  expect((await measured()).pages[0].slots[0].fragments[0].decorations).toEqual([
    { rect: { x: 20, y: 100, w: 600, h: 30 }, fill: { r: 255, g: 255, b: 0, a: 1 }, border: null },
    { rect: { x: 20, y: 100, w: 3, h: 30 }, fill: { r: 0, g: 0, b: 0, a: 1 }, border: null }
  ]);
});

it("preserves effective opacity, inherited decoration, full font stacks and inline highlights", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0"><a href="https://example.com"><code>styled</code></a></p></div>`);
  browser.styles.set(slide, { opacity: "0.5" });
  browser.styles.set(slide.querySelector("a")!, { opacity: "0.5", textDecorationLine: "underline line-through" });
  browser.styles.set(slide.querySelector("code")!, { display: "inline", color: "oklch(0.5 0.1 250 / 0.5)", backgroundColor: "rgb(255, 255, 0)", letterSpacing: "-0.75px" });
  expect(paragraphs(await measured())[0].runs[0].style).toEqual({ fontFamily: 'Inter, "Noto Sans JP", sans-serif', sizePx: 24,
    color: { r: 49, g: 102, b: 154, a: 128 / 255 * 0.25 }, bold: false, italic: false, underline: true, strike: true,
    letterSpacingPx: -0.75, baselineShift: "none", highlight: { r: 255, g: 255, b: 0, a: 0.25 } });
});

const numberStyle = { position: "absolute", left: "1150.25px", top: "680.5px", width: "80px", height: "22.5px", content: '"3" " / " "12"',
  fontSize: "18px", color: "oklch(0.5 0.1 250 / 0.5)" };

it("measures only root page-number pseudo-elements in the supported used-pixel quoted-string shape", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.styles.set(slide, { borderLeftWidth: "2px", borderTopWidth: "3px", opacity: "0.5" });
  browser.pseudos.set(slide, { "::before": { ...numberStyle, position: "static" }, "::after": { ...numberStyle, opacity: "0.5" } });
  expect((await measured()).pages[0].pageNumber).toMatchObject({ text: "3 / 12", rect: { x: 1152.25, y: 683.5, w: 80, h: 22.5 },
    style: { sizePx: 18, color: { r: 49, g: 102, b: 154, a: 128 / 255 * 0.25 }, highlight: null } });
  slide.removeAttribute("data-peitho-page-number");
  expect((await measured()).pages[0].pageNumber).toBeNull();
});

it("converts fixed page-number coordinates from the viewport to an off-viewport slide", async () => {
  const browser = layout();
  const slide = fixture("");
  slide.setAttribute("data-peitho-page-number", "3");
  browser.boxes.set(slide, rect(100, 900, 1280, 720));
  browser.pseudos.set(slide, { "::after": { ...numberStyle, position: "fixed" } });
  expect((await measured()).pages[0].pageNumber?.rect).toEqual({ x: 1050.25, y: -219.5, w: 80, h: 22.5 });
});

it.each([{ content: "counter(page)" }, { content: "none" }, { left: "auto" }, { position: "relative" }])(
  "omits unmeasurable page-number pseudo-elements: %j", async (override) => {
    const browser = layout();
    const slide = fixture("");
    slide.setAttribute("data-peitho-page-number", "3");
    browser.pseudos.set(slide, { "::after": { ...numberStyle, ...override } });
    expect((await measured()).pages[0].pageNumber).toBeNull();
  }
);

it("uses embedded record order and exact steps even when sections have a different DOM order", async () => {
  layout();
  fixture("", [{ key: "second", step: 7 }, { key: "intro", step: 3 }]);
  const second = document.createElement("section");
  second.className = "peitho-slide";
  second.dataset.slideKey = "second";
  second.dataset.peithoStep = "7";
  document.body.append(second);
  expect((await measured()).pages.map(({ key, step }) => ({ key, step }))).toEqual([{ key: "second", step: 7 }, { key: "intro", step: 3 }]);
});

it.each([{ display: "none" }, { visibility: "hidden" }, { opacity: "0" }] as Array<Record<string, string>>)(
  "keeps unexpectedly CSS-hidden fragment identity with invalid visible geometry for Rust: %j", async (style) => {
    const browser = layout();
    const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Hidden.</p><p data-peitho-frag="body:1" data-reveal-hidden>Future.</p></div>`);
    browser.styles.set(slide.querySelector("p")!, style);
    const result = await measured();
    expect(result.pages[0].slots[0].fragments).toMatchObject([{ id: "body:0", rect: { w: 0, h: 0 }, content: { paragraphs: [{ runs: [] }] } }]);
    expect(result.pages[0].slots[0].fragments).toHaveLength(1);
  }
);

it("marks a partial CSS-hidden paragraph as incomplete instead of emitting a plausible partial fragment", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Visible <span>hidden</span></p></div>`);
  browser.styles.set(slide.querySelector("span")!, { visibility: "hidden" });
  expect((await measured()).pages[0].slots[0].fragments[0].rect).toMatchObject({ w: 0, h: 0 });
});

it("excludes reveal-hidden ranges from inline geometry and runs", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->visible<span data-reveal-hidden>future</span><!--peitho-frag--></span></h1>`);
  browser.boxes.set(slide, rect(100, 200, 1280, 720));
  const slot = slide.querySelector("h1 > span")!;
  browser.lines.set(slot.firstChild!, [rect(110, 220, 100, 24), rect(210, 220, 500, 24)]);
  browser.lines.set(slot.childNodes[1], [rect(110, 220, 100, 24)]);
  expect((await measured()).pages[0].slots[0].fragments[0]).toMatchObject({ rect: { x: 10, y: 20, w: 100, h: 24 }, content: { paragraphs: [{ runs: [{ text: "visible" }] }] } });
});

it("awaits document.fonts.ready and image load events, with no decode call and no lingering image listeners", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="image" data-peitho-accepts="image"><img data-peitho-frag="image:0" src="assets/photo.png"></div>`);
  const image = slide.querySelector("img")!;
  browser.image(image, false);
  const decode = vi.fn(() => new Promise(() => {}));
  Object.defineProperty(image, "decode", { value: decode });
  let fontsReady!: () => void;
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready: new Promise<void>((resolve) => { fontsReady = resolve; }), forEach() {} } });
  const remove = vi.spyOn(image, "removeEventListener");
  const result = measured();
  expect(document.documentElement.hasAttribute("data-peitho-pptx-measured")).toBe(false);
  fontsReady();
  await Promise.resolve();
  expect(document.documentElement.hasAttribute("data-peitho-pptx-measured")).toBe(false);
  browser.image(image, true);
  image.dispatchEvent(new Event("load"));
  await result;
  expect(decode).not.toHaveBeenCalled();
  expect(remove.mock.calls.map(([event]) => event)).toContain("load");
  expect(remove.mock.calls.map(([event]) => event)).toContain("error");
});

async function fails(reason: string | RegExp): Promise<void> {
  await expect(measurePptx(document)).rejects.toThrow(reason);
  expect(document.documentElement.getAttribute("data-peitho-pptx-measure-error")).toEqual(expect.stringMatching(reason));
  expect(document.documentElement.hasAttribute("data-peitho-pptx-measured")).toBe(false);
}

it.each(["already broken", "error event"])("fails the entire measurement on a broken image (%s)", async (mode) => {
  const browser = layout();
  const slide = fixture(`<img src="assets/broken.png"><img src="assets/pending.png">`);
  const [broken, pending] = slide.querySelectorAll("img");
  browser.image(broken, mode === "already broken", 0);
  browser.image(pending, false);
  const remove = vi.spyOn(pending, "removeEventListener");
  const result = fails(/Unable to load.*broken\.png/);
  if (mode === "error event") broken.dispatchEvent(new Event("error"));
  await result;
  expect(remove).toHaveBeenCalledWith("load", expect.any(Function));
  expect(remove).toHaveBeenCalledWith("error", expect.any(Function));
});

it.each(["not json", '[{"key":"intro"}]', '[{"key":"intro","step":-1}]'])("fails on unparseable Rust page records: %s", async (records) => {
  layout(); fixture("");
  document.getElementById("peitho-pptx-pages")!.textContent = records;
  await fails(/Rust PPTX page records/);
});

it("fails on missing page records or missing slide sections without publishing an empty payload", async () => {
  layout(); fixture("");
  document.querySelector("section")!.remove();
  await fails(/intro.*step 3.*found 0/);
});

it("sets an error for unnormalizable colors instead of retaining a canvas sentinel", async () => {
  const browser = layout();
  const slide = fixture(`<div data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Text.</p></div>`);
  browser.styles.set(slide.querySelector("p")!, { color: "invalid-color" });
  await fails(/Unable to normalize PPTX color.*invalid-color/);
});

it("preserves prior initialization errors and never marks the failed document measured", async () => {
  layout(); fixture("");
  document.documentElement.setAttribute("data-peitho-pptx-error", "Layout script failed: boom");
  await fails("Layout script failed: boom");
  await fails("Layout script failed: boom");
});

it("treats timed-out font readiness as a terminal measurement error", async () => {
  vi.useFakeTimers();
  layout(); fixture("");
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready: new Promise(() => {}), forEach() {} } });
  const result = fails(/document.fonts.ready timed out/);
  await vi.advanceTimersByTimeAsync(3000);
  await result;
});

it("treats rejected font readiness as a terminal measurement error", async () => {
  layout(); fixture("");
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready: Promise.reject(new Error("Font readiness failed")), forEach() {} } });
  await fails("Font readiness failed");
});

it("does not invent positive geometry for empty title, quote or code fragments", async () => {
  const browser = layout();
  const slide = fixture(`<h1><span data-peitho-slot="title" data-peitho-accepts="inline" data-peitho-frag="title:0"></span></h1>
    <div data-peitho-slot="body" data-peitho-accepts="blocks"><blockquote data-peitho-frag="body:0"></blockquote><pre data-peitho-frag="body:1"><code></code></pre></div>`);
  for (const element of slide.querySelectorAll("[data-peitho-frag]")) browser.boxes.set(element, rect(110, 220, element.matches("span") ? 0 : 500, 0));
  const result = await measured();
  expect(result.pages[0].slots.flatMap(({ fragments }) => fragments).every(({ rect }) => rect.h === 0)).toBe(true);
  expect(paragraphs({ ...result, pages: [{ ...result.pages[0], slots: [result.pages[0].slots[1]] }] }, 1)).toMatchObject([{ runs: [], linePitchPx: 30 }]);
});
