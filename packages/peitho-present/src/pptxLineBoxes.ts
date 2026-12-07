import type { FragmentRasterReason } from "../../../bindings/FragmentRasterReason";
/** Out-of-flow probes read line-box static positions at direct-child segment edges. */
export type ParagraphSource = { element: Element; nodes: Node[]; range?: Range; code: boolean };
export type LineBox = { top: number; bottom: number; linePitchPx: number };
export type LineBoxInput = {
  source: ParagraphSource; rects: DOMRect[]; excludedRects: DOMRect[]; glyphs: DOMRect[];
  hasText: boolean; noLine: boolean;
  allowFirstLineOffset?: boolean;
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

export function containsGlyphMidpoint(anchor: DOMRect, glyph: DOMRect): boolean {
  const midpoint = glyph.top + glyph.height / 2;
  return midpoint >= anchor.top && midpoint <= anchor.bottom;
}

function lineGroups(rects: DOMRect[]): DOMRect[] {
  const lines: DOMRect[] = [];
  for (const rect of rects.filter((rect) => rect.height > 0).sort((a, b) => a.top - b.top)) {
    const previous = lines.at(-1);
    // Keep each group anchored to its first rect; never chain-merge overlaps.
    // A bottom-edge touch is membership, but not overlap for grouping.
    if (!previous || rect.top + rect.height / 2 === previous.bottom
      || !containsGlyphMidpoint(previous, rect)) lines.push(rect);
  }
  return lines;
}

/** Count visual lines, flagging asymmetric midpoint overlap as ambiguous. */
export function textLineGeometry(rects: DOMRect[], excludedRects: DOMRect[]): {
  count: number; ambiguous: boolean; ordinaryAnchors: DOMRect[]
} {
  const ordinary = lineGroups(rects);
  const separate = excludedRects.filter(rect => !ordinary.some(line => containsGlyphMidpoint(line, rect)));
  const glyphs = [...rects, ...excludedRects].filter((rect) => rect.height > 0);
  // A tall inline can swallow another line's midpoint. Such geometry cannot
  // prove that the paragraph is unwrapped, even when grouping finds one line.
  // As in main, bottom-edge contact alone is not an interior overlap.
  const ambiguous = glyphs.some((rect, index) => glyphs.some((other, otherIndex) => otherIndex > index
    && (containsGlyphMidpoint(rect, other) && other.top + other.height / 2 !== rect.bottom)
      !== (containsGlyphMidpoint(other, rect) && rect.top + rect.height / 2 !== other.bottom)));
  // Excluded-only visual lines still count, including when all text is excluded.
  return { count: ordinary.length + lineGroups(separate).length, ambiguous, ordinaryAnchors: ordinary };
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

type Segment = { start: Node | null; end: Node | null; range: Range };
type InspectedSegment = { kind: "native"; segment: Segment } | { kind: "raster"; reason: FragmentRasterReason };
class InlineProbeRewrap extends Error {}

function segment({ source }: LineBoxInput, context: Context): InspectedSegment {
  const { element, nodes } = source;
  if (["flex", "inline-flex", "grid", "inline-grid"].includes(context.style(element).display)) {
    return { kind: "raster", reason: { kind: "flexOrGrid" } };
  }
  for (let ancestor: Element | null = element;
    ancestor && ancestor !== context.slide; ancestor = ancestor.parentElement) {
    const style = context.style(ancestor);
    if (style.columnCount !== "auto" || style.columnWidth !== "auto") {
      return { kind: "raster", reason: { kind: "multiColumn" } };
    }
  }
  if (source.range) {
    // Measurement.slot() rejects nested boundary comments: both endpoints are direct slot-child offsets.
    const range = source.range.cloneRange();
    return { kind: "native", segment: { start: element.childNodes[range.startOffset] ?? null,
      end: element.childNodes[range.endOffset] ?? null, range } };
  }
  const range = context.doc.createRange();
  range.setStartBefore(nodes[0]);
  range.setEndAfter(nodes.at(-1)!);
  return { kind: "native", segment: { start: nodes[0], end: nodes.at(-1)!.nextSibling, range } };
}

export function isInlineContainer(element: Element): boolean {
  return element.ownerDocument.defaultView!.getComputedStyle(element).display === "inline" && element.hasChildNodes();
}

/**
 * Return top-level selected elements' border boxes and all selected text rects
 * in document order, clamping text to the range's offsets. An element is fully
 * selected when the range contains the boundary points immediately before and
 * after it (tested against selectNode()); partially selected elements add no box.
 *
 * The one difference from range.getClientRects() is that selected display:inline
 * elements with child nodes are recursively replaced by their children. Chrome
 * relayout can switch such a container between line boxes and descendant boxes
 * without moving content. Text rects under a skipped container still guard its content.
 */
export function rangeContentRects(range: Range, isInlineContainer: (element: Element) => boolean): DOMRect[] {
  const root = range.commonAncestorContainer;
  const doc = root.ownerDocument ?? (root as Document);
  const walker = doc.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
  const rects: DOMRect[] = [];
  let boxedElement: Element | null = null;
  for (let node: Node | null = root; node; node = walker.nextNode()) {
    if (!range.intersectsNode(node)) continue;
    if (node.nodeType === Node.TEXT_NODE) {
      const selected = doc.createRange();
      selected.selectNodeContents(node);
      if (node === range.startContainer) selected.setStart(node, range.startOffset);
      if (node === range.endContainer) selected.setEnd(node, range.endOffset);
      rects.push(...Array.from(selected.getClientRects()));
    } else if (node instanceof Element && node.parentNode && !boxedElement?.contains(node)) {
      const selected = doc.createRange();
      selected.selectNode(node);
      if (range.compareBoundaryPoints(Range.START_TO_START, selected) <= 0
        && range.compareBoundaryPoints(Range.END_TO_END, selected) >= 0) {
        if (isInlineContainer(node)) continue;
        rects.push(...Array.from(node.getClientRects()));
        // Suppress descendant element boxes, but keep walking their text nodes.
        boxedElement = node;
      }
    }
  }
  return rects;
}

/**
 * Check vertical layout at read() return. Line-box probes are still present then;
 * slot width probes have been removed, so only their persistent effects are seen.
 */
export function guardMeasurementProbes<T>(ranges: Range[], guards: Element[],
  context: { slide: Element; inlineSlot: boolean }, read: () => T): T {
  const vertical = (rect: DOMRect): number[] => [rect.top, rect.height];
  const contentRects = (range: Range): number[][] => rangeContentRects(range, isInlineContainer)
    .filter((rect) => rect.width !== 0 || rect.height !== 0) // Ignore the probes' zero-size rects.
    .map(vertical);
  const changed = (current: number[][], before: number[][]): boolean => current.length !== before.length
    || current.some((rect, index) => rect.some((value, side) => !Number.isFinite(value) || value !== before[index][side]));
  // Chrome 158: probes at inline-slot edges can break kerning across adjacent text
  // shaping runs, shifting glyphs horizontally without changing their line structure.
  // Guard vertical geometry exactly; horizontal output uses glyphs captured before insertion.
  const rangeRects = ranges.map(contentRects);
  const rootRects = guards.map((element) => vertical(element.getBoundingClientRect()));
  const scrollHeight = context.slide.scrollHeight;
  const result = read();
  if (guards.some((element, index) => vertical(element.getBoundingClientRect())
    .some((value, side) => !Number.isFinite(value) || value !== rootRects[index][side]))
    || ranges.some((range, index) => changed(contentRects(range), rangeRects[index]))
    || context.slide.scrollHeight !== scrollHeight) {
    if (context.inlineSlot) throw new InlineProbeRewrap("measurement probe changed layout at an inline-slot fragment edge");
    throw new Error("measurement probe changed layout");
  }
  return result;
}

export type InspectedLines = { kind: "native"; boxes: LineBox[] } | { kind: "raster"; reason: FragmentRasterReason };

/** Native emission consumes the inspected geometry; it never probes again. */
export function measureLineBoxes(inspected: InspectedLines): LineBox[] {
  if (inspected.kind === "raster") throw new Error(`native text classifier invariant: ${inspected.reason.kind}`);
  return inspected.boxes;
}

export function inspectLineBoxes(pending: LineBoxInput[], guards: Element[], context: Context): InspectedLines {
  const segments: (Segment | undefined)[] = [];
  for (const entry of pending) {
    if (!entry.hasText) { segments.push(undefined); continue; }
    const inspected = segment(entry, context);
    if (inspected.kind === "raster") return inspected;
    segments.push(inspected.segment);
  }
  const empty = pending.map(({ source, noLine }, index) => segments[index]
    ? undefined : context.emptyBox(source, noLine));
  const probes: HTMLSpanElement[] = [];
  try {
    const pairs = guardMeasurementProbes(segments.flatMap((entry) => entry ? [entry.range] : []), guards,
      { slide: context.slide, inlineSlot: pending.some(({ source }) => source.range) }, () => {
        return segments.map((edge, index) => {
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
      });
    const boxes: LineBox[] = [];
    for (const [index, { source, rects, excludedRects, glyphs, allowFirstLineOffset }] of pending.entries()) {
      const pair = pairs[index];
      if (!pair) { boxes.push(empty[index]!); continue; }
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
        return { kind: "raster", reason: { kind: "ambiguousInlineStart" } };
      }
      const midLine = (B - T > 0.5) && (midpoint < B);
      // A singleton paragraph's measured indent preserves its first-line start.
      // Multiple inline fragments keep their existing mid-line wrap fallback.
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
