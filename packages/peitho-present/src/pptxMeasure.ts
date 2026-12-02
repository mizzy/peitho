/**
 * DOM contract with render_pptx_measure_document
 *
 * - Task 7 embeds this bundle inside one bootstrap IIFE, like the distribution
 *   viewer, and exposes the same API object via its return value/esbuild globalName.
 *   The caller invokes measurePptx(document, { timeoutMs }) after parsed-slide
 *   announcement and reveal expansion. This module does not mount or reveal slides.
 * - Font and image readiness each use timeoutMs (default 30000). Measured slide
 *   images are made eager before waiting. fonts.ready also resolves when a face
 *   failed; Task 9's actual-font probe detects fallback.
 * - script#peitho-pptx-pages contains the ordered Rust JSON array of {key, step}.
 *   Match each record to section.peitho-slide[data-slide-key][data-peitho-step];
 *   both final pages and step copies carry their actual step, including zero.
 *   --peitho-canvas-width/height on documentElement are logical CSS-pixel lengths.
 *   Measurement pages are unscaled; viewport fitting and PDF resolution do not apply.
 * - data-peitho-slot="name" and data-peitho-accepts="inline|blocks|text|list|code|image"
 *   mark slot elements, including empty ones, in declaration order. Multiple roots
 *   (e.g. existing code-slot pre/figure siblings) may share a slot; their border-box
 *   union is its frame. No extra wrapper is needed. Inline frames use the nearest
 *   block ancestor's content box inside the slide, including the slide if necessary.
 * - data-peitho-frag="slot:n" identifies element roots. Joined lists annotate
 *   their top-level li roots, sharing an ID across one fragment's items; nested
 *   items belong to that root. Footnotes annotate the existing .peitho-footnotes
 *   wrapper. Other multi-root fragments share an ID too.
 * - In inline slots, <!--peitho-frag slot:n--> starts a range. The next boundary
 *   ends it; <!--peitho-frag--> ends a range without starting another. Put joining
 *   whitespace outside these ranges. The slot's end also closes the last range.
 * - Rust marks capture-only roots with data-peitho-pptx-raster (math, cards and
 *   SVG/WebP images). Other image roots contain exactly one img; src is read as an
 *   attribute. No filename/IR classification or actual-font resolution happens here.
 * - Existing pre/code, .code-title, table, list, blockquote and footnote markup
 *   supplies paragraph boundaries. Nested tables flatten in row/cell order. Only
 *   stepState.ts's data-reveal-hidden subtree is intentionally excluded. Unexpected
 *   CSS hiding leaves an incomplete (zero-extent) fragment for Rust to reject.
 * - Measurement temporarily inserts zero-size line-box probes and splits text
 *   at content boundaries, then restores the DOM. Layout scripts may observe
 *   these transient mutations. A layout change caused by probes is an error.
 *   Chrome 158 displaces probes inside vertically shifted inlines: boundaries
 *   move outside the outermost non-baseline inline ancestor below the paragraph
 *   block or Range context. Baseline inlines keep their in-place boundaries.
 * - A page-number candidate is a measurable root ::before/::after whose text
 *   contains the root's data-peitho-page-number as a whole numeric token, plus
 *   data-peitho-page-total when present. Exactly one is reported; zero or two
 *   means null. Only absolute, untransformed pseudos with
 *   used-px left/top/width/height and quoted-string content are supported. They use
 *   a positioned root's padding edge, including margins, border/padding and
 *   box-sizing. Other shapes have no page-number measurement.
 * - The returned Promise<string> is the complete JSON payload. Success sets
 *   data-peitho-pptx-measured="true"; failure rejects and sets the first specific
 *   data-peitho-pptx-measure-error. Task 7's data-peitho-pptx-error is also terminal.
 */
import type { PptxMeasurement } from "../../../bindings/PptxMeasurement";
import type { MeasuredPage } from "../../../bindings/MeasuredPage";
import type { MeasuredSlot } from "../../../bindings/MeasuredSlot";
import type { MeasuredFragment } from "../../../bindings/MeasuredFragment";
import type { MeasuredContent } from "../../../bindings/MeasuredContent";
import type { MeasuredParagraph } from "../../../bindings/MeasuredParagraph";
import type { MeasuredRun } from "../../../bindings/MeasuredRun";
import type { MeasuredRunStyle } from "../../../bindings/MeasuredRunStyle";
import type { MeasuredColor } from "../../../bindings/MeasuredColor";
import type { MeasuredBorder } from "../../../bindings/MeasuredBorder";
import type { MeasuredDecoration } from "../../../bindings/MeasuredDecoration";
import type { MeasuredPageNumber } from "../../../bindings/MeasuredPageNumber";
import type { BoxStyle } from "../../../bindings/BoxStyle";
import type { Rect } from "../../../bindings/Rect";
import { waitForImages } from "./imagesReady";

const MEASURED = "data-peitho-pptx-measured";
const ERROR = "data-peitho-pptx-measure-error";
// This attribute belongs to stepState.ts. Never derive visibility from step numbers.
const REVEAL_HIDDEN = "[data-reveal-hidden]";
const PARAGRAPH = "p,h1,h2,h3,h4,h5,h6,pre,figcaption,td,th";
const BLOCK = `${PARAGRAPH},ul,ol,li,blockquote,table,thead,tbody,tfoot,tr,div,figure`;
const SIDES = ["Left", "Top", "Right", "Bottom"] as const;
type PageRecord = Pick<MeasuredPage, "key" | "step">;
type FragmentSource = { id: string; roots: Element[]; ranges: Range[] };
type ParagraphSource = { element: Element; nodes: Node[]; range?: Range; code: boolean };
type VerticalBox = { top: number; bottom: number; linePitchPx: number };
type TextPoint = { node: Text; offset: number; outside?: Element };
type PendingParagraph = {
  source: ParagraphSource; paragraph: MeasuredParagraph; rects: DOMRect[]; texts: Text[]; brs: Element[];
  origin?: Pick<Rect, "x" | "y">;
};
type RangeGeometry = { rects: DOMRect[]; top: number; bottom: number };
class MeasurementError extends Error {}

export type MeasurePptxOptions = { timeoutMs?: number };

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function terminalError(doc: Document): string | null {
  return doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-pptx-error");
}

