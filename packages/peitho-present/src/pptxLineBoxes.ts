/** Out-of-flow probes read line-box static positions without adding wrap opportunities. */
export type ParagraphSource = { element: Element; nodes: Node[]; range?: Range; code: boolean };
export type LineBox = { top: number; bottom: number; linePitchPx: number };
export type LineBoxInput = {
  source: ParagraphSource; rects: DOMRect[]; texts: Text[]; brs: Element[]; noLine: boolean;
};

type Styles = {
  style(element: Element): CSSStyleDeclaration;
  blockContainer(element: Element): Element;
  isBlock(element: Element): boolean;
};
type Context = Styles & {
  doc: Document; slide: Element; originTop: number;
  emptyBox(source: ParagraphSource, noLine: boolean): LineBox;
};
type Point = { node: Text; offset: number } | { node: Node; after: boolean };
type Boundaries = { start: Point; end: Point };

/** Placement escapes containing/atomic ancestors; line counting also excludes shifted glyphs. */
export function outerLineBoxAncestor(
  element: Element, source: ParagraphSource, context: Styles, includeAlignment = false
): Element | undefined {
  const block = context.blockContainer(element);
  const boundary = source.range || !source.element.contains(block) ? source.element : block;
  let outside: Element | undefined;
  for (let parent: Element | null = element; parent && parent !== boundary; parent = parent.parentElement) {
    const style = context.style(parent);
    if (style.position !== "static" || style.display !== "inline"
      || [style.transform, style.translate, style.rotate, style.scale].some((value) => value && value !== "none")
      || (includeAlignment && style.verticalAlign !== "baseline")) outside = parent;
  }
  return outside;
}

function lineCount(rects: DOMRect[]): number {
  const lines: DOMRect[] = [];
  for (const rect of rects.filter((rect) => rect.height > 0).sort((a, b) => a.top - b.top)) {
    const previous = lines.at(-1);
    const midpoint = rect.top + rect.height / 2;
    // Keep each group anchored to its first rect; never chain-merge overlaps.
    if (!previous || midpoint < previous.top || midpoint >= previous.bottom) lines.push(rect);
  }
  return lines.length;
}

class LineBoxes {
  private readonly cleanups: Array<() => void> = [];
  constructor(private readonly context: Context) {}

