/**
 * DOM contract with render_pptx_measure_document
 *
 * - The built bundle is var PeithoPptxMeasure = (() => …)(). Task 7 embeds it
 *   inside its own bootstrap IIFE, then calls
 *   PeithoPptxMeasure.measurePptx(document, { timeoutMs }), which resolves to the
 *   JSON string. The document's own ready signal means only that announcement
 *   and reveal expansion are done and measurePptx may be called. This module
 *   does not mount or reveal slides; measurePptx itself waits for document load,
 *   fonts, and images.
 * - Capture entry points on the same scoped bundle (no window globals):
 *   PeithoPptxMeasure.isolatePptxRaster(document, {key, step, fragment}) -> string;
 *   PeithoPptxMeasure.restorePptxRaster(document) -> null;
 *   PeithoPptxMeasure.preparePptxBackground(document, {key, step}) -> string.
 *   CDP uses the callable document[Symbol.for("peitho.pptx.measure")] object:
 *   await api({timeoutMs}); api.isolateRaster({key,step,fragment});
 *   api.restoreRaster(); api.prepareBackground({key,step}). The existing callable
 *   measure shape is unchanged. Isolation JSON is {key,step,fragment,clip,rect,overflow};
 *   background JSON is {key,step,clip,diagnostics:[{key,step,slot,fragment,kind,detail?}]}.
 *   Optional detail is an English explanation for Task 11's note output.
 *   clip is {x,y,width,height} in document CSS pixels (including scroll offsets).
 *   Raster rect is the original, unsnapped measured fragment border-box union translated
 *   into those same document coordinates; PptxMeasurement keeps its original
 *   slide-relative rect. The PNG belongs at clip, which may differ from rect.
 *   clip unions the root border boxes, descendant element boxes and individual
 *   visible text ranges, excluding hidden descendants and reveal-hidden subtrees,
 *   then snaps outward to whole CSS pixels (floor x/y, ceil right/bottom) before
 *   intersecting the slide. No outsets from root decoration
 *   retained in the background are added. Keep rect for layout/root-decoration
 *   geometry; place the picture using clip minus the background page clip origin.
 *   An empty slide intersection or invalid bounds is a located PptxCaptureClipError.
 *   Diagnostics are deduplicated per (fragment, kind): gradient, shadow, image,
 *   border, radius, fill, generated, outline, filter, backdrop-filter,
 *   mix-blend-mode, list-image, page-number-decoration, clip-text, border-image,
 *   generated-decoration, joining-decoration. Empty generated boxes without paint get no diagnostic.
 *   Effect diagnostics apply to editable content, never rasters, and also
 *   say they are not carried to editable shape properties. Page-number decoration
 *   has null slot/fragment; other diagnostics name their content owner.
 *   overflow reports each raster root's rect, scrollWidth/Height, clientWidth/Height,
 *   and the union of descendant element/text-range rects (including direct root
 *   text), all geometry unsnapped in document CSS pixels. That union defines
 *   clip before outward snapping and slide intersection.
 * - A successful measurement records node identities, paint transfers from the
 *   actual BoxStyle/MeasuredDecoration/highlight/cell decisions, retained paint,
 *   and full slot/fragment rects. Capture never classifies or reads computed CSS.
 *   Forging data-peitho-pptx-measured cannot replace this private state.
 *   A missing/changed measured node is PptxCaptureDomError; unknown ownership is
 *   PptxCaptureOwnershipError. An ancestor underline mixing static layout text
 *   and editable content is also an ownership error: keeping it doubles the
 *   editable underline; hiding it erases the static underline. Generated-only
 *   text stays painted with generated-decoration reporting any omitted segment
 *   of its propagated underline/strike. Uncovered whitespace is not static layout
 *   text; joining-decoration reports its omitted underline/strike segment.
 *   Horizontal AND vertical rects stay exactly
 *   equal (non-finite values are changes), else PptxCaptureLayoutError names
 *   the page/slot/fragment. No in-flow nodes or text are removed or wrapped.
 * - Text is hidden with -webkit-text-fill-color, cleared shadow/stroke/decoration
 *   and text-emphasis paint. ListMarker.marker is a closed tagged object:
 *   {style:"disc"|"circle"|"square"|"decimal"|"lower-alpha"|"upper-alpha"|
 *   "lower-roman"|"upper-roman",color:MeasuredColor}, or {style:"none"}.
 *   The colour is ::marker's computed text fill with effective item/pseudo opacity.
 *   A supported style requires an li under ol/ul with display:list-item, no
 *   list-style-image, normal ::marker content, the built-in suffix and the item's
 *   own font, left alignment and list-style-position: outside.
 *   Numbered markers also require an HTML-derived ordinal in the style's
 *   range, without CSS list-item counter overrides. Others stay background-owned.
 *   Numbering is derived from style; there is no redundant ordered field.
 *   Level and indent stay structural. marginLeftPx is relative to the text body
 *   box (the slot frame, or the cell rect inset by padding); the marker starts
 *   at marginLeftPx - hangingPx from that box's left edge.
 *   One cached decision supplies wire and hide.
 *   Marker none always has start:null; a numbered segment starts/restarts after
 *   a background-owned/bullet item or style change at its actual browser ordinal. Continuation
 *   paragraphs never start numbering. Image markers stay with list-image notes.
 *   Other retained marker glyphs get generated notes, like authored ::marker text.
 *   Only those glyph-owning li elements hide text via color:transparent and
 *   text-fill:currentcolor, letting ::marker inherit a paintable fill and restore
 *   its measured color using the allowed color property. Pin their box paint and
 *   descendants' original color; before/after keep rules restore pseudo paint.
 *   A retained li paint value still containing currentcolor raises a located
 *   PptxMarkerPaintError rather than changing its pixels. A retained marker with
 *   a text stroke also fails: ::marker cannot restore its inherited stroke width
 *   independently of the item's hidden text. Other elements keep
 *   the normal fill-based hiding and preserve color/currentColor.
 *   Run color is computed -webkit-text-fill-color, resolving currentcolor.
 *   Text-clipped backgrounds stay as glyph pixels with clip-text diagnostics
 *   at every affected fragment, even for slot/layout-ancestor owners. Transparent
 *   foreground fill preserves this background glyph mask; solid child foreground
 *   is hidden here and recreated with its actual fill by the editable run.
 *   Every recorded generated ::before/::after gets an explicit rule restoring its
 *   measured text/box paint and visibility. Its private data-peitho-pptx-keep
 *   attribute, inline styles, and injected stylesheet (inner rule count and CSSOM) are
 *   explicitly registered guard mutations; other attribute changes are errors.
 *   Inline highlight owners must belong to the fragment or inline slot container;
 *   layout ancestors never supply highlights. Non-text SVG/canvas/video/embedded
 *   elements and form controls inside editable text fail with a located
 *   PptxUnsupportedContentError, rather than disappear. Color emoji need Chrome
 *   verification; text fill alone is not evidence that a color-font glyph hid.
 * - Raster isolation is reversible and paint-only. It hides other content and
 *   excludes the fragment's own box paint (shape-owned and background-owned),
 *   including border images, while keeping root compositing effects (filter,
 *   backdrop-filter, mix-blend-mode) and raster descendants. A single root's generated content stays
 *   in the background; interior generated content stays in the raster. Multi-root
 *   groups carry their root box/generated paint in the raster too, since their
 *   wire BoxStyle is empty. Restyling is scoped to this page, its containing boxes, and overlapping
 *   outside elements. Every restyled element/pseudo disables transitions with
 *   !important, including restore; authored animation stays unchanged. Restore
 *   restores authored styles except that transitions remain disabled.
 *   The CDP caller captures its clip at scale
 *   factor 2 with a transparent canvas before restoreRaster(). Each page's
 *   rasters must complete isolation/capture/restore before prepareBackground().
 *   Background preparation is terminal for the DOCUMENT, even on mutation/guard
 *   failure: measure/isolate/restore subsequently throw PptxCaptureStateError.
 *   All needed rasters across pages therefore precede any background preparation.
 *   Further pages may prepare backgrounds, once each; discard the document last.
 *   Capture/state failures never publish a partial result. Reveal-hidden subtrees
 *   stay under stepState's control; only the selected background page is changed.
 * - Document-load, font, and image readiness each use timeoutMs (default 30000).
 *   Wait for readyState === "complete" (window load), including stylesheets and
 *   their @imports, before forcing layout and reading fonts.ready. Measured slide
 *   images are made eager before waiting. fonts.ready also resolves when a face
 *   failed; Task 9's actual-font probe detects fallback.
 * - script#peitho-pptx-pages contains the ordered Rust JSON array of
 *   {key, step, slots: [{name, empty}]}. slots is in layout declaration order.
 *   empty means ordinary rendering deleted the slot because its retained IR
 *   has no fragments; reveal-hidden fragments do not make a slot empty.
 *   Empty slots have NO DOM element and report a null frame and no fragments.
 *   A DOM root for an empty slot, a missing root for any other declared slot,
 *   an undeclared root, or a duplicate slot declaration is an error.
 *   Match each record to section.peitho-slide[data-slide-key][data-peitho-step];
 *   both final pages and step copies carry their actual step, including zero.
 *   --peitho-canvas-width/height on documentElement are logical CSS-pixel lengths.
 *   Measurement pages are unscaled; viewport fitting and PDF resolution do not apply.
 * - data-peitho-slot="name" and data-peitho-accepts="inline|blocks|text|list|code|image"
 *   mark the remaining slot elements. Returned slots follow Rust record order,
 *   including deleted slots, rather than DOM discovery order. Multiple roots
 *   (e.g. existing code-slot pre/figure siblings) may share a slot; their content-box
 *   union is its frame. No extra wrapper is needed. MeasuredSlot.frame is the
 *   content box of the slot element, or of its nearest ancestor that generates a
 *   box with positive content extent. For text-accepting slots (all accepts except
 *   image), also skip content-sized candidates. Inline frames start at the block
 *   ancestor. The slide root is the last resort and is never content-sized for
 *   this purpose.
 * - data-peitho-frag="slot:n" identifies element roots. Joined lists annotate
 *   their top-level li roots, sharing an ID across one fragment's items; nested
 *   items belong to that root. Footnotes annotate the existing .peitho-footnotes
 *   wrapper. Other multi-root fragments share an ID too. A slot element may
 *   also be a fragment root: data-peitho-slot and data-peitho-frag may coexist.
 * - Inline slots ALWAYS use boundary comments, even for one fragment; never put
 *   data-peitho-frag on the inline slot element or its descendants.
 *   <!--peitho-frag slot:n--> starts a range. The next boundary
 *   ends it; <!--peitho-frag--> ends a range without starting another. Put joining
 *   whitespace outside these ranges. The slot's end also closes the last range.
 * - A table fragment's data-peitho-frag must be on the table element itself.
 *   A picture fragment's root contains exactly one img (or is that img); src is
 *   read as an attribute. Rust marks capture-only roots (math, cards, SVG/WebP)
 *   with data-peitho-pptx-raster on the element carrying data-peitho-frag.
 *   The page alone classifies CSS clips and non-tiling tables for raster capture.
 *   A native table's fragment rect is the union of its cell rects: the grid whose
 *   edges centre the DrawingML borders. A collapsed table's border box may extend
 *   by half the widest outer cell border on each side (plus the shared tolerance).
 *   Separate tables still require cells to tile the whole table box. Capture
 *   records DOM border boxes privately and also guards this same native grid;
 *   transferred cell border colours hide the entire stroke, including its outsets.
 *   Filename-required captures are annotated by Rust; no actual-font resolution happens here.
 * - Existing pre/code, .code-title, table, list, blockquote and footnote markup
 *   supplies paragraph boundaries. Nested tables flatten in row/cell order. Only
 *   stepState.ts's data-reveal-hidden subtree is intentionally excluded. Unexpected
 *   CSS hiding leaves an incomplete (zero-extent) fragment for Rust to reject.
 * - Slot-frame sizing temporarily inserts an in-flow block span as wide as the
 *   slide root's content box, with zero height/margins/padding/border. Growth of
 *   the candidate's content-box width makes a text-accepting slot use its parent.
 *   The slide root and table cells are never probed. Remove the span before the
 *   guard's post-read comparison: this guard observes persistent layout changes,
 *   not the transient effects of the width probe. Cache decisions per candidate.
 *   Paragraph margins always report their block container's measured content
 *   edges. softWrapped compares the paragraph's distinct Range line positions
 *   with one plus the runs' breakBefore total; uncertain geometry reports true.
 *   Measurement also temporarily inserts zero-size, position:absolute spans, then
 *   removes them without changing text nodes. Layout scripts may observe these
 *   transient mutations. An inline START probe reads T; a block START probe reads B.
 *   T is the top of the START probes' line. B is the bottom
 *   of that line when in-flow content precedes the probes on it, otherwise that
 *   line's top (B == T). Either the first glyph shares the probes' line (start = T)
 *   or it is on the next line, whose top is B (start = B). Prefer the first
 *   ordinary glyph, otherwise the DOM-first glyph. For a Range with B - T > 0.5
 *   whose DOM-first glyph is excluded, an ordinary glyph must cross-check its
 *   membership: both midpoints must agree on m < B. No ordinary glyph or any
 *   disagreement is a named shifted-inline ambiguity error. When B - T <= 0.5,
 *   start remains T.
 *   For its midpoint m, start = (m < B || B - T <= 0.5) ? T : B.
 *   Glyphs choose line membership, never positions. The block END probe reads
 *   the last line's bottom. Probes add no wrap opportunities. They sit at the
 *   segment edges of the container directly holding inline content: block-level
 *   children are descended into uniformly, even under pre, p, headings or cells.
 *   Range probes sit inside boundary comments. They never enter inline descendants;
 *   this also measures blank final lines. Nested Range markers are rejected.
 *   A Range spanning multiple lines is rejected only if it starts mid-line:
 *   midLine = (B - T > 0.5) && (m < B).
 *   Ordinary glyph groups count lines; displaced/atomic glyphs add groups only
 *   outside all ordinary groups' vertical spans. Unrendered probes, direct
 *   flex/grid text, columns on the container/ancestors below the slide root,
 *   and inverted extents are errors.
 *   Probes may break kerning across inline-slot edges and shift glyphs horizontally
 *   (Chrome 158: AAAA followed by a space). Guard only vertical structure: content
 *   rect count (ignoring zero-size probe rects), each rect's top/height, root top/height
 *   and slide scrollHeight must remain exactly unchanged. Horizontal geometry uses
 *   the glyph rects captured before insertion.
 *   Only cell-origin subtraction rounds negative offsets above -1/32px to zero
 *   (computed padding 8.8px vs layout 8.796875px).
 * - A page-number candidate is a measurable root ::before/::after that uses
 *   data-peitho-page-number exactly once. Synchronously swap that attribute for
 *   a sentinel absent from the original content, read fresh computed content,
 *   and restore it before any geometry read. Capture's transition suppression
 *   spans the swap and a restored-layout flush, then restores the cascade.
 *   The sentinel identifies the exact
 *   {prefix, number, suffix}; data-peitho-page-total stays literal text. Missing
 *   or repeated sentinels and unresolved content mean null. Exactly one candidate
 *   is reported; zero or two means null. Only absolute, untransformed block-flow pseudos with supported
 *   ltr text alignment, used-px left/top/width/height and quoted-string content
 *   are supported. They use
 *   the padding edge of a root that establishes an absolute containing block
 *   through positioning or a transform, including margins, border/padding and
 *   box-sizing, returning only the content box. Alignment and line pitch come
 *   from the pseudo's computed text style using the paragraph helpers.
 *   Each page also carries the root's computed run style, line pitch and alignment.
 *   Never remove page-number/total attributes. A null measurement
 *   leaves the number fully painted, including an in-flow number. Otherwise hide
 *   exactly the recorded pseudo; if it owns box decoration, retain that box, hide
 *   only its text, and emit page-number-decoration. Other root pseudos stay.
 * - The returned Promise<string> is the complete JSON payload. Success sets
 *   data-peitho-pptx-measured="true"; failure rejects and sets the first specific
 *   data-peitho-pptx-measure-error. Task 7's data-peitho-pptx-error is also terminal.
 */
