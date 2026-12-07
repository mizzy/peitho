import { afterEach, expect, it, vi } from "vitest";
import { guardMeasurementProbes } from "../src/pptxLineBoxes";
import { checkCaptureGeometry, recordCaptureGuard } from "../src/pptxCapture";
import type { RecordedPage } from "../src/pptxCapture";

const rangeDescriptor = Object.getOwnPropertyDescriptor(Range.prototype, "getClientRects");
const rect = (x: number, y: number, width: number, height: number): DOMRect => new DOMRect(x, y, width, height);

afterEach(() => {
  vi.restoreAllMocks();
  document.body.replaceChildren();
  if (rangeDescriptor) Object.defineProperty(Range.prototype, "getClientRects", rangeDescriptor);
  else Reflect.deleteProperty(Range.prototype, "getClientRects");
});

function fixture(html = "<code><span>ab</span><span>cd</span></code>") {
  document.body.innerHTML = `<section><pre>${html}</pre></section>`;
  const slide = document.querySelector("section")!;
  const pre = slide.querySelector("pre")!;
  const range = document.createRange();
  range.selectNodeContents(pre);
  const textRects = new Map<Node, DOMRect[]>();
  const walker = document.createTreeWalker(pre, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    textRects.set(node, [rect(textRects.size * 20, 20, 20, 10)]);
  }
  const elementRects = new Map<Element, DOMRect[]>();
  const containerRects = { value: [rect(0, 20, 40, 10)] };
  const rangeRects = vi.fn(function (this: Range): DOMRect[] {
    if (this.startContainer === this.endContainer && this.startContainer.nodeType === Node.TEXT_NODE) {
      return textRects.get(this.startContainer) ?? [];
    }
    return [
      ...containerRects.value,
      ...Array.from(textRects).filter(([node]) => this.intersectsNode(node)).flatMap(([, rects]) => rects),
      ...Array.from(elementRects).filter(([node]) => this.intersectsNode(node)).flatMap(([, rects]) => rects)
    ];
  });
  Object.defineProperty(Range.prototype, "getClientRects", { configurable: true, value: rangeRects });
  vi.spyOn(Element.prototype, "getClientRects").mockImplementation(function (this: Element) {
    return (elementRects.get(this) ?? []) as unknown as DOMRectList;
  });
  const guard = <T>(read: () => T): T => guardMeasurementProbes([range], [pre], { slide, inlineSlot: false }, read);
  return { slide, pre, range, textRects, elementRects, containerRects, rangeRects, guard };
}

function recordedPage(slide: Element): RecordedPage {
  return {
    key: "slide", step: 0, slide, clip: { x: 0, y: 0, width: 100, height: 100 },
    fragments: [], guards: [], backgroundPrepared: false, textDecorators: [], pageNumber: null,
    diagnostics: [], isolation: [], ancestors: [], outside: [], mutations: new Map(),
    styleNodes: new Map(), keeps: new Map(), tag: "test"
  };
}

it("measurement probes ignore a selected container's changing rect count", () => {
  const { guard, containerRects } = fixture();
  expect(() => guard(() => {
    containerRects.value = [rect(0, 20, 20, 10), rect(20, 20, 20, 10)];
  })).not.toThrow();
});

it.each(["top", "height"] as const)("measurement probes reject a text rect's changed %s", (side) => {
  const { guard, textRects } = fixture();
  const text = textRects.keys().next().value!;
  expect(() => guard(() => {
    textRects.set(text, [side === "top" ? rect(0, 20 + 1 / 64, 20, 10) : rect(0, 20, 20, 10 + 1 / 64)]);
  })).toThrow("measurement probe changed layout");
});

it("measurement probes reject changed text rect counts with unchanged distinct tops", () => {
  const { guard, textRects } = fixture();
  const text = textRects.keys().next().value!;
  textRects.set(text, [rect(0, 20, 20, 10), rect(0, 40, 20, 10)]);
  expect(() => guard(() => {
    textRects.set(text, [rect(0, 20, 10, 10), rect(10, 20, 10, 10), rect(0, 40, 20, 10)]);
  })).toThrow("measurement probe changed layout");
});

it.each(["br", "img"])("measurement probes reject a childless %s element's vertical change", (tag) => {
  const { guard, pre, elementRects } = fixture(`<code><span>ab</span><${tag}><span>cd</span></code>`);
  const leaf = pre.querySelector(tag)!;
  elementRects.set(leaf, [rect(20, 20, 5, 10)]);
  expect(() => guard(() => {
    elementRects.set(leaf, [rect(20, 20 + 1 / 64, 5, 10)]);
  })).toThrow("measurement probe changed layout");
});

it("measurement probes still ignore inserted zero-size probe rects and return the reading", () => {
  const { guard, pre, elementRects } = fixture();
  expect(guard(() => {
    const probe = document.createElement("span");
    pre.append(probe);
    elementRects.set(probe, [rect(0, 0, 0, 0)]);
    return "measured";
  })).toBe("measured");
});

it.each(["element", "range"] as const)("capture guards ignore a selected container's changing rect count for %s sources", (source) => {
  const { slide, pre, range, containerRects } = fixture();
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", source === "element" ? pre : range);
  containerRects.value = [rect(0, 20, 20, 10), rect(20, 20, 20, 10)];
  expect(() => checkCaptureGeometry(page)).not.toThrow();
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

it("capture records only leaf rects in document order, including every childless element rect", () => {
  const { slide, pre, range, textRects, elementRects } = fixture(
    "<code><span>ab</span><!--ignored--><br><span>cd</span></code><i><!--comment only--></i>");
  elementRects.set(pre.querySelector("br")!, [rect(20, 20, 5, 10), rect(0, 30, 5, 10)]);
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  expect(textRects.size).toBe(2);
  expect(page.guards[0].before).toEqual([
    [0, 20, 20, 10], [20, 20, 5, 10], [0, 30, 5, 10], [20, 20, 20, 10]
  ]);
});

it.each(["same text", "different texts"])("capture clamps selected text offsets within %s", (end) => {
  const { slide, range, textRects, rangeRects } = fixture("<code><span>abcd</span><span>efgh</span></code>");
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
  const { slide, pre, range } = fixture("<code><span>before</span><span>ab</span><span>cd</span><img></code>");
  const code = pre.querySelector("code")!;
  range.setStart(code, 1);
  range.setEnd(code, 3);
  const page = recordedPage(slide);
  recordCaptureGuard(page, "code", range);
  expect(page.guards[0].before).toEqual([[20, 20, 20, 10], [40, 20, 20, 10]]);
});

it("capture includes a childless element when it is the range's common ancestor", () => {
  const { slide, pre, range, elementRects } = fixture("<img>");
  const image = pre.querySelector("img")!;
  range.selectNodeContents(image);
  elementRects.set(image, [rect(0, 20, 40, 30)]);
  const page = recordedPage(slide);
  recordCaptureGuard(page, "image", range);
  expect(page.guards[0].before).toEqual([[0, 20, 40, 30]]);
});

it.each(["left", "width"] as const)("measurement probes keep their vertical-only comparison when text %s changes", (side) => {
  const { guard, textRects } = fixture();
  expect(() => guard(() => {
    textRects.set(textRects.keys().next().value!, [side === "left"
      ? rect(1 / 64, 20, 20, 10) : rect(0, 20, 20 + 1 / 64, 10)]);
  })).not.toThrow();
});
