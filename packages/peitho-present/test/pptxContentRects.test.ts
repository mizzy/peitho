import { afterEach, expect, it, vi } from "vitest";
import { guardMeasurementProbes, inspectLineBoxes, isInlineContainer, rangeContentRects } from "../src/pptxLineBoxes";
import { checkCaptureGeometry, recordCaptureGuard } from "../src/pptxCapture";
import type { RecordedPage } from "../src/pptxCapture";

const rangeDescriptor = Object.getOwnPropertyDescriptor(Range.prototype, "getClientRects");
const rect = (x: number, y: number, width: number, height: number): DOMRect => new DOMRect(x, y, width, height);
const inlineCode = '<code style="display:inline"><span style="display:inline">ab</span><span style="display:inline">cd</span></code>';

afterEach(() => {
  vi.restoreAllMocks();
  document.body.replaceChildren();
  if (rangeDescriptor) Object.defineProperty(Range.prototype, "getClientRects", rangeDescriptor);
  else Reflect.deleteProperty(Range.prototype, "getClientRects");
});

function fixture(html = inlineCode, tag = "pre") {
  // Explicit display styles avoid relying on jsdom's incomplete UA defaults.
  document.body.innerHTML = `<section style="display:block"><${tag} style="display:block">${html}</${tag}></section>`;
  const slide = document.querySelector("section")!;
  const content = slide.firstElementChild!;
  const range = document.createRange();
  range.selectNodeContents(content);
  const textRects = new Map<Node, DOMRect[]>();
  const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    textRects.set(node, [rect(textRects.size * 20, 20, 20, 10)]);
  }
  const elementRects = new Map(Array.from(content.querySelectorAll("*"), (element, index): [Element, DOMRect[]] =>
    [element, [rect(index * 10, 15, 40, 20)]]));
  const rangeRects = vi.fn(function (this: Range): DOMRect[] {
    // Model the native list independently: selected elements whose parents are
    // not selected, plus every intersected text node, all in document order.
    const root = this.commonAncestorContainer;
    const nodes: Node[] = [root];
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) nodes.push(node);
    const selected = new Set(nodes.filter((node): node is Element => {
      if (!(node instanceof Element) || !node.parentNode) return false;
      const index = Array.prototype.indexOf.call(node.parentNode.childNodes, node);
      return this.comparePoint(node.parentNode, index) === 0 && this.comparePoint(node.parentNode, index + 1) === 0;
    }));
    return nodes.flatMap(node => node.nodeType === Node.TEXT_NODE && this.intersectsNode(node)
      ? textRects.get(node) ?? []
      : node instanceof Element && selected.has(node) && !selected.has(node.parentElement!)
        ? elementRects.get(node) ?? [] : []);
  });
  Object.defineProperty(Range.prototype, "getClientRects", { configurable: true, value: rangeRects });
  const elementReads = vi.spyOn(Element.prototype, "getClientRects").mockImplementation(function (this: Element) {
    return (elementRects.get(this) ?? []) as unknown as DOMRectList;
  });
  const guard = <T>(read: () => T, inlineSlot = false): T =>
    guardMeasurementProbes([range], [content], { slide, inlineSlot }, read);
  return { slide, content, range, textRects, elementRects, rangeRects, elementReads, guard };
}

function recordedPage(slide: Element): RecordedPage {
  return {
    key: "slide", step: 0, slide, clip: { x: 0, y: 0, width: 100, height: 100 },
    fragments: [], guards: [], backgroundPrepared: false, textDecorators: [], pageNumber: null,
    diagnostics: [], isolation: [], ancestors: [], outside: [], mutations: new Map(),
    styleNodes: new Map(), keeps: new Map(), tag: "test"
  };
}