/** Measure once on demand; a failed document cannot later publish a partial success. */
export async function measurePptx(
  doc: Document = document,
  { timeoutMs = 30000 }: MeasurePptxOptions = {}
): Promise<string> {
  const cleanups: Array<() => void> = [];
  doc.documentElement.removeAttribute(MEASURED);
  try {
    const prior = terminalError(doc);
    if (prior !== null) throw new Error(prior);
    if (!Number.isFinite(timeoutMs) || timeoutMs <= 0) {
      throw new Error("Invalid PPTX timeoutMs: expected a finite number greater than 0");
    }
    const win = doc.defaultView;
    if (!win) throw new Error("PPTX measurement requires a document with a defaultView");
    const slides = Array.from(doc.querySelectorAll("section.peitho-slide"));
    for (const slide of slides) {
      for (const image of slide.querySelectorAll("img")) image.setAttribute("loading", "eager");
    }
    // Force layout before fonts.ready so parsed content initiates its font loads.
    doc.documentElement.getBoundingClientRect();
    await Promise.all([
      waitForPptxFonts(doc, win, timeoutMs, cleanups),
      ...slides.map((slide) => waitForImages(slide, cleanups, {
        errorMessage: (src) => `Unable to load image ${src}`,
        timeout: { ms: timeoutMs, errorMessage: (src) => `Image ${src} timed out after ${timeoutMs}ms` }
      }))
    ]);
    const measurement = new Measurement(doc, win).read();
    const error = terminalError(doc);
    if (error !== null) throw new Error(error);
    const json = JSON.stringify(measurement);
    doc.documentElement.setAttribute(MEASURED, "true");
    return json;
  } catch (error) {
    if (!doc.documentElement.hasAttribute(ERROR)) doc.documentElement.setAttribute(ERROR, message(error));
    throw error;
  } finally {
    for (const cleanup of cleanups) cleanup();
  }
}

async function waitForPptxFonts(
  doc: Document,
  win: Window,
  timeoutMs: number,
  cleanups: Array<() => void>
): Promise<void> {
  if (!doc.fonts) throw new Error("PPTX measurement requires document.fonts");
  let timer: number | undefined;
  const cleanup = (): void => win.clearTimeout(timer);
  cleanups.push(cleanup);
  try {
    await Promise.race([
      doc.fonts.ready,
      new Promise<never>((_, reject) => {
        timer = win.setTimeout(() => {
          reject(new Error(`document.fonts.ready timed out after ${timeoutMs}ms`));
        }, timeoutMs);
      })
    ]);
  } finally {
    cleanup();
  }
}

function fragmentMarker(comment: Comment): RegExpMatchArray | null {
  const marker = comment.data.match(/^peitho-frag(?: (\S+))?$/);
  if (!marker && comment.data.startsWith("peitho-frag")) {
    throw new Error(`Malformed PPTX fragment comment: ${JSON.stringify(comment.data)}`);
  }
  return marker;
}

function px(raw: string, property: string): number {
  if (!/^-?(?:\d+(?:\.\d*)?|\.\d+)(?:px)?$/.test(raw.trim())) {
    throw new Error(`Unable to measure ${property}: expected CSS pixels, got ${JSON.stringify(raw)}`);
  }
  const value = Number.parseFloat(raw);
  if (!Number.isFinite(value)) throw new Error(`Non-finite ${property}: ${raw}`);
  return value;
}

function union(rects: readonly Rect[]): Rect {
  if (!rects.length) return { x: 0, y: 0, w: 0, h: 0 };
  const x = Math.min(...rects.map((rect) => rect.x));
  const y = Math.min(...rects.map((rect) => rect.y));
  return {
    x, y, w: Math.max(...rects.map((rect) => rect.x + rect.w)) - x,
    h: Math.max(...rects.map((rect) => rect.y + rect.h)) - y
  };
}

function textLines(rects: DOMRect[]): DOMRect[] {
  const lines: DOMRect[] = [];
  for (const rect of rects.filter((rect) => rect.height > 0).sort((a, b) => a.top - b.top)) {
    const previous = lines.at(-1);
    const midpoint = rect.top + rect.height / 2;
    // Keep each group anchored to its first rect; never chain-merge overlaps.
    if (!previous || midpoint < previous.top || midpoint >= previous.bottom) lines.push(rect);
  }
  return lines;
}

class Measurement {
  private readonly styles = new Map<Element, CSSStyleDeclaration>();
  private readonly colors = new Map<string, MeasuredColor>();
  private readonly normalLineHeights = new Map<string, number>();
  private readonly collectedFragments = new Set<Node>();
  private colorContext?: CanvasRenderingContext2D;
  private slide!: Element;
  private origin!: DOMRect;
  private context = "PPTX";

  constructor(private readonly doc: Document, private readonly win: Window) {}

  private within<T>(label: string, read: () => T): T {
    const parent = this.context;
    this.context += ` ${label}`;
    try { return read(); }
    catch (error) {
      if (error instanceof MeasurementError) throw error;
      throw new MeasurementError(`${this.context}: ${message(error)}`);
    } finally { this.context = parent; }
  }

  style(element: Element): CSSStyleDeclaration {
    let style = this.styles.get(element);
    if (!style) {
      style = this.win.getComputedStyle(element);
      this.styles.set(element, style);
    }
    return style;
  }

  read(): PptxMeasurement {
    const node = this.doc.getElementById("peitho-pptx-pages");
    if (!node) throw new Error("Missing Rust page records: script#peitho-pptx-pages");
    let records: unknown;
    try { records = JSON.parse(node.textContent ?? ""); }
    catch (error) { throw new Error(`Unable to parse Rust PPTX page records: ${message(error)}`); }
    if (!Array.isArray(records) || records.some((record) => !record || typeof record !== "object"
      || typeof record.key !== "string" || !record.key.trim()
      || !Number.isSafeInteger(record.step) || record.step < 0)) {
      throw new Error("Invalid Rust PPTX page records: expected an array of "
        + "{key: string, step: non-negative safe integer}");
    }
    const sections = Array.from(this.doc.querySelectorAll("section.peitho-slide"));
    if (sections.length !== records.length) {
      throw new Error(`PPTX slide section count: expected ${records.length}, found ${sections.length}`);
    }
    for (const section of sections) {
      if (!(records as PageRecord[]).some((record) => this.matchesPage(section, record))) {
        throw new Error(`PPTX slide section ${JSON.stringify(section.getAttribute("data-slide-key"))} `
          + `step ${section.getAttribute("data-peitho-step")} matches no Rust page record`);
      }
    }
    const root = this.style(this.doc.documentElement);
    return {
      canvas: {
        w: px(root.getPropertyValue("--peitho-canvas-width"), "logical canvas width"),
        h: px(root.getPropertyValue("--peitho-canvas-height"), "logical canvas height")
      },
      pages: (records as PageRecord[]).map((record) => this.page(record))
    };
  }

