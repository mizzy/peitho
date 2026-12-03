/** Out-of-flow probes read line-box static positions at direct-child segment edges. */
// Capture guards share the probe guard's exact layout equality (no tolerance).
export const PPTX_LAYOUT_EPSILON_PX = 0;
export type ParagraphSource = { element: Element; nodes: Node[]; range?: Range; code: boolean };
export type LineBox = { top: number; bottom: number; linePitchPx: number };
export type LineBoxInput = {
  source: ParagraphSource; rects: DOMRect[]; excludedRects: DOMRect[]; glyphs: DOMRect[];
  hasText: boolean; noLine: boolean;
};

type Styles = { style(element: Element): CSSStyleDeclaration };
type Context = Styles & {
  doc: Document; slide: Element; originTop: number;
  emptyBox(source: ParagraphSource, noLine: boolean): LineBox;
};

/** Separate displaced/atomic glyphs so they cannot split ordinary lines during grouping. */
export function hasDisplacedInlineAncestor(element: Element, source: ParagraphSource, context: Styles): boolean {
  for (let parent: Element | null = element; parent && parent !== source.element; parent = parent.parentElement) {
    const style = context.style(parent);
    const transformed = [style.transform, style.translate, style.rotate, style.scale]
      .some((value) => value && value !== "none");
    if (style.position !== "static" || style.display !== "inline" || style.verticalAlign !== "baseline"
      || transformed) return true;
  }
  return false;
}

function lineGroups(rects: DOMRect[]): DOMRect[] {
  const lines: DOMRect[] = [];
  for (const rect of rects.filter((rect) => rect.height > 0).sort((a, b) => a.top - b.top)) {
    const previous = lines.at(-1);
    const midpoint = rect.top + rect.height / 2;
    // Keep each group anchored to its first rect; never chain-merge overlaps.
    if (!previous || midpoint < previous.top || midpoint >= previous.bottom) lines.push(rect);
  }
  return lines;
}

function lineCount(rects: DOMRect[], excludedRects: DOMRect[]): number {
  const ordinary = lineGroups(rects);
  const separate = excludedRects.filter((rect) => {
    const midpoint = rect.top + rect.height / 2;
    return ordinary.every((line) => midpoint < line.top || midpoint > line.bottom);
  });
  // Excluded-only visual lines still count, including when all text is excluded.
  return ordinary.length + lineGroups(separate).length;
}

type ProbeRole = "start-top" | "start-bottom" | "end";

function probe(context: Context, probes: HTMLSpanElement[], role: ProbeRole): HTMLSpanElement {
  const element = context.doc.createElement("span");
  element.setAttribute("data-peitho-measure-probe", role);
  element.style.setProperty("all", "initial", "important");
  for (const [property, value] of Object.entries({
    position: "absolute", display: role === "start-top" ? "inline" : "block", width: "0px", height: "0px",
    margin: "0px", padding: "0px", border: "0px", visibility: "hidden", overflow: "hidden"
  })) element.style.setProperty(property, value, "important");
  probes.push(element);
  return element;
}

function segment({ source }: LineBoxInput, context: Context): { start: Node | null; end: Node | null; range: Range } {
  const { element, nodes } = source;
  if (["flex", "inline-flex", "grid", "inline-grid"].includes(context.style(element).display)) {
    throw new Error("text directly inside a flex or grid container is not supported by pptx export; "
      + "wrap it in an element");
  }
  for (let ancestor: Element | null = element;
    ancestor && ancestor !== context.slide; ancestor = ancestor.parentElement) {
    const style = context.style(ancestor);
    if (style.columnCount !== "auto" || style.columnWidth !== "auto") {
      throw new Error("multi-column text is not supported by pptx export");
    }
  }
  if (source.range) {
    // Measurement.slot() rejects nested boundary comments: both endpoints are direct slot-child offsets.
    const range = source.range.cloneRange();
    return { start: element.childNodes[range.startOffset] ?? null,
      end: element.childNodes[range.endOffset] ?? null, range };
  }
  const range = context.doc.createRange();
  range.setStartBefore(nodes[0]);
  range.setEndAfter(nodes.at(-1)!);
  return { start: nodes[0], end: nodes.at(-1)!.nextSibling, range };
}