it("matches the old Range list without selected inline containers, including blocks, images, brs, comments and nested blocks", () => {
  const { content, range, textRects, elementRects } = fixture(
    '<p style="display:block">ab<img style="display:inline"><br style="display:inline"></p>'
    + '<img style="display:inline"><br style="display:inline"><!--ignored-->'
    + '<div style="display:block">cd<p style="display:block">ef</p></div>'
    + '<div style="display:block"><!--comment only--></div>'
    + '<table style="display:table"><tbody style="display:table-row-group"><tr style="display:table-row">'
    + '<td style="display:table-cell">gh</td></tr></tbody></table>', "div");
  const [paragraph, , , image, br, block, , commentBlock, table] = content.querySelectorAll("*");
  const texts = Array.from(textRects.values()).flat();
  const old = Array.from(range.getClientRects());
  expect(old).toEqual([
    ...elementRects.get(paragraph)!, texts[0], ...elementRects.get(image)!, ...elementRects.get(br)!,
    ...elementRects.get(block)!, texts[1], texts[2], ...elementRects.get(commentBlock)!,
    ...elementRects.get(table)!, texts[3]
  ]);
  expect(rangeContentRects(range, isInlineContainer)).toEqual(old);
  expect(rangeContentRects(range, () => false)).toEqual(old);
});

it("reuses one scratch Range for selected elements and text nodes", () => {
  const { range } = fixture('<p style="display:block">ab</p><img style="display:inline">cd', "div");
  const createRange = vi.spyOn(document, "createRange");
  expect(rangeContentRects(range, () => false)).toEqual(Array.from(range.getClientRects()));
  expect(createRange).toHaveBeenCalledTimes(1);
});

it("a selected inline SVG keeps its own box without reading child boxes or computed styles", () => {
  const { content, range, elementRects, elementReads } = fixture("");
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const bar = document.createElementNS("http://www.w3.org/2000/svg", "rect");
  svg.style.display = "inline";
  svg.append(bar);
  content.append(svg);
  range.selectNode(svg);
  elementRects.set(svg, [rect(0, 20, 40, 20)]);
  elementRects.set(bar, [rect(10, 20, 5, 10)]);
  const styles = vi.spyOn(window, "getComputedStyle");
  expect(rangeContentRects(range, isInlineContainer)).toEqual(elementRects.get(svg));
  expect(elementReads.mock.contexts).toEqual([svg]);
  expect(styles).not.toHaveBeenCalled();
});

it.each([
  ["video", '<video style="display:inline"><source></video>'],
  ["canvas", '<canvas style="display:inline">fallback</canvas>'],
  ["object", '<object style="display:inline"><span style="display:inline">fallback</span></object>']
])("a selected inline %s keeps its own box without reading child boxes or computed styles", (_, html) => {
  const { content, range, elementRects, textRects, elementReads } = fixture(html);
  const atomic = content.firstElementChild!;
  const styles = vi.spyOn(window, "getComputedStyle");
  expect(rangeContentRects(range, isInlineContainer)).toEqual([
    ...elementRects.get(atomic)!, ...Array.from(textRects.values()).flat()
  ]);
  expect(elementReads.mock.contexts).toEqual([atomic]);
  expect(styles).not.toHaveBeenCalled();
});

it("recognizes inline HTML containers using their own window's HTMLElement", () => {
  const frame = document.createElement("iframe");
  document.body.append(frame);
  const view = frame.contentWindow!;
  const span = view.document.createElement("span");
  span.style.display = "inline";
  span.textContent = "ab";
  view.document.body.append(span);
  expect(span).not.toBeInstanceOf(HTMLElement);
  expect(isInlineContainer(span)).toBe(true);
});

it("an inline container under a boxed block is never passed to the predicate or style-read", () => {
  const { content, range, elementRects, textRects, elementReads } = fixture(
    '<div style="display:block"><span style="display:inline">ab</span></div>', "div");
  const block = content.firstElementChild!;
  const predicate = vi.fn(isInlineContainer);
  const styles = vi.spyOn(window, "getComputedStyle");
  expect(rangeContentRects(range, predicate)).toEqual([
    ...elementRects.get(block)!, ...Array.from(textRects.values()).flat()
  ]);
  expect(elementReads.mock.contexts).toEqual([block]);
  expect(predicate.mock.calls).toEqual([[block]]);
  expect(styles.mock.calls).toEqual([[block]]);
});