import type { PptxMeasurement } from "../../../bindings/PptxMeasurement";
import type { MeasuredPage } from "../../../bindings/MeasuredPage";
import type { MeasuredSlot } from "../../../bindings/MeasuredSlot";
import type { MeasuredFragment } from "../../../bindings/MeasuredFragment";
import type { TableRasterReason } from "../../../bindings/TableRasterReason";
import type { MeasuredContent } from "../../../bindings/MeasuredContent";
import type { MeasuredParagraph } from "../../../bindings/MeasuredParagraph";
import type { ListMarkerKind } from "../../../bindings/ListMarkerKind";
import type { MeasuredRun } from "../../../bindings/MeasuredRun";
import type { MeasuredRunStyle } from "../../../bindings/MeasuredRunStyle";
import type { MeasuredColor } from "../../../bindings/MeasuredColor";
import type { MeasuredBorder } from "../../../bindings/MeasuredBorder";
import type { MeasuredDecoration } from "../../../bindings/MeasuredDecoration";
import type { MeasuredPageNumber } from "../../../bindings/MeasuredPageNumber";
import type { BoxStyle } from "../../../bindings/BoxStyle";
import type { Rect } from "../../../bindings/Rect";
import { waitForImages } from "./imagesReady";
import { guardMeasurementProbes, measureLineBoxes, hasDisplacedInlineAncestor, textLineGeometry } from "./pptxLineBoxes";
import type { LineBox, ParagraphSource } from "./pptxLineBoxes";
import { beginPptxMeasurement, completePptxMeasurement, failPptxMeasurement, recordCaptureGuard, withoutPptxTransitions,
  ERROR, REVEAL_HIDDEN, CAPTURE_KEEP } from "./pptxCapture";
import type { RecordedPage, RecordedElement, RecordedPaint, RecordedPseudo, RecordedFragment, PaintProperty, PptxDecorationDiagnostic } from "./pptxCapture";
export { preparePptxBackground, isolatePptxRaster, restorePptxRaster } from "./pptxCapture";
export type { PptxPageIdentity, PptxRasterIdentity, PptxCaptureClip,
  PptxBackgroundPreparation, PptxRasterPreparation, PptxDecorationDiagnostic } from "./pptxCapture";

const MEASURED = "data-peitho-pptx-measured";
const PARAGRAPH = "p,h1,h2,h3,h4,h5,h6,pre,figcaption,td,th";
const BLOCK = `${PARAGRAPH},ul,ol,li,blockquote,table,thead,tbody,tfoot,tr,div,figure`;
// Chrome 158 reports padding as 8.8px while layout uses 8.796875px (1/64px).
// Only cell-origin subtraction tolerates this computed-style rounding.
const CELL_PADDING_ROUNDING_PX = 1 / 32;
// Shared with Rust TEXT_END_TOLERANCE_PX: one Chrome layout unit.
const GEOMETRY_TOLERANCE_PX = 1 / 64;
const SIDES = ["Left", "Top", "Right", "Bottom"] as const;
type PageRecord = Pick<MeasuredPage, "key" | "step"> & {
  slots: Array<{ name: string; empty: boolean }>;
};
type FragmentSource = { id: string; roots: Element[]; ranges: Range[] };
type PendingParagraph = {
  source: ParagraphSource; paragraph: MeasuredParagraph; rects: DOMRect[]; excludedRects: DOMRect[];
  glyphs: DOMRect[]; cellTop?: number; body?: Rect;
};
type RangeGeometry = { rects: DOMRect[]; top: number; bottom: number };

/** Slot-frame heuristic; the caller's guard observes only changes left after removal. */
function isContentSized(container: Element, actual: Rect, probeWidth: number,
  contentBox: (element: Element) => Rect, cache: WeakMap<Element, boolean>): boolean {
  let contentSized = cache.get(container);
  if (contentSized === undefined) {
    const probe = container.ownerDocument.createElement("span");
    probe.setAttribute("data-peitho-measure-probe", "slot-frame");
    probe.style.setProperty("all", "initial", "important");
    for (const [property, value] of Object.entries({ position: "static", display: "block",
      width: `${probeWidth}px`, height: "0px", margin: "0px", padding: "0px", border: "0px",
      visibility: "hidden", overflow: "hidden" })) probe.style.setProperty(property, value, "important");
    container.append(probe);
    try {
      contentSized = contentBox(container).w > actual.w;
      cache.set(container, contentSized);
    } finally {
      probe.remove();
    }
  }
  return contentSized;
}

class MeasurementError extends Error {}
class PptxMarkerPaintError extends MeasurementError {
  constructor(context: string, detail: string) {
    super(`PptxMarkerPaintError: ${context}: ${detail}`);
    this.name = "PptxMarkerPaintError";
  }
}
class PptxUnsupportedContentError extends MeasurementError {
  constructor(context: string, tag: string) {
    super(`PptxUnsupportedContentError: ${context}: non-text ${tag} inside editable text`);
    this.name = "PptxUnsupportedContentError";
  }
}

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
    const capturePages = beginPptxMeasurement(doc);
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
    if (doc.readyState !== "complete") await waitForPptxDocument(doc, win, timeoutMs, cleanups);
    // Force layout before fonts.ready so parsed content initiates its font loads.
    doc.documentElement.getBoundingClientRect();
    await Promise.all([
      waitForPptxFonts(doc, win, timeoutMs, cleanups),
      ...slides.map((slide) => waitForImages(slide, cleanups, {
        errorMessage: (src) => `Unable to load image ${src}`,
        timeout: { ms: timeoutMs, errorMessage: (src) => `Image ${src} timed out after ${timeoutMs}ms` }
      }))
    ]);
    const measurement = new Measurement(doc, win, capturePages).read();
    const error = terminalError(doc);
    if (error !== null) throw new Error(error);
    const json = JSON.stringify(measurement);
    doc.documentElement.setAttribute(MEASURED, "true");
    completePptxMeasurement(doc);
    return json;
  } catch (error) {
    failPptxMeasurement(doc);
    if (!doc.documentElement.hasAttribute(ERROR)) doc.documentElement.setAttribute(ERROR, message(error));
    throw error;
  } finally {
    for (const cleanup of cleanups) cleanup();
  }
}