  private atInlineEnd(node: Text, source: ParagraphSource): boolean {
    const { doc, blockContainer, style, isBlock } = this.context;
    const walker = doc.createTreeWalker(blockContainer(source.element), NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
      acceptNode: (child) => child.nodeType === Node.ELEMENT_NODE
        && ((child as Element).closest("[data-reveal-hidden]") || style(child as Element).display === "none")
        ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT
    });
    let after = false;
    for (let next = walker.nextNode(); next; next = walker.nextNode()) {
      if (next === node) { after = true; continue; }
      if (!after) continue;
      if (next.nodeType === Node.ELEMENT_NODE) {
        if (isBlock(next as Element)) return true;
        if ((next as Element).matches("br,img,svg,canvas,video")) return false;
      } else if (next.nodeValue && (source.code || style(next.parentElement!).whiteSpaceCollapse !== "collapse"
        || /\S/.test(next.nodeValue))) return false;
    }
    return true;
  }

  private escape(point: Point, source: ParagraphSource, end: boolean): Point {
    const outside = outerLineBoxAncestor(point.node.parentElement!, source, this.context);
    return outside ? { node: outside, after: end } : point;
  }

  private contentPoints({ source, texts, brs }: LineBoxInput): Boundaries | undefined {
    const bounds = texts.map((node) => {
      const collapse = this.context.style(node.parentElement!).whiteSpaceCollapse;
      const preserveSpaces = source.code || ["preserve", "break-spaces", "preserve-spaces"].includes(collapse);
      const preserveBreaks = source.code || ["preserve", "break-spaces", "preserve-breaks"].includes(collapse);
      return { node, start: 0, end: node.length, preserveBreaks,
        whitespace: preserveSpaces ? /$^/ : preserveBreaks ? /[\t\f ]/ : /[\t\n\r\f ]/ };
    });
    while (bounds.length) {
      const first = bounds[0];
      while (first.start < first.end && first.whitespace.test(first.node.data[first.start])) first.start += 1;
      if (first.start < first.end) break;
      bounds.shift();
    }
    const trimEnd = (): void => {
      while (bounds.length) {
        const last = bounds.at(-1)!;
        while (last.end > last.start && last.whitespace.test(last.node.data[last.end - 1])) last.end -= 1;
        if (last.end > last.start) break;
        bounds.pop();
      }
    };
    trimEnd();
    const terminal = bounds.at(-1);
    let terminalEnd: Point | undefined;
    if (terminal?.preserveBreaks && this.atInlineEnd(terminal.node, source)) {
      // Only the final newline is inert; earlier newlines still represent blank lines.
      const newline = terminal.node.data.slice(0, terminal.end).match(/\r\n$|[\r\n]$/)?.[0];
      if (newline) {
        terminal.end -= newline.length;
        terminalEnd = { node: terminal.node, offset: terminal.end };
        trimEnd();
      }
    }
    if (!bounds.length) return undefined;
    const first = bounds[0];
    const last = bounds.at(-1)!;
    const leading = brs.find((br) => !!(br.compareDocumentPosition(first.node) & Node.DOCUMENT_POSITION_FOLLOWING));
    const trailing = brs.filter((br) => !!(last.node.compareDocumentPosition(br) & Node.DOCUMENT_POSITION_FOLLOWING));
    const start: Point = leading ? { node: leading, after: false } : { node: first.node, offset: first.start };
    // Earlier trailing brs render blank lines; stop before the final inert one.
    const end: Point = !terminalEnd && trailing.length > 1 ? { node: trailing.at(-1)!, after: false }
      : terminalEnd ?? { node: last.node, offset: last.end };
    return { start: this.escape(start, source, false), end: this.escape(end, source, true) };
  }

  private insert(point: Point, probe: HTMLSpanElement): void {
    const { node } = point;
    let next: Node | null = node;
    if ("after" in point) next = point.after ? node.nextSibling : node;
    else if (point.offset === point.node.length) next = node.nextSibling;
    else if (point.offset > 0) {
      const text = point.node;
      const original = text.data;
      const tail = text.splitText(point.offset);
      this.cleanups.push(() => { text.data = original; tail.remove(); });
      next = tail;
    }
    node.parentNode!.insertBefore(probe, next);
    const display = this.context.style(probe.parentElement!).display;
    if (["flex", "inline-flex", "grid", "inline-grid"].includes(display)) {
      throw new Error("text directly inside a flex or grid container is not supported by pptx export; wrap it in an element");
    }
  }

  private probe(display: "inline" | "block"): HTMLSpanElement {
    const element = this.context.doc.createElement("span");
    element.style.setProperty("all", "initial", "important");
    for (const [property, value] of Object.entries({
      position: "absolute", display, width: "0px", height: "0px", margin: "0px", padding: "0px", border: "0px",
      visibility: "hidden", overflow: "hidden"
    })) element.style.setProperty(property, value, "important");
    this.cleanups.push(() => element.remove());
    return element;
  }

  private contentRange({ source }: LineBoxInput): Range {
    if (source.range) return source.range.cloneRange();
    const range = this.context.doc.createRange();
    range.setStartBefore(source.nodes[0]);
    range.setEndAfter(source.nodes.at(-1)!);
    return range;
  }

  measure(pending: LineBoxInput[], guards: Element[]): LineBox[] {
    const values = (rect: DOMRect): number[] => [rect.left, rect.top, rect.width, rect.height];
    const points = pending.map((entry) => this.contentPoints(entry));
    const empty = pending.map(({ source, noLine }, index) => points[index]
      ? undefined : this.context.emptyBox(source, noLine));
    // Snapshot all geometry before mutating any paragraph, including fixed-size roots.
    const ranges = pending.map((entry, index) => points[index] ? this.contentRange(entry) : undefined);
    const rangeRects = ranges.map((range) => range && values(range.getBoundingClientRect()));
    const rootRects = guards.map((element) => values(element.getBoundingClientRect()));
    const scrollHeight = this.context.slide.scrollHeight;
    try {
      const pairs = points.map((boundary) => {
        if (!boundary) return undefined;
        const top = this.probe("inline");
        const bottom = this.probe("block");
        // Descending offsets keep boundaries valid when they share a text node.
        this.insert(boundary.end, bottom);
        this.insert(boundary.start, top);
        return { top, bottom };
      });
      if (guards.some((element, index) => values(element.getBoundingClientRect())
        .some((value, side) => value !== rootRects[index][side]))
        || ranges.some((range, index) => range && values(range.getBoundingClientRect())
          .some((value, side) => value !== rangeRects[index]![side]))
        || this.context.slide.scrollHeight !== scrollHeight) {
        throw new Error("PPTX measurement probe changed layout");
      }
      return pending.map(({ rects }, index) => {
        const pair = pairs[index];
        if (!pair) return empty[index]!;
        if (!pair.top.getClientRects().length || !pair.bottom.getClientRects().length) {
          throw new Error("PPTX measurement probe is not rendered");
        }
        // An absolute inline's static position is the line top; an absolute block's is below the line.
        const top = pair.top.getBoundingClientRect().top - this.context.originTop;
        const bottom = pair.bottom.getBoundingClientRect().top - this.context.originTop;
        if (bottom < top) throw new Error("PPTX measurement probe end precedes start");
        const count = lineCount(rects);
        if (!count) throw new Error("PPTX measurement probe found no glyph lines");
        return { top, bottom, linePitchPx: (bottom - top) / count };
      });
    } finally {
      for (const cleanup of this.cleanups.reverse()) cleanup();
    }
  }
}

export function measureLineBoxes(pending: LineBoxInput[], guards: Element[], context: Context): LineBox[] {
  return new LineBoxes(context).measure(pending, guards);
}