it("hands over from a boxed block to a skipped sibling inline container while retaining its text", () => {
  const { content, range, elementRects, textRects, elementReads } = fixture(
    '<div style="display:block"><span style="display:inline">ab</span></div>'
    + '<code style="display:inline"><em style="display:inline">cd</em></code>', "div");
  const block = content.firstElementChild!;
  const code = content.lastElementChild!;
  const predicate = vi.fn(isInlineContainer);
  expect(rangeContentRects(range, predicate)).toEqual([
    ...elementRects.get(block)!, ...Array.from(textRects.values()).flat()
  ]);
  expect(elementReads.mock.contexts).toEqual([block]);
  expect(predicate.mock.calls).toEqual([[block], [code]]);
});

it.each([false, true])("measurement probes ignore an inline container's changing rect count (inlineSlot=%s)", (inlineSlot) => {
  const { content, guard, elementRects } = fixture();
  const code = content.querySelector("code")!;
  elementRects.set(code, [rect(0, 20, 40, 10)]);
  expect(() => guard(() => {
    elementRects.set(code, [rect(0, 20, 20, 10), rect(20, 20, 20, 10)]);
  }, inlineSlot)).not.toThrow();
});

it.each(["top", "height"] as const)("measurement probes reject a text rect's changed %s", (side) => {
  const { guard, textRects } = fixture();
  const text = textRects.keys().next().value!;
  expect(() => guard(() => {
    textRects.set(text, [side === "top" ? rect(0, 20 + 1 / 64, 20, 10) : rect(0, 20, 20, 10 + 1 / 64)]);
  })).toThrow("measurement probe changed layout");
});

it.each(["top", "height"] as const)("inline-slot probes report a text rect's changed %s at the fragment edge", (side) => {
  const { guard, textRects } = fixture();
  const text = textRects.keys().next().value!;
  expect(() => guard(() => {
    textRects.set(text, [side === "top" ? rect(0, 20 + 1 / 64, 20, 10) : rect(0, 20, 20, 10 + 1 / 64)]);
  }, true)).toThrow("measurement probe changed layout at an inline-slot fragment edge");
});

it("measurement probes reject changed text rect counts with unchanged distinct tops", () => {
  const { guard, textRects } = fixture();
  const text = textRects.keys().next().value!;
  textRects.set(text, [rect(0, 20, 20, 10), rect(0, 40, 20, 10)]);
  expect(() => guard(() => {
    textRects.set(text, [rect(0, 20, 10, 10), rect(10, 20, 10, 10), rect(0, 40, 20, 10)]);
  })).toThrow("measurement probe changed layout");
});

it.each(["measurement", "capture"] as const)("%s guards compare a selected block child's own box", (kind) => {
  const { slide, content, range, guard, elementRects } = fixture(
    '<p style="display:block">ab</p><p style="display:block">cd</p>', "div");
  const paragraph = content.lastElementChild!;
  const change = () => elementRects.set(paragraph, [rect(10, 15 + 1 / 64, 40, 20)]);
  if (kind === "measurement") expect(() => guard(change)).toThrow("measurement probe changed layout");
  else {
    const page = recordedPage(slide);
    recordCaptureGuard(page, "blocks", range);
    change();
    expect(() => checkCaptureGeometry(page)).toThrow(expect.objectContaining({ name: "PptxCaptureLayoutError" }));
  }
});

it("neither guard reads a decorative leaf under a selected non-inline child", () => {
  const { slide, content, range, guard, elementRects, elementReads } = fixture(
    '<div class="bg" style="display:block"><i class="orb" style="display:inline"></i></div>text', "div");
  const orb = content.querySelector("i")!;
  const page = recordedPage(slide);
  recordCaptureGuard(page, "background", slide);
  expect(() => guard(() => {
    elementRects.set(orb, [rect(10, 100, 20, 30), rect(30, 120, 40, 50)]);
  })).not.toThrow();
  expect(() => checkCaptureGeometry(page)).not.toThrow();
  expect(elementReads.mock.contexts).not.toContain(orb);
  expect(rangeContentRects(range, isInlineContainer)).toEqual(Array.from(range.getClientRects()));
});