export function measureLineBoxes(pending: LineBoxInput[], guards: Element[], context: Context): LineBox[] {
  const vertical = (rect: DOMRect): number[] => [rect.top, rect.height];
  const contentRects = (range: Range): number[][] => Array.from(range.getClientRects())
    .filter((rect) => rect.width !== 0 || rect.height !== 0) // Ignore the probes' zero-size rects.
    .map(vertical);
  const changed = (current: number[][], before: number[][]): boolean => current.length !== before.length
    || current.some((rect, index) => rect.some((value, side) => Math.abs(value - before[index][side]) > PPTX_LAYOUT_EPSILON_PX));
  const segments = pending.map((entry) => entry.hasText ? segment(entry, context) : undefined);
  const empty = pending.map(({ source, noLine }, index) => segments[index]
    ? undefined : context.emptyBox(source, noLine));
  // Chrome 158: probes at inline-slot edges can break kerning across adjacent text
  // shaping runs, shifting glyphs horizontally without changing their line structure.
  // Guard vertical geometry exactly; horizontal output uses glyphs captured before insertion.
  const rangeRects = segments.map((entry) => entry && contentRects(entry.range));
  const rootRects = guards.map((element) => vertical(element.getBoundingClientRect()));
  const scrollHeight = context.slide.scrollHeight;
  const probes: HTMLSpanElement[] = [];
  try {
    const pairs = segments.map((edge, index) => {
      if (!edge) return undefined;
      const top = probe(context, probes, "start-top");
      const startBottom = probe(context, probes, "start-bottom");
      const bottom = probe(context, probes, "end");
      const container = pending[index].source.element;
      container.insertBefore(top, edge.start);
      container.insertBefore(startBottom, edge.start);
      container.insertBefore(bottom, edge.end);
      return { top, startBottom, bottom };
    });
    if (guards.some((element, index) => vertical(element.getBoundingClientRect())
      .some((value, side) => Math.abs(value - rootRects[index][side]) > PPTX_LAYOUT_EPSILON_PX))
      || segments.some((edge, index) => edge && changed(contentRects(edge.range), rangeRects[index]!))
      || context.slide.scrollHeight !== scrollHeight) {
      throw new Error(pending.some(({ source }) => source.range)
        ? "measurement probe changed layout at an inline-slot fragment edge "
          + "(a line that only just fits re-wrapped when the shaping run was split); "
          + "give the slot a little more room or keep one fragment per inline slot"
        : "measurement probe changed layout");
    }
    return pending.map(({ source, rects, excludedRects, glyphs }, index) => {
      const pair = pairs[index];
      if (!pair) return empty[index]!;
      if (Object.values(pair).some((element) => !element.getClientRects().length)) {
        throw new Error("measurement probe is not rendered");
      }
      const count = lineCount(rects, excludedRects);
      const ordinary = rects.find((rect) => rect.height > 0);
      const domFirst = glyphs.find((rect) => rect.height > 0);
      if (!count || !domFirst) throw new Error("measurement probe found no glyph lines");
      const first = ordinary ?? domFirst;
      const T = pair.top.getBoundingClientRect().top;
      const B = pair.startBottom.getBoundingClientRect().top;
      // The inline START probe reads T; the block START probe reads B.
      // T is the top of the START probes' line. B is the bottom of that line when
      // in-flow content precedes the probes on it, otherwise that line's top (B == T).
      // Either the first glyph shares the probes' line (start = T) or it is on the next
      // line, whose top is B (start = B). A Range's shifted DOM-first glyph needs an
      // ordinary glyph to confirm membership when preceding content exists.
      const midpoint = first.top + first.height / 2;
      const domOnProbeLine = domFirst.top + domFirst.height / 2 < B;
      if (source.range && B - T > 0.5 && excludedRects.includes(domFirst)
        && (!ordinary || domOnProbeLine !== (midpoint < B))) {
        throw new Error("an inline-slot fragment begins with a shifted inline whose line cannot be determined");
      }
      const midLine = (B - T > 0.5) && (midpoint < B);
      if (source.range && count > 1 && midLine) {
        throw new Error("an inline-slot fragment that starts mid-line and wraps is not supported by pptx export");
      }
      const top = (midpoint < B || B - T <= 0.5 ? T : B) - context.originTop;
      const bottom = pair.bottom.getBoundingClientRect().top - context.originTop;
      if (bottom < top) throw new Error("measurement probe end precedes start");
      return { top, bottom, linePitchPx: (bottom - top) / count };
    });
  } finally {
    for (const element of probes) element.remove();
  }
}