  private matchesPage(section: Element, record: PageRecord): boolean {
    return section.getAttribute("data-slide-key") === record.key
      && section.getAttribute("data-peitho-step") === String(record.step);
  }

  private page(record: PageRecord): MeasuredPage {
    return this.within(`page ${record.key} step ${record.step}`, () => {
      const matches = Array.from(this.doc.querySelectorAll("section.peitho-slide"))
        .filter((section) => this.matchesPage(section, record));
      if (matches.length !== 1) {
        throw new Error(`PPTX page ${JSON.stringify(record.key)} step ${record.step}: `
          + `expected one slide section, found ${matches.length}`);
      }
      this.slide = matches[0];
      this.origin = this.slide.getBoundingClientRect();
      this.collectedFragments.clear();
      const slots = new Map<string, Element[]>();
      for (const element of this.slide.querySelectorAll("[data-peitho-slot]")) {
        const name = element.getAttribute("data-peitho-slot")!;
        const roots = slots.get(name) ?? [];
        roots.push(element);
        slots.set(name, roots);
      }
      const measuredSlots = Array.from(slots, ([name, roots]) => this.slot(name, roots));
      this.checkFragmentsCollected();
      return { key: record.key, step: record.step, slots: measuredSlots, pageNumber: this.pageNumber() };
    });
  }