it.each([
  ["br", '<br style="display:inline">'],
  ["img", '<img style="display:inline">'],
  ["span", '<span style="display:inline-block">atomic</span>']
])("both guards ignore a %s directly inside a skipped inline container but still compare its text", (tag, html) => {
  const { slide, content, range, guard, elementRects, elementReads, textRects } = fixture(
    `<code style="display:inline"><span style="display:inline">ab</span>${html}<span style="display:inline">cd</span></code>`);
  const child = content.querySelector(`code > ${tag}${tag === "span" ? '[style="display:inline-block"]' : ""}`)!;
  elementRects.set(child, [rect(20, 20, 5, 10)]);
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  expect(() => guard(() => {
    elementRects.set(child, [rect(20, 20 + 1 / 64, 5, 10)]);
  })).not.toThrow();
  expect(() => checkCaptureGeometry(page)).not.toThrow();
  expect(elementReads.mock.contexts).not.toContain(child);
  expect(() => guard(() => {
    textRects.set(textRects.keys().next().value!, [rect(0, 20 + 1 / 64, 20, 10)]);
  })).toThrow("measurement probe changed layout");
  expect(() => checkCaptureGeometry(page)).toThrow(expect.objectContaining({ name: "PptxCaptureLayoutError" }));
  expect(elementReads.mock.contexts).not.toContain(child);
});

it("measurement probes still ignore inserted zero-size probe rects and return the reading", () => {
  const { guard, content, elementRects, elementReads } = fixture();
  const probe = document.createElement("span");
  probe.style.display = "block";
  elementRects.set(probe, [rect(0, 0, 0, 0)]);
  expect(guard(() => {
    content.insertBefore(probe, content.firstChild);
    return "measured";
  })).toBe("measured");
  expect(elementReads.mock.contexts).toContain(probe);
});

it.each(["element", "range"] as const)("capture guards ignore an inline container's changing rect count for %s sources", (source) => {
  const { slide, content, range, elementRects } = fixture();
  const code = content.querySelector("code")!;
  elementRects.set(code, [rect(0, 20, 40, 10)]);
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", source === "element" ? content : range);
  elementRects.set(code, [rect(0, 20, 20, 10), rect(20, 20, 20, 10)]);
  expect(() => checkCaptureGeometry(page)).not.toThrow();
});

it.each(["element", "range"] as const)("capture checks reuse recorded inline decisions without computed style reads for %s sources", (source) => {
  const { slide, content, range } = fixture();
  const styles = vi.spyOn(window, "getComputedStyle");
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", source === "element" ? content : range);
  expect(styles).toHaveBeenCalledWith(content.querySelector("code"));
  styles.mockClear();
  expect(() => checkCaptureGeometry(page)).not.toThrow();
  expect(() => checkCaptureGeometry(page)).not.toThrow();
  expect(styles).not.toHaveBeenCalled();
});

it("capture rejects a top-level inline container inserted into a guarded range after recording", () => {
  const { slide, content, range, elementRects, elementReads } = fixture();
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  const inserted = document.createElement("span");
  inserted.style.display = "inline";
  inserted.append(document.createComment("inserted"));
  elementRects.set(inserted, [rect(20, 20, 5, 10)]);
  content.insertBefore(inserted, content.querySelector("code"));
  expect(() => checkCaptureGeometry(page)).toThrow(expect.objectContaining({ name: "PptxCaptureLayoutError" }));
  expect(elementReads.mock.contexts).toContain(inserted);
});

it("capture suppresses an element inserted inside a recorded skipped inline container", () => {
  const { slide, content, range, elementRects, elementReads } = fixture();
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  const inserted = document.createElement("span");
  inserted.style.display = "inline";
  inserted.append(document.createComment("inserted"));
  elementRects.set(inserted, [rect(20, 20, 5, 10)]);
  content.querySelector("code")!.insertBefore(inserted, content.querySelector("span"));
  expect(() => checkCaptureGeometry(page)).not.toThrow();
  expect(elementReads.mock.contexts).not.toContain(inserted);
});

