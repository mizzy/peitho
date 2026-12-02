/** Out-of-flow probes read line-box static positions at direct-child segment edges. */
export type ParagraphSource = { element: Element; nodes: Node[]; range?: Range; code: boolean };
export type LineBox = { top: number; bottom: number; linePitchPx: number };
export type LineBoxInput = {
  source: ParagraphSource; rects: DOMRect[]; excludedRects: DOMRect[]; hasText: boolean; noLine: boolean;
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
    if (style.position !== "static" || style.display !== "inline" || style.verticalAlign !== "baseline"
      || [style.transform, style.translate, style.rotate, style.scale].some((value) => value && value !== "none")) return true;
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

class LineBoxes {
  private readonly probes: HTMLSpanElement[] = [];
  constructor(private readonly context: Context) {}

  private probe(display: "inline" | "block"): HTMLSpanElement {
    const element = this.context.doc.createElement("span");
    element.style.setProperty("all", "initial", "important");
    for (const [property, value] of Object.entries({
      position: "absolute", display, width: "0px", height: "0px", margin: "0px", padding: "0px", border: "0px",
      visibility: "hidden", overflow: "hidden"
    })) element.style.setProperty(property, value, "important");
    this.probes.push(element);
    return element;
  }

  private segment({ source }: LineBoxInput): { start: Node | null; end: Node | null; range: Range } {
    const { element, nodes } = source;
    const style = this.context.style(element);
    if (["flex", "inline-flex", "grid", "inline-grid"].includes(style.display)) {
      throw new Error("text directly inside a flex or grid container is not supported by pptx export; wrap it in an element");
    }
    if (style.columnCount !== "auto" || style.columnWidth !== "auto") {
      throw new Error("multi-column text is not supported by pptx export");
    }
    if (source.range) {
      // Measurement.slot() rejects nested boundary comments: both endpoints are direct slot-child offsets.
      const range = source.range.cloneRange();
      return { start: element.childNodes[range.startOffset] ?? null,
        end: element.childNodes[range.endOffset] ?? null, range };
    }
    const range = this.context.doc.createRange();
    range.setStartBefore(nodes[0]);
    range.setEndAfter(nodes.at(-1)!);
    return { start: nodes[0], end: nodes.at(-1)!.nextSibling, range };
  }

  measure(pending: LineBoxInput[], guards: Element[]): LineBox[] {
    const values = (rect: DOMRect): number[] => [rect.left, rect.top, rect.width, rect.height];
    const segments = pending.map((entry) => entry.hasText ? this.segment(entry) : undefined);
    const empty = pending.map(({ source, noLine }, index) => segments[index]
      ? undefined : this.context.emptyBox(source, noLine));
    // Snapshot all geometry before mutating any paragraph, including fixed-size roots.
    const rangeRects = segments.map((segment) => segment && values(segment.range.getBoundingClientRect()));
    const rootRects = guards.map((element) => values(element.getBoundingClientRect()));
    const scrollHeight = this.context.slide.scrollHeight;
    try {
      const pairs = segments.map((segment, index) => {
        if (!segment) return undefined;
        const top = this.probe("inline");
        const bottom = this.probe("block");
        const container = pending[index].source.element;
        container.insertBefore(top, segment.start);
        container.insertBefore(bottom, segment.end);
        return { top, bottom };
      });
      if (guards.some((element, index) => values(element.getBoundingClientRect())
        .some((value, side) => value !== rootRects[index][side]))
        || segments.some((segment, index) => segment && values(segment.range.getBoundingClientRect())
          .some((value, side) => value !== rangeRects[index]![side]))
        || this.context.slide.scrollHeight !== scrollHeight) {
        throw new Error("PPTX measurement probe changed layout");
      }
      return pending.map(({ rects, excludedRects }, index) => {
        const pair = pairs[index];
        if (!pair) return empty[index]!;
        if (!pair.top.getClientRects().length || !pair.bottom.getClientRects().length) {
          throw new Error("PPTX measurement probe is not rendered");
        }
        const top = pair.top.getBoundingClientRect().top - this.context.originTop;
        const bottom = pair.bottom.getBoundingClientRect().top - this.context.originTop;
        if (bottom < top) throw new Error("PPTX measurement probe end precedes start");
        const count = lineCount(rects, excludedRects);
        if (!count) throw new Error("PPTX measurement probe found no glyph lines");
        return { top, bottom, linePitchPx: (bottom - top) / count };
      });
    } finally {
      for (const probe of this.probes) probe.remove();
    }
  }
}

export function measureLineBoxes(pending: LineBoxInput[], guards: Element[], context: Context): LineBox[] {
  return new LineBoxes(context).measure(pending, guards);
}