  private checkFragmentsCollected(): void {
    const walker = this.doc.createTreeWalker(this.slide, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
    let current: Node | null = this.slide;
    while (current) {
      const element = current.nodeType === Node.ELEMENT_NODE ? current as Element : current.parentElement;
      const annotation = current.nodeType === Node.COMMENT_NODE
        ? fragmentMarker(current as Comment) !== null : element?.hasAttribute("data-peitho-frag");
      if (annotation && !element?.closest(REVEAL_HIDDEN) && !this.collectedFragments.has(current)) {
        throw new Error(`Uncollected PPTX fragment: ${current.nodeType === Node.COMMENT_NODE
          ? (current as Comment).data : element?.getAttribute("data-peitho-frag")}`);
      }
      current = walker.nextNode();
    }
  }

  private slot(name: string, roots: Element[]): MeasuredSlot {
    return this.within(`slot ${name}`, () => {
      const accepts = roots[0].getAttribute("data-peitho-accepts");
      if (!accepts || roots.some((root) => root.getAttribute("data-peitho-accepts") !== accepts)) {
        throw new Error(`PPTX slot ${JSON.stringify(name)}: missing or inconsistent data-peitho-accepts`);
      }
      if (!["inline", "blocks", "text", "list", "code", "image"].includes(accepts)) {
        throw new Error(`PPTX slot ${JSON.stringify(name)}: unsupported data-peitho-accepts ${JSON.stringify(accepts)}`);
      }
      const sources = new Map<string, FragmentSource>();
      const source = (id: string): FragmentSource => {
        let value = sources.get(id);
        if (!value) {
          value = { id, roots: [], ranges: [] };
          sources.set(id, value);
        }
        return value;
      };
      for (const root of roots) {
        const walker = this.doc.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
        let current: Node | null = root;
        let boundary: Comment | null = null;
        let id: string | null = null;
        const endRange = (end?: Comment): void => {
          if (!boundary || id === null || boundary.parentElement?.closest(REVEAL_HIDDEN)) return;
          const range = this.doc.createRange();
          range.setStartAfter(boundary);
          if (end) range.setEndBefore(end);
          else range.setEnd(root, root.childNodes.length);
          source(id).ranges.push(range);
        };
        while (current) {
          if (current.nodeType === Node.ELEMENT_NODE) {
            const element = current as Element;
            const fragmentId = element.getAttribute("data-peitho-frag");
            if (fragmentId !== null && !element.closest(REVEAL_HIDDEN)) {
              this.collectedFragments.add(element);
              const ancestors = source(fragmentId).roots;
              if (!ancestors.some((ancestor) => ancestor.contains(element))) ancestors.push(element);
            }
          } else {
            const marker = fragmentMarker(current as Comment);
            if (marker) {
              this.collectedFragments.add(current);
              endRange(current as Comment);
              boundary = current as Comment;
              id = marker[1] ?? null;
            }
          }
          current = walker.nextNode();
        }
        endRange();
      }
      return {
        name,
        frame: union(roots.flatMap((root) => {
          if (!root.getClientRects().length) return [];
          const rect = accepts === "inline" ? this.inlineFrame(root) : this.rect(root);
          return rect.w === 0 || rect.h === 0 ? [] : [rect];
        })),
        fragments: Array.from(sources.values(), (fragment) => this.fragment(fragment))
      };
    });
  }

  rect(element: Element): Rect {
    return this.relative(element.getBoundingClientRect());
  }

  private relative(rect: DOMRect): Rect {
    const values = [rect.left, rect.top, rect.width, rect.height];
    if (values.some((value) => !Number.isFinite(value))) throw new Error("Non-finite PPTX DOM rectangle");
    return { x: rect.left - this.origin.left, y: rect.top - this.origin.top, w: rect.width, h: rect.height };
  }

  private inlineFrame(element: Element): Rect {
    let block = element.parentElement;
    while (block && block !== this.slide
      && (this.style(block).display.startsWith("inline") || this.style(block).display === "contents")) {
      block = block.parentElement;
    }
    if (!block || !this.slide.contains(block)) {
      throw new Error("Inline PPTX slot has no block ancestor inside its slide");
    }
    return this.contentBox(block);
  }

  private contentBox(element: Element): Rect {
    const rect = this.rect(element);
    const style = this.style(element);
    const inset = SIDES.map((side) => px(style[`border${side}Width`], `border-${side} width`)
      + px(style[`padding${side}`], `padding-${side}`));
    return {
      x: rect.x + inset[0], y: rect.y + inset[1],
      w: Math.max(0, rect.w - inset[0] - inset[2]), h: Math.max(0, rect.h - inset[1] - inset[3])
    };
  }

  private fragment(source: FragmentSource): MeasuredFragment {
    return this.within(`fragment ${source.id}`, () => {
      const guards = source.roots.length ? source.roots : Array.from(new Set(source.ranges.map((range) => {
        const node = range.commonAncestorContainer;
        const element = node.nodeType === Node.ELEMENT_NODE ? node as Element : node.parentElement!;
        return element.closest("[data-peitho-slot]")!;
      })));
      const walker = new TextMeasurement(this, source.id, guards);
      const first = source.roots[0] ?? source.ranges[0]?.startContainer as Element;
      const element = first.nodeType === Node.ELEMENT_NODE ? first as Element : first.parentElement!;
      const raster = source.roots.some((root) => root.hasAttribute("data-peitho-pptx-raster"));
      let content: MeasuredContent;
      if (raster) content = { kind: "raster" };
      else if (source.roots.length === 1 && element.matches("table")) {
        content = this.table(element as HTMLTableElement, walker);
      } else if (source.roots.length && source.roots.every((root) => root.matches("img") || root.querySelector("img"))) {
        const images = source.roots.flatMap((root) => root.matches("img")
          ? [root] : Array.from(root.querySelectorAll("img")));
        if (images.length !== 1) {
          throw new Error(`PPTX fragment ${source.id}: expected exactly one picture img, found ${images.length}`);
        }
        const src = images[0].getAttribute("src");
        if (src === null) throw new Error(`PPTX fragment ${source.id}: picture img is missing src`);
        content = { kind: "picture", src };
      } else {
        content = { kind: "text", paragraphs: walker.read(source) };
      }
      const rects = source.roots.map((root) => this.rect(root));
      for (const range of source.ranges) {
        const geometry = walker.rangeGeometry.get(range)!;
        const boxes = geometry.rects;
        const bounds = union(boxes.map((rect) => this.relative(rect)));
        rects.push(boxes.some((rect) => rect.height > 0)
          ? { ...bounds, y: geometry.top, h: geometry.bottom - geometry.top }
          : bounds);
      }
      const rect = union(rects);
      if (content.kind === "text") walker.place(rect);
      const hidden = walker.unpainted || source.roots.some((root) => !this.painted(root));
      return {
        id: source.id, rect: hidden ? { x: 0, y: 0, w: 0, h: 0 } : rect,
        box: source.ranges.length || source.roots.length !== 1 ? this.emptyBox() : this.box(element),
        content, decorations: raster ? [] : this.decorations(source)
      };
    });
  }

  private emptyBox(): BoxStyle { return { fill: null, border: null, radiusPx: 0, ownership: "shape" }; }

  private table(table: HTMLTableElement, walker: TextMeasurement): MeasuredContent {
    const rows = Array.from(table.rows);
    const content: MeasuredContent = {
      kind: "table", columns: Array.from(rows[0]?.cells ?? [], (cell) => cell.getBoundingClientRect().width),
      rows: rows.map((row) => ({
        heightPx: row.getBoundingClientRect().height,
        cells: Array.from(row.cells, (cell) => {
          const style = this.style(cell);
          return {
            rect: this.rect(cell),
            padding: {
              l: px(style.paddingLeft, "cell padding-left"), t: px(style.paddingTop, "cell padding-top"),
              r: px(style.paddingRight, "cell padding-right"), b: px(style.paddingBottom, "cell padding-bottom")
            },
            fill: this.fill(cell), borders: this.borders(cell), paragraphs: walker.cell(cell)
          };
        })
      }))
    };
    walker.finish();
    return content;
  }

  opacity(element: Element): number {
    let opacity = 1;
    for (let current: Element | null = element; current; current = current.parentElement) {
      opacity *= Number(this.style(current).opacity);
    }
    if (!Number.isFinite(opacity)) throw new Error("Unable to measure effective CSS opacity");
    return opacity;
  }

  painted(element: Element): boolean {
    for (let current: Element | null = element; current; current = current.parentElement) {
      const style = this.style(current);
      if (style.display === "none" || style.contentVisibility === "hidden") return false;
    }
    return !["hidden", "collapse"].includes(this.style(element).visibility) && this.opacity(element) > 0;
  }

  /** The only CSS color conversion seam: rasterize into the default sRGB canvas. */
  color(raw: string, opacity = 1): MeasuredColor {
    let color = this.colors.get(raw);
    if (!color) {
      if (!this.colorContext) {
        const canvas = this.doc.createElement("canvas");
        canvas.width = canvas.height = 1;
        this.colorContext = canvas.getContext("2d", { willReadFrequently: true }) ?? undefined;
        if (!this.colorContext) throw new Error("PPTX color normalization requires a 2d canvas context");
      }
      const context = this.colorContext;
      const paint = (value: string): void => {
        // Two sentinels distinguish an invalid assignment from either valid color.
        context.fillStyle = "#010203";
        context.fillStyle = value;
        const first = context.fillStyle;
        context.fillStyle = "#030201";
        context.fillStyle = value;
        if (!value.trim() || first !== context.fillStyle) {
          throw new Error(`Unable to normalize PPTX color ${JSON.stringify(raw)}`);
        }
        context.clearRect(0, 0, 1, 1);
        context.fillRect(0, 0, 1, 1);
      };
      paint(raw);
      const a = context.getImageData(0, 0, 1, 1).data[3];
      // Read channels at full opacity to avoid premultiplication quantizing low alpha.
      paint(`rgb(from ${raw} r g b / 1)`);
      const [r, g, b] = context.getImageData(0, 0, 1, 1).data;
      color = { r, g, b, a: a / 255 };
      this.colors.set(raw, color);
    }
    return { ...color, a: color.a * opacity };
  }

  fill(element: Element): MeasuredColor | null {
    const style = this.style(element);
    if (style.backgroundImage !== "none") return null;
    const color = this.color(style.backgroundColor, this.opacity(element));
    return color.a > 0 ? color : null;
  }

  private borders(element: Element): [
    MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null
  ] {
    const style = this.style(element);
    return SIDES.map((side) => {
      const width = px(style[`border${side}Width`], `border-${side} width`);
      if (width <= 0 || style[`border${side}Style`] !== "solid") return null;
      return { widthPx: width, color: this.color(style[`border${side}Color`], this.opacity(element)) };
    }) as [MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null];
  }

  private box(element: Element): BoxStyle {
    const style = this.style(element);
    const borders = this.borders(element);
    const uniform = borders.every((border) => JSON.stringify(border) === JSON.stringify(borders[0]));
    const radii = [
      style.borderTopLeftRadius, style.borderTopRightRadius, style.borderBottomRightRadius, style.borderBottomLeftRadius
    ];
    const radius = /^\d+(?:\.\d+)?px$/.test(radii[0]) ? px(radii[0], "box radius") : null;
    const solidSides = SIDES.every((side) => px(style[`border${side}Width`], "box border width") === 0
      || style[`border${side}Style`] === "solid");
    return {
      fill: this.fill(element), border: uniform ? borders[0] : null, radiusPx: radius ?? 0,
      ownership: style.backgroundImage === "none" && style.boxShadow === "none" && radius !== null
        && radii.every((value) => value === radii[0]) && solidSides && (uniform || radius === 0)
        ? "shape" : "background"
    };
  }

  /** stepState's zero-blur inset emphasis marker is itself a solid rectangle. */
  private codeMarker(element: Element): MeasuredDecoration | null {
    if (!element.matches(".code-line")) return null;
    const style = this.style(element);
    if (style.backgroundImage !== "none" || [style.borderTopLeftRadius, style.borderTopRightRadius,
      style.borderBottomLeftRadius, style.borderBottomRightRadius].some((radius) => radius !== "0px")) return null;
    const shadow = style.boxShadow.replace(/^inset\s+/, "").replace(/\s+inset$/, "");
    if (shadow === style.boxShadow) return null;
    const match = shadow.match(/^(.*?) (-?[\d.]+)px (-?[\d.]+)px ([\d.]+)px (-?[\d.]+)px$/);
    if (!match || Number(match[3]) !== 0 || Number(match[4]) !== 0 || Number(match[5]) !== 0) return null;
    const width = Number(match[2]);
    if (!Number.isFinite(width) || width === 0) return null;
    const rect = this.rect(element);
    return {
      rect: { ...rect, x: rect.x + (width < 0 ? rect.w + width : 0), w: Math.min(Math.abs(width), rect.w) },
      fill: this.color(match[1], this.opacity(element)), border: null
    };
  }

  private decorations(source: FragmentSource): MeasuredDecoration[] {
    const decorations: MeasuredDecoration[] = [];
    const push = (decoration: MeasuredDecoration): void => {
      if (decoration.rect.w <= 0 || decoration.rect.h <= 0) return;
      decorations.push(decoration);
    };
    const seen = new Set<Element>();
    const ownRoot = source.roots.length === 1 ? source.roots[0] : null;
    const visit = (element: Element): void => {
      if (seen.has(element) || element.closest(REVEAL_HIDDEN) || !this.painted(element)) return;
      seen.add(element);
      const style = this.style(element);
      const box = this.box(element);
      const marker = this.codeMarker(element);
      const rect = this.rect(element);
      const inline = style.display === "inline" || (style.display === "inline-block" && !element.matches(".code-line"));
      // Inline backgrounds are run highlights; native table cells own their styling.
      if (!inline && !element.matches("td,th")
        && ((box.ownership === "shape" && box.radiusPx === 0) || marker !== null)) {
        if (element !== ownRoot && (box.fill || box.border)) push({ rect, fill: box.fill, border: box.border });
        if (marker) push(marker);
        const borders = this.borders(element);
        if (!box.border) borders.forEach((border, index) => {
          if (!border) return;
          const vertical = index === 0 || index === 2;
          push({
            rect: {
              x: rect.x + (index === 2 ? rect.w - border.widthPx : 0),
              y: rect.y + (index === 3 ? rect.h - border.widthPx : 0),
              w: vertical ? border.widthPx : rect.w, h: vertical ? rect.h : border.widthPx
            },
            fill: border.color, border: null
          });
        });
      }
      for (const child of element.children) visit(child);
    };
    source.roots.forEach(visit);
    return decorations;
  }

  runStyle(element: Element, override?: CSSStyleDeclaration, paragraph?: Element): MeasuredRunStyle {
    const style = override ?? this.style(element);
    let underline = false;
    let strike = false;
    let baselineShift: MeasuredRunStyle["baselineShift"] = "none";
    let highlight: MeasuredColor | null = null;
    for (let current: Element | null = element; current; current = current.parentElement) {
      const inherited = current === element ? style : this.style(current);
      underline ||= inherited.textDecorationLine.includes("underline");
      strike ||= inherited.textDecorationLine.includes("line-through");
      if (baselineShift === "none" && ["super", "sub"].includes(inherited.verticalAlign)) {
        baselineShift = inherited.verticalAlign as "super" | "sub";
      }
      if (!highlight && paragraph && current !== paragraph && paragraph.contains(current)
        && ["inline", "inline-block"].includes(inherited.display) && !current.matches(".code-line")) {
        highlight = this.fill(current);
      }
      if (current === this.slide) break;
    }
    return {
      fontFamily: style.fontFamily, sizePx: px(style.fontSize, "run font-size"),
      color: this.color(style.color, this.opacity(element)),
      bold: style.fontWeight === "bold" || Number.parseFloat(style.fontWeight) >= 600,
      italic: /^(italic|oblique)/.test(style.fontStyle), underline, strike,
      letterSpacingPx: style.letterSpacing === "normal" ? 0 : px(style.letterSpacing, "letter-spacing"),
      baselineShift, highlight
    };
  }

  lineHeight(element: Element): number {
    const style = this.style(element);
    if (style.lineHeight !== "normal") return px(style.lineHeight, "paragraph line-height");
    const font = {
      fontFamily: style.fontFamily, fontSize: style.fontSize, fontWeight: style.fontWeight,
      fontStyle: style.fontStyle, fontStretch: style.fontStretch, fontVariant: style.fontVariant,
      fontFeatureSettings: style.fontFeatureSettings, fontVariationSettings: style.fontVariationSettings,
      fontOpticalSizing: style.fontOpticalSizing, fontSizeAdjust: style.fontSizeAdjust
    };
    const key = JSON.stringify(font);
    const cached = this.normalLineHeights.get(key);
    if (cached !== undefined) return cached;
    // Measure the browser's normal strut, rather than guessing a font-size ratio.
    const probe = this.doc.createElement("div");
    Object.assign(probe.style, font, {
      position: "absolute", visibility: "hidden", width: "max-content", margin: "0",
      padding: "0", border: "0", lineHeight: "normal"
    });
    probe.textContent = "\u200b";
    this.doc.body.append(probe);
    try {
      const height = probe.getBoundingClientRect().height;
      this.normalLineHeights.set(key, height);
      return height;
    } finally {
      probe.remove();
    }
  }

  isBlock(element: Element): boolean {
    const display = this.style(element).display;
    return !display.startsWith("inline") && /^(block|flow-root|list-item|table|flex|grid)(?:$|[ -])/.test(display);
  }

  blockContainer(element: Element): Element {
    for (let current: Element | null = element; current; current = current.parentElement) {
      if (this.isBlock(current) || current === this.slide) return current;
    }
    throw new Error("PPTX paragraph has no block container");
  }

  private atInlineEnd(node: Text, source: ParagraphSource): boolean {
    const walker = this.doc.createTreeWalker(this.blockContainer(source.element), NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
      acceptNode: (child) => child.nodeType === Node.ELEMENT_NODE
        && ((child as Element).closest(REVEAL_HIDDEN) || this.style(child as Element).display === "none")
        ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT
    });
    let after = false;
    for (let next = walker.nextNode(); next; next = walker.nextNode()) {
      if (next === node) { after = true; continue; }
      if (!after) continue;
      if (next.nodeType === Node.ELEMENT_NODE) {
        if (this.isBlock(next as Element)) return true;
        if ((next as Element).matches("br,img,svg,canvas,video")) return false;
      } else if (next.nodeValue && (source.code || this.style(next.parentElement!).whiteSpaceCollapse !== "collapse" || /\S/.test(next.nodeValue))) return false;
    }
    return true;
  }