it("capture keeps the recorded inline decision when computed display later changes", () => {
  const { slide, content, range, elementReads } = fixture();
  const code = content.querySelector("code")!;
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  const computedStyle = window.getComputedStyle.bind(window);
  vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) => element === code
    ? { display: "block" } as CSSStyleDeclaration : computedStyle(element, pseudo));
  expect(isInlineContainer(code)).toBe(false);
  expect(() => checkCaptureGeometry(page)).not.toThrow();
  expect(elementReads.mock.contexts).not.toContain(code);
});

it.each([
  ["left", [1 / 64, 20, 20, 10]],
  ["top", [0, 20 + 1 / 64, 20, 10]],
  ["width", [0, 20, 20 + 1 / 64, 10]],
  ["height", [0, 20, 20, 10 + 1 / 64]]
] as const)("capture guards reject a text rect's changed %s", (_, current) => {
  const { slide, range, textRects } = fixture();
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  textRects.set(textRects.keys().next().value!, [rect(current[0], current[1], current[2], current[3])]);
  expect(() => checkCaptureGeometry(page)).toThrow(expect.objectContaining({
    name: "PptxCaptureLayoutError", message: expect.stringContaining("code: capture changed measured layout")
  }));
});

it("capture rejects changed text rect counts with unchanged distinct tops", () => {
  const { slide, range, textRects } = fixture();
  const text = textRects.keys().next().value!;
  textRects.set(text, [rect(0, 20, 20, 10), rect(0, 40, 20, 10)]);
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  textRects.set(text, [rect(0, 20, 10, 10), rect(10, 20, 10, 10), rect(0, 40, 20, 10)]);
  expect(() => checkCaptureGeometry(page)).toThrow(expect.objectContaining({ name: "PptxCaptureLayoutError" }));
});

it("capture keeps only text rects under skipped nested inline containers in document order", () => {
  const { slide, content, range, elementRects, elementReads } = fixture(
    '<code style="display:inline"><span style="display:inline"><em style="display:inline">ab</em></span>'
    + '<!--ignored--><br style="display:inline"><span style="display:inline">cd</span></code>'
    + '<i style="display:inline"><!--comment only--></i>');
  const br = content.querySelector("br")!;
  elementRects.set(br, [rect(20, 20, 5, 10), rect(0, 30, 5, 10)]);
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  expect(page.guards[0].before).toEqual([[0, 20, 20, 10], [20, 20, 20, 10]]);
  expect(elementReads.mock.contexts).toEqual([]);
});

it.each(["same text", "different texts"])("capture clamps selected text offsets within %s", (end) => {
  const { slide, range, textRects, rangeRects } = fixture(
    '<code style="display:inline"><span style="display:inline">abcd</span><span style="display:inline">efgh</span></code>');
  const [first, second] = Array.from(textRects.keys());
  range.setStart(first, 1);
  range.setEnd(end === "same text" ? first : second, end === "same text" ? 3 : 2);
  rangeRects.mockImplementation(function (this: Range) {
    if (this.startContainer !== this.endContainer || this.startContainer.nodeType !== Node.TEXT_NODE) {
      return [rect(0, 20, 80, 10)];
    }
    const left = this.startContainer === first ? 0 : 40;
    return [rect(left + this.startOffset * 10, 20, (this.endOffset - this.startOffset) * 10, 10)];
  });
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  expect(page.guards[0].before).toEqual(end === "same text"
    ? [[10, 20, 20, 10]] : [[10, 20, 30, 10], [40, 20, 20, 10]]);
  expect([range.startContainer, range.startOffset, range.endContainer, range.endOffset])
    .toEqual([first, 1, end === "same text" ? first : second, end === "same text" ? 3 : 2]);
});