function waitForPptxDocument(
  doc: Document,
  win: Window,
  timeoutMs: number,
  cleanups: Array<() => void>
): Promise<void> {
  return new Promise((resolve, reject) => {
    let timer: number | undefined;
    const cleanup = (): void => {
      win.clearTimeout(timer);
      win.removeEventListener("load", loaded);
    };
    const loaded = (): void => {
      if (doc.readyState !== "complete") return;
      cleanup();
      resolve();
    };
    cleanups.push(cleanup);
    timer = win.setTimeout(() => {
      cleanup();
      reject(new Error("PPTX measurement timed out waiting for the document to finish loading"));
    }, timeoutMs);
    win.addEventListener("load", loaded);
    loaded();
  });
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
    throw new Error(`Malformed fragment comment: ${JSON.stringify(comment.data)}`);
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

function union(rects: readonly Rect[]): Rect | null {
  if (!rects.length) return null;
  const x = Math.min(...rects.map((rect) => rect.x));
  const y = Math.min(...rects.map((rect) => rect.y));
  return {
    x, y, w: Math.max(...rects.map((rect) => rect.x + rect.w)) - x,
    h: Math.max(...rects.map((rect) => rect.y + rect.h)) - y
  };
}

class Measurement {
  private readonly slotContentSized = new WeakMap<Element, boolean>();
  private readonly styles = new Map<Element, CSSStyleDeclaration>();
  private readonly colors = new Map<string, MeasuredColor>();
  private readonly normalLineHeights = new Map<string, number>();
  private readonly collectedFragments = new Set<Node>();
  private readonly boxes = new Map<Element, BoxStyle>();
  private readonly pseudoStyles = new Map<Element, Map<string, CSSStyleDeclaration>>();
  private readonly listMarkers = new Map<Element, RecordedElement["marker"]>();
  private readonly defaultCounterStyles = new Map<string, boolean>();
  private transfers = new Map<Element, Set<PaintProperty>>();
  private capturePage!: RecordedPage;
  private captureSlot = "";
  private textDecorators = new Set<Element>();
  private readonly runPaint = new WeakMap<MeasuredRunStyle, { highlight?: Element; decorators: Element[]; clipText: boolean }>();
  private readonly clipTextFragments = new WeakSet<MeasuredFragment>();
  private fragmentClipsText = false;
  private pendingCaptures: Array<{ source: FragmentSource; measured: MeasuredFragment; slot: string }> = [];
  private colorContext?: CanvasRenderingContext2D;
  private slide!: Element;
  private origin!: DOMRect;
  private context = "PPTX";

  constructor(private readonly doc: Document, private readonly win: Window, private readonly capturePages: RecordedPage[]) {}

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
      || !Number.isSafeInteger(record.step) || record.step < 0
      || !Array.isArray(record.slots) || record.slots.some((slot: unknown) => {
        if (!slot || typeof slot !== "object") return true;
        const declaration = slot as { name?: unknown; empty?: unknown };
        return typeof declaration.name !== "string" || !declaration.name.trim()
          || typeof declaration.empty !== "boolean";
      }))) {
      throw new Error("Invalid Rust PPTX page records: expected an array of "
        + "{key: string, step: non-negative safe integer, slots: [{name: string, empty: boolean}]}");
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
        throw new Error(`expected one slide section, found ${matches.length}`);
      }
      this.slide = matches[0];
      this.origin = this.slide.getBoundingClientRect();
      this.capturePage = { key: record.key, step: record.step, slide: this.slide, fragments: [], guards: [], textDecorators: [],
        pageNumber: null, diagnostics: [], isolation: [], outside: [], ancestors: [],
        mutations: this.capturePages[0]?.mutations ?? new Map(), styleNodes: new Map(), keeps: new Map(), tag: `p${this.capturePages.length}`,
        backgroundPrepared: false, clip: {
          x: this.origin.left + this.win.scrollX, y: this.origin.top + this.win.scrollY,
          width: this.origin.width, height: this.origin.height
        } };
      this.capturePages.push(this.capturePage);
      this.transfers = new Map();
      this.textDecorators = new Set();
      this.pendingCaptures = [];
      this.collectedFragments.clear();
      const slots = new Map<string, Element[]>();
      for (const element of this.slide.querySelectorAll("[data-peitho-slot]")) {
        const name = element.getAttribute("data-peitho-slot")!;
        const roots = slots.get(name) ?? [];
        roots.push(element);
        slots.set(name, roots);
      }
      const declared = new Set<string>();
      const measuredSlots = record.slots.map(({ name, empty }) => this.within(`slot ${name}`, () => {
        if (declared.has(name)) throw new Error("duplicate Rust slot declaration");
        declared.add(name);
        const roots = slots.get(name) ?? [];
        if (empty) {
          if (roots.length) throw new Error("empty slot must have no DOM element");
          return { name, frame: null, fragments: [] };
        }
        if (!roots.length) throw new Error("missing DOM element for nonempty slot");
        return roots;
      }));
      for (const name of slots.keys()) {
        if (!declared.has(name)) this.within(`slot ${name}`, () => { throw new Error("undeclared slot DOM element"); });
      }
      const orderedSlots = measuredSlots.map((slot, index) => Array.isArray(slot)
        ? this.slot(record.slots[index].name, slot) : slot);
      this.checkFragmentsCollected();
      // A single inline slot can belong to several fragment Ranges. Finish all
      // run/decoration decisions before recording its shared-node paint actions.
      for (const { source, measured, slot } of this.pendingCaptures) {
        this.captureSlot = slot;
        this.recordFragmentCapture(source, measured);
      }
      this.recordTextDecorators();
      const pageNumber = this.pageNumber();
      const rootStyle = { style: this.runStyle(this.slide), linePitchPx: this.lineHeight(this.slide),
        align: this.textAlign(this.style(this.slide), true) };
      // Fragment guards run first so a changed fragment carries its full identity.
      for (const [index, slot] of measuredSlots.entries()) {
        if (Array.isArray(slot)) for (const root of slot) recordCaptureGuard(this.capturePage,
          `PPTX page ${record.key} step ${record.step} slot ${record.slots[index].name}`, root);
      }
      recordCaptureGuard(this.capturePage, `PPTX page ${record.key} step ${record.step}`, this.slide);
      this.recordIsolation();
      return { key: record.key, step: record.step, slots: orderedSlots, pageNumber, rootStyle };
    });
  }

  private checkFragmentsCollected(): void {
    const walker = this.doc.createTreeWalker(this.slide, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
    let current: Node | null = this.slide;
    while (current) {
      const element = current.nodeType === Node.ELEMENT_NODE ? current as Element : current.parentElement;
      const annotation = current.nodeType === Node.COMMENT_NODE
        ? fragmentMarker(current as Comment) !== null : element?.hasAttribute("data-peitho-frag");
      if (current.nodeType === Node.ELEMENT_NODE && !element?.closest(REVEAL_HIDDEN)
        && element?.hasAttribute("data-peitho-pptx-raster") && !element.hasAttribute("data-peitho-frag")) {
        const fail = (): never => {
          throw new Error("data-peitho-pptx-raster must be on the element carrying data-peitho-frag");
        };
        const fragment = element.closest("[data-peitho-frag]")?.getAttribute("data-peitho-frag");
        const slot = element.closest("[data-peitho-slot]")?.getAttribute("data-peitho-slot");
        const check = (): void => { if (fragment == null) fail(); else this.within(`fragment ${fragment}`, fail); };
        if (slot == null) check(); else this.within(`slot ${slot}`, check);
      }
      if (annotation && !element?.closest(REVEAL_HIDDEN) && !this.collectedFragments.has(current)) {
        throw new Error(`Uncollected fragment: ${current.nodeType === Node.COMMENT_NODE
          ? (current as Comment).data : element?.getAttribute("data-peitho-frag")}`);
      }
      current = walker.nextNode();
    }
  }

  private slot(name: string, roots: Element[]): MeasuredSlot {
    return this.within(`slot ${name}`, () => {
      this.captureSlot = name;
      const accepts = roots[0].getAttribute("data-peitho-accepts");
      if (!accepts || roots.some((root) => root.getAttribute("data-peitho-accepts") !== accepts)) {
        throw new Error("missing or inconsistent data-peitho-accepts");
      }
      if (!["inline", "blocks", "text", "list", "code", "image"].includes(accepts)) {
        throw new Error(`unsupported data-peitho-accepts ${JSON.stringify(accepts)}`);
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
          this.within(`fragment ${id}`, () => {
            // This walker visits descendants too; reject nested markers so Range context is always the slot root.
            if (boundary!.parentNode !== root || (end && end.parentNode !== root)) {
              throw new Error("Range fragment boundaries must be direct children of the slot element");
            }
            const range = this.doc.createRange();
            range.setStartAfter(boundary!);
            if (end) range.setEndBefore(end);
            else range.setEnd(root, root.childNodes.length);
            source(id!).ranges.push(range);
          });
        };
        while (current) {
          if (current.nodeType === Node.ELEMENT_NODE) {
            const element = current as Element;
            const fragmentId = element.getAttribute("data-peitho-frag");
            if (!element.closest(REVEAL_HIDDEN)) {
              const collect = (): void => {
                if (fragmentId === null) return;
                if (accepts === "inline") {
                  throw new Error("inline slots require boundary comments instead of data-peitho-frag");
                }
                this.collectedFragments.add(element);
                const ancestors = source(fragmentId).roots;
                if (!ancestors.some((ancestor) => ancestor.contains(element))) ancestors.push(element);
              };
              const owner = element.closest("[data-peitho-frag]")?.getAttribute("data-peitho-frag");
              if (owner != null) this.within(`fragment ${owner}`, collect);
              else collect();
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
        if (accepts === "inline" && boundary === null && root.textContent?.trim()
          && !root.closest(REVEAL_HIDDEN)) {
          throw new Error("inline slots require boundary comments for fragment content");
        }
      }
      const imageSlot = accepts === "image";
      const frame = union(roots.map((root) => this.slotFrame(root, accepts === "inline", imageSlot)));
      if (frame === null) throw new Error("Slot has no DOM frame roots");
      const fragments = Array.from(sources.values(), (fragment) => this.fragment(fragment, imageSlot, frame));
      return { name, frame, fragments };
    });
  }

  rect(element: Element): Rect {
    return this.relative(element.getBoundingClientRect());
  }

  private relative(rect: DOMRect, origin = this.origin): Rect {
    const values = [rect.left, rect.top, rect.width, rect.height];
    if (values.some((value) => !Number.isFinite(value))) throw new Error("Non-finite DOM rectangle");
    return { x: rect.left - origin.left, y: rect.top - origin.top, w: rect.width, h: rect.height };
  }

  private generatesBox(element: Element): boolean {
    if (["contents", "none"].includes(this.style(element).display) || !element.getClientRects().length) return false;
    const rect = this.rect(element);
    return rect.w > 0 && rect.h > 0;
  }

  /**
   * Text-frame heuristic with a definite slide-wide probe. An intrinsic-minimum
   * track item (1fr, or flex: 1 with min-width: auto) can grow under the probe and
   * climb to its container. A content-sized candidate's max-width is not kept as
   * the frame width. These limits affect placeholder editing room only: signed
   * paragraph margins and shape extension preserve rendered text positions.
   * With max-width on a content-sized wrapper, the frame can differ between
   * slides of one layout depending on whether the text reaches the maximum.
   * Rendering stays exact; such slides carry a per-slide a:xfrm.
   */
  private slotFrame(element: Element, inline: boolean, imageSlot: boolean): Rect {
    const guards: Element[] = [];
    for (let ancestor: Element | null = element; ancestor && this.slide.contains(ancestor); ancestor = ancestor.parentElement) {
      guards.push(ancestor);
      if (ancestor === this.slide) break;
    }
    const range = this.doc.createRange();
    range.selectNodeContents(element);
    return guardMeasurementProbes([range], guards, { slide: this.slide, inlineSlot: inline }, () => {
      // Inline slots start at their block ancestor. Text-accepting slots also
      // skip content-sized candidates, stopping at the slide.
      let candidate = inline ? element.parentElement : element;
      while (candidate && this.slide.contains(candidate)) {
        if (this.generatesBox(candidate) && (!inline || !this.style(candidate).display.startsWith("inline"))) {
          const frame = this.contentBox(candidate);
          if (frame.w > 0 && frame.h > 0 && (candidate === this.slide || imageSlot
            || this.style(candidate).display === "table-cell"
            || !isContentSized(candidate, frame, this.contentBox(this.slide).w,
              (element) => this.contentBox(element), this.slotContentSized))) return frame;
        }
        if (candidate === this.slide) break;
        candidate = candidate.parentElement;
      }
      throw new Error("Slot has no frame ancestor inside its slide");
    });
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

  private fragment(source: FragmentSource, imageSlot: boolean, body: Rect): MeasuredFragment {
    return this.within(`fragment ${source.id}`, () => {
      this.fragmentClipsText = false;
      const guards = source.roots.length ? source.roots : Array.from(new Set(source.ranges.map((range) => {
        const node = range.commonAncestorContainer;
        const element = node.nodeType === Node.ELEMENT_NODE ? node as Element : node.parentElement!;
        return element.closest("[data-peitho-slot]")!;
      })));
      const walker = new TextMeasurement(this, guards, source, body);
      const first = source.roots[0] ?? source.ranges[0]?.startContainer as Element;
      const element = first.nodeType === Node.ELEMENT_NODE ? first as Element : first.parentElement!;
      const raster = source.roots.some((root) => root.hasAttribute("data-peitho-pptx-raster"));
      if (!raster && source.roots.some((root) =>
        (root.matches("table") && source.roots.length !== 1)
        || (root.querySelector("table") && !root.matches("table,li,blockquote,.peitho-footnotes")))) {
        throw new Error("table fragment root must be the table element itself");
      }
      const images = source.roots.flatMap((root) => root.matches("img")
        ? [root] : Array.from(root.querySelectorAll("img")));
      if (imageSlot && !raster && !images.length) {
        throw new Error("picture fragment root must contain exactly one img");
      }
      let content: MeasuredContent;
      let nativeRect: Rect | undefined;
      if (raster) content = { kind: "raster" };
      else if (source.roots.length === 1 && element.matches("table")) {
        const table = element as HTMLTableElement;
        const grid = this.tableGrid(table);
        const tableReason = this.tableRasterReason(table, grid);
        content = tableReason === null ? this.table(table, walker) : { kind: "raster", tableReason };
        if (tableReason === null && grid !== null) nativeRect = grid;
      } else if (images.length) {
        if (!source.roots.every((root) => root.matches("img") || root.querySelector("img"))) {
          throw new Error("picture fragment roots must contain exactly one img");
        }
        if (images.length !== 1) {
          throw new Error(`expected exactly one picture img, found ${images.length}`);
        }
        const src = images[0].getAttribute("src");
        if (src === null) throw new Error("picture img is missing src");
        const picture = this.picture(images[0] as HTMLImageElement);
        if (picture === null) content = { kind: "raster" };
        else {
          nativeRect = picture.rect;
          content = { kind: "picture", src, opacity: this.opacity(images[0]), crop: picture.crop,
            cornerRadius: { px: picture.radius } };
        }
      } else {
        content = { kind: "text", paragraphs: walker.read(source), textEndPx: 0 };
      }
      const rects = source.roots.filter((root) => this.generatesBox(root)).map((root) => this.rect(root));
      for (const range of source.ranges) {
        const geometry = walker.rangeGeometry.get(range)!;
        const boxes = geometry.rects;
        const bounds = union(boxes.map((rect) => this.relative(rect)));
        if (bounds === null) continue;
        rects.push(boxes.some((rect) => rect.height > 0)
          ? { ...bounds, y: geometry.top, h: geometry.bottom - geometry.top }
          : bounds);
      }
      const bounds = union(rects);
      const hidden = walker.unpainted || source.roots.some((root) => !this.painted(root));
      const painted = nativeRect ?? bounds;
      const rect = hidden || painted === null || painted.w <= 0 || painted.h <= 0 ? null : painted;
      if (content.kind === "text") {
        if (rect === null) content.paragraphs = [];
        else content.textEndPx = walker.place(rect);
      }
      const box = rect === null || source.ranges.length || source.roots.length !== 1 ? this.emptyBox() : this.box(element);
      // An image's own box paint stays in the background at its original border
      // box. It must never acquire the replaced content's smaller shape geometry.
      if (rect !== null && images.length && (!raster || imageSlot)) box.ownership = "background";
      const measured: MeasuredFragment = {
        id: source.id, rect,
        box,
        content, decorations: rect === null || content.kind === "raster" || images.length ? [] : this.decorations(source)
      };
      if (this.fragmentClipsText) this.clipTextFragments.add(measured);
      if (source.roots.length === 1) {
        // This is the very BoxStyle serialized for Rust, not another predicate.
        if (measured.box.ownership === "shape") {
          if (measured.box.fill) this.transfer(element, "background-color");
          if (measured.box.border) this.transfer(element, ...SIDES.map((side) =>
            `border-${side.toLowerCase()}-color` as PaintProperty));
        }
      }
      this.pendingCaptures.push({ source, measured, slot: this.captureSlot });
      return measured;
    });
  }

  private transfer(element: Element, ...properties: PaintProperty[]): void {
    let decision = this.transfers.get(element);
    if (!decision) this.transfers.set(element, decision = new Set());
    properties.forEach((property) => decision.add(property));
  }

  recordRunStyle(style: MeasuredRunStyle): void {
    const paint = this.runPaint.get(style);
    if (paint?.highlight) this.transfer(paint.highlight, "background-color");
    paint?.decorators.forEach((element) => this.textDecorators.add(element));
    this.fragmentClipsText ||= paint?.clipText ?? false;
  }

  private pseudoStyle(element: Element, selector: string): CSSStyleDeclaration {
    let entries = this.pseudoStyles.get(element);
    if (!entries) this.pseudoStyles.set(element, entries = new Map());
    let style = entries.get(selector);
    if (!style) entries.set(selector, style = this.win.getComputedStyle(element, selector));
    return style;
  }

  private pseudo(element: Element, selector: RecordedPseudo["selector"], marker = false): RecordedPseudo | null {
    const style = this.pseudoStyle(element, selector);
    if (!marker && (!style.content || ["none", "normal"].includes(style.content) || style.display === "none")) return null;
    const value = (property: string, fallback: string): string => style.getPropertyValue(property) || fallback;
    const decoration = style.backgroundImage !== "none" || style.boxShadow !== "none"
      || (!!style.borderImageSource && style.borderImageSource !== "none")
      || this.color(style.backgroundColor).a > 0
      || (style.outlineStyle && !["none", "hidden"].includes(style.outlineStyle)
        && px(style.outlineWidth, "pseudo outline width") > 0 && this.color(style.outlineColor).a > 0)
      || SIDES.some((side) => px(style[`border${side}Width`], "pseudo border width") > 0
        && !["none", "hidden"].includes(style[`border${side}Style`]) && this.color(style[`border${side}Color`]).a > 0);
    return { selector, color: style.color, visibility: style.visibility, decoration: !!decoration,
      boxPaint: {
        "background-color": style.backgroundColor, "background-image": style.backgroundImage, "box-shadow": style.boxShadow,
        "border-image-source": style.borderImageSource || "none",
        "object-position": value("object-position", "50% 50%"),
        "outline-color": style.outlineColor || style.color,
        ...Object.fromEntries(SIDES.map((side) => [`border-${side.toLowerCase()}-color`, style[`border${side}Color`]]))
      },
      owner: "background", textPaint: {
        "-webkit-text-fill-color": this.textFill(style),
        "text-shadow": style.textShadow || "none",
        "-webkit-text-stroke-width": value("-webkit-text-stroke-width", "0px"),
        "-webkit-text-stroke-color": value("-webkit-text-stroke-color", style.color),
        "text-decoration-color": style.textDecorationColor || style.color,
        "text-emphasis-color": value("text-emphasis-color", style.color),
        "-webkit-text-emphasis-color": value("-webkit-text-emphasis-color", style.color)
      } };
  }

  private pseudoPaints(element: Element, pseudo: RecordedPseudo): boolean {
    const content = this.pseudoStyle(element, pseudo.selector).content;
    const style = this.style(element);
    const counter = pseudo.selector === "::marker" && content === "normal"
      && !!style.listStyleType && style.listStyleType !== "none" && (!style.listStyleImage || style.listStyleImage === "none");
    return pseudo.visibility === "visible" && (pseudo.decoration || (quotedContent(content)?.trim().length ?? 0) > 0
      || counter || /(?:url|image-set|counter|counters|attr)\(/i.test(content));
  }

  /** The wire marker and capture rule share this cached decision. */
  listMarker(element: Element): RecordedElement["marker"] {
    if (this.listMarkers.has(element)) return this.listMarkers.get(element)!;
    const style = this.style(element);
    let marker: RecordedElement["marker"] = null;
    if (style.display === "list-item") {
      const pseudo = this.pseudo(element, "::marker", true)!;
      const markerStyle = this.pseudoStyle(element, "::marker");
      const content = markerStyle.content;
      const image = !!style.listStyleImage && style.listStyleImage !== "none";
      const normal = !content || content === "normal";
      const supported = ["disc", "circle", "square", "decimal", "lower-alpha", "upper-alpha", "lower-roman", "upper-roman"] as const;
      const authoredType = style.listStyleType;
      const wireType = authoredType === "lower-latin" ? "lower-alpha" : authoredType === "upper-latin" ? "upper-alpha" : authoredType;
      const type = supported.find((type) => type === wireType);
      const paint: ListMarkerKind = isListItem(element) && !image && normal && type
        && this.normalizedTextAlign(style) === "left" && style.listStylePosition === "outside"
        && ["font-family", "font-size", "font-weight", "font-style"].every((property) =>
          markerStyle.getPropertyValue(property) === style.getPropertyValue(property))
        && (!numberedMarker(type) || (!this.hasListCounterOverride(element)
          && supportedOrdinal(type, ordinal(element, element.parentElement!))))
        && this.defaultCounterStyle(authoredType)
        ? { style: type, color: this.color(this.textFill(markerStyle), this.opacity(element)
          * Number(markerStyle.opacity || "1")) } : { style: "none" };
      // Authored marker content replaces list-style-image, so it may still be a
      // retained glyph even when the li also specifies an image fallback.
      const glyph = (normal && !image && !!style.listStyleType && style.listStyleType !== "none")
        || (!normal && content !== "none" && (quotedContent(content)?.trim().length ?? 1) > 0);
      marker = { pseudo, paint, retainedGlyph: paint.style === "none" && glyph };
    }
    this.listMarkers.set(element, marker);
    return marker;
  }

  private hasListCounterOverride(item: HTMLLIElement): boolean {
    // Native numbering cannot count down or jump. CSS list-item counter
    // overrides also stay retained until their UA behavior is verified.
    const touchesListItem = (element: Element): boolean => ["counter-reset", "counter-increment", "counter-set"]
      .some((property) => /(^|[^\w-])list-item(?=$|[^\w-])/.test(this.style(element).getPropertyValue(property)));
    if (item.parentElement!.matches("ol[reversed]") || touchesListItem(item.parentElement!)) return true;
    for (let sibling: Element | null = item; sibling; sibling = sibling.previousElementSibling) {
      if (isListItem(sibling) && (sibling.hasAttribute("value") || touchesListItem(sibling))) return true;
    }
    return false;
  }

  private defaultCounterStyle(type: string): boolean {
    const cached = this.defaultCounterStyles.get(type);
    if (cached !== undefined) return cached;
    // CSS forbids redefining these built-ins. Alphabetic/Roman names can be
    // overridden, including their suffix; custom definitions stay in CSS.
    const seen = new Set<CSSStyleSheet>();
    const standard = (sheet: CSSStyleSheet): boolean => {
      if (seen.has(sheet)) return true;
      seen.add(sheet);
      const visit = (rules: CSSRuleList): boolean => Array.from(rules).every((rule) => {
        if (new RegExp(`^@counter-style\\s+${type}\\s*\\{`, "i").test(rule.cssText)) return false;
        if ("styleSheet" in rule && (rule as CSSImportRule).styleSheet
          && !standard((rule as CSSImportRule).styleSheet!)) return false;
        return !("cssRules" in rule) || visit((rule as CSSGroupingRule).cssRules);
      });
      // Headless Chrome throws SecurityError for linked file:// CSS on a file://
      // page, and for file:// @imports even from a readable inline <style>.
      // The page is the only authority: unreadable remote/imported sheets may
      // override these names, so keep alpha/Roman glyphs in the background.
      try { return visit(sheet.cssRules); } catch { return false; }
    };
    const standardType = ["disc", "circle", "square", "decimal"].includes(type)
      || Array.from(this.doc.styleSheets).every(standard);
    this.defaultCounterStyles.set(type, standardType);
    return standardType;
  }

  private textFill(style: CSSStyleDeclaration): string {
    const fill = style.getPropertyValue("-webkit-text-fill-color").trim();
    return !fill || /^currentcolor$/i.test(fill) ? style.color : fill;
  }

  private clipText(element: Element): boolean {
    const style = this.style(element);
    return [style.getPropertyValue("background-clip"), style.getPropertyValue("-webkit-background-clip")]
      .some((value) => value.split(",").some((clip) => clip.trim() === "text"));
  }

  private borderImage(element: Element): boolean {
    const source = this.style(element).borderImageSource;
    return !!source && source !== "none";
  }

  private note(fragment: RecordedFragment, kind: PptxDecorationDiagnostic["kind"], detail?: string): void {
    if (fragment.diagnostics.some((note) => note.kind === kind)) return;
    fragment.diagnostics.push({ key: this.capturePage.key, step: this.capturePage.step,
      slot: fragment.slot, fragment: fragment.measured.id, kind, ...(detail ? { detail } : {}) });
  }

  private pseudos(element: Element): RecordedPseudo[] {
    return (["::before", "::after"] as const).flatMap((selector) => {
      const pseudo = this.pseudo(element, selector);
      return pseudo ? [pseudo] : [];
    });
  }

  private recordIsolation(): void {
    const page = this.capturePage;
    const label = `PPTX page ${page.key} step ${page.step}`;
    const ancestors = new Set<Element>();
    for (let parent = page.slide.parentElement; parent; parent = parent.parentElement) ancestors.add(parent);
    page.ancestors = Array.from(ancestors);
    for (const element of this.doc.querySelectorAll("html, body, body *")) {
      if (element.hasAttribute(CAPTURE_KEEP)) throw new Error(`PptxCaptureDomError: ${label}: reserved capture attribute ${CAPTURE_KEEP}`);
      if (element.closest(REVEAL_HIDDEN)) continue;
      if (element === page.slide || page.slide.contains(element)) {
        page.isolation.push({ element, visibility: this.style(element).visibility, pseudos: this.pseudos(element) });
      } else if (ancestors.has(element)) recordCaptureGuard(page, `${label} isolation ancestor ${element.tagName}`, element, true);
      else {
        const rect = element.getBoundingClientRect();
        if (rect.right > this.origin.left && rect.left < this.origin.right
          && rect.bottom > this.origin.top && rect.top < this.origin.bottom) {
          page.outside.push({ element, visibility: this.style(element).visibility, pseudos: this.pseudos(element) });
          recordCaptureGuard(page, `${label} overlapping outside element ${element.tagName}`, element, true);
        }
      }
    }
  }

  /** Effects remain CSS-only, so no affected box, cell paint or highlight transfers. */
  private effects(element: Element): Array<"filter" | "backdrop-filter" | "mix-blend-mode"> {
    const style = this.style(element);
    return [
      ...(style.filter && style.filter !== "none" ? ["filter" as const] : []),
      ...(style.backdropFilter && style.backdropFilter !== "none" ? ["backdrop-filter" as const] : []),
      ...(style.mixBlendMode && style.mixBlendMode !== "normal" ? ["mix-blend-mode" as const] : [])
    ];
  }

  private affected(element: Element): boolean {
    for (let current: Element | null = element; current; current = current.parentElement) {
      const style = this.style(current);
      const outline = style.outlineStyle && !["none", "hidden"].includes(style.outlineStyle)
        && px(style.outlineWidth || "0px", "outline width") > 0;
      if (this.effects(current).length || outline) return true;
      if (current === this.slide) break;
    }
    return false;
  }

  assertTextElement(element: Element): void {
    if (element.matches("svg,canvas,video,audio,iframe,object,embed,input,select,textarea,button,progress,meter,img,picture")) {
      throw new PptxUnsupportedContentError(this.context, element.tagName.toLowerCase());
    }
  }

  private recordTextDecorators(): void {
    const covered = (node: Node): boolean => this.pendingCaptures.some(({ source }) =>
      source.roots.some((root) => root.contains(node)) || source.ranges.some((range) => range.intersectsNode(node)));
    for (const element of this.textDecorators) {
      const walker = this.doc.createTreeWalker(element, NodeFilter.SHOW_TEXT);
      let staticText = false;
      let joiningText = false;
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        if (node.nodeValue && !node.parentElement!.closest(REVEAL_HIDDEN)
          && this.painted(node.parentElement!) && !covered(node)) {
          const range = this.doc.createRange();
          range.selectNodeContents(node);
          if (Array.from(range.getClientRects()).some((rect) => rect.width > 0 && rect.height > 0)) {
            if (node.nodeValue.trim()) staticText = true;
            else joiningText = true;
          }
        }
      }
      const generatedText = [element, ...element.querySelectorAll("*")].some((node) => {
        if (node.closest(REVEAL_HIDDEN)) return false;
        return (["::before", "::after"] as const).some((selector) => {
          const style = this.pseudoStyle(node, selector);
          return style.display === "inline" && !["absolute", "fixed"].includes(style.position)
            && (quotedContent(style.content)?.length ?? 0) > 0;
        });
      });
      const fragments = this.capturePage.fragments.filter((entry) => entry.elements.some((record) => element.contains(record.element)));
      if (staticText) {
        const fragment = fragments[0];
        if (fragment) throw new Error(`PptxCaptureOwnershipError: page ${this.capturePage.key} step ${this.capturePage.step} `
          + `slot ${fragment.slot} fragment ${fragment.measured.id}: ancestor text decoration spans static layout text `
          + "and editable content; its painting cannot be separated without changing the DOM");
      } else {
        this.capturePage.textDecorators.push(element);
        // Clearing a propagated decoration can omit its segment under generated
        // glyphs. Retaining it would instead double the editable run's underline.
        if (generatedText) for (const fragment of fragments) this.note(fragment, "generated-decoration");
        if (joiningText) for (const fragment of fragments) this.note(fragment, "joining-decoration");
      }
    }
  }

  /** Record paint ownership at the same seam that emits boxes/decorations/highlights. */
  private recordFragmentCapture(source: FragmentSource, measured: MeasuredFragment): void {
    const elements = new Set<Element>();
    const visit = (element: Element, range?: Range): void => {
      if (element.closest(REVEAL_HIDDEN) || (range && !range.intersectsNode(element))) return;
      elements.add(element);
      for (const child of element.children) visit(child, range);
    };
    source.roots.forEach((element) => visit(element));
    for (const range of source.ranges) {
      const container = range.commonAncestorContainer;
      const element = container.nodeType === Node.ELEMENT_NODE ? container as Element : container.parentElement!;
      // The containing inline slot owns text styles, but its layout decoration
      // stays unless runStyle actually emitted it as a highlight.
      for (const child of element.children) visit(child, range);
      elements.add(element);
    }
    for (const element of this.transfers.keys()) {
      if (source.roots.some((root) => root.contains(element)) || source.ranges.some((range) => range.intersectsNode(element))) {
        elements.add(element);
      }
    }
    const label = `PPTX page ${this.capturePage.key} step ${this.capturePage.step} slot ${this.captureSlot} fragment ${source.id}`;
    const origin = this.origin;
    for (const root of source.roots) recordCaptureGuard(this.capturePage, label, root, false,
      measured.content.kind === "table" ? () => this.tableGrid(root as HTMLTableElement, origin) : undefined);
    for (const range of source.ranges) recordCaptureGuard(this.capturePage, label, range);
    const records: RecordedElement[] = [];
    const fragment: RecordedFragment = { slot: this.captureSlot, measured, roots: source.roots, elements: records,
      diagnostics: [], rasterReady: false };
    if (this.clipTextFragments.has(measured)) this.note(fragment, "clip-text");
    const raster = measured.content.kind === "raster";
    for (const element of elements) {
      const style = this.style(element);
      const rasterContent = measured.content.kind === "raster"
        && (source.roots.length !== 1 || element !== source.roots[0]);
      const paint: RecordedPaint[] = [];
      const activePaint = new Set<PaintProperty>();
      const add = (property: PaintProperty, value: string, active: boolean): void => {
        if (active) activePaint.add(property);
        paint.push({ property, value, owner: rasterContent ? "raster"
          : this.transfers.get(element)?.has(property) ? "shape" : "background" });
      };
      add("background-color", style.backgroundColor, this.color(style.backgroundColor, this.opacity(element)).a > 0);
      add("background-image", style.backgroundImage, style.backgroundImage !== "none");
      add("border-image-source", style.borderImageSource || "none", this.borderImage(element));
      add("box-shadow", style.boxShadow, style.boxShadow !== "none");
      add("outline-color", style.outlineColor, px(style.outlineWidth || "0px", "outline width") > 0
        && !["none", "hidden"].includes(style.outlineStyle) && this.color(style.outlineColor).a > 0);
      add("filter", style.filter || "none", !!style.filter && style.filter !== "none");
      add("backdrop-filter", style.backdropFilter || "none", !!style.backdropFilter && style.backdropFilter !== "none");
      add("mix-blend-mode", style.mixBlendMode || "normal", !!style.mixBlendMode && style.mixBlendMode !== "normal");
      for (const side of SIDES) add(`border-${side.toLowerCase()}-color` as PaintProperty,
        style[`border${side}Color`], px(style[`border${side}Width`], "capture border width") > 0
          && !["none", "hidden"].includes(style[`border${side}Style`])
          && this.color(style[`border${side}Color`], this.opacity(element)).a > 0);
      // Inline slot containers are layout boxes. Preserve their untransferred
      // paint (including currentColor) without calling it in-content decoration.
      const inlineContainer = source.ranges.some((range) => range.commonAncestorContainer === element);
      const retained = paint.filter(({ property, owner }) => activePaint.has(property) && owner === "background");
      const pseudos = this.pseudos(element).map((pseudo): RecordedPseudo => ({ ...pseudo,
        owner: rasterContent ? "raster" : "background" }));
      const listImage = !!style.listStyleImage && style.listStyleImage !== "none";
      const marker = this.listMarker(element);
      let pinColor = false;
      for (let parent = element.parentElement; parent && this.slide.contains(parent); parent = parent.parentElement) {
        pinColor ||= this.listMarker(parent)?.retainedGlyph ?? false;
      }
      if (marker?.retainedGlyph && !rasterContent) {
        const unpinned = paint.find(({ value, owner }) => owner === "background"
          && /\bcurrentcolor\b/i.test(value.replace(/"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/g, "")));
        const stroke = px(marker.pseudo.textPaint["-webkit-text-stroke-width"], "marker text stroke width") > 0;
        if (unpinned || stroke) {
          const item = Array.from(element.parentElement!.children).indexOf(element) + 1;
          throw new PptxMarkerPaintError(`page ${this.capturePage.key} step ${this.capturePage.step} `
            + `slot ${this.captureSlot} fragment ${source.id}`, `li item ${item} retained marker cannot pin `
            + (unpinned ? `${unpinned.property}: ${unpinned.value}` : "::marker text stroke") + " while hiding item text");
        }
      }
      const kinds = new Set<PptxDecorationDiagnostic["kind"]>();
      if (!rasterContent && this.painted(element)) {
        if (retained.some(({ property }) => property === "outline-color")) kinds.add("outline");
        for (let current: Element | null = element; current; current = current.parentElement) {
          if (!raster) for (const kind of this.effects(current)) kinds.add(kind);
          if (current === this.slide) break;
        }
        if (listImage) kinds.add("list-image");
        if (this.borderImage(element)) kinds.add("border-image");
      }
      if (!rasterContent && !inlineContainer && this.painted(element)) {
        if (!this.clipText(element) && retained.some(({ property }) => property === "background-image")) {
          const gradient = /gradient\(/i.test(style.backgroundImage);
          if (gradient) kinds.add("gradient");
          if (!gradient || /(?:url|image-set|cross-fade|paint)\(/i.test(style.backgroundImage)) kinds.add("image");
        }
        if (retained.some(({ property }) => property === "box-shadow")) kinds.add("shadow");
        if (!this.borderImage(element) && retained.some(({ property }) => property.startsWith("border-"))) kinds.add("border");
        if (!kinds.size && retained.some(({ property }) => property === "background-color")) {
          kinds.add([style.borderTopLeftRadius, style.borderTopRightRadius, style.borderBottomLeftRadius,
            style.borderBottomRightRadius].some((radius) => radius !== "0px") ? "radius" : "fill");
        }
      }
      if (!rasterContent && (pseudos.some((pseudo) => this.pseudoPaints(element, pseudo))
        || (marker?.paint.style === "none" && this.pseudoPaints(element, marker.pseudo)))) kinds.add("generated");
      for (const kind of kinds) {
        this.note(fragment, kind, ["filter", "backdrop-filter", "mix-blend-mode"].includes(kind)
          ? `CSS ${kind} is not carried to editable shape properties.` : undefined);
      }
      records.push({ element, paint, visibility: style.visibility, image: element.matches("img"), rasterContent,
        pseudos, marker, color: style.color, pinColor });
    }
    this.capturePage.fragments.push(fragment);
  }

  private emptyBox(): BoxStyle { return { fill: null, border: null, radiusPx: 0, ownership: "shape" }; }

  /** The single native-table classifier; raster reasons stay attached to the wire value. */
  private tableRasterReason(table: HTMLTableElement, grid: Rect | null): TableRasterReason | null {
    if (this.clippedOrTransformed(this.rect(table), table)) return "clippedOrTransformed";
    const collapsed = this.style(table).borderCollapse === "collapse";
    const edges = (element: Element) => {
      const css = this.style(element);
      return SIDES.map(side => {
        const width = px(css[`border${side}Width`], `cell border-${side} width`);
        const style = css[`border${side}Style`];
        const color = this.color(css[`border${side}Color`], this.opacity(element));
        return { hidden: style === "hidden", line: this.painted(element)
          && width > 0 && !["none", "hidden"].includes(style) && color.a > 0
          ? { width, style, color } : null };
      });
    };
    // These paints cannot travel with a solid cell fill: leaving them in the
    // background PNG would put them underneath the native cell's whole box.
    let unsupportedPaint = false;
    const rows = Array.from(table.rows, row => Array.from(row.cells));
    const lines = rows.map(row => row.map(cell => {
      const css = this.style(cell);
      unsupportedPaint ||= css.backgroundImage !== "none" || /\binset\b/.test(css.boxShadow)
        || this.borderImage(cell) || this.clipText(cell) || this.affected(cell);
      const borders = edges(cell);
      unsupportedPaint ||= borders.some(({ line }) => line && line.style !== "solid");
      return borders;
    }));
    // Collapsed borders from structural table boxes never appear in a cell's
    // computed style, so the cell-border wire cannot carry their winning lines.
    const structural = collapsed ? [table, ...table.querySelectorAll("tr,thead,tbody,tfoot,col,colgroup")]
      .filter(element => element.closest("table") === table)
      .map(element => ({ element, borders: edges(element) })) : [];
    if (unsupportedPaint || structural.some(({ borders }) => borders.some(({ line }) => line))) {
      return "unsupportedCellBorders";
    }
    if (!this.tableTiles(table, grid, collapsed)) return "nonTilingCells";
    // Hidden structural sides also suppress coincident cell lines. Match the
    // measured edge segments, including the sides of row/column groups.
    const segments = (element: Element): number[][] => {
      const { x, y, w, h } = this.rect(element);
      return [[x,y,y+h], [y,x,x+w], [x+w,y,y+h], [y+h,x,x+w]];
    };
    const hidden = structural.flatMap(({ element, borders }) => borders.flatMap((edge, side) =>
      edge.hidden ? [{ side, segment: segments(element)[side] }] : []));
    for (const [r, row] of lines.entries()) {
      for (const [c, cell] of row.entries()) {
        if (hidden.length) {
          const sides = segments(rows[r][c]);
          if (hidden.some(({ side, segment: [at, start, end] }) => cell.some(({ line }, i) => line
            && i % 2 === side % 2 && Math.abs(sides[i][0] - at) <= GEOMETRY_TOLERANCE_PX
            && Math.min(sides[i][2], end) - Math.max(sides[i][1], start) > GEOMETRY_TOLERANCE_PX))) {
            return "unsupportedCellBorders";
          }
        }
        for (const [edge, facing] of [[cell[2], row[c+1]?.[0]], [cell[3], lines[r+1]?.[c]?.[1]]]) {
          if (collapsed && ((edge?.hidden && facing?.line) || (edge?.line && facing?.hidden))) {
            return "unsupportedCellBorders";
          }
          const line = edge?.line, opposite = facing?.line;
          if (!line || !opposite) continue;
          if (JSON.stringify(line) !== JSON.stringify(opposite)) return "conflictingCellBorders";
          if (!collapsed) return "separateCellBorders";
        }
      }
    }
    return null;
  }

  /** The single native table frame definition, also read by the capture guard. */
  private tableGrid(table: HTMLTableElement, origin = this.origin): Rect | null {
    return union(Array.from(table.rows).flatMap(row =>
      Array.from(row.cells, cell => this.relative(cell.getBoundingClientRect(), origin))));
  }

  /** Cells tile the grid; only collapsed outer strokes may grow the table box. */
  private tableTiles(table: HTMLTableElement, frame: Rect | null, collapsed: boolean): boolean {
    if (frame === null) return false;
    const rows = Array.from(table.rows);
    const near = (a: number, b: number): boolean => Math.abs(a - b) <= GEOMETRY_TOLERANCE_PX;
    const outer = [rows.flatMap(row => Array.from(row.cells).slice(0, 1)), Array.from(rows[0]?.cells ?? []),
      rows.flatMap(row => Array.from(row.cells).slice(-1)), Array.from(rows.at(-1)?.cells ?? [])];
    const slack = outer.map((cells, side) => collapsed ? Math.max(0, ...cells.map(cell => {
      const css = this.style(cell);
      return ["none", "hidden"].includes(css[`border${SIDES[side]}Style`]) ? 0
        : px(css[`border${SIDES[side]}Width`], "collapsed outer border width") / 2;
    })) : 0);
    const box = this.rect(table);
    const outsets = [frame.x-box.x, frame.y-box.y, box.x+box.w-frame.x-frame.w, box.y+box.h-frame.y-frame.h];
    // Padding, spacing and a table border still prevent separate cells tiling
    // their table box. Collapsed paint only explains outward half-border slack.
    if (outsets.some((value, side) => value < -GEOMETRY_TOLERANCE_PX
      || value > slack[side] + GEOMETRY_TOLERANCE_PX)) return false;
    let y = frame.y;
    const columns = Array.from(rows[0]?.cells ?? [], cell => this.rect(cell).w);
    if (!columns.length || !near(columns.reduce((a,b) => a+b, 0), frame.w)) return false;
    for (const row of rows) {
      if (!row.cells.length) return false;
      const rowRect = this.rect(row);
      if (!near(rowRect.y, y) || !near(rowRect.h, this.rect(row.cells[0]).h)
        || row.cells.length !== columns.length) return false;
      let x = frame.x;
      for (const [i, cell] of Array.from(row.cells).entries()) {
        const r = this.rect(cell);
        if (!near(r.x, x) || !near(r.y, y) || !near(r.w, columns[i]) || !near(r.h, rowRect.h)) return false;
        x += r.w;
      }
      if (!near(x, frame.x + frame.w)) return false;
      y += rowRect.h;
    }
    return near(y, frame.y + frame.h);
  }

  /** One clip/transform walk for native content, including the starting box. */
  private clippedOrTransformed(painted: Rect, start: Element): boolean {
    const identity = (raw: string): boolean => {
      if (!raw || raw === "none") return true;
      const matrix = raw.match(/^matrix(3d)?\(([^)]*)\)$/);
      if (!matrix) return false;
      const expected = matrix[1] ? [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] : [1, 0, 0, 1, 0, 0];
      const values = matrix[2].split(",").map(Number);
      return values.length === expected.length && values.every((value, i) => value === expected[i]);
    };
    const neutral = (raw: string, scale = false): boolean => !raw || raw === "none"
      || raw.trim().split(/\s+/).every(value => /^[+-]?(?:\d*\.)?\d+(?:px|%)?$/.test(value)
        && Number.parseFloat(value) === (scale ? (value.endsWith("%") ? 100 : 1) : 0));
    const unrotated = (raw: string): boolean => !raw || raw === "none"
      || /^[+-]?0(?:\.0+)?(?:deg|rad|grad|turn)$/.test(raw.trim().split(/\s+/).at(-1)!);
    for (let ancestor: Element | null = start; ancestor; ancestor = ancestor.parentElement) {
      const css = this.style(ancestor);
      if ([css.clipPath, css.maskImage, css.webkitMaskImage, css.filter].some(v => v && v !== "none")
        || !identity(css.transform) || !neutral(css.translate) || !unrotated(css.rotate) || !neutral(css.scale, true)) return true;
      const paintContainment = /(?:^|\s)(?:paint|strict|content)(?:\s|$)/.test(css.contain)
        || ["auto", "hidden"].includes(css.contentVisibility);
      const clips = (axis: string): boolean => paintContainment || ["hidden", "clip", "scroll", "auto"].includes(axis);
      const clipX = clips(css.overflowX), clipY = clips(css.overflowY);
      // A replaced image's own content clip has already been resolved by picture().
      if ((ancestor !== start || !start.matches("img")) && (clipX || clipY)) {
        const borderBox = this.rect(ancestor);
        const left = borderBox.x + px(css.borderLeftWidth, "ancestor border-left");
        const top = borderBox.y + px(css.borderTopWidth, "ancestor border-top");
        const right = borderBox.x + borderBox.w - px(css.borderRightWidth, "ancestor border-right");
        const bottom = borderBox.y + borderBox.h - px(css.borderBottomWidth, "ancestor border-bottom");
        const rounded = [css.borderTopLeftRadius, css.borderTopRightRadius,
          css.borderBottomRightRadius, css.borderBottomLeftRadius].some(raw =>
            raw.trim().split(/\s+/).some(value => Number.parseFloat(value) !== 0));
        if (rounded || (clipX && (painted.x < left || painted.x+painted.w > right))
          || (clipY && (painted.y < top || painted.y+painted.h > bottom))) return true;
      }
      if (ancestor === this.slide) break;
    }
    return false;
  }

  /** Resolve the replaced content and its content clip exactly once, before capture. */
  private picture(image: HTMLImageElement): { rect: Rect; crop: { l: number; t: number; r: number; b: number } | null; radius: number } | null {
    const style = this.style(image);
    const viewBox = style.getPropertyValue("object-view-box");
    if ((viewBox && viewBox !== "none")
      || (style.content && style.content !== "normal")
      || [style.overflowX, style.overflowY].some(v => v && !["clip", "hidden"].includes(v))) return null;
    const border = this.rect(image);
    const content = this.contentBox(image);
    if (content.w <= 0 || content.h <= 0) return { rect: content, crop: null, radius: 0 };
    const length = (raw: string, basis: number): number => {
      const value = raw.trim();
      if (value === "0") return 0;
      if (/^[+-]?(?:\d*\.)?\d+(?:px|%)$/.test(value)) {
        return Number.parseFloat(value) * (value.endsWith("%") ? basis / 100 : 1);
      }
      if (value.startsWith("calc(") && value.endsWith(")")) {
        const terms = value.slice(5, -1).replace(/\s+/g, "").match(/[+-]?(?:\d*\.)?\d+(?:px|%)/g);
        if (terms && terms.join("").replace(/^\+/, "") === value.slice(5,-1).replace(/\s+/g, "").replace(/^\+/, "")) {
          return terms.reduce((sum, term) => sum + length(term, basis), 0);
        }
      }
      throw new Error(`Unsupported computed image length: ${raw}`);
    };
    const corners = [style.borderTopLeftRadius, style.borderTopRightRadius,
      style.borderBottomRightRadius, style.borderBottomLeftRadius].map(raw => {
        const parts = raw.trim().match(/calc\([^)]*\)|\S+/g)!;
        return [length(parts[0], border.w), length(parts[1] ?? parts[0], border.h)];
      });
    // CSS scales all outer radii together before subtracting border and padding.
    const factor = Math.min(1, ...[
      [border.w, corners[0][0]+corners[1][0]], [border.w, corners[3][0]+corners[2][0]],
      [border.h, corners[0][1]+corners[3][1]], [border.h, corners[1][1]+corners[2][1]]
    ].filter(([,sum]) => sum > 0).map(([side,sum]) => side/sum));
    const insets = [content.x-border.x, content.y-border.y,
      border.x+border.w-content.x-content.w, border.y+border.h-content.y-content.h];
    const inner = corners.map(([rx,ry],i) => [Math.max(0,rx*factor-insets[i === 0 || i === 3 ? 0 : 2]),
      Math.max(0,ry*factor-insets[i < 2 ? 1 : 3])]);
    const radius = inner[0][0];
    if (inner.some(([rx,ry]) => Math.abs(rx-radius) > 1e-8 || Math.abs(ry-radius) > 1e-8)) return null;
    const fit = style.objectFit;
    if (!["fill", "contain", "cover", "none", "scale-down"].includes(fit)) {
      throw new Error(`Unsupported computed image fit: ${fit}`);
    }
    let w = content.w, h = content.h;
    if (fit !== "fill") {
      if (!(image.naturalWidth > 0 && image.naturalHeight > 0)) throw new Error("Image has no natural size");
      const contain = Math.min(w/image.naturalWidth, h/image.naturalHeight);
      const scale = fit === "cover" ? Math.max(w/image.naturalWidth,h/image.naturalHeight)
        : fit === "none" ? 1 : fit === "scale-down" ? Math.min(1,contain) : contain;
      w = image.naturalWidth*scale; h = image.naturalHeight*scale;
    }
    const position = style.objectPosition.match(/calc\([^)]*\)|\S+/g);
    if (position?.length !== 2) throw new Error(`Unsupported computed image position: ${style.objectPosition}`);
    const offsets = [length(position[0], content.w-w), length(position[1], content.h-h)];
    const x = content.x + offsets[0], y = content.y + offsets[1];
    const painted = { x: Math.max(x,content.x), y: Math.max(y,content.y),
      w: Math.max(0,Math.min(x+w,content.x+content.w)-Math.max(x,content.x)),
      h: Math.max(0,Math.min(y+h,content.y+content.h)-Math.max(y,content.y)) };
    const cropPx = { l:Math.max(0,content.x-x), t:Math.max(0,content.y-y),
      r:Math.max(0,x+w-content.x-content.w), b:Math.max(0,y+h-content.y-content.h) };
    const crop = Object.values(cropPx).some(v => v > GEOMETRY_TOLERANCE_PX)
      ? { l:cropPx.l/w, t:cropPx.t/h, r:cropPx.r/w, b:cropPx.b/h } : null;
    const near = (a: number, b: number): boolean => Math.abs(a - b) <= GEOMETRY_TOLERANCE_PX;
    // Compare edges independently; two acceptable gaps can add up to a larger width difference.
    const fillsContent = near(painted.x,content.x) && near(painted.y,content.y)
      && near(painted.x+painted.w,content.x+content.w) && near(painted.y+painted.h,content.y+content.h);
    // A fitted image intersecting only part of a rounded content clip has a
    // non-uniform effective clip. The same classifier sends it to capture.
    if (radius > 0 && !fillsContent) return null;
    if (this.clippedOrTransformed(painted, image)) return null;
    return { rect: fillsContent ? content : painted, crop, radius };
  }

  private table(table: HTMLTableElement, walker: TextMeasurement): MeasuredContent {
    const rows = Array.from(table.rows);
    const content: MeasuredContent = {
      kind: "table", columns: Array.from(rows[0]?.cells ?? [], (cell) => cell.getBoundingClientRect().width),
      rows: rows.map((row) => ({
        heightPx: row.getBoundingClientRect().height,
        cells: Array.from(row.cells, (cell) => {
          const style = this.style(cell);
          const fill = this.fill(cell);
          const borders = this.borders(cell).map(border => border && border.color.a > 0 ? border : null) as [
            MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null
          ];
          if (fill) this.transfer(cell, "background-color");
          borders.forEach((border, index) => {
            if (border) this.transfer(cell, `border-${SIDES[index].toLowerCase()}-color` as PaintProperty);
          });
          return {
            rect: this.rect(cell),
            padding: {
              l: px(style.paddingLeft, "cell padding-left"), t: px(style.paddingTop, "cell padding-top"),
              r: px(style.paddingRight, "cell padding-right"), b: px(style.paddingBottom, "cell padding-bottom")
            },
            fill, borders, paragraphs: walker.cell(cell)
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
        if (!this.colorContext) throw new Error("color normalization requires a 2d canvas context");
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
          throw new Error(`Unable to normalize color ${JSON.stringify(raw)}`);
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
    if (style.backgroundImage !== "none" || this.clipText(element) || this.borderImage(element) || this.affected(element)) return null;
    const color = this.color(style.backgroundColor, this.opacity(element));
    return color.a > 0 ? color : null;
  }

  private borders(element: Element): [
    MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null
  ] {
    const style = this.style(element);
    if (this.borderImage(element) || this.affected(element)) return [null, null, null, null];
    return SIDES.map((side) => {
      const width = px(style[`border${side}Width`], `border-${side} width`);
      if (width <= 0 || style[`border${side}Style`] !== "solid") return null;
      return { widthPx: width, color: this.color(style[`border${side}Color`], this.opacity(element)) };
    }) as [MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null, MeasuredBorder | null];
  }

  private box(element: Element): BoxStyle {
    const cached = this.boxes.get(element);
    if (cached) return cached;
    const style = this.style(element);
    const borders = this.borders(element);
    const uniform = borders.every((border) => JSON.stringify(border) === JSON.stringify(borders[0]));
    const radii = [
      style.borderTopLeftRadius, style.borderTopRightRadius, style.borderBottomRightRadius, style.borderBottomLeftRadius
    ];
    const radius = /^\d+(?:\.\d+)?px$/.test(radii[0]) ? px(radii[0], "box radius") : null;
    const solidSides = SIDES.every((side) => px(style[`border${side}Width`], "box border width") === 0
      || style[`border${side}Style`] === "solid");
    const box: BoxStyle = {
      fill: this.fill(element), border: uniform ? borders[0] : null, radiusPx: radius ?? 0,
      ownership: !this.affected(element) && !this.borderImage(element) && !this.clipText(element)
        && style.backgroundImage === "none" && style.boxShadow === "none" && radius !== null
        && radii.every((value) => value === radii[0]) && solidSides && (uniform || radius === 0)
        ? "shape" : "background"
    };
    this.boxes.set(element, box);
    return box;
  }

  /** stepState's zero-blur inset emphasis marker is itself a solid rectangle. */
  private codeMarker(element: Element): MeasuredDecoration | null {
    if (!element.matches(".code-line")) return null;
    const style = this.style(element);
    if (style.backgroundImage !== "none" || this.clipText(element) || this.borderImage(element)
      || [style.borderTopLeftRadius, style.borderTopRightRadius,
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
    const push = (decoration: MeasuredDecoration, element: Element, ...properties: PaintProperty[]): void => {
      if (decoration.rect.w <= 0 || decoration.rect.h <= 0) return;
      decorations.push(decoration);
      this.transfer(element, ...properties);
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
      if (!this.affected(element) && !inline && !element.matches("td,th")
        && ((box.ownership === "shape" && box.radiusPx === 0) || marker !== null)) {
        if (element !== ownRoot && (box.fill || box.border)) push({ rect, fill: box.fill, border: box.border }, element,
          ...(box.fill ? ["background-color" as const] : []),
          ...(box.border ? SIDES.map((side) => `border-${side.toLowerCase()}-color` as PaintProperty) : []));
        if (marker) push(marker, element, "box-shadow");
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
          }, element, `border-${SIDES[index].toLowerCase()}-color` as PaintProperty);
        });
      }
      for (const child of element.children) visit(child);
    };
    source.roots.forEach(visit);
    return decorations;
  }

  runStyle(element: Element, override?: CSSStyleDeclaration, paragraph?: Element,
    highlightWithin?: (candidate: Element) => boolean): MeasuredRunStyle {
    const style = override ?? this.style(element);
    let underline = false;
    let strike = false;
    let baselineShift: MeasuredRunStyle["baselineShift"] = "none";
    let highlight: MeasuredColor | null = null;
    let highlightOwner: Element | undefined;
    let clipText = false;
    const decorators: Element[] = [];
    for (let current: Element | null = element; current; current = current.parentElement) {
      const inherited = current === element ? style : this.style(current);
      clipText ||= this.clipText(current);
      if (paragraph && /underline|line-through/.test(inherited.textDecorationLine)) decorators.push(current);
      underline ||= inherited.textDecorationLine.includes("underline");
      strike ||= inherited.textDecorationLine.includes("line-through");
      if (baselineShift === "none" && ["super", "sub"].includes(inherited.verticalAlign)) {
        baselineShift = inherited.verticalAlign as "super" | "sub";
      }
      if (!highlight && paragraph && current !== paragraph && paragraph.contains(current)
        && (!highlightWithin || highlightWithin(current))
        && ["inline", "inline-block"].includes(inherited.display) && !current.matches(".code-line")) {
        highlight = this.fill(current);
        if (highlight) highlightOwner = current;
      }
      if (current === this.slide) break;
    }
    const run: MeasuredRunStyle = {
      fontFamily: style.fontFamily, sizePx: px(style.fontSize, "run font-size"),
      color: this.color(this.textFill(style), this.opacity(element)),
      bold: style.fontWeight === "bold" || Number.parseFloat(style.fontWeight) >= 600,
      italic: /^(italic|oblique)/.test(style.fontStyle), underline, strike,
      letterSpacingPx: style.letterSpacing === "normal" ? 0 : px(style.letterSpacing, "letter-spacing"),
      baselineShift, highlight
    };
    // RunBuilder commits only styles that survive whitespace collapse, before
    // equal styles from different DOM nodes merge into one wire run.
    this.runPaint.set(run, { highlight: highlightOwner, decorators, clipText });
    return run;
  }

  lineHeight(element: Element, style = this.style(element)): number {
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
    throw new Error("paragraph has no block container");
  }

  measureLines(pending: PendingParagraph[], guards: Element[], body: Rect): LineBox[] {
    for (const entry of pending) {
      const origin = entry.body ?? body;
      const container = this.contentBox(this.blockContainer(entry.source.element));
      entry.paragraph.marginLeftPx = container.x - origin.x;
      entry.paragraph.marginRightPx = origin.x + origin.w - (container.x + container.w);
    }
    return measureLineBoxes(pending.map((entry, index) => ({ ...entry,
      hasText: entry.paragraph.runs.some((run) => run.text.length > 0),
      noLine: !entry.paragraph.runs.length && entry.paragraph.list !== null && !entry.paragraph.list.continuation
        && pending[index + 1]?.paragraph.level > entry.paragraph.level
    })), guards, {
      doc: this.doc, slide: this.slide, originTop: this.origin.top,
      style: (element) => this.style(element),
      emptyBox: (source, noLine) => {
        const content = this.contentBox(source.element);
        return { top: content.y, bottom: content.y + (noLine ? 0 : content.h), linePitchPx: this.lineHeight(
          source.element) };
      }
    });
  }

  paragraph(source: ParagraphSource, runs: MeasuredRun[]): MeasuredParagraph {
    const style = this.style(source.element);
    const align = this.textAlign(style);
    return { align, level: 0, list: null, softWrapped: true,
      marginLeftPx: 0, marginRightPx: 0, spaceBeforePx: 0, linePitchPx: 0, runs };
  }

  private normalizedTextAlign(style: CSSStyleDeclaration): MeasuredParagraph["align"] | null {
    const rtl = style.direction === "rtl";
    const align = style.textAlign === "start" ? (rtl ? "right" : "left")
      : style.textAlign === "end" ? (rtl ? "left" : "right") : style.textAlign;
    return ["left", "right", "center", "justify"].includes(align) ? align as MeasuredParagraph["align"] : null;
  }

  private textAlign(style: CSSStyleDeclaration, root = false): MeasuredParagraph["align"] {
    // Root metrics are required even on image-only pages. Text paragraphs check
    // their own direction and retain their slot/fragment error location.
    if (!root && style.direction === "rtl") throw new Error("right-to-left text is not supported");
    const align = this.normalizedTextAlign(style);
    if (align === null) {
      throw new Error(`Unsupported computed text-align: ${JSON.stringify(style.textAlign)}`);
    }
    return align as MeasuredParagraph["align"];
  }

  private pageNumberText(pseudo: string, number: string): MeasuredPageNumber["text"] | null {
    const original = quotedContent(this.pseudoStyle(this.slide, pseudo).content);
    if (original === null) return null;
    // Choose a token absent from the evaluated theme text. Only attr(number)
    // can introduce it; a literal number or an unresolved counter cannot.
    let sentinel = "\uE000peitho-page-number\uE001";
    while (original.includes(sentinel)) sentinel += "\uE001";
    const marked = withoutPptxTransitions(this.capturePage, () => {
      try {
        this.slide.setAttribute("data-peitho-page-number", sentinel);
        // Bypass the style cache, and read only content during the synchronous swap.
        return quotedContent(this.win.getComputedStyle(this.slide, pseudo).content);
      } finally {
        this.slide.setAttribute("data-peitho-page-number", number);
      }
    });
    if (marked === null) return null;
    const parts = marked.split(sentinel);
    if (parts.length !== 2) return null;
    const [prefix, suffix] = parts;
    if (prefix + number + suffix !== original) return null;
    return { prefix, number, suffix };
  }

  private pageNumber(): MeasuredPageNumber | null {
    const number = this.slide.getAttribute("data-peitho-page-number");
    if (number === null || !number.trim()) return null;
    const rootStyle = this.style(this.slide);
    const candidates: Array<{ measured: MeasuredPageNumber; pseudo: RecordedPseudo }> = [];
    for (const pseudo of ["::before", "::after"] as const) {
      const style = this.pseudoStyle(this.slide, pseudo);
      if (style.position !== "absolute" || !this.painted(this.slide)
        || !["block", "flow-root", "block flow", "block flow-root"].includes(style.display)
        || ["hidden", "collapse"].includes(style.visibility) || Number(style.opacity) === 0) continue;
      const align = style.direction === "rtl" ? null : this.normalizedTextAlign(style);
      if (align === null) continue;
      if (rootStyle.position === "static" && rootStyle.transform === "none") continue;
      if ([style.transform, style.translate, style.rotate, style.scale]
        .some((value) => value && value !== "none")) continue;
      const values = [style.left, style.top, style.width, style.height];
      if (values.some((value) => !/^-?(?:\d+(?:\.\d*)?|\.\d+)px$/.test(value))) continue;
      const text = this.pageNumberText(pseudo, number);
      if (text === null) continue;
      const [left, top, width, height] = values.map((value) => px(value, "page number geometry"));
      const extras = SIDES.map((side) => px(style[`padding${side}`], "page number padding")
        + px(style[`border${side}Width`], "page number border"));
      const contentWidth = width - (style.boxSizing === "border-box" ? extras[0] + extras[2] : 0);
      const contentHeight = height - (style.boxSizing === "border-box" ? extras[1] + extras[3] : 0);
      const linePitchPx = this.lineHeight(this.slide, style);
      if (contentWidth <= 0 || contentHeight <= 0 || linePitchPx <= 0) continue;
      const run = this.runStyle(this.slide, style);
      run.color = this.color(this.textFill(style), this.opacity(this.slide) * Number(style.opacity));
      candidates.push({ pseudo: this.pseudo(this.slide, pseudo)!, measured: {
        text,
        rect: {
          x: px(this.style(this.slide).borderLeftWidth, "slide border-left")
            + left + px(style.marginLeft, "page number margin-left") + extras[0],
          y: px(this.style(this.slide).borderTopWidth, "slide border-top")
            + top + px(style.marginTop, "page number margin-top") + extras[1],
          w: contentWidth, h: contentHeight
        },
        style: run, align, linePitchPx
      } });
    }
    if (candidates.length !== 1) return null;
    const candidate = candidates[0];
    this.capturePage.pageNumber = candidate.pseudo;
    if (candidate.pseudo.decoration) this.capturePage.diagnostics.push({ key: this.capturePage.key, step: this.capturePage.step,
      slot: null, fragment: null, kind: "page-number-decoration" });
    return candidate.measured;
  }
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
  private space: Omit<MeasuredRun, "text" | "breakBefore"> | null = null;

  private push(text: string, style: MeasuredRunStyle, href: string | null): void {
    if (!text) return;
    if (this.space && this.runs.length && !this.breaks) this.runs.push({ ...this.space, text: " ", breakBefore: 0 });
    this.space = null;
    this.runs.push({ text, style, href, breakBefore: this.breaks });
    this.breaks = 0;
  }

  private collapse(text: string, style: MeasuredRunStyle, href: string | null): void {
    const collapsed = text.replace(/[\t\n\r\f ]+/g, " ");
    if (collapsed.startsWith(" ") && this.runs.length && !this.breaks) this.space = { style, href };
    this.push(collapsed.replace(/^ | $/g, ""), style, href);
    if (collapsed.endsWith(" ")) this.space = { style, href };
  }

  lineBreak(): void {
    this.breaks += 1;
    this.space = null;
  }

  text(text: string, style: MeasuredRunStyle, href: string | null, collapse: string, code: boolean): void {
    if (code || ["preserve", "break-spaces", "preserve-breaks"].includes(collapse)) {
      text.split(/\r\n|[\n\r]/).forEach((part, index) => {
        if (index) this.lineBreak();
        if (collapse === "preserve-breaks" && !code) this.collapse(part, style, href);
        else this.push(part, style, href);
      });
    } else if (collapse === "preserve-spaces") this.push(text.replace(/\r\n|[\t\n\r\f]/g, " "), style, href);
    else this.collapse(text, style, href);
  }

  finish(style: () => MeasuredRunStyle, record: (style: MeasuredRunStyle) => void): MeasuredRun[] {
    // One terminal br or preserved newline is inert in Chrome, even in a syntax span.
    if (this.breaks) this.breaks -= 1;
    if (this.breaks) this.runs.push({ text: "", style: style(), href: null, breakBefore: this.breaks });
    const merged: MeasuredRun[] = [];
    for (const run of this.runs) {
      record(run.style);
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
  private textBottom: number | undefined;
  private readonly itemCounts = new Map<Element, number>();
  private readonly startedLists = new Map<Element, ListMarkerKind["style"]>();
  private readonly pending: PendingParagraph[] = [];
  private root!: Element;
  constructor(private readonly measurement: Measurement, private readonly guards: Element[],
    private readonly source: FragmentSource, private readonly body: Rect) {}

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
    const start = this.pending.length;
    this.root = element;
    this.block(element, false, false);
    const rect = this.measurement.rect(element);
    const style = this.measurement.style(element);
    const entries = this.pending.slice(start);
    const left = rect.x + px(style.paddingLeft, "cell padding-left");
    const right = rect.x + rect.w - px(style.paddingRight, "cell padding-right");
    for (const entry of entries) {
      entry.body = { x: left, y: rect.y, w: right - left, h: rect.h };
    }
    entries[0].cellTop = rect.y + px(style.paddingTop, "cell padding-top");
    return entries.map(({ paragraph }) => paragraph);
  }

  finish(): void {
    const boxes = this.measurement.measureLines(this.pending, this.guards, this.body);
    let previous: number | undefined;
    for (const [index, entry] of this.pending.entries()) {
      const { paragraph, cellTop, source } = entry;
      const { top, bottom, linePitchPx } = boxes[index];
      paragraph.linePitchPx = linePitchPx;
      const gap = top - (cellTop ?? previous ?? 0);
      paragraph.spaceBeforePx = cellTop !== undefined && gap < 0 && gap > -CELL_PADDING_ROUNDING_PX ? 0 : gap;
      previous = bottom;
      this.textBottom = bottom;
      if (source.range) Object.assign(this.rangeGeometry.get(source.range)!, { top, bottom });
    }
  }

  /** Vertical offsets use the fragment union; columns already use the body box. */
  place(origin: Pick<Rect, "y">): number {
    if (this.paragraphs[0]) this.paragraphs[0].spaceBeforePx -= origin.y;
    return this.textBottom === undefined ? 0 : this.textBottom - origin.y;
  }

  private block(element: Element, code = false, listOwnership = true): void {
    if (element.closest(REVEAL_HIDDEN)) return;
    this.measurement.assertTextElement(element);
    if (!this.measurement.painted(element)) this.unpainted = true;
    code ||= element.matches("pre");
    const inlineOnly = !Array.from(element.children).some((child) => this.measurement.isBlock(child));
    const before = this.paragraphs.length;
    const inline: Node[] = [];
    const flush = (): void => {
      if (!inline.length) return;
      // Formatting whitespace between blocks is not a DOM paragraph.
      if ((code && inlineOnly)
        || inline.some((node) => node.nodeType === Node.ELEMENT_NODE || /\S/.test(node.nodeValue ?? ""))) {
        this.add({ element, nodes: inline.splice(0), code }, listOwnership);
      } else inline.length = 0;
    };
    for (const node of element.childNodes) {
      if (node.nodeType === Node.COMMENT_NODE) continue;
      if (node.nodeType === Node.ELEMENT_NODE && this.measurement.isBlock(node as Element)) {
        flush();
        if (listOwnership && (node as Element).matches("ol,ul") && element.matches("li")
          && !this.itemCounts.has(element)) {
          this.add({ element, nodes: [], code }, listOwnership);
        }
        this.block(node as Element, code, listOwnership);
      } else inline.push(node);
    }
    flush();
    if (listOwnership && element.matches("li") && !this.itemCounts.has(element)) {
      this.add({ element, nodes: [], code }, listOwnership);
    } else if (this.paragraphs.length === before
      && (element.matches(PARAGRAPH) || (!element.matches(BLOCK) && element.childNodes.length === 0))) {
      this.add({ element, nodes: [], code }, listOwnership);
    }
  }

  private readRuns(source: ParagraphSource): {
    runs: MeasuredRun[]; rects: DOMRect[]; excludedRects: DOMRect[]; glyphs: DOMRect[]; revealSkipped: boolean
  } {
    const builder = new RunBuilder();
    const rects: DOMRect[] = [];
    const excludedRects: DOMRect[] = [];
    const glyphs: DOMRect[] = [];
    let revealSkipped = false;
    const boundary = this.measurement.blockContainer(source.element);
    const within = (candidate: Element): boolean => this.source.roots.some((root) => root.contains(candidate))
      || this.source.ranges.some((range) => {
        const container = range.commonAncestorContainer;
        return container instanceof Element && container.contains(candidate);
      });
    const style = (element: Element): MeasuredRunStyle => this.measurement.runStyle(element, undefined, boundary, within);
    const visit = (node: Node): void => {
      if (source.range && !source.range.intersectsNode(node)) return;
      const element = node.nodeType === Node.ELEMENT_NODE ? node as Element : node.parentElement!;
      if (element.closest(REVEAL_HIDDEN)) { revealSkipped = true; return; }
      if (node.nodeType === Node.ELEMENT_NODE) {
        this.measurement.assertTextElement(element);
        if (element.matches("br")) {
          if (!element.getClientRects().length) return;
          builder.lineBreak();
          const range = element.ownerDocument.createRange();
          range.selectNode(element);
          const boxes = Array.from(range.getClientRects());
          rects.push(...boxes);
          glyphs.push(...boxes);
        }
        for (const child of element.childNodes) visit(child);
      } else if (node.nodeType === Node.TEXT_NODE) {
        if (!this.measurement.painted(element)) { this.unpainted = true; return; }
        const range = node.ownerDocument!.createRange();
        range.selectNodeContents(node);
        const runStyle = style(element);
        const target = hasDisplacedInlineAncestor(element, source, this.measurement) ? excludedRects : rects;
        const boxes = Array.from(range.getClientRects());
        target.push(...boxes);
        glyphs.push(...boxes);
        builder.text(node.nodeValue ?? "", runStyle, element.closest("a[href]")?.getAttribute("href") ?? null,
          this.measurement.style(element).whiteSpaceCollapse, source.code);
      }
    };
    source.nodes.forEach(visit);
    return { runs: builder.finish(() => style(source.element),
      (runStyle) => this.measurement.recordRunStyle(runStyle)), rects, excludedRects, glyphs,
      revealSkipped };
  }

  private add(source: ParagraphSource, listOwnership = true): void {
    if (this.measurement.style(source.element).direction === "rtl") {
      throw new Error("right-to-left text is not supported by pptx export yet");
    }
    if (this.measurement.style(source.element).textAlignLast !== "auto") throw new Error("text-align-last is not supported by pptx export yet");
    const { runs, rects, excludedRects, glyphs, revealSkipped } = this.readRuns(source);
    const paragraph = this.measurement.paragraph(source, runs);
    const forcedLines = 1 + runs.reduce((total, run) => total + run.breakBefore, 0);
    const { count: lines, ambiguous } = textLineGeometry(rects, excludedRects);
    // Missing/non-finite geometry cannot prove the absence of a soft wrap.
    const uncertain = ambiguous || glyphs.some((rect) => ![rect.top, rect.bottom, rect.height].every(Number.isFinite))
      || (runs.length > 0 && lines < forcedLines);
    paragraph.softWrapped = uncertain || lines > forcedLines;
    if (source.range) this.rangeGeometry.set(source.range, {
      rects: revealSkipped ? glyphs : Array.from(source.range.getClientRects()), top: 0, bottom: 0
    });
    this.pending.push({ source, paragraph, rects, excludedRects, glyphs });
    if (listOwnership) this.assignList(paragraph, source.element);
    this.paragraphs.push(paragraph);
  }

  private assignList(paragraph: MeasuredParagraph, element: Element): void {
    const item = this.closestWithinFragment(element, "li");
    if (!isListItem(item)) return;
    const list = item.parentElement!;
    if (!this.root.contains(list) && item !== this.root) return;
    const count = this.itemCounts.get(item) ?? 0;
    const marker = this.measurement.listMarker(item)?.paint ?? { style: "none" as const };
    const numbered = numberedMarker(marker.style);
    if (!numbered) this.startedLists.delete(list);
    const start = numbered && count === 0 && this.startedLists.get(list) !== marker.style
      ? ordinal(item, list) : null;
    if (numbered) this.startedLists.set(list, marker.style);
    let level = 0;
    for (let parent = item === this.root ? null : item.parentElement;
      parent && this.root.contains(parent); parent = parent.parentElement) {
      if (parent.matches("li")) level += 1;
      if (parent === this.root) break;
    }
    paragraph.level = level;
    paragraph.list = { start, continuation: count > 0, marker,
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

function isListItem(element: Element | null): element is HTMLLIElement {
  return !!element?.matches("li") && !!element.parentElement?.matches("ol,ul");
}

function numberedMarker(style: ListMarkerKind["style"]): boolean {
  return ["decimal", "lower-alpha", "upper-alpha", "lower-roman", "upper-roman"].includes(style);
}

function supportedOrdinal(style: ListMarkerKind["style"], value: number): boolean {
  // CSS continues aa, ab beyond z; this cap is conservative until the alpha
  // scheme beyond z has been measured in PowerPoint.
  const max = ["lower-alpha", "upper-alpha"].includes(style) ? 26
    : ["lower-roman", "upper-roman"].includes(style) ? 3999 : 32767;
  return Number.isInteger(value) && value >= 1 && value <= max;
}

function ordinal(item: HTMLLIElement, list: Element): number {
  const index = Array.from(list.children).filter(isListItem).indexOf(item);
  if (index < 0) throw new Error("Unable to measure list ordinal: item is absent from its list");
  // Only ol defines start; an authored start on ul has no numbering semantics.
  return (list.matches("ol") ? (list as HTMLOListElement).start : 1) + index;
}