  private probePoint(point: TextPoint, source: ParagraphSource): TextPoint {
    const boundary = source.range ? source.element : this.blockContainer(source.element);
    let outside: Element | undefined;
    for (let parent = point.node.parentElement; parent && parent !== boundary; parent = parent.parentElement) {
      const style = this.style(parent);
      if (style.display === "contents") continue;
      if (!style.display.startsWith("inline")) break;
      if (style.verticalAlign !== "baseline") outside = parent;
    }
    return outside ? { ...point, outside } : point;
  }

  private contentPoints({ source, texts, brs }: PendingParagraph): { start: TextPoint; end: TextPoint; before?: Node } | undefined {
    const bounds = texts.map((node) => {
      const collapse = this.style(node.parentElement!).whiteSpaceCollapse;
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
    let terminalEnd: TextPoint | undefined;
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
    const last = bounds.at(-1)!;
    const trailing = brs.filter((br) => !!(last.node.compareDocumentPosition(br) & Node.DOCUMENT_POSITION_FOLLOWING));
    return { start: this.probePoint({ node: bounds[0].node, offset: bounds[0].start }, source),
      end: this.probePoint(terminalEnd ?? { node: last.node, offset: last.end }, source),
      // Earlier trailing brs render blank lines; stop before the final inert one.
      before: !terminalEnd && trailing.length > 1 ? trailing.at(-1) : undefined };
  }

  measureLines(pending: PendingParagraph[], guards: Element[], fragmentId: string): VerticalBox[] {
    const rectValues = (element: Element): number[] => {
      const rect = element.getBoundingClientRect();
      return [rect.left, rect.top, rect.width, rect.height];
    };
    const points = pending.map((entry) => this.contentPoints(entry));
    const empty = pending.map(({ source, paragraph }, index) => {
      if (points[index]) return undefined;
      const content = this.contentBox(source.element);
      const noLine = !paragraph.runs.length && paragraph.list && !paragraph.list.continuation
        && pending[index + 1]?.paragraph.level > paragraph.level;
      return { top: content.y, bottom: content.y + (noLine ? 0 : content.h), linePitchPx: this.lineHeight(source.element) };
    });
    const before = guards.map(rectValues);
    const scrollHeight = this.slide.scrollHeight;
    const cleanups: Array<() => void> = [];
    const insert = ({ node, offset, outside }: TextPoint, probe: HTMLSpanElement, side: "start" | "end"): void => {
      if (outside) {
        outside.parentNode!.insertBefore(probe, side === "start" ? outside : outside.nextSibling);
        return;
      }
      let next: Node | null = node;
      if (offset === node.length) next = node.nextSibling;
      else if (offset > 0) {
        const original = node.data;
        const tail = node.splitText(offset);
        cleanups.push(() => { node.data = original; tail.remove(); });
        next = tail;
      }
      node.parentNode!.insertBefore(probe, next);
    };
    const probe = (align: "top" | "bottom"): HTMLSpanElement => {
      const element = this.doc.createElement("span");
      element.style.setProperty("all", "initial", "important");
      for (const [property, value] of Object.entries({ display: "inline-block", width: "0px", height: "0px", margin: "0px", padding: "0px", border: "0px", "vertical-align": align, visibility: "hidden", overflow: "hidden" })) {
        element.style.setProperty(property, value, "important");
      }
      cleanups.push(() => element.remove());
      return element;
    };
    try {
      const pairs = points.map((boundary) => {
        if (!boundary) return undefined;
        const top = probe("top");
        const bottom = probe("bottom");
        // Descending offsets keep both boundaries valid when they share a text node.
        if (boundary.before) boundary.before.parentNode!.insertBefore(bottom, boundary.before);
        else insert(boundary.end, bottom, "end");
        insert(boundary.start, top, "start");
        return { top, bottom };
      });
      if (guards.some((element, index) => rectValues(element).some((value, side) => value !== before[index][side]))
        || this.slide.scrollHeight !== scrollHeight) {
        throw new Error(`PPTX measurement probe changed layout in fragment ${fragmentId}`);
      }
      return pending.map(({ rects }, index) => {
        const pair = pairs[index];
        if (!pair) return empty[index]!;
        const top = this.relative(pair.top.getBoundingClientRect()).y;
        const end = this.relative(pair.bottom.getBoundingClientRect());
        const bottom = end.y + end.h;
        const count = textLines(rects).length;
        if (!count) throw new Error(`PPTX measurement probe found no glyph lines in fragment ${fragmentId}`);
        return { top, bottom, linePitchPx: (bottom - top) / count };
      });
    } finally {
      for (const cleanup of cleanups.reverse()) cleanup();
    }
  }

  paragraph(source: ParagraphSource, runs: MeasuredRun[], rects: DOMRect[]): MeasuredParagraph {
    const style = this.style(source.element);
    const align = style.textAlign === "start" ? "left" : style.textAlign === "end" ? "right" : style.textAlign;
    if (!["left", "right", "center", "justify"].includes(align)) {
      throw new Error(`Unsupported computed PPTX text-align: ${JSON.stringify(style.textAlign)}`);
    }
    const left = source.range && rects.length
      ? Math.min(...rects.map((rect) => rect.left)) - this.origin.left : this.contentBox(source.element).x;
    return { align: align as MeasuredParagraph["align"], level: 0, list: null,
      marginLeftPx: left, spaceBeforePx: 0, linePitchPx: 0, runs };
  }

  private pageNumber(): MeasuredPageNumber | null {
    const number = this.slide.getAttribute("data-peitho-page-number");
    if (number === null || !number.trim()) return null;
    const total = this.slide.getAttribute("data-peitho-page-total");
    const candidates: MeasuredPageNumber[] = [];
    for (const pseudo of ["::before", "::after"]) {
      const style = this.win.getComputedStyle(this.slide, pseudo);
      if (style.position !== "absolute" || !this.painted(this.slide) || style.display === "none"
        || ["hidden", "collapse"].includes(style.visibility) || Number(style.opacity) === 0) continue;
      if (this.style(this.slide).position === "static") continue;
      if ([style.transform, style.translate, style.rotate, style.scale]
        .some((value) => value && value !== "none")) continue;
      const values = [style.left, style.top, style.width, style.height];
      if (values.some((value) => !/^-?(?:\d+(?:\.\d*)?|\.\d+)px$/.test(value))) continue;
      const text = quotedContent(style.content);
      if (text === null || !hasNumericToken(text, number)
        || (total !== null && !hasNumericToken(text, total))) continue;
      const [left, top, width, height] = values.map((value) => px(value, "page number geometry"));
      const extras = SIDES.map((side) => px(style[`padding${side}`], "page number padding")
        + px(style[`border${side}Width`], "page number border"));
      const run = this.runStyle(this.slide, style);
      run.color = this.color(style.color, this.opacity(this.slide) * Number(style.opacity));
      candidates.push({
        text,
        rect: {
          x: px(this.style(this.slide).borderLeftWidth, "slide border-left")
            + left + px(style.marginLeft, "page number margin-left"),
          y: px(this.style(this.slide).borderTopWidth, "slide border-top")
            + top + px(style.marginTop, "page number margin-top"),
          w: width + (style.boxSizing === "border-box" ? 0 : extras[0] + extras[2]),
          h: height + (style.boxSizing === "border-box" ? 0 : extras[1] + extras[3])
        },
        style: run
      });
    }
    return candidates.length === 1 ? candidates[0] : null;
  }
}

function hasNumericToken(text: string, value: string): boolean {
  return /^\d+$/.test(value) && (text.match(/\d+/g)?.includes(value) ?? false);
}

/** CSS quoted strings only; unresolved counter()/attr()/url() cannot be measured. */
function quotedContent(content: string): string | null {
  let rest = content.trim();
  let result = "";
  if (!rest) return null;
  while (rest) {
    const match = rest.match(/^(["'])((?:\\[\s\S]|(?!\1)[^\\])*)\1/);
    if (!match) return null;
    result += match[2].replace(/\\([\da-f]{1,6})(?:\r\n|[\t\n\f\r ])?|\\(?:\r\n|[\n\r\f])|\\([\s\S])/gi,
      (_, hex: string | undefined, escaped: string | undefined) => hex
        ? String.fromCodePoint(Math.min(Number.parseInt(hex, 16) || 0xfffd, 0x10ffff)) : escaped ?? "");
    rest = rest.slice(match[0].length).trimStart();
  }
  return result;
}

/** CSS whitespace and explicit breaks, independent of DOM geometry. */
class RunBuilder {
  private readonly runs: MeasuredRun[] = [];
  private breaks = 0;
  private terminal: "text" | "br" | null = null;
  private space: Omit<MeasuredRun, "text" | "breakBefore"> | null = null;

  private push(text: string, style: MeasuredRunStyle, href: string | null): void {
    if (!text) return;
    if (this.space && this.runs.length && !this.breaks) this.runs.push({ ...this.space, text: " ", breakBefore: 0 });
    this.space = null;
    this.runs.push({ text, style, href, breakBefore: this.breaks });
    this.breaks = 0;
    this.terminal = null;
  }

  private collapse(text: string, style: MeasuredRunStyle, href: string | null): void {
    const collapsed = text.replace(/[\t\n\r\f ]+/g, " ");
    if (collapsed.startsWith(" ") && this.runs.length && !this.breaks) this.space = { style, href };
    this.push(collapsed.replace(/^ | $/g, ""), style, href);
    if (collapsed.endsWith(" ")) this.space = { style, href };
  }

  lineBreak(kind: "text" | "br"): void {
    this.breaks += 1;
    this.space = null;
    this.terminal = kind;
  }

  text(text: string, style: MeasuredRunStyle, href: string | null, collapse: string, code: boolean): void {
    if (code || ["preserve", "break-spaces", "preserve-breaks"].includes(collapse)) {
      text.split(/\r\n|[\n\r]/).forEach((part, index) => {
        if (index) this.lineBreak("text");
        if (collapse === "preserve-breaks" && !code) this.collapse(part, style, href);
        else this.push(part, style, href);
      });
    } else if (collapse === "preserve-spaces") this.push(text.replace(/\r\n|[\t\n\r\f]/g, " "), style, href);
    else this.collapse(text, style, href);
  }

  finish(style: () => MeasuredRunStyle, code: boolean): MeasuredRun[] {
    // One terminal br/pre newline is inert in Chrome, even in a syntax span.
    if (this.breaks && (this.terminal === "br" || (code && this.terminal === "text"))) this.breaks -= 1;
    if (this.breaks) this.runs.push({ text: "", style: style(), href: null, breakBefore: this.breaks });
    const merged: MeasuredRun[] = [];
    for (const run of this.runs) {
      const previous = merged.at(-1);
      if (previous && run.breakBefore === 0 && run.href === previous.href
        && JSON.stringify(run.style) === JSON.stringify(previous.style)) previous.text += run.text;
      else merged.push(run);
    }
    return merged;
  }
}

/** Structural traversal captures paragraph content before inserting any probes. */
class TextMeasurement {
  unpainted = false;
  readonly rangeGeometry = new Map<Range, RangeGeometry>();
  private readonly paragraphs: MeasuredParagraph[] = [];
  private readonly itemCounts = new Map<Element, number>();
  private readonly startedLists = new Set<Element>();
  private readonly pending: PendingParagraph[] = [];
  private root!: Element;
  constructor(private readonly measurement: Measurement, private readonly fragmentId: string, private readonly guards: Element[]) {}

  read(source: FragmentSource): MeasuredParagraph[] {
    for (const root of source.roots) {
      this.root = root;
      this.block(root);
    }
    for (const range of source.ranges) {
      const container = range.commonAncestorContainer;
      const element = container.nodeType === Node.ELEMENT_NODE ? container as Element : container.parentElement!;
      this.root = element;
      const nodes = Array.from(element.childNodes).filter((node) => range.intersectsNode(node));
      this.add({ element, nodes, range, code: false });
    }
    this.finish();
    return this.paragraphs;
  }

  cell(element: Element): MeasuredParagraph[] {
    this.add({ element, nodes: Array.from(element.childNodes), code: false }, false);
    const rect = this.measurement.rect(element);
    const style = this.measurement.style(element);
    this.pending.at(-1)!.origin = { x: rect.x + px(style.paddingLeft, "cell padding-left"),
      y: rect.y + px(style.paddingTop, "cell padding-top") };
    return [this.paragraphs.at(-1)!];
  }

  finish(): void {
    const boxes = this.measurement.measureLines(this.pending, this.guards, this.fragmentId);
    let previous: number | undefined;
    for (const [index, entry] of this.pending.entries()) {
      const { paragraph, origin, source } = entry;
      const { top, bottom, linePitchPx } = boxes[index];
      paragraph.linePitchPx = linePitchPx;
      paragraph.spaceBeforePx = top - (origin?.y ?? previous ?? 0);
      if (origin) paragraph.marginLeftPx -= origin.x;
      previous = origin ? undefined : bottom;
      if (source.range) Object.assign(this.rangeGeometry.get(source.range)!, { top, bottom });
    }
  }

  /** Apply the final fragment union after every probe has been removed. */
  place(origin: Pick<Rect, "x" | "y">): void {
    for (const [index, paragraph] of this.paragraphs.entries()) {
      paragraph.marginLeftPx -= origin.x;
      if (index === 0) paragraph.spaceBeforePx -= origin.y;
    }
  }

  private block(element: Element): void {
    if (element.closest(REVEAL_HIDDEN)) return;
    if (!this.measurement.painted(element)) this.unpainted = true;
    if (element.matches(PARAGRAPH)) {
      this.add({ element, nodes: Array.from(element.childNodes), code: element.matches("pre") });
      return;
    }
    const inline: Node[] = [];
    const flush = (): void => {
      if (!inline.length) return;
      // Formatting whitespace between blocks is not a DOM paragraph.
      if (inline.some((node) => node.nodeType === Node.ELEMENT_NODE || /\S/.test(node.nodeValue ?? ""))) {
        this.add({ element, nodes: inline.splice(0), code: false });
      } else inline.length = 0;
    };
    for (const node of element.childNodes) {
      if (node.nodeType === Node.COMMENT_NODE) continue;
      if (node.nodeType === Node.ELEMENT_NODE && ((node as Element).matches(BLOCK) || this.measurement.isBlock(node as Element))) {
        flush();
        if ((node as Element).matches("ol,ul") && element.matches("li") && !this.itemCounts.has(element)) {
          this.add({ element, nodes: [], code: false });
        }
        this.block(node as Element);
      } else inline.push(node);
    }
    flush();
    if (element.matches("li") && !this.itemCounts.has(element)) this.add({ element, nodes: [], code: false });
    else if (!element.matches(BLOCK) && element.childNodes.length === 0) this.add({ element, nodes: [], code: false });
  }

  private readRuns(source: ParagraphSource): { runs: MeasuredRun[]; rects: DOMRect[]; texts: Text[]; brs: Element[]; revealSkipped: boolean } {
    const builder = new RunBuilder();
    const rects: DOMRect[] = [];
    const shifted: DOMRect[] = [];
    const texts: Text[] = [];
    const brs: Element[] = [];
    let revealSkipped = false;
    const boundary = this.measurement.blockContainer(source.element);
    const style = (element: Element): MeasuredRunStyle => this.measurement.runStyle(element, undefined, boundary);
    const visit = (node: Node): void => {
      if (source.range && !source.range.intersectsNode(node)) return;
      const element = node.nodeType === Node.ELEMENT_NODE ? node as Element : node.parentElement!;
      if (element.closest(REVEAL_HIDDEN)) { revealSkipped = true; return; }
      if (node.nodeType === Node.ELEMENT_NODE) {
        if (element.matches("br")) {
          brs.push(element);
          builder.lineBreak("br");
          const range = element.ownerDocument.createRange();
          range.selectNode(element);
          rects.push(...Array.from(range.getClientRects()));
        }
        for (const child of element.childNodes) visit(child);
      } else if (node.nodeType === Node.TEXT_NODE) {
        if (!this.measurement.painted(element)) { this.unpainted = true; return; }
        if (node.nodeValue) texts.push(node as Text);
        const range = node.ownerDocument!.createRange();
        range.selectNodeContents(node);
        const runStyle = style(element);
        (runStyle.baselineShift === "none" ? rects : shifted).push(...Array.from(range.getClientRects()));
        builder.text(node.nodeValue ?? "", runStyle, element.closest("a[href]")?.getAttribute("href") ?? null,
          this.measurement.style(element).whiteSpaceCollapse, source.code);
      }
    };
    source.nodes.forEach(visit);
    if (!rects.length) rects.push(...shifted);
    return { runs: builder.finish(() => style(source.element), source.code), rects, texts, brs, revealSkipped };
  }

  private add(source: ParagraphSource, listOwnership = true): void {
    if (this.measurement.style(source.element).direction === "rtl") {
      throw new Error(`right-to-left text is not supported by pptx export yet: ${this.fragmentId}`);
    }
    const { runs, rects, texts, brs, revealSkipped } = this.readRuns(source);
    const paragraph = this.measurement.paragraph(source, runs, rects);
    if (source.range) this.rangeGeometry.set(source.range, {
      rects: revealSkipped ? rects : Array.from(source.range.getClientRects()), top: 0, bottom: 0
    });
    this.pending.push({ source, paragraph, rects, texts, brs });
    if (listOwnership) this.assignList(paragraph, source.element);
    this.paragraphs.push(paragraph);
  }

  private assignList(paragraph: MeasuredParagraph, element: Element): void {
    const item = this.closestWithinFragment(element, "li");
    const list = item?.parentElement;
    if (!item || !list?.matches("ol,ul") || (!this.root.contains(list) && item !== this.root)) return;
    const count = this.itemCounts.get(item) ?? 0;
    const ordered = list.matches("ol");
    const start = ordered && !this.startedLists.has(list)
      ? ordinal(item as HTMLLIElement, list as HTMLOListElement) : null;
    this.startedLists.add(list);
    let level = 0;
    for (let parent = item === this.root ? null : item.parentElement;
      parent && this.root.contains(parent); parent = parent.parentElement) {
      if (parent.matches("li")) level += 1;
      if (parent === this.root) break;
    }
    paragraph.level = level;
    paragraph.list = { ordered, start, continuation: count > 0,
      hangingPx: px(this.measurement.style(list).paddingInlineStart, "list padding-inline-start") };
    this.itemCounts.set(item, count + 1);
  }

  private closestWithinFragment(element: Element, selector: string): Element | null {
    for (let current: Element | null = element;
      current && this.root.contains(current); current = current.parentElement) {
      if (current.matches(selector)) return current;
      if (current === this.root) break;
    }
    return null;
  }
}

function ordinal(item: HTMLLIElement, list: HTMLOListElement): number {
  const items = Array.from(list.children).filter((element) => element.matches("li")) as HTMLLIElement[];
  const increment = list.reversed ? -1 : 1;
  let value = list.hasAttribute("start") ? list.start : list.reversed ? items.length : 1;
  for (const sibling of items) {
    if (sibling.hasAttribute("value")) value = sibling.value;
    if (sibling === item) return value;
    value += increment;
  }
  throw new Error("Unable to measure list ordinal: item is absent from its list");
}