it("capture excludes leaves outside element-offset range boundaries", () => {
  const { slide, content, range, elementRects } = fixture(
    '<code style="display:inline"><img style="display:inline"><span style="display:inline">ab</span>'
    + '<br style="display:inline"><span style="display:inline">cd</span><img style="display:inline"></code>');
  const code = content.querySelector("code")!;
  range.setStart(code, 1);
  range.setEnd(code, 4);
  elementRects.set(code.querySelector("br")!, [rect(20, 20, 0, 10)]);
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  expect(page.guards[0].before).toEqual([[0, 20, 20, 10], [20, 20, 0, 10], [20, 20, 20, 10]]);
});

it("partially selected blocks contribute no own box while their selected descendants do", () => {
  const { content, range, textRects, elementRects, elementReads } = fixture(
    '<div style="display:block">ab<img style="display:inline"></div>'
    + '<p style="display:block">cd</p><div style="display:block"><br style="display:inline">ef</div>', "div");
  const [first, , last] = Array.from(textRects.keys());
  range.setStart(first, 1);
  range.setEnd(last, 1);
  const [startBlock, image, paragraph, endBlock, br] = content.querySelectorAll("*");
  expect(rangeContentRects(range, isInlineContainer)).toEqual(Array.from(range.getClientRects()));
  expect(elementReads.mock.contexts).toEqual([image, paragraph, br]);
  expect(elementReads.mock.contexts).not.toContain(startBlock);
  expect(elementReads.mock.contexts).not.toContain(endBlock);
  expect(rangeContentRects(range, isInlineContainer)).toContain(elementRects.get(paragraph)![0]);
});

it("a childless common ancestor contributes no own box when only its contents are selected", () => {
  const { content, range, elementReads } = fixture('<img style="display:inline">');
  range.selectNodeContents(content.querySelector("img")!);
  expect(rangeContentRects(range, isInlineContainer)).toEqual(Array.from(range.getClientRects()));
  expect(rangeContentRects(range, isInlineContainer)).toEqual([]);
  expect(elementReads).not.toHaveBeenCalled();
});

it("a fully selected childless element contributes its box", () => {
  const { content, range, elementRects } = fixture('<img style="display:inline">');
  const image = content.querySelector("img")!;
  range.selectNode(image);
  expect(rangeContentRects(range, isInlineContainer)).toEqual(elementRects.get(image));
});

it("inline container rect-count changes cannot send inspectLineBoxes to inlineProbeRewrap", () => {
  const { slide, content, range, textRects, elementRects, elementReads } = fixture();
  const code = content.querySelector("code")!;
  elementRects.set(code, [rect(0, 20, 40, 10)]);
  const insertBefore = content.insertBefore.bind(content);
  vi.spyOn(content, "insertBefore").mockImplementation((node, child) => {
    elementRects.set(code, [rect(0, 20, 20, 10), rect(20, 20, 20, 10)]);
    elementRects.set(node as Element, [rect(0, 0, 0, 0)]);
    return insertBefore(node, child);
  });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    return rect(0, this.getAttribute("data-peitho-measure-probe") === "end" ? 30 : 20, 0, 0);
  });
  const glyphs = Array.from(textRects.values()).flat();
  expect(inspectLineBoxes([{
    source: { element: content, nodes: [code], range, code: true },
    rects: glyphs, excludedRects: [], glyphs, hasText: true, noLine: false
  }], [content], {
    doc: document, slide, originTop: 0,
    style: element => window.getComputedStyle(element),
    emptyBox: () => { throw new Error("unexpected empty line"); }
  })).toEqual({ kind: "native", boxes: [{ top: 20, bottom: 30, linePitchPx: 10 }] });
  expect(elementReads.mock.contexts).not.toContain(code);
});

it.each(["left", "width"] as const)("measurement probes keep their vertical-only comparison when text %s changes", (side) => {
  const { guard, textRects } = fixture();
  expect(() => guard(() => {
    textRects.set(textRects.keys().next().value!, [side === "left"
      ? rect(1 / 64, 20, 20, 10) : rect(0, 20, 20 + 1 / 64, 10)]);
  })).not.toThrow();
});
