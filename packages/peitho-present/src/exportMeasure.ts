/**
 * DOM contract with render_export_measure_document
 *
 * - The built bundle is var PeithoExportMeasure = (() => …)(). Task 7 embeds it
 *   inside its own bootstrap IIFE, then calls
 *   PeithoExportMeasure.measureExport(document, { timeoutMs, quietPeriodMs }), which resolves to the
 *   JSON string. The document's own ready signal means only that announcement
 *   and reveal expansion are done and measureExport may be called. This module
 *   does not mount or reveal slides; measureExport itself waits for document load,
 *   fonts, and images.
 * - Capture entry points on the same scoped bundle (no window globals):
 *   PeithoExportMeasure.isolateExportRaster(document, {key, step, fragment}) -> string;
 *   PeithoExportMeasure.restoreExportRaster(document) -> null;
 *   PeithoExportMeasure.prepareExportBackground(document, {key, step}) -> string.
 *   CDP uses the callable document[Symbol.for("peitho.export.measure")] object:
 *   await api({timeoutMs,quietPeriodMs}); api.isolateRaster({key,step,fragment});
 *   api.restoreRaster(); api.prepareBackground({key,step}). The existing callable
 *   measure shape is unchanged. Isolation JSON is {key,step,fragment,clip,rect,overflow,trim?:true};
 *   background JSON is {key,step,clip,diagnostics:[{key,step,slot,fragment,kind,detail?}]}.
 *   Optional detail is an English explanation for Task 11's note output.
 *   clip is {x,y,width,height} in document CSS pixels (including scroll offsets).
 *   Raster rect is the original, unsnapped measured fragment border-box union translated
 *   into those same document coordinates; ExportMeasurement keeps its original
 *   slide-relative rect. The PNG belongs at clip, which may differ from rect.
 *   clip unions the root border boxes, descendant element boxes and individual
 *   visible text ranges, excluding hidden descendants and reveal-hidden subtrees,
 *   then snaps outward to whole CSS pixels (floor x/y, ceil right/bottom) before
 *   intersecting the slide. No outsets from root decoration
 *   retained in the background are added. Outside markers have no CSSOM extent:
 *   their rasters capture the full canvas width and one line pitch above/below
 *   the fragment ink, carry trim:true, and are trimmed to alpha bounds in Rust.
 *   Unflagged captures keep their original bytes and placement.
 *   Keep rect for layout/root-decoration
 *   geometry; place the picture using clip minus the background page clip origin.
 *   An empty slide intersection or invalid bounds is a located ExportCaptureClipError.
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
 *   Forging data-peitho-export-measured cannot replace this private state.
 *   A missing/changed measured node is ExportCaptureDomError; unknown ownership is
 *   ExportCaptureOwnershipError. An ancestor underline mixing static layout text
 *   and editable content is also an ownership error: keeping it doubles the
 *   editable underline; hiding it erases the static underline. Generated-only
 *   text stays painted with generated-decoration reporting any omitted segment
 *   of its propagated underline/strike. Uncovered whitespace is not static layout
 *   text; joining-decoration reports its omitted underline/strike segment.
 *   Horizontal AND vertical rects stay exactly
 *   equal (non-finite values are changes), else ExportCaptureLayoutError names
 *   the page/slot/fragment. One inspection plan classifies hidden-by-paint
 *   fragments before native measurement. If a painted inline fragment needs a
 *   raster, the whole inline slot uses one element-rooted capture. List markers
 *   belong to their native item, retained background, or complete raster item.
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
 *   List level and marker hanging stay structural. marginLeftPx is relative to the text body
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
 *   A retained li paint value still containing currentcolor, or a marker text
 *   stroke, classifies the fragment as unseparableMarkerPaint before any native
 *   ownership is recorded. ::marker cannot restore its inherited stroke width
 *   independently of hidden item text. Other elements keep
 *   the normal fill-based hiding and preserve color/currentColor.
 *   Run color is computed -webkit-text-fill-color, resolving currentcolor.
 *   Text-clipped backgrounds stay as glyph pixels with clip-text diagnostics
 *   at every affected fragment, even for slot/layout-ancestor owners. Transparent
 *   foreground fill preserves this background glyph mask; solid child foreground
 *   is hidden here and recreated with its actual fill by the editable run.
 *   Every recorded generated ::before/::after gets an explicit rule restoring its
 *   measured text/box paint and visibility. Its private data-peitho-export-keep
 *   attribute, inline styles, and injected stylesheet (inner rule count and CSSOM) are
 *   explicitly registered guard mutations; other attribute changes are errors.
 *   Inline highlight owners must belong to the fragment or inline slot container;
 *   layout ancestors never supply highlights. One fragment classifier inspects
 *   text/code/table/picture content before native measurement. Embedded elements,
 *   RTL, unsupported alignment and unsupported text geometry become typed raster
 *   reasons; native assertions remain invariant checks. Color emoji need Chrome
 *   verification; text fill alone is not evidence that a color-font glyph hid.
 * - Raster isolation is reversible and paint-only. It hides other content and
 *   excludes the fragment's own box paint (shape-owned and background-owned),
 *   including border images, while keeping root compositing effects (filter,
 *   backdrop-filter, mix-blend-mode) and raster descendants. A single root's generated content stays
 *   in the background; interior generated content stays in the raster. Multi-root
 *   groups and slot rasters carry their root box/generated paint in the picture.
 *   A slot raster has no wire BoxStyle: {rect,reasons}; its fragments carry
 *   slotRaster with null rects and empty boxes. A wrapping inline root's line
 *   boxes and ancestor text-clipped glyph masks paint in that one picture. Restyling is scoped to this page, its containing boxes, and overlapping
 *   outside elements. Every restyled element/pseudo disables transitions with
 *   !important, including restore. The shared document guard pins only infinite
 *   CSS animations on the default document timeline at local time zero;
 *   finite animations stay unchanged. Restore
 *   restores authored styles except that transitions remain disabled.
 *   The CDP caller captures its clip at scale
 *   factor 2 with a transparent canvas before restoreRaster(). Each page's
 *   rasters must complete isolation/capture/restore before prepareBackground().
 *   Background preparation is terminal for the DOCUMENT, even on mutation/guard
 *   failure: measure/isolate/restore subsequently throw ExportCaptureStateError.
 *   All needed rasters across pages therefore precede any background preparation.
 *   Further pages may prepare backgrounds, once each; discard the document last.
 *   Capture/state failures never publish a partial result. Reveal-hidden subtrees
 *   stay under stepState's control; only the selected background page is changed.
 * - Document load uses timeoutMs (default 30000); fonts and images share a second
 *   timeoutMs budget. DOM settling may extend that budget by quietPeriodMs,
 *   supplied by Rust. A quiet period is followed by a resource recheck; new work
 *   requires another quiet period before measurement. Pending resources keep
 *   their own errors, and only observed changes can cause an unsettled-page error.
 *   Wait for readyState === "complete" (window load), including stylesheets and
 *   their @imports, before forcing layout and reading fonts.ready. Measured slide
 *   images are made eager before waiting. fonts.ready also resolves when a face
 *   failed; Task 9's actual-font probe detects fallback.
 * - script#peitho-export-pages contains the ordered Rust JSON array of
 *   {key, step, slots: [{name, empty,tables?:string[]}]}. slots is in declaration order.
 *   tables lists IR table ids independently of script-injected DOM elements.
 *   An IR table fragment root must be the table element itself, exactly once;
 *   a wrapper or multiple roots remains a renderer contract error.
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
 *   with data-peitho-export-raster on the element carrying data-peitho-frag.
 *   IR-determined native refusals carry their typed reason in that hint; the
 *   renderer and validator share the same IR classification.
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
 *   CSS hiding reports Hidden with a null rect and no shape-owned paint. Partial
 *   CSS hiding rasterizes the visible fragment instead. Hidden fragments own no
 *   capture paint, so layout replacements remain in the background.
 * - Slot-frame sizing temporarily inserts an in-flow block span as wide as the
 *   slide root's content box, with zero height/margins/padding/border. Growth of
 *   the candidate's content-box width makes a text-accepting slot use its parent.
 *   The slide root and table cells are never probed. Remove the span before the
 *   guard's post-read comparison: this guard observes persistent layout changes,
 *   not the transient effects of the width probe. Cache decisions per candidate.
 *   Paragraph margins always report their block container's measured content
 *   edges. Every paragraph measures its exported glyphs before probes. Left
 *   first-line displacement uses the firstLineIndent variant; a single center/right
 *   line uses alignmentShift with its measured width for Rust validation.
 *   Offsets within one Chrome layout unit are omitted. Unrepresentable measured
 *   displacement rasterizes when a retained box occupies the displaced gap;
 *   spacing of exported content keeps main's native geometry. Multi-fragment
 *   inline slots inspect gaps against the shared paragraph's exported glyphs;
 *   their joining whitespace and sibling fragments do not count for #904.
 *   A retained box between the DOM-first and DOM-last exported glyph rasterizes
 *   the fragment when it shares a line with exported ink. Out-of-flow boxes do
 *   not count. Rect-less pseudos use DOM position regardless of wrapping, except
 *   provably empty, unpainted inline pseudos. Existing reasons take precedence;
 *   #810 still sees the same boxes, including sibling embedded elements.
 *   Ancestors in the paragraph's block formatting context add their ::before
 *   pseudos and floated element children outside this fragment to the same
 *   line-start boxes; only computed left/inline-start floats are collected.
 *   Element floats use layout rects even when hidden and must occupy the first
 *   line's gap. Child collection descends only through contents wrappers;
 *   contents ancestors contribute after their next box-generating ancestor
 *   rules out flex/grid items. Independent contexts, including overflow-x/y
 *   other than visible/clip, flow-root display tokens and table displays, stop
 *   collection; contents creates no boundary.
 *   #810 alone decides native indentation or raster fallback;
 *   #904 is unchanged. A collected rect-less ancestor pseudo explains any
 *   unrepresentable first-line gap, even below the float, yielding a correctly
 *   placed picture. Right floats remain uncovered.
 *   An unrepresentable gap makes the whole slot one picture. Generated content
 *   participates only in inline flow (including display:contents) or as a float. Before
 *   pseudos can occupy the first line's start; after pseudos can occupy the last
 *   line's center/right end. Absolute/fixed and ordinary block pseudos cannot.
 *   softWrapped compares the paragraph's distinct Range line positions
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
 *   disagreement is a typed shifted-inline raster reason. When B - T <= 0.5,
 *   start remains T.
 *   For its midpoint m, start = (m < B || B - T <= 0.5) ? T : B.
 *   Vertical positions come from probes. The block END probe reads
 *   the last line's bottom. Probes add no wrap opportunities. They sit at the
 *   segment edges of the container directly holding inline content: block-level
 *   children are descended into uniformly, even under pre, p, headings or cells.
 *   Range probes sit inside boundary comments. They never enter inline descendants;
 *   this also measures blank final lines. Nested Range markers are rejected.
 *   A Range spanning multiple lines is rasterized if it starts mid-line without
 *   a singleton paragraph's measured first-line indent:
 *   midLine = (B - T > 0.5) && (m < B).
 *   Ordinary glyph groups count lines; displaced/atomic glyphs add groups only
 *   outside all ordinary groups' vertical spans. Direct flex/grid text and columns
 *   below the slide root are classified as raster. Unrendered probes and inverted
 *   extents remain measurement errors. Native inline line geometry reuses the
 *   classifier's probe inspection, so the document is probed only once.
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
 *   Page-number softWrapped compares its content width to a text-wrap-mode: nowrap
 *   max-content probe in capture's first cascade layer, using the shared geometry
 *   tolerance and restoring the rule synchronously. No-wrap themes skip the probe.
 *   Each page also carries the root's computed run style, line pitch and alignment.
 *   Never remove page-number/total attributes. A null measurement
 *   leaves the number fully painted, including an in-flow number. Otherwise hide
 *   exactly the recorded pseudo; if it owns box decoration, retain that box, hide
 *   only its text, and emit page-number-decoration. Other root pseudos stay.
 * - The returned Promise<string> is the complete JSON payload. Success sets
 *   data-peitho-export-measured="true"; failure rejects and sets the first specific
 *   data-peitho-export-measure-error. Task 7's data-peitho-export-error is also terminal.
 */
import type { ExportMeasurement } from "../../../bindings/ExportMeasurement";
import type { MeasuredPage } from "../../../bindings/MeasuredPage";
import type { MeasuredSlot } from "../../../bindings/MeasuredSlot";
import type { MeasuredFragment } from "../../../bindings/MeasuredFragment";
import type { FragmentRasterReason } from "../../../bindings/FragmentRasterReason";
import type { RasterReason } from "../../../bindings/RasterReason";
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
import { guardMeasurementProbes, inspectLineBoxes, measureLineBoxes, hasDisplacedInlineAncestor, textLineGeometry, containsGlyphMidpoint, NON_TEXT } from "./exportLineBoxes";
import type { InspectedLines, LineBox, ParagraphSource } from "./exportLineBoxes";
import { beginExportMeasurement, checkExportMeasurementDocument, completeExportMeasurement, failExportMeasurement, recordCaptureGuard, withoutExportTransitions,
  ERROR, REVEAL_HIDDEN, CAPTURE_KEEP, BOX_PAINT } from "./exportCapture";
import type { RecordedPage, RecordedElement, RecordedPaint, RecordedPseudo, RecordedFragment, PaintProperty, ExportDecorationDiagnostic } from "./exportCapture";
export { prepareExportBackground, isolateExportRaster, restoreExportRaster } from "./exportCapture";
export type { ExportPageIdentity, ExportRasterIdentity, ExportCaptureClip,
  ExportBackgroundPreparation, ExportRasterPreparation, ExportDecorationDiagnostic } from "./exportCapture";

const MEASURED = "data-peitho-export-measured";
const PARAGRAPH = "p,h1,h2,h3,h4,h5,h6,pre,figcaption,td,th";
const BLOCK = `${PARAGRAPH},ul,ol,li,blockquote,table,thead,tbody,tfoot,tr,div,figure`;
// Chrome 158 reports padding as 8.8px while layout uses 8.796875px (1/64px).
// Only cell-origin subtraction tolerates this computed-style rounding.
import { CELL_PADDING_ROUNDING_PX, EMU_PER_CSS_PX } from "../../../bindings/ExportTextGeometry";

function cellFirstLineGap(top: number, bodyTop: number): number {
  const gap = top - bodyTop;
  return gap < 0 && gap > -CELL_PADDING_ROUNDING_PX ? 0 : gap;
}
// Shared with Rust TEXT_END_TOLERANCE_PX: one Chrome layout unit.
const GEOMETRY_TOLERANCE_PX = 1 / 64;
const SIDES = ["Left", "Top", "Right", "Bottom"] as const;
type PageRecord = Pick<MeasuredPage, "key" | "step"> & {
  slots: Array<{ name: string; empty: boolean; tables?: string[] }>;
};
type FragmentSource = { id: string; roots: Element[]; ranges: Range[]; inlineRanges?: Range[];
  inlineParagraphs?: Map<Element, ParagraphGeometry>;
  multiFragment?: boolean; scope?: "slot"; table?: boolean };
type ParagraphGeometry = {
  rects: DOMRect[]; excludedRects: DOMRect[]; glyphs: DOMRect[]; textGlyphs: DOMRect[]; retainedBoxes: RetainedInlineBox[];
};
type PendingParagraph = ParagraphGeometry & {
  source: ParagraphSource; paragraph: MeasuredParagraph; multiFragment: boolean;
  slotParagraph?: ParagraphGeometry;
  cellTop?: number; body?: Rect; cell?: Rect;
};
// Generated inline boxes are located by their adjoining pre-probe glyphs;
// element/text boxes also retain their measured rects to exclude other lines.
type RetainedInlineBox = { position: number } & (
  { rects: DOMRect[]; element: Element; pseudo?: undefined }
  | { rects?: undefined; element?: undefined; pseudo: { element: Element; selector: "::before" | "::after" } });
// #810 and #904 share this strict vertical intersection; touching edges are not overlap.
const overlapsLineInk = (rect: DOMRect, ink: DOMRect[]): boolean =>
  ink.some(glyph => Math.min(rect.bottom, glyph.bottom) > Math.max(rect.top, glyph.top));
type NativePicture = { rect: Rect; crop: { l: number; t: number; r: number; b: number } | null; radius: number };
type FragmentDecision = { kind: "hidden" } | { kind: "raster"; reason?: RasterReason }
  | { kind: "native"; grid?: Rect; picture?: NativePicture; frameless?: boolean };
type TextPlan = {
  paragraphs: MeasuredParagraph[]; pending: PendingParagraph[]; styles: MeasuredRunStyle[];
  cells: Map<Element, MeasuredParagraph[]>; elements: Set<Element>;
  lines: Extract<InspectedLines, { kind: "native" }>;
  rect: Rect | null;
};
type InspectedText = { kind: "native"; plan: TextPlan } | { kind: "raster"; reason: FragmentRasterReason };
const PICTURE_ROOT = "img";
type FragmentPaint = { bounds: Rect | null;
  hasContent: boolean; hasPaint: boolean; clippedDecorationOnly: boolean; partial: boolean };
type RangeGeometry = { rects: DOMRect[]; top: number; bottom: number };
type AncestorClip = { left: number; top: number; right: number; bottom: number; rounded: boolean };
type ClipPolicy = "visibility" | "main";
type PaintTarget = "content" | "box";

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

class ExportUnsupportedContentError extends MeasurementError {
  constructor(context: string, tag: string) {
    super(`ExportUnsupportedContentError: ${context}: non-text ${tag} inside editable text`);
    this.name = "ExportUnsupportedContentError";
  }
}

class ExportPageUnsettledError extends MeasurementError {
  constructor(timeoutMs: number, quietPeriodMs: number, changes: number, observedMs: number,
    lastChangeMs: number, lastChange: string) {
    super(`ExportPageUnsettledError: page was still changing when the ${timeoutMs / 1000} second readiness budget plus ${quietPeriodMs}ms quiet period ended; observed ${changes} DOM change${changes === 1 ? "" : "s"} during the last ${observedMs}ms; last change ${lastChangeMs}ms ago${lastChange}`);
    this.name = "ExportPageUnsettledError";
  }
}

export type MeasureExportOptions = { timeoutMs?: number; quietPeriodMs: number };

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function terminalError(doc: Document): string | null {
  return doc.documentElement.getAttribute(ERROR) ?? doc.documentElement.getAttribute("data-peitho-export-error");
}

/** Measure once on demand; a failed document cannot later publish a partial success. */
export async function measureExport(
  doc: Document = document,
  { timeoutMs = 30000, quietPeriodMs }: MeasureExportOptions
): Promise<string> {
  const cleanups: Array<() => void> = [];
  doc.documentElement.removeAttribute(MEASURED);
  try {
    const capturePages = beginExportMeasurement(doc);
    const prior = terminalError(doc);
    if (prior !== null) throw new Error(prior);
    if (!Number.isFinite(timeoutMs) || timeoutMs <= 0) {
      throw new Error("Invalid export measurement timeoutMs: expected a finite number greater than 0");
    }
    if (!Number.isFinite(quietPeriodMs) || quietPeriodMs <= 0) {
      throw new Error("Invalid export measurement quietPeriodMs: expected a finite number greater than 0");
    }
    const win = doc.defaultView;
    if (!win) throw new Error("export measurement requires a document with a defaultView");
    const slides = Array.from(doc.querySelectorAll("section.peitho-slide"));
    for (const slide of slides) {
      for (const image of slide.querySelectorAll("img")) image.setAttribute("loading", "eager");
    }
    if (doc.readyState !== "complete") await waitForExportDocument(doc, win, timeoutMs, cleanups);
    const readinessDeadline = Date.now() + timeoutMs;
    await waitForExportSettle(doc, win, timeoutMs, quietPeriodMs, readinessDeadline, cleanups);
    const measurement = new Measurement(doc, win, capturePages).read();
    const error = terminalError(doc);
    if (error !== null) throw new Error(error);
    const json = JSON.stringify(measurement);
    doc.documentElement.setAttribute(MEASURED, "true");
    completeExportMeasurement(doc);
    return json;
  } catch (error) {
    doc.documentElement.removeAttribute(MEASURED);
    failExportMeasurement(doc);
    if (!doc.documentElement.hasAttribute(ERROR)) doc.documentElement.setAttribute(ERROR, message(error));
    throw error;
  } finally {
    for (const cleanup of cleanups) cleanup();
  }
}

async function waitForExportSettle(
  doc: Document,
  win: Window,
  timeoutMs: number,
  quietPeriodMs: number,
  resourceDeadline: number,
  cleanups: Array<() => void>
): Promise<void> {
  let quietTimer: number | undefined;
  let timeoutTimer: number | undefined;
  const settleDeadline = resourceDeadline + quietPeriodMs;
  let observing = false;
  let observationStarted = 0;
  let lastChangeAt = 0;
  let quietSince = 0;
  let quiet: (() => void) | undefined;
  let changes = 0;
  let lastChange = "";
  const changed = (records: MutationRecord[]): void => {
    if (records.length === 0) return;
    changes += records.length;
    lastChangeAt = quietSince = Date.now();
    const target = records.at(-1)?.target;
    const element = target instanceof Element ? target : target?.parentElement;
    const key = element?.closest("[data-slide-key]")?.getAttribute("data-slide-key");
    lastChange = element ? ` at ${key ? `slide '${key}' ` : ""}<${element.tagName.toLowerCase()}>` : "";
    if (quiet) {
      win.clearTimeout(quietTimer);
      quietTimer = win.setTimeout(quiet, quietPeriodMs);
    }
  };
  const observer = new MutationObserver(changed);
  try {
    for (;;) {
      const slides = Array.from(doc.querySelectorAll("section.peitho-slide"));
      const images = slides.flatMap(slide => Array.from(slide.querySelectorAll("img")));
      // Retain queued authored changes, then drain only our synchronous eager
      // writes. MutationObserver callbacks cannot interleave this synchronous block.
      changed(observer.takeRecords());
      for (const image of images) {
        if (image.getAttribute("loading") !== "eager") image.setAttribute("loading", "eager");
      }
      observer.takeRecords();
      // Parsed content (including a late mount) may initiate fonts only on layout.
      checkExportMeasurementDocument(doc);
      doc.documentElement.getBoundingClientRect();
      const version = changes;
      const newWork = doc.fonts?.status === "loading" || images.some(image =>
        !image.complete && (image.hasAttribute("src") || image.currentSrc));
      const remaining = Math.max(0, resourceDeadline - Date.now());
      // Never race resource errors with the DOM deadline: an unloaded image or
      // font must identify itself, even if mutations consumed the quiet window.
      await Promise.all([
        waitForExportFonts(doc, win, remaining, timeoutMs, cleanups),
        ...slides.map(slide => waitForImages(slide, cleanups, {
          errorMessage: src => `Unable to load image ${src}`,
          timeout: { ms: remaining, errorMessage: src => `Image ${src} timed out after ${timeoutMs}ms` }
        }))
      ]);
      if (!observing) {
        // Entry-point mutations (including eager image attributes) are over.
        // Observation starts after initial readiness, before any measurement probes.
        observer.observe(doc, { childList: true, attributes: true, characterData: true, subtree: true });
        observing = true;
        observationStarted = quietSince = Date.now();
      } else if (newWork || changes !== version) {
        quietSince = Date.now();
      }
      const quietRemaining = Math.max(0, quietPeriodMs - (Date.now() - quietSince));
      if (quietRemaining === 0) return;
      if (Date.now() >= settleDeadline) {
        if (changes > 0) throw new ExportPageUnsettledError(timeoutMs, quietPeriodMs, changes,
          Date.now() - observationStarted, Date.now() - lastChangeAt, lastChange);
        return;
      }
      await new Promise<void>((resolve) => {
        quiet = resolve;
        quietTimer = win.setTimeout(resolve, quietRemaining);
        // Recheck pending resources at their own deadline even while a script
        // continuously resets the DOM quiet timer.
        const wakeDeadline = Date.now() < resourceDeadline ? resourceDeadline : settleDeadline;
        timeoutTimer = win.setTimeout(resolve, Math.max(0, wakeDeadline - Date.now()));
      });
      quiet = undefined;
      win.clearTimeout(quietTimer);
      win.clearTimeout(timeoutTimer);
    }
  } finally {
    observer.disconnect();
    win.clearTimeout(quietTimer);
    win.clearTimeout(timeoutTimer);
  }
}

function waitForExportDocument(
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
      reject(new Error("export measurement timed out waiting for the document to finish loading"));
    }, timeoutMs);
    win.addEventListener("load", loaded);
    loaded();
  });
}

async function waitForExportFonts(
  doc: Document,
  win: Window,
  remainingMs: number,
  configuredTimeoutMs: number,
  cleanups: Array<() => void>
): Promise<void> {
  if (!doc.fonts) throw new Error("export measurement requires document.fonts");
  let timer: number | undefined;
  const cleanup = (): void => win.clearTimeout(timer);
  cleanups.push(cleanup);
  try {
    await Promise.race([
      doc.fonts.ready,
      new Promise<never>((_, reject) => {
        timer = win.setTimeout(() => {
          reject(new Error(`document.fonts.ready timed out after ${configuredTimeoutMs}ms`));
        }, remainingMs);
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

function computedPx(raw: string): number {
  return /^[+-]?(?:\d*\.)?\d+px$/.test(raw) ? Number.parseFloat(raw) : NaN;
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
  // Like styles, these values are read only during this measurement. Capture
  // uses recorded paint actions; remeasurement creates fresh caches.
  private readonly clipSurvival = new Map<Element, Partial<Record<PaintTarget, boolean>>>();
  private readonly runRects = new WeakMap<Node, DOMRect[]>();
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
  private context = "export measurement";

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

  /** One collector supplies paint inspection, paragraph planning and native
   * line geometry, including br rects and skipped hidden whitespace. */
  glyphRects(node: Node): DOMRect[] {
    let boxes = this.runRects.get(node);
    if (!boxes) {
      const range = this.doc.createRange();
      if (node.nodeType === Node.TEXT_NODE) range.selectNodeContents(node);
      else range.selectNode(node);
      boxes = Array.from(range.getClientRects());
      this.runRects.set(node, boxes);
    }
    return boxes;
  }

  read(): ExportMeasurement {
    checkExportMeasurementDocument(this.doc);
    const node = this.doc.getElementById("peitho-export-pages");
    if (!node) throw new Error("Missing Rust page records: script#peitho-export-pages");
    let records: unknown;
    try { records = JSON.parse(node.textContent ?? ""); }
    catch (error) { throw new Error(`Unable to parse Rust export measurement page records: ${message(error)}`); }
    if (!Array.isArray(records) || records.some((record) => !record || typeof record !== "object"
      || typeof record.key !== "string" || !record.key.trim()
      || !Number.isSafeInteger(record.step) || record.step < 0
      || !Array.isArray(record.slots) || record.slots.some((slot: unknown) => {
        if (!slot || typeof slot !== "object") return true;
        const declaration = slot as { name?: unknown; empty?: unknown; tables?: unknown };
        return typeof declaration.name !== "string" || !declaration.name.trim()
          || typeof declaration.empty !== "boolean"
          || (declaration.tables !== undefined && (!Array.isArray(declaration.tables)
            || declaration.tables.some(id => typeof id !== "string" || !id.startsWith(`${declaration.name}:`))));
      }))) {
      throw new Error("Invalid Rust export measurement page records: expected an array of "
        + "{key: string, step: non-negative safe integer, slots: [{name: string, empty: boolean}]}");
    }
    const sections = Array.from(this.doc.querySelectorAll("section.peitho-slide"));
    if (sections.length !== records.length) {
      throw new Error(`export measurement slide section count: expected ${records.length}, found ${sections.length}`);
    }
    for (const section of sections) {
      if (!(records as PageRecord[]).some((record) => this.matchesPage(section, record))) {
        throw new Error(`export measurement slide section ${JSON.stringify(section.getAttribute("data-slide-key"))} `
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
        mutations: this.capturePages[0]?.mutations ?? new Map(), keeps: new Map(), tag: `p${this.capturePages.length}`,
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
        ? this.slot(record.slots[index].name, slot, record.slots[index].tables) : slot);
      this.checkFragmentsCollected();
      // A single inline slot can belong to several fragment Ranges. Finish all
      // run/decoration decisions before recording its shared-node paint actions.
      for (const { source, measured, slot } of this.pendingCaptures) {
        this.captureSlot = slot;
        this.recordFragmentCapture(source, measured);
      }
      this.recordTextDecorators();
      const pageNumber = this.pageNumber();
      // Root text-align is page-level authority; unsupported values remain errors.
      const rootStyle = { style: this.runStyle(this.slide), linePitchPx: this.lineHeight(this.slide),
        align: this.textAlign(this.style(this.slide), true) };
      // Fragment guards run first so a changed fragment carries its full identity.
      for (const [index, slot] of measuredSlots.entries()) {
        if (Array.isArray(slot)) for (const root of slot) recordCaptureGuard(this.capturePage,
          `export measurement page ${record.key} step ${record.step} slot ${record.slots[index].name}`, root);
      }
      recordCaptureGuard(this.capturePage, `export measurement page ${record.key} step ${record.step}`, this.slide);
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
        && element?.hasAttribute("data-peitho-export-raster") && !element.hasAttribute("data-peitho-frag")) {
        const fail = (): never => {
          throw new Error("data-peitho-export-raster must be on the element carrying data-peitho-frag");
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

  private slot(name: string, roots: Element[], tables: string[] = []): MeasuredSlot {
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
          value = { id, roots: [], ranges: [], table: tables.includes(id) };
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
      const pendingStart = this.pendingCaptures.length;
      const transfersBefore = new Map([...this.transfers].map(([element, properties]) => [element, new Set(properties)]));
      const decoratorsBefore = new Set(this.textDecorators);
      if (accepts === "inline") {
        const inlineRanges = [...sources.values()].flatMap(source => source.ranges);
        const inlineParagraphs = new Map<Element, ParagraphGeometry>();
        for (const source of sources.values()) Object.assign(source, { inlineRanges, inlineParagraphs,
          multiFragment: sources.size > 1 || inlineRanges.length > 1 });
      }
      const fragments = Array.from(sources.values(), (fragment) => this.fragment(fragment, imageSlot, frame));
      const reasons = fragments.flatMap(fragment => {
        if (accepts !== "inline" || fragment.content.kind !== "raster") return [];
        if (fragment.content.reason?.kind !== "fragment") {
          throw new Error("inline slot raster invariant: typed fragment reason required");
        }
        return [{ fragment: fragment.id, reason: fragment.content.reason.reason }];
      });
      if (accepts !== "inline" || !reasons.length) return { name, frame, fragments };
      if (roots.length !== 1) {
        throw new Error("inline slot raster invariant: one slot root and typed triggering reasons required");
      }
      // Discard native run transfers before assigning the whole slot to its
      // single element-rooted capture. The inline root paints a box per line;
      // all its paint belongs to the picture, never a native union rectangle.
      this.pendingCaptures.splice(pendingStart);
      // Roll back the slot's entire editable-text transaction, including owners
      // above the root. Earlier slots keep their own transfers and decorators.
      this.transfers = transfersBefore;
      this.textDecorators = decoratorsBefore;
      const raster = this.fragment({ id: name, roots, ranges: [], scope: "slot" }, false, frame, true);
      if (!raster.rect) throw new Error("inline slot raster invariant: missing slot ink bounds");
      for (const fragment of fragments) if (fragment.content.kind !== "hidden") {
        fragment.content = { kind: "slotRaster" };
        fragment.rect = null;
        fragment.box = this.emptyBox();
        fragment.decorations = [];
      }
      return { name, frame, fragments, raster: { rect: raster.rect, reasons } };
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

  private fragment(source: FragmentSource, imageSlot: boolean, body: Rect, slotRaster = false): MeasuredFragment {
    return this.within(source.scope === "slot" ? "" : `fragment ${source.id}`, () => {
      this.fragmentClipsText = false;
      const guards = source.roots.length ? source.roots : Array.from(new Set(source.ranges.map((range) => {
        const node = range.commonAncestorContainer;
        const element = node.nodeType === Node.ELEMENT_NODE ? node as Element : node.parentElement!;
        return element.closest("[data-peitho-slot]")!;
      })));
      const walker = new TextMeasurement(this, guards, source, body);
      const first = source.roots[0] ?? source.ranges[0]?.startContainer as Element;
      const element = first.nodeType === Node.ELEMENT_NODE ? first as Element : first.parentElement!;
      const raster = source.roots.some((root) => root.hasAttribute("data-peitho-export-raster"));
      const images = source.roots.flatMap((root) => root.matches("img")
        ? [root] : Array.from(root.querySelectorAll("img")));
      // An IR table has exactly one table root. A script-injected table in
      // non-table IR is instead an embedded-element fallback.
      if (source.table && (source.roots.length !== 1 || !element.matches("table"))) {
        throw new Error("table fragment root must be the table element itself");
      }
      const rootRects = source.roots.filter((root) => this.generatesBox(root)).map((root) => this.rect(root));
      const rangeRects = source.ranges.flatMap(range => Array.from(range.getClientRects()).map(rect => this.relative(rect)));
      const bounds = union([...rootRects, ...rangeRects]);
      const paint = this.fragmentPaint(source);
      let decision: FragmentDecision = slotRaster ? { kind: "raster" } : this.classifyFragment(source, imageSlot, images, bounds, paint);
      let content: MeasuredContent;
      let nativeRect: Rect | null | undefined;
      if (decision.kind === "hidden") content = { kind: "hidden" };
      else if (decision.kind === "raster") content = { ...decision };
      else if (decision.frameless) content = { kind: "text", paragraphs: [], textEndPx: 0 };
      else if (decision.picture) {
        const src = images[0].getAttribute("src");
        if (src === null) throw new Error("picture img is missing src");
        const picture = decision.picture;
        nativeRect = picture.rect;
        content = { kind: "picture", src, opacity: this.opacity(images[0]), crop: picture.crop,
          cornerRadius: { px: picture.radius } };
      } else {
        const table = source.roots.length === 1 && element.matches("table") ? element as HTMLTableElement : null;
        const inspected = walker.inspect(table, rootRects);
        if (inspected.kind === "raster") {
          decision = { kind: "raster", reason: { kind: "fragment", reason: inspected.reason } };
          content = decision;
        } else if (table) {
          content = this.table(table, walker, inspected.plan);
          nativeRect = decision.grid;
        } else {
          nativeRect = inspected.plan.rect;
          content = { kind: "text", paragraphs: walker.read(inspected.plan), textEndPx: 0 };
        }
      }
      // A boxless/overflowing root cannot supply native shape geometry. Its
      // fallback still owns all visible descendant ink, rather than disappearing.
      const painted = nativeRect !== undefined ? nativeRect
        : decision.kind === "raster" && (!bounds || bounds.w <= 0 || bounds.h <= 0)
          ? paint.bounds : this.fragmentRect(source, rootRects);
      const rect = decision.kind === "hidden" || (decision.kind === "native" && decision.frameless) || painted === null || painted.w <= 0 || painted.h <= 0 ? null : painted;
      if (content.kind === "text") {
        if (rect === null) {
          if (decision.kind !== "native" || !decision.frameless) {
            throw new Error("native text classifier invariant: non-empty fragment has no rect");
          }
        } else content.textEndPx = walker.place(rect);
      }
      const ownBox = rootRects.length === 1 && rootRects[0].w > 0 && rootRects[0].h > 0;
      const box = slotRaster || rect === null || source.ranges.length || source.roots.length !== 1
        || (content.kind === "raster" && (!ownBox || this.style(element).display === "list-item"))
        ? this.emptyBox() : this.box(element);
      // An image's own box paint stays in the background at its original border
      // box. It must never acquire the replaced content's smaller shape geometry.
      if (rect !== null && images.length && (imageSlot || (!raster
        && source.roots.every(root => root.matches(PICTURE_ROOT))))) box.ownership = "background";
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

  /** Native text uses the inspected line extents for ranges, while fallback
   * geometry retains the DOM boxes. The inspected rect also owns placement. */
  fragmentRect(source: FragmentSource, rootRects: Rect[], ranges?: ReadonlyMap<Range, RangeGeometry>): Rect | null {
    const rects = [...rootRects];
    for (const range of source.ranges) {
      const geometry = ranges?.get(range);
      if (!geometry) {
        rects.push(...Array.from(range.getClientRects()).map(rect => this.relative(rect)));
        continue;
      }
      const boxes = geometry.rects;
      const bounds = union(boxes.map(rect => this.relative(rect)));
      if (bounds === null) continue;
      rects.push(boxes.some(rect => rect.height > 0)
        ? { ...bounds, y: geometry.top, h: geometry.bottom - geometry.top }
        : bounds);
    }
    return union(rects);
  }

  /** Paint visibility is independent of the root's formatting box. Paragraph
   * capabilities are inspected only by TextMeasurement's native source walk. */
  private fragmentPaint(source: FragmentSource): FragmentPaint {
    const elements = new Set<Element>();
    const texts: Text[] = [];
    const visit = (node: Node, range?: Range): void => {
      if (range && !range.intersectsNode(node)) return;
      const element = node instanceof Element ? node : node.parentElement!;
      if (element.closest(REVEAL_HIDDEN)) return;
      if (node.nodeType === Node.TEXT_NODE) {
        if (node.nodeValue?.trim()) texts.push(node as Text);
        return;
      }
      if (!(node instanceof Element)) return;
      elements.add(node);
      for (const child of node.childNodes) visit(child, range);
    };
    source.roots.forEach(root => visit(root));
    for (const range of source.ranges) Array.from(range.startContainer.childNodes).forEach(node => visit(node, range));
    const rects: Rect[] = [];
    const textPaint = texts.flatMap(text => {
      const element = text.parentElement!;
      // Preserve main's visibility-before-default-ignorable ordering for empty clips too.
      if (!this.contentPainted(element) || px(this.style(element).fontSize, "font-size") === 0) return [false];
      const boxes = this.glyphRects(text).filter(rect => rect.width > 0 && rect.height > 0);
      // Default-ignorable controls with no advance are not missing glyph ink.
      // A soft hyphen that actually paints at a line break still counts.
      if (!boxes.length && !text.data.replace(/\p{Default_Ignorable_Code_Point}/gu, "").trim()) return [];
      boxes.forEach(rect => rects.push(this.relative(rect)));
      return [boxes.length > 0];
    });
    const embedded = [...elements].filter(element => element.matches(NON_TEXT));
    const embeddedPaint = embedded.map(element => {
      if (!this.contentPainted(element)) return false;
      const rect = this.rect(element);
      if (rect.w <= 0 || rect.h <= 0) return false;
      rects.push(rect);
      return true;
    });
    let decoration = false;
    let decorationPaint = false;
    for (const element of elements) {
      // Keep potential decoration separate so a decoration-only fragment whose
      // paint is entirely clipped retains #889's Hidden result.
      if (!this.cssPainted(element)) continue;
      const rect = this.rect(element);
      if (rect.w <= 0 || rect.h <= 0) continue;
      const css = this.style(element);
      const paints = this.color(css.backgroundColor).a > 0 || css.backgroundImage !== "none" || css.boxShadow !== "none"
        || (px(css.outlineWidth || "0px", "outline width") > 0 && !["none", "hidden"].includes(css.outlineStyle)
          && this.color(css.outlineColor).a > 0)
        || this.borderImage(element) || SIDES.some(side => px(css[`border${side}Width`], "border width") > 0
          && !["none", "hidden"].includes(css[`border${side}Style`]) && this.color(css[`border${side}Color`]).a > 0);
      if (paints) {
        // Overflow clips content, never the box's own decoration.
        decoration = true;
        if (this.boxPainted(element)) {
          rects.push(rect);
          decorationPaint = true;
        }
      }
      if (this.pseudos(element).some(pseudo => this.pseudoPaints(element, pseudo))) {
        decoration = true;
        if (this.contentPainted(element)) {
          rects.push(rect);
          decorationPaint = true;
        }
      }
    }
    const hasContent = texts.some(text => text.data.replace(/\p{Default_Ignorable_Code_Point}/gu, "").trim().length > 0)
      || embedded.length > 0;
    const hasPaint = textPaint.some(Boolean) || embeddedPaint.some(Boolean) || (!hasContent && decorationPaint);
    return { bounds: union(rects), hasContent, hasPaint,
      clippedDecorationOnly: !hasContent && decoration && !decorationPaint,
      partial: [...textPaint, ...embeddedPaint].some(value => !value)
        || [...elements].some(element => this.isBlock(element) && !this.boxPainted(element)) };
  }

  /** #808's hidden decision also applies to retained DOM boxes. */
  private hiddenByPaint(paint: FragmentPaint, requiredRaster = false): boolean {
    return paint.clippedDecorationOnly || ((paint.hasContent || requiredRaster) && !paint.hasPaint);
  }

  private classifyFragment(source: FragmentSource, imageSlot: boolean, images: Element[], bounds: Rect | null,
    paint: FragmentPaint): FragmentDecision {
    // Empty IR text retains main's FramelessText state, including its silent
    // derivation behaviour. A zero root extent says nothing about descendant ink.
    const requiredRaster = source.roots.some(root => root.hasAttribute("data-peitho-export-raster"));
    if (this.hiddenByPaint(paint, requiredRaster)) return { kind: "hidden" };
    if (requiredRaster) {
      const hint = source.roots.find(root => root.hasAttribute("data-peitho-export-raster"))!.getAttribute("data-peitho-export-raster");
      return { kind: "raster", ...(hint ? { reason: JSON.parse(hint) as RasterReason } : {}) };
    }
    if (!paint.hasContent && !paint.hasPaint && ((!bounds || bounds.w <= 0 || bounds.h <= 0)
      || source.roots.some(root => !this.boxPainted(root)))) {
      return imageSlot || source.roots.some(root => root.matches("table"))
        ? { kind: "hidden" } : { kind: "native", frameless: true };
    }
    const table = source.roots.length === 1 && source.roots[0].matches("table")
      ? source.roots[0] as HTMLTableElement : null;
    if (table && !source.table) return { kind: "raster", reason: {
      kind: "fragment", reason: { kind: "embeddedElement", tag: "table" }
    } };
    if (imageSlot || (images.length > 0 && source.roots.every(root => root.matches(PICTURE_ROOT)))) {
      if (images.length !== 1 || source.roots.length !== 1 || !source.roots[0].matches("img")) {
        // This seam cannot distinguish script replacement from malformed DOM;
        // the renderer checks the original bare-img root before scripts run.
        const embedded = source.roots.flatMap(root => [root, ...root.querySelectorAll(NON_TEXT)])
          .find(root => root.matches(NON_TEXT));
        return { kind: "raster", reason: { kind: "fragment", reason: {
          kind: "embeddedElement", tag: embedded?.tagName.toLowerCase() ?? "img"
        } } };
      }
      const reason = this.pictureGeometryReason(this.style(images[0]));
      if (reason) return { kind: "raster", reason: { kind: "fragment", reason } };
      const picture = this.picture(images[0] as HTMLImageElement);
      // Native image rasters carry their cause; labels preserve main's wording.
      return picture === null ? { kind: "raster", reason: { kind: "fragment", reason: { kind: "unsupportedPicturePainting" } } }
        : picture.rect.w <= 0 || picture.rect.h <= 0 ? { kind: "hidden" } : { kind: "native", picture };
    }
    // Preserve main's table decision and note before inspecting cell paragraphs.
    if (table) {
      const grid = this.tableGrid(table);
      const tableReason = this.tableRasterReason(table, grid);
      if (tableReason !== null) return { kind: "raster", reason: { kind: "table", reason: tableReason } };
      if (!paint.partial) return { kind: "native", ...(grid ? { grid } : {}) };
    }
    if (paint.hasPaint && (bounds === null || bounds.w <= 0 || bounds.h <= 0)) {
      return { kind: "raster", reason: { kind: "fragment", reason: { kind: "boxlessRoot" } } };
    }
    if (paint.partial && paint.hasPaint) return { kind: "raster", reason: { kind: "fragment", reason: { kind: "partiallyHidden" } } };
    return { kind: "native" };
  }

  paragraphRasterReason(source: ParagraphSource): FragmentRasterReason | null {
    const style = this.style(source.element);
    if (style.direction === "rtl") return { kind: "rightToLeft" };
    if (this.normalizedTextAlign(style) === null) return { kind: "unsupportedAlignment", value: style.textAlign };
    if (style.textAlignLast !== "auto") return { kind: "textAlignLast", value: style.textAlignLast };
    return null;
  }

  textElementReason(element: Element, root: Element): FragmentRasterReason | null {
    if (element.matches(NON_TEXT) || (element.matches("table") && !root.matches("li,blockquote,td,th,.peitho-footnotes"))) {
      return { kind: "embeddedElement", tag: element.tagName.toLowerCase() };
    }
    if (this.listMarker(element)?.retainedGlyph) {
      const style = this.style(element);
      const unpinned = [...BOX_PAINT, "filter", "backdrop-filter", "mix-blend-mode"].some(property =>
        /\bcurrentcolor\b/i.test(style.getPropertyValue(property).replace(/"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/g, "")));
      const stroke = px(this.pseudoStyle(element, "::marker").getPropertyValue("-webkit-text-stroke-width") || "0px", "marker text stroke width") > 0;
      if (unpinned || stroke) return { kind: "unseparableMarkerPaint" };
    }
    return null;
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

  pseudoStyle(element: Element, selector: string): CSSStyleDeclaration {
    let entries = this.pseudoStyles.get(element);
    if (!entries) this.pseudoStyles.set(element, entries = new Map());
    let style = entries.get(selector);
    if (!style) entries.set(selector, style = this.win.getComputedStyle(element, selector));
    return style;
  }

  /** A generated box can share the adjoining text line in inline flow or as a float. */
  retainedPseudoBox(element: Element, selector: "::before" | "::after"): boolean {
    const style = this.pseudoStyle(element, selector);
    if (!style.content || ["none", "normal"].includes(style.content)
      || style.display === "none" || ["absolute", "fixed"].includes(style.position)
      || !this.contentPainted(element, style)) return false;
    // Pseudos have no DOM rects, so #808's fragment paint/clip inspection cannot
    // prove them hidden. After the shared CSS visibility check, err toward raster.
    return style.display === "contents" || style.display.startsWith("inline") || (!!style.cssFloat && style.cssFloat !== "none");
  }

  /** Rect-less pseudos are retained unless computed values prove no space or paint. */
  emptyInlinePseudo(element: Element, selector: "::before" | "::after"): boolean {
    const style = this.pseudoStyle(element, selector);
    return ['""', "''"].includes(style.content)
      && (style.display === "inline" || (style.display === "inline-block"
        && [style.width, style.height, style.minWidth, style.minHeight].every(value => value === "0px")))
      && SIDES.every(side => [style[`margin${side}`], style[`padding${side}`], style[`border${side}Width`]]
        .every(value => value === "0px"))
      && this.color(style.backgroundColor).a === 0 && style.backgroundImage === "none"
      && style.borderImageSource === "none" && style.boxShadow === "none"
      && style.filter === "none" && style.backdropFilter === "none"
      && ["none", "hidden"].includes(style.outlineStyle);
  }

  retainedBoxRects(node: Node): DOMRect[] {
    const owner = node instanceof Element ? node : node.parentElement;
    if (!owner || !(node instanceof Element ? this.boxPainted(owner) : this.contentPainted(owner))) return [];
    // Collapsible whitespace in this inline context paints no retained content,
    // including the renderer's separator outside adjacent fragment ranges.
    if (node.nodeType === Node.TEXT_NODE && !node.nodeValue?.trim()) return [];
    const range = this.doc.createRange();
    range.selectNode(node);
    const paint = this.fragmentPaint({ id: "", roots: node instanceof Element ? [node] : [],
      ranges: node instanceof Element ? [] : [range] });
    if (this.hiddenByPaint(paint)) return [];
    return (node instanceof Element ? Array.from(node.getClientRects()) : this.glyphRects(node))
      .filter(rect => rect.width > 0 && rect.height > 0);
  }

  private pseudo(element: Element, selector: RecordedPseudo["selector"], marker = false): RecordedPseudo | null {
    const style = this.pseudoStyle(element, selector);
    if (!marker && (!style.content || ["none", "normal"].includes(style.content) || style.display === "none")) return null;
    const value = (property: string, fallback: string): string => style.getPropertyValue(property) || fallback;
    const decoration = style.backgroundImage !== "none" || style.boxShadow !== "none"
      || (!!style.borderImageSource && style.borderImageSource !== "none")
      || this.color(style.backgroundColor).a > 0
      || (!!style.outlineStyle && !["none", "hidden"].includes(style.outlineStyle)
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
  listMarker(element: Element, raster = false): RecordedElement["marker"] {
    if (this.listMarkers.has(element)) {
      const marker = this.listMarkers.get(element)!;
      if (marker && raster) { marker.owner = "raster"; marker.retainedGlyph = false; }
      return marker;
    }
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
      marker = { pseudo, paint, retainedGlyph: !raster && paint.style === "none" && glyph,
        owner: raster ? "raster" : paint.style === "none" ? "background" : "native",
        capturePitch: (glyph || image)
          ? Math.max(this.lineHeight(element), px(markerStyle.fontSize, "marker font-size")) : null };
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

  private note(fragment: RecordedFragment, kind: ExportDecorationDiagnostic["kind"], detail?: string): void {
    if (fragment.diagnostics.some((note) => note.kind === kind)) return;
    fragment.diagnostics.push({ key: this.capturePage.key, step: this.capturePage.step,
      slot: fragment.slot, fragment: fragment.target === "slot" ? null : fragment.measured.id, kind, ...(detail ? { detail } : {}) });
  }

  private pseudos(element: Element): RecordedPseudo[] {
    return (["::before", "::after"] as const).flatMap((selector) => {
      const pseudo = this.pseudo(element, selector);
      return pseudo ? [pseudo] : [];
    });
  }

  private recordIsolation(): void {
    const page = this.capturePage;
    const label = `export measurement page ${page.key} step ${page.step}`;
    const ancestors = new Set<Element>();
    for (let parent = page.slide.parentElement; parent; parent = parent.parentElement) ancestors.add(parent);
    page.ancestors = Array.from(ancestors);
    for (const element of this.doc.querySelectorAll("html, body, body *")) {
      if (element.hasAttribute(CAPTURE_KEEP)) throw new Error(`ExportCaptureDomError: ${label}: reserved capture attribute ${CAPTURE_KEEP}`);
      if (element.closest(REVEAL_HIDDEN)) continue;
      if (element === page.slide || page.slide.contains(element)) {
        page.isolation.push({ element, visibility: this.style(element).visibility,
          boxPainted: this.boxPainted(element), contentPainted: this.contentPainted(element), pseudos: this.pseudos(element) });
      } else if (ancestors.has(element)) recordCaptureGuard(page, `${label} isolation ancestor ${element.tagName}`, element, true);
      else {
        const rect = element.getBoundingClientRect();
        if (rect.right > this.origin.left && rect.left < this.origin.left + page.clip.width
          && rect.bottom > this.origin.top && rect.top < this.origin.top + page.clip.height) {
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
    if (element.matches(NON_TEXT)) {
      throw new ExportUnsupportedContentError(this.context, element.tagName.toLowerCase());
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
          && this.contentPainted(node.parentElement!) && !covered(node)) {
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
        // Capture integrity error: paint shared with static layout text cannot
        // be reassigned by the native capability classifier.
        if (fragment) throw new Error(`ExportCaptureOwnershipError: page ${this.capturePage.key} step ${this.capturePage.step} `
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
    // Hidden fragments own no exported paint. Leave any layout replacement
    // untouched in the background, and do not register a raster or decoration.
    if (measured.content.kind === "hidden") return;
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
    const label = `export measurement page ${this.capturePage.key} step ${this.capturePage.step} slot ${this.captureSlot}`
      + (source.scope === "slot" ? "" : ` fragment ${source.id}`);
    const origin = this.origin;
    for (const root of source.roots) recordCaptureGuard(this.capturePage, label, root, false,
      measured.content.kind === "table" ? () => this.tableGrid(root as HTMLTableElement, origin) : undefined);
    for (const range of source.ranges) recordCaptureGuard(this.capturePage, label, range);
    const records: RecordedElement[] = [];
    const clipTextAncestors: Element[] = [];
    if (source.scope === "slot") for (let parent = source.roots[0].parentElement; parent; parent = parent.parentElement) {
      if (this.clipText(parent)) clipTextAncestors.push(parent);
      if (parent === this.slide) break;
    }
    const fragment: RecordedFragment = { slot: this.captureSlot, target: source.scope ?? "fragment", measured, roots: source.roots, elements: records, clipTextAncestors,
      diagnostics: [], rasterReady: false };
    if (this.clipTextFragments.has(measured) || clipTextAncestors.length) this.note(fragment, "clip-text");
    const raster = measured.content.kind === "raster";
    for (const element of elements) {
      const style = this.style(element);
      const inlineContainer = source.ranges.some((range) => range.commonAncestorContainer === element);
      const rasterContent = measured.content.kind === "raster"
        && !inlineContainer && (source.scope === "slot" || source.roots.length !== 1 || element !== source.roots[0] || style.display === "list-item");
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
      const retained = paint.filter(({ property, owner }) => activePaint.has(property) && owner === "background");
      const pseudos = this.pseudos(element).map((pseudo): RecordedPseudo => ({ ...pseudo,
        owner: rasterContent ? "raster" : "background" }));
      const listImage = !!style.listStyleImage && style.listStyleImage !== "none";
      const marker = this.listMarker(element, raster);
      let pinColor = false;
      for (let parent = element.parentElement; parent && this.slide.contains(parent); parent = parent.parentElement) {
        pinColor ||= this.listMarker(parent)?.retainedGlyph ?? false;
      }
      const kinds = new Set<ExportDecorationDiagnostic["kind"]>();
      if (!rasterContent && this.boxPainted(element)) {
        if (retained.some(({ property }) => property === "outline-color")) kinds.add("outline");
        for (let current: Element | null = element; current; current = current.parentElement) {
          if (!raster) for (const kind of this.effects(current)) kinds.add(kind);
          if (current === this.slide) break;
        }
        if (listImage) kinds.add("list-image");
        if (this.borderImage(element)) kinds.add("border-image");
      }
      if (!rasterContent && !inlineContainer && this.boxPainted(element)) {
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
      const generatedPaints = (pseudo: RecordedPseudo): boolean =>
        this.contentPainted(element, this.pseudoStyle(element, pseudo.selector)) && this.pseudoPaints(element, pseudo);
      if (!rasterContent && (pseudos.some(generatedPaints)
        || (marker?.paint.style === "none" && generatedPaints(marker.pseudo)))) kinds.add("generated");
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
        return { hidden: style === "hidden", line: this.boxPainted(element)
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
        if (!(r.w > 0 && r.h > 0) || !near(r.x, x) || !near(r.y, y) || !near(r.w, columns[i]) || !near(r.h, rowRect.h)) return false;
        x += r.w;
      }
      if (!near(x, frame.x + frame.w)) return false;
      y += rowRect.h;
    }
    return near(y, frame.y + frame.h);
  }

  /** Walk the containing-block chain as well as DOM ancestry. An out-of-flow
   * box escapes intervening overflow until its containing block is reached.
   * https://www.w3.org/TR/css-position-3/#def-cb */
  private *clipAncestors(start: Element, policy: ClipPolicy, target: PaintTarget): Generator<{ css: CSSStyleDeclaration; clip: AncestorClip | null }> {
    let positioning: "absolute" | "fixed" | null = null;
    let uncertainContainer = false;
    for (let ancestor: Element | null = start; ancestor; ancestor = ancestor.parentElement) {
      const css = this.style(ancestor);
      const hasBox = !["none", "contents"].includes(css.display);
      const nonNone = (value: string): boolean => !!value && value !== "none";
      const willChange = css.willChange.split(/\s*,\s*/);
      const fixedContainer = hasBox && css.display !== "inline" && (
        [css.transform, css.translate, css.rotate, css.scale, css.perspective, css.filter, css.backdropFilter].some(nonNone)
        || /(?:^|\s)(?:layout|paint|strict|content)(?:\s|$)/.test(css.contain)
        || ["auto", "hidden"].includes(css.contentVisibility)
        || willChange.some(value => ["transform", "translate", "rotate", "scale", "perspective", "filter", "backdrop-filter"].includes(value)));
      const establishesContainer = fixedContainer || (positioning === "absolute" && hasBox
        && ["relative", "absolute", "fixed", "sticky"].includes(css.position));
      // will-change:contain cannot prove a containing block. Continuing past an
      // ambiguous out-of-flow container could falsely apply an outer clip.
      if (policy === "visibility" && positioning && !establishesContainer && hasBox
        && css.display !== "inline" && willChange.includes("contain")) uncertainContainer = true;
      if (positioning && establishesContainer) positioning = null;
      let clip = uncertainContainer || (target === "box" && ancestor === start) ? null
        : this.effectiveClipRect(ancestor, start, css, positioning === null, policy);
      // Unlike overflow, clip/clip-path clip the box's own paint and every
      // descendant, regardless of which box establishes its containing block.
      if (policy === "visibility") for (const region of [this.clipPathRect(ancestor, css), this.legacyClipRect(ancestor, css)]) {
        if (region) clip = clip ? { left: Math.max(clip.left, region.left), top: Math.max(clip.top, region.top),
          right: Math.min(clip.right, region.right), bottom: Math.min(clip.bottom, region.bottom), rounded: false } : region;
      }
      yield { css, clip };
      // Chrome's top layer escapes ancestor clips; its own content clip still
      // applies. jsdom cannot open these states, so tests stub only matches().
      if (policy === "visibility" && ancestor.matches(":modal, :popover-open")) break;
      if (positioning === null && hasBox && (css.position === "absolute" || css.position === "fixed")) positioning = css.position;
      if (ancestor === this.slide) break;
    }
  }

  /** Clip offsets require one unfragmented HTML reference box. */
  private clipReferenceBox(element: Element, css: CSSStyleDeclaration, reference = "border-box"): Rect | null {
    if (element.namespaceURI !== "http://www.w3.org/1999/xhtml"
      || ["none", "contents"].includes(css.display) || element.getClientRects().length !== 1) return null;
    const box = this.rect(element);
    const edge = (side: typeof SIDES[number]): number => {
      if (reference === "margin-box") return -computedPx(css[`margin${side}`]);
      return (reference === "border-box" ? 0 : computedPx(css[`border${side}Width`]))
        + (reference === "content-box" ? computedPx(css[`padding${side}`]) : 0);
    };
    const [left, top, right, bottom] = SIDES.map(edge);
    const x = box.x + left, y = box.y + top;
    const w = Math.max(0, box.w - left - right), h = Math.max(0, box.h - top - bottom);
    if (![x, y, w, h].every(Number.isFinite)) return null;
    return { x, y, w, h };
  }

  /** Legacy clip uses border-box offsets and only applies to absolute/fixed boxes.
   * Chrome serializes both authored rect grammars with commas and px lengths. */
  private legacyClipRect(element: Element, css: CSSStyleDeclaration): AncestorClip | null {
    if (!["absolute", "fixed"].includes(css.position)) return null;
    const match = css.clip?.match(/^rect\(([^()]*)\)$/);
    if (!match) return null;
    const args = match[1].trim().split(/\s*,\s*/);
    if (args.length !== 4) return null;
    const box = this.clipReferenceBox(element, css);
    if (!box) return null;
    const edges = args.map((value, i) => value === "auto" ? (i === 1 ? box.w : i === 2 ? box.h : 0)
      : computedPx(value));
    if (!edges.every(Number.isFinite)) return null;
    return { left: box.x + edges[3], top: box.y + edges[0], right: box.x + edges[1], bottom: box.y + edges[2], rounded: false };
  }

  /** Only resolve shapes whose empty region can be proved from a single CSS
   * box. Unknown syntax/geometry stays visible; radii cannot empty an inset. */
  private clipPathRect(element: Element, css: CSSStyleDeclaration): AncestorClip | null {
    const raw = css.clipPath;
    if (!raw || raw === "none") return null;
    const shape = raw.match(/^(?:(border-box|padding-box|content-box|margin-box)\s+)?(inset|rect|xywh|circle|ellipse)\((.*)\)(?:\s+(border-box|padding-box|content-box|margin-box))?$/);
    if (!shape || (shape[1] && shape[4])) return null;
    const box = this.clipReferenceBox(element, css, shape[1] ?? shape[4] ?? "border-box");
    if (!box) return null;
    const { x, y, w, h } = box;
    // Computed lengths are px, percentages, or calc sums of the two. Keep a
    // calc expression together; unsupported/nested math fails the length parser.
    const tokens = (raw: string): string[] => raw.trim().match(/calc\([^()]*\)|[^\s]+/g) ?? [];
    const args = tokens(shape[3].split(/\s+round\s+/)[0]);
    const length = (raw: string, basis: number): number => this.pictureLength(raw, basis) ?? NaN;
    let bounds: number[];
    if (shape[2] === "circle" || shape[2] === "ellipse") {
      const radii = tokens(shape[3].split(/\s+at\s+/)[0]);
      if (radii.length !== (shape[2] === "circle" ? 1 : 2)) return null;
      const values = radii.map((radius, i) => length(radius,
        shape[2] === "circle" ? Math.hypot(w, h) / Math.SQRT2 : i === 0 ? w : h));
      if (!values.every(value => Number.isFinite(value) && value >= 0) || !values.includes(0)) return null;
      bounds = [x, y, x, y];
    } else if (shape[2] === "inset") {
      if (args.length < 1 || args.length > 4) return null;
      const offsets = [args[0], args[1] ?? args[0], args[2] ?? args[0], args[3] ?? args[1] ?? args[0]]
        .map((value, i) => length(value, i % 2 === 0 ? h : w));
      bounds = [x + offsets[3], y + offsets[0], x + w - offsets[1], y + h - offsets[2]];
    } else {
      if (args.length !== 4) return null;
      if (shape[2] === "rect") {
        const edges = args.map((value, i) => value === "auto" ? (i === 1 ? w : i === 2 ? h : 0)
          : length(value, i % 2 === 0 ? h : w));
        bounds = [x + edges[3], y + edges[0], x + edges[1], y + edges[2]];
      } else {
        const [dx, dy, width, height] = args.map((value, i) => length(value, i % 2 === 0 ? w : h));
        if (width < 0 || height < 0) return null;
        bounds = [x + dx, y + dy, x + dx + width, y + dy + height];
      }
    }
    if (!bounds.every(Number.isFinite)) return null;
    return { left: bounds[0], top: bounds[1], right: bounds[2], bottom: bounds[3], rounded: false };
  }

  /** An effective per-axis clip, or none when it cannot prove paint is clipped.
   * Overflow applies to block/flex/grid containers, not contents or ordinary
   * inline boxes. Clip margins use their authored reference box, per
   * https://www.w3.org/TR/css-overflow-3/#overflow-clip-margin */
  private effectiveClipRect(ancestor: Element, start: Element, css: CSSStyleDeclaration,
    onContainingBlockChain: boolean, policy: ClipPolicy): AncestorClip | null {
    // Preserve main's conservative picture/table raster decisions, including
    // static clippers escaped by positioned content: exported byte identity wins.
    const legacy = policy === "main";
    if (!legacy && (!onContainingBlockChain || !["block", "flow-root", "inline-block", "list-item", "flex", "inline-flex", "grid", "inline-grid"].includes(css.display))) return null;
    // A replaced image's own content clip is already resolved by picture().
    if (ancestor === start && start.matches("img")) return null;
    const paintContainment = /(?:^|\s)(?:paint|strict|content)(?:\s|$)/.test(css.contain)
      || ["auto", "hidden"].includes(css.contentVisibility);
    const clips = (axis: string): boolean => paintContainment || ["hidden", "clip", "scroll", "auto"].includes(axis);
    const clipX = clips(css.overflowX), clipY = clips(css.overflowY);
    if (!clipX && !clipY) return null;
    const marginX = !legacy && (paintContainment || css.overflowX === "clip");
    const marginY = !legacy && (paintContainment || css.overflowY === "clip");
    let reference = "padding-box", margin = 0;
    if (marginX || marginY) {
      const tokens = (css.overflowClipMargin || "0px").trim().split(/\s+/);
      const box = tokens.find(value => ["content-box", "padding-box", "border-box"].includes(value));
      const lengths = tokens.filter(value => value !== box);
      if (lengths.length > 1 || (lengths.length === 1 && !/^(?:\d*\.)?\d+px$/.test(lengths[0]))) return null;
      reference = box ?? reference;
      margin = lengths.length ? Number.parseFloat(lengths[0]) : 0;
      if (!Number.isFinite(margin)) return null;
    }
    const borderBox = this.rect(ancestor);
    const inset = (side: typeof SIDES[number], expanded: boolean): number => {
      const edge = expanded ? reference : "padding-box";
      const length = (raw: string): number => legacy ? px(raw, "ancestor clip inset")
        : /^(?:\d*\.)?\d+px$/.test(raw) ? Number.parseFloat(raw) : NaN;
      return (edge === "border-box" ? 0 : length(css[`border${side}Width`]))
        + (edge === "content-box" ? length(css[`padding${side}`]) : 0) - (expanded ? margin : 0);
    };
    const clip = {
      left: clipX ? borderBox.x + inset("Left", marginX) : -Infinity,
      top: clipY ? borderBox.y + inset("Top", marginY) : -Infinity,
      right: clipX ? borderBox.x + borderBox.w - inset("Right", marginX) : Infinity,
      bottom: clipY ? borderBox.y + borderBox.h - inset("Bottom", marginY) : Infinity,
      rounded: [css.borderTopLeftRadius, css.borderTopRightRadius, css.borderBottomRightRadius, css.borderBottomLeftRadius]
        .some(raw => raw.trim().split(/\s+/).some(value => Number.parseFloat(value) !== 0))
    };
    return Object.values(clip).some(value => typeof value === "number" && Number.isNaN(value)) ? null : clip;
  }

  /** Only a clipper with an empty clipped axis hides content. Paint outside a
   * nonempty clipper keeps main's classification; uncertain geometry is visible. */
  private paintSurvivesEmptyClips(start: Element, target: PaintTarget): boolean {
    const survival = this.clipSurvival.get(start) ?? {};
    const cached = survival[target];
    if (cached !== undefined) return cached;
    const ancestors = [...this.clipAncestors(start, "visibility", target)];
    // Rects are viewport-aligned. Insets in transformed or fragmented boxes
    // cannot be subtracted reliably in that coordinate system.
    const survives = ancestors.some(({ css }) => this.nonIdentityTransform(css) || (css.perspective && css.perspective !== "none")
      || (css.zoom && !["1", "normal", "100%"].includes(css.zoom))
      || (css.columnCount && !["auto", "1"].includes(css.columnCount))
      || (css.columnWidth && css.columnWidth !== "auto"))
      || ancestors.every(({ clip }) => clip === null || (clip.right > clip.left && clip.bottom > clip.top));
    survival[target] = survives;
    this.clipSurvival.set(start, survival);
    return survives;
  }

  /** Identity transforms establish containing blocks without changing clip geometry. */
  private nonIdentityTransform(css: CSSStyleDeclaration): boolean {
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
    return !identity(css.transform) || !neutral(css.translate) || !unrotated(css.rotate) || !neutral(css.scale, true);
  }

  /** The shared ancestor walk retains main's native picture/table eligibility. */
  private clippedOrTransformed(painted: Rect, start: Element): boolean {
    for (const { css, clip } of this.clipAncestors(start, "main", "content")) {
      if ([css.clipPath, css.maskImage, css.webkitMaskImage, css.filter].some(v => v && v !== "none")
        || this.nonIdentityTransform(css)) return true;
      if (clip && (clip.rounded || painted.x < clip.left || painted.x + painted.w > clip.right
        || painted.y < clip.top || painted.y + painted.h > clip.bottom)) return true;
    }
    return false;
  }

  /** The native parser and classifier consume exactly the same length grammar. */
  private pictureLength(raw: string, basis: number): number | null {
    const value = raw.trim();
    if (value === "0") return 0;
    if (/^[+-]?(?:\d*\.)?\d+(?:px|%)$/.test(value)) {
      const length = Number.parseFloat(value) * (value.endsWith("%") ? basis / 100 : 1);
      return Number.isFinite(length) ? length : null;
    }
    if (value.startsWith("calc(") && value.endsWith(")")) {
      const compact = value.slice(5, -1).replace(/\s+/g, "");
      const terms = compact.match(/[+-]?(?:\d*\.)?\d+(?:px|%)/g);
      if (terms && terms.join("").replace(/^\+/, "") === compact.replace(/^\+/, "")) {
        const lengths = terms.map(term => this.pictureLength(term, basis));
        if (lengths.every(length => length !== null)) {
          const sum = lengths.reduce((sum, length) => sum + length, 0);
          if (Number.isFinite(sum)) return sum;
        }
      }
    }
    return null;
  }

  private pictureGeometryReason(style: CSSStyleDeclaration): FragmentRasterReason | null {
    const unsupported = (property: string, value: string): FragmentRasterReason =>
      ({ kind: "unsupportedPictureGeometry", property, value });
    if (!["fill", "contain", "cover", "none", "scale-down"].includes(style.objectFit)) {
      return unsupported("object-fit", style.objectFit);
    }
    for (const [property, value] of [
      ["object-position", style.objectPosition],
      ["border-top-left-radius", style.borderTopLeftRadius],
      ["border-top-right-radius", style.borderTopRightRadius],
      ["border-bottom-left-radius", style.borderBottomLeftRadius],
      ["border-bottom-right-radius", style.borderBottomRightRadius],
    ]) {
      const parts = value.trim().match(/calc\([^)]*\)|\S+/g) ?? [];
      if (parts.length < (property === "object-position" ? 2 : 1) || parts.length > 2
        || parts.some(part => this.pictureLength(part, 1) === null)) return unsupported(property, value);
    }
    return null;
  }

  /** Resolve the replaced content and its content clip exactly once, before capture. */
  private picture(image: HTMLImageElement): NativePicture | null {
    const style = this.style(image);
    const viewBox = style.getPropertyValue("object-view-box");
    if ((viewBox && viewBox !== "none")
      || (style.content && style.content !== "normal")
      || [style.overflowX, style.overflowY].some(v => v && !["clip", "hidden"].includes(v))) return null;
    const border = this.rect(image);
    const content = this.contentBox(image);
    if (content.w <= 0 || content.h <= 0) return { rect: content, crop: null, radius: 0 };
    const length = (raw: string, basis: number): number => {
      const value = this.pictureLength(raw, basis);
      if (value !== null) return value;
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

  private table(table: HTMLTableElement, walker: TextMeasurement, plan: TextPlan): MeasuredContent {
    walker.read(plan);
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
            fill, borders, paragraphs: walker.cell(cell, plan)
          };
        })
      }))
    };
    return content;
  }

  opacity(element: Element): number {
    let opacity = 1;
    for (let current: Element | null = element; current; current = current.parentElement) {
      // Computed opacity is measured as-is, including the time-zero frame of a
      // pinned infinite CSS animation. Finite animations keep their elapsed time.
      opacity *= Number(this.style(current).opacity);
    }
    if (!Number.isFinite(opacity)) throw new Error("Unable to measure effective CSS opacity");
    return opacity;
  }

  /** Content and generated pseudos are subject to the box's own overflow. */
  contentPainted(element: Element, pseudo?: CSSStyleDeclaration): boolean {
    return this.cssPainted(element, pseudo) && this.paintSurvivesEmptyClips(element, "content");
  }

  /** A box's existence and own paint escape its overflow, but never clip/clip-path. */
  boxPainted(element: Element): boolean {
    return this.cssPainted(element) && this.paintSurvivesEmptyClips(element, "box");
  }

  private cssPainted(element: Element, pseudo?: CSSStyleDeclaration): boolean {
    for (let current: Element | null = element; current; current = current.parentElement) {
      const style = this.style(current);
      if (style.display === "none" || style.contentVisibility === "hidden") return false;
    }
    const style = pseudo ?? this.style(element);
    return !["hidden", "collapse"].includes(style.visibility) && style.display !== "none"
      && style.contentVisibility !== "hidden" && Number(pseudo?.opacity || "1") > 0 && this.opacity(element) > 0;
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
      fill: this.color(match[1], this.opacity(element)), border: null, radiusPx: 0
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
      if (seen.has(element) || element.closest(REVEAL_HIDDEN) || !this.boxPainted(element)) return;
      seen.add(element);
      const style = this.style(element);
      const box = this.box(element);
      const marker = this.codeMarker(element);
      const rect = this.rect(element);
      const inline = style.display === "inline" || (style.display === "inline-block" && !element.matches(".code-line"));
      // #886 transfers rounded boxes only for these block-level displays;
      // other displays require radius 0: radius does not apply or is not measured.
      const allowedRadius = box.radiusPx === 0 || ["block", "flow-root", "list-item", "flex", "grid"].includes(style.display);
      // Inline backgrounds are run highlights; native table cells own their styling.
      if (!this.affected(element) && !inline && !element.matches("td,th")
        && allowedRadius
        && (box.ownership === "shape" || marker !== null)) {
        if (element !== ownRoot && (box.fill || box.border)) push({ rect, fill: box.fill, border: box.border, radiusPx: box.radiusPx }, element,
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
            fill: border.color, border: null, radiusPx: 0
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

  inspectLines(pending: PendingParagraph[], guards: Element[], body: Rect): InspectedLines {
    const representable = pending.map(entry => {
      const origin = entry.body ?? body;
      const container = this.contentBox(this.blockContainer(entry.source.element));
      entry.paragraph.marginLeftPx = container.x - origin.x;
      entry.paragraph.marginRightPx = origin.x + origin.w - (container.x + container.w);
      return this.paragraphTextGeometry(entry, container);
    });
    // Preserve existing raster reasons and their notes before applying the new
    // retained-content fallback. A measured singleton indent can now be native.
    const inspected = inspectLineBoxes(pending.map((entry, index) => ({ ...entry,
      allowFirstLineOffset: !entry.multiFragment && entry.paragraph.displacement?.kind === "firstLineIndent",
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
    if (inspected.kind === "raster") return inspected;
    return representable.every(Boolean) ? inspected
      : { kind: "raster", reason: { kind: "unrepresentableInlineContent" } };
  }

  /** Every paragraph uses pre-probe exported glyphs, regardless of its CSS.
   * Retained boxes only decide fallback when measured geometry cannot be expressed. */
  private paragraphTextGeometry(entry: PendingParagraph, column: Rect): boolean {
    const { paragraph, multiFragment } = entry;
    // Inline fragments share one paragraph's start and line alignment. Keep
    // their own native geometry and main's reasons, but inspect gaps together.
    const geometry = entry.slotParagraph ?? entry;
    const { textGlyphs, retainedBoxes } = geometry;
    const ink = textGlyphs.filter(rect => rect.width > GEOMETRY_TOLERANCE_PX && rect.height > 0);
    if (!ink.length || ink.some(rect => ![rect.left, rect.right, rect.top, rect.bottom].every(Number.isFinite))) return true;
    const near = (value: number): boolean => Math.abs(value) <= GEOMETRY_TOLERANCE_PX;
    // Only ordinary lines measure horizontal starts and shifts. Separate displaced
    // anchors (such as ruby annotations) still count for vertical geometry.
    const { ordinaryAnchors } = textLineGeometry(geometry.rects, geometry.excludedRects);
    const lines = ordinaryAnchors.map(() => [] as DOMRect[]);
    for (const rect of ink) {
      const index = ordinaryAnchors.findIndex(anchor => containsGlyphMidpoint(anchor, rect));
      if (index < 0) continue;
      lines[index].push(rect);
    }
    const occupied = lines.filter(line => line.length > 0);
    if (!occupied.length) return true;
    // Boundary lines contain the DOM-first/last exported glyph on an ordinary
    // line. Excluded glyphs sharing that line still contribute, including a ruby
    // base centred within its own annotation box. Ties belong to the upper line.
    const lineOf = (glyph: DOMRect | undefined): number => {
      const index = glyph ? ordinaryAnchors.findIndex(anchor => containsGlyphMidpoint(anchor, glyph)) : -1;
      return index < 0 ? -1 : occupied.indexOf(lines[index]);
    };
    const ordinaryInk = ink.filter(glyph => lineOf(glyph) >= 0);
    const firstLine = lineOf(ordinaryInk[0]), lastLine = lineOf(ordinaryInk.at(-1));
    const memberships = ink.map(lineOf);
    const firstOther = memberships.findIndex(line => line >= 0 && line !== firstLine);
    const lastOther = memberships.reduce((last, line, index) => line >= 0 && line !== lastLine ? index : last, -1);
    // Separate anchors still have native runs. If a boundary line skipped one,
    // its remaining glyphs cannot prove a displacement or a retained-content gap.
    // DOM neighbours associate displaced glyphs with their adjoining ordinary lines.
    if (memberships.some((line, index) => line < 0
      && (index < (firstOther < 0 ? ink.length : firstOther) || index > lastOther))) return true;
    const edges = occupied.map(line => ({ left: Math.min(...line.map(rect => rect.left)) - this.origin.left,
      right: Math.max(...line.map(rect => rect.right)) - this.origin.left }));
    // Associate retained boxes with the line edges they border. A box at an unchanged
    // first-line edge must not turn another line's spacing into a raster fallback.
    const edgeBoxes = occupied.map(() => false);
    const inGap = (box: RetainedInlineBox, line: DOMRect[], left: number, right: number): boolean =>
      right - left > GEOMETRY_TOLERANCE_PX && (box.rects === undefined || box.rects.some(rect =>
        Math.min(rect.right, right) > Math.max(rect.left, left)
        && overlapsLineInk(rect, line)));
    for (const box of retainedBoxes) {
      const { position } = box;
      // Mid-paragraph pseudos were excluded from #810. Decide them only after
      // all existing raster reasons, rather than assigning them to a line edge.
      if (box.pseudo && position > geometry.glyphs.indexOf(ink[0])
        && position <= geometry.glyphs.indexOf(ink.at(-1)!)) continue;
      // Include the exported spaces adjoining this boundary. Their advance is
      // already in native runs and must not be mistaken for retained content.
      const nonempty = (rect: DOMRect): boolean => rect.width > GEOMETRY_TOLERANCE_PX && rect.height > 0 && lineOf(rect) >= 0;
      const before = geometry.glyphs.slice(0, position).reverse().find(nonempty);
      const after = geometry.glyphs.slice(position).find(nonempty);
      const beforeLine = lineOf(before), afterLine = lineOf(after);
      // Boundary geometry retains #810's line-edge rule. #904 is checked later.
      if (beforeLine !== afterLine) {
        if ((paragraph.align === "center" || paragraph.align === "right") && beforeLine >= 0
          && (!box.pseudo || (box.pseudo.selector === "::after" && beforeLine === lastLine))) {
          edgeBoxes[beforeLine] ||= inGap(box, occupied[beforeLine], before!.right,
            this.origin.left + column.x + column.w);
        }
        if (afterLine >= 0 && (!box.pseudo || (box.pseudo.selector === "::before" && afterLine === firstLine))) {
          edgeBoxes[afterLine] ||= inGap(box, occupied[afterLine], this.origin.left + column.x, after!.left);
        }
      }
    }
    const first = edges[firstLine];
    const columnRight = column.x + column.w;
    if (paragraph.align === "left" || paragraph.align === "justify") {
      // The start is the DOM-first exported glyph, even if a later run overlaps
      // it. Center/right anchors instead use the full exported ink bounds below.
      const starts = occupied.map(line => line[0].left - this.origin.left - column.x);
      const indent = starts[firstLine];
      const nativeMarker = paragraph.list && !paragraph.list.continuation && paragraph.list.marker.style !== "none";
      const exact = paragraph.align === "left" && !multiFragment && !nativeMarker && indent >= 0 && indent < column.w
        && starts.every((start, index) => index === firstLine || near(start));
      if (!exact) {
        // Spacing alone retains main's native geometry, including multi-fragment slots.
        return !starts.some((start, index) => edgeBoxes[index] && !near(start));
      }
      if (!near(indent)) paragraph.displacement = { kind: "firstLineIndent", px: indent };
      return true;
    }
    if (paragraph.align !== "center" && paragraph.align !== "right") return true;
    const shifts = edges.map(line => paragraph.align === "center"
      ? (line.left + line.right - column.x - columnRight) / 2 : line.right - columnRight);
    if (shifts.every(near)) return true;
    const singleLine = occupied.length === 1 && !paragraph.softWrapped && !paragraph.runs.some(run => run.breakBefore > 0);
    // Keep the validator's one-layout-unit tolerance as slack for recomputing
    // these edges through paragraph margins and alignment arithmetic.
    if (multiFragment || !singleLine || first.left < column.x
      || first.right > columnRight) return !shifts.some((shift, index) => edgeBoxes[index] && !near(shift));
    paragraph.displacement = { kind: "alignmentShift", px: shifts[0], lineWidthPx: first.right - first.left };
    return true;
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
    // Root alignment is page-level and remains an error; fragment alignment is classified earlier.
    if (align === null) throw new Error(`Unsupported computed text-align: ${JSON.stringify(style.textAlign)}`);
    return align as MeasuredParagraph["align"];
  }

  private pageNumberText(pseudo: string, number: string): MeasuredPageNumber["text"] | null {
    const original = quotedContent(this.pseudoStyle(this.slide, pseudo).content);
    if (original === null) return null;
    // Choose a token absent from the evaluated theme text. Only attr(number)
    // can introduce it; a literal number or an unresolved counter cannot.
    let sentinel = "\uE000peitho-page-number\uE001";
    while (original.includes(sentinel)) sentinel += "\uE001";
    const marked = withoutExportTransitions(this.capturePage, () => {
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
      if (style.position !== "absolute" || !this.contentPainted(this.slide)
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
      let softWrapped = false;
      if (!forbidsSoftWraps(style)) {
        const selector = `section.peitho-slide[data-slide-key="${this.capturePage.key}"][data-peitho-step="${this.capturePage.step}"]${pseudo}`;
        const unwrappedWidth = withoutExportTransitions(this.capturePage,
          () => this.win.getComputedStyle(this.slide, pseudo).width,
          [`${selector} { text-wrap-mode: nowrap !important; width: max-content !important; min-width: 0 !important; max-width: none !important; }`]);
        if (!/^-?(?:\d+(?:\.\d*)?|\.\d+)px$/.test(unwrappedWidth)) continue;
        const unwrappedContentWidth = px(unwrappedWidth, "unwrapped page number width")
          - (style.boxSizing === "border-box" ? extras[0] + extras[2] : 0);
        softWrapped = unwrappedContentWidth > contentWidth + GEOMETRY_TOLERANCE_PX;
      }
      candidates.push({ pseudo: this.pseudo(this.slide, pseudo)!, measured: {
        text,
        rect: {
          x: px(this.style(this.slide).borderLeftWidth, "slide border-left")
            + left + px(style.marginLeft, "page number margin-left") + extras[0],
          y: px(this.style(this.slide).borderTopWidth, "slide border-top")
            + top + px(style.marginTop, "page number margin-top") + extras[1],
          w: contentWidth, h: contentHeight
        },
        style: run, align, linePitchPx, softWrapped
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

function forbidsSoftWraps(style: CSSStyleDeclaration): boolean {
  return style.textWrapMode === "nowrap"
    || (!style.textWrapMode && ["nowrap", "pre"].includes(style.whiteSpace));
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
  private readonly rangeGeometry = new Map<Range, RangeGeometry>();
  private readonly paragraphs: MeasuredParagraph[] = [];
  private textBottom: number | undefined;
  private readonly itemCounts = new Map<Element, number>();
  private readonly startedLists = new Map<Element, ListMarkerKind["style"]>();
  private readonly pending: PendingParagraph[] = [];
  private readonly styles: MeasuredRunStyle[] = [];
  private readonly cells = new Map<Element, MeasuredParagraph[]>();
  private readonly elements = new Set<Element>();
  private refusal: FragmentRasterReason | null = null;
  private plan?: TextPlan;
  private root!: Element;
  constructor(private readonly measurement: Measurement, private readonly guards: Element[],
    private readonly source: FragmentSource, private readonly body: Rect) {}

  /** The only paragraph discovery/run-rect walk. Unsupported native facts are
   * values here; the accepted plan is consumed without rediscovering sources. */
  inspect(table: HTMLTableElement | null, rootRects: Rect[]): InspectedText {
    if (table) {
      for (const row of table.rows) for (const cell of row.cells) this.discoverCell(cell);
    } else {
      for (const root of this.source.roots) {
        this.root = root;
        this.block(root);
      }
      for (const range of this.source.ranges) {
        const container = range.commonAncestorContainer;
        const element = container instanceof Element ? container : container.parentElement!;
        this.root = element;
        const nodes = Array.from(element.childNodes).filter(node => range.intersectsNode(node));
        this.add({ element, nodes, range, code: false });
      }
    }
    if (this.refusal) return { kind: "raster", reason: this.refusal };
    // Only a container's first/last exported segment owns its boundary pseudo.
    // Use captured glyphs: even preserved spaces in a nested code block count.
    for (const [index, entry] of this.pending.entries()) {
      const block = this.measurement.blockContainer(entry.source.element);
      entry.retainedBoxes = entry.retainedBoxes.filter(box => {
        if (!box.pseudo) return true;
        const { element, selector } = box.pseudo;
        // A float above this block can border each paragraph. Only pseudos
        // inside the paragraph's own block belong to its first/last segment.
        if (!block.contains(element)) return true;
        return !this.pending.some((other, otherIndex) => (selector === "::before" ? otherIndex < index : otherIndex > index)
          && other.textGlyphs.some(rect => rect.width > GEOMETRY_TOLERANCE_PX && rect.height > 0)
          && other.source.nodes.some(node => element.contains(node)));
      });
    }
    const inspected = this.measurement.inspectLines(this.pending, this.guards, this.body);
    if (inspected.kind === "raster") return inspected;
    // finish() expresses each subsequent paragraph's top as a nonnegative
    // gap from the preceding line bottom. Classify from these same line boxes;
    // table cells have separate text bodies and already refuse multiple paragraphs.
    if (!table && inspected.boxes.some((box, index) => index > 0 && box.top < inspected.boxes[index - 1].bottom)) {
      return { kind: "raster", reason: { kind: "nonStackedParagraphs" } };
    }
    for (const [index, entry] of this.pending.entries()) if (entry.source.range) {
      const { top, bottom } = inspected.boxes[index];
      Object.assign(this.rangeGeometry.get(entry.source.range)!, { top, bottom });
    }
    const rect = table ? null : this.measurement.fragmentRect(this.source, rootRects, this.rangeGeometry);
    // This exact rect is returned on the wire and subtracted by place(). Use
    // the same inspected first line as finish(), with no tolerance or clamp.
    if (rect && inspected.boxes[0] && inspected.boxes[0].top < rect.y) {
      return { kind: "raster", reason: { kind: "firstParagraphAboveBox" } };
    }
    // Mirror layout/derivation.rs::position_text and its CellMargin conversion:
    // top must be strictly before the padded body's bottom; margins round to
    // unsigned EMU. Line bottoms are not a limit: a:tr/@h is only a minimum.
    // The same first-line clamp is consumed by finish(), never a second rule.
    for (const [index, entry] of this.pending.entries()) if (entry.cell && entry.body) {
      const { cell, body, paragraph } = entry;
      const gap = cellFirstLineGap(inspected.boxes[index].top, body.y);
      const top = body.y + gap;
      const marginRounding = 0.5 / EMU_PER_CSS_PX;
      // measure.rs::validate_paragraphs also requires a nonnegative gap.
      if (gap < 0 || body.x + Math.min(0, paragraph.marginLeftPx) - cell.x <= -marginRounding
        || cell.x + cell.w - (body.x + body.w - Math.min(0, paragraph.marginRightPx)) <= -marginRounding
        || top - cell.y <= -marginRounding
        || top >= body.y + body.h) {
        return { kind: "raster", reason: { kind: "textLeavingCell" } };
      }
    }
    // #904 uses DOM position, including raised glyphs and wraps. Keep every
    // existing reason above; do not infer a rect-less pseudo's visual line.
    if (this.pending.some(entry => {
      const { glyphs, textGlyphs, retainedBoxes } = entry.slotParagraph ?? entry;
      const ink = textGlyphs.filter(rect => rect.width > GEOMETRY_TOLERANCE_PX && rect.height > 0);
      const first = glyphs.indexOf(ink[0]), last = glyphs.indexOf(ink.at(-1)!);
      return first >= 0 && retainedBoxes.some(box => {
        if (box.position <= first || box.position > last) return false;
        if (!box.rects) return true;
        if (["absolute", "fixed"].includes(this.measurement.style(box.element).position)) return false;
        // Keep sibling embedded boxes in #810's collection and line-edge rule,
        // but their own fragment already decides how they export.
        if (box.element.matches(NON_TEXT)
          && this.source.inlineRanges?.some(range => range.intersectsNode(box.element))) return false;
        return box.rects.some(rect => overlapsLineInk(rect, ink));
      });
    })) return { kind: "raster", reason: { kind: "unrepresentableInlineContent" } };
    const plan = this.plan = { paragraphs: this.paragraphs, pending: this.pending, styles: this.styles,
      cells: this.cells, elements: this.elements, lines: inspected, rect };
    return { kind: "native", plan };
  }

  read(plan: TextPlan): MeasuredParagraph[] {
    if (plan !== this.plan || this.refusal) throw new Error("native text classifier invariant: uninspected plan");
    // Keep the native assertions at the consuming seam. They inspect exactly
    // the planned paragraph sources, never a broader element walk.
    plan.elements.forEach(element => this.measurement.assertTextElement(element));
    for (const { source } of plan.pending) {
      if (this.measurement.paragraphRasterReason(source)) throw new Error("native text classifier invariant: paragraph");
    }
    this.finish(measureLineBoxes(plan.lines));
    plan.styles.forEach(style => this.measurement.recordRunStyle(style));
    return plan.paragraphs;
  }

  cell(element: Element, plan: TextPlan): MeasuredParagraph[] {
    const paragraphs = plan.cells.get(element);
    if (plan !== this.plan || !paragraphs) throw new Error("native text classifier invariant: unplanned cell");
    return paragraphs;
  }

  private discoverCell(element: Element): void {
    const start = this.pending.length;
    this.root = element;
    this.block(element, false, false);
    const rect = this.measurement.rect(element);
    const style = this.measurement.style(element);
    const entries = this.pending.slice(start);
    if (entries.length > 1) this.refusal = { kind: "multipleCellParagraphs" };
    const left = rect.x + px(style.paddingLeft, "cell padding-left");
    const right = rect.x + rect.w - px(style.paddingRight, "cell padding-right");
    for (const entry of entries) {
      const top = rect.y + px(style.paddingTop, "cell padding-top");
      const bottom = rect.y + rect.h - px(style.paddingBottom, "cell padding-bottom");
      entry.body = { x: left, y: top, w: right - left, h: bottom - top };
      entry.cell = rect;
    }
    if (entries[0]) entries[0].cellTop = rect.y + px(style.paddingTop, "cell padding-top");
    this.cells.set(element, entries.map(({ paragraph }) => paragraph));
  }

  private finish(boxes: LineBox[]): void {
    let previous: number | undefined;
    for (const [index, entry] of this.pending.entries()) {
      const { paragraph, cellTop } = entry;
      const { top, bottom, linePitchPx } = boxes[index];
      paragraph.linePitchPx = linePitchPx;
      const gap = top - (cellTop ?? previous ?? 0);
      paragraph.spaceBeforePx = cellTop === undefined ? gap : cellFirstLineGap(top, cellTop);
      previous = bottom;
      this.textBottom = bottom;
    }
  }

  /** Vertical offsets use the fragment union; columns already use the body box. */
  place(origin: Pick<Rect, "y">): number {
    if (this.paragraphs[0]) this.paragraphs[0].spaceBeforePx -= origin.y;
    return this.textBottom === undefined ? 0 : this.textBottom - origin.y;
  }

  private block(element: Element, code = false, listOwnership = true): void {
    if (this.refusal || element.closest(REVEAL_HIDDEN)) return;
    this.refusal = this.measurement.textElementReason(element, this.root);
    if (this.refusal) return;
    this.elements.add(element);
    if (!this.measurement.boxPainted(element) && element.textContent?.trim()) {
      this.refusal = { kind: "partiallyHidden" };
      return;
    }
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

  private readRuns(source: ParagraphSource, paragraphRanges?: Range[]): ParagraphGeometry & {
    runs: MeasuredRun[]; revealSkipped: boolean
  } {
    const builder = new RunBuilder();
    const rects: DOMRect[] = [];
    const excludedRects: DOMRect[] = [];
    const glyphs: DOMRect[] = [];
    const textGlyphs: DOMRect[] = [];
    const retainedBoxes: RetainedInlineBox[] = [];
    let firstTextElement: Element | undefined, lastTextElement: Element | undefined;
    let revealSkipped = false;
    const boundary = this.measurement.blockContainer(source.element);
    const generated = (element: Element, selector: "::before" | "::after"): void => {
      if (this.measurement.retainedPseudoBox(element, selector)) {
        retainedBoxes.push({ position: glyphs.length, pseudo: { element, selector } });
      }
    };
    const ancestors: Element[] = [];
    let withinParagraph = true;
    let sameContext = true;
    const flexGrid = ["flex", "inline-flex", "grid", "inline-grid"];
    const floatAncestors: Element[] = [];
    const floatingChildren = (parent: Element): void => {
      for (const child of parent.children) {
        if (child.contains(source.element) || this.source.roots.some(root => root.contains(child))) continue;
        const style = this.measurement.style(child);
        if (style.display === "none") continue;
        if (style.display === "contents") {
          floatingChildren(child);
          continue;
        }
        if (!["left", "inline-start"].includes(style.cssFloat) || ["absolute", "fixed"].includes(style.position)) continue;
        // Hidden floats still shorten lines; these are layout rects, not paint.
        const rects = Array.from(child.getClientRects());
        if (rects.length) retainedBoxes.push({ position: 0, rects, element: child });
      }
    };
    // Preserve #810's inline collection, then extend this same walk only
    // within the block formatting context. New boxes precede every glyph.
    for (let element: Element | null = source.element; element; element = element.parentElement) {
      const css = this.measurement.style(element);
      if (withinParagraph) ancestors.push(element);
      else {
        // This parent makes the path below it a flex/grid item, and its
        // children do not participate in float layout.
        if (flexGrid.includes(css.display)) break;
        floatAncestors.push(element);
        // Contents has no box: defer its floats until their formatting parent
        // is known, so a flex/grid parent can discard every pending contributor.
        if (css.display !== "contents") {
          for (const ancestor of floatAncestors) {
            if (["left", "inline-start"].includes(this.measurement.pseudoStyle(ancestor, "::before").cssFloat)) generated(ancestor, "::before");
            floatingChildren(ancestor);
          }
          floatAncestors.length = 0;
        }
      }
      if (css.display !== "contents" && (
        (!!css.cssFloat && css.cssFloat !== "none") || ["absolute", "fixed"].includes(css.position)
        || [css.overflowX, css.overflowY].some(value => value && !["visible", "clip"].includes(value))
        || /(?:^|\s)flow-root(?:\s|$)/.test(css.display) || css.display.startsWith("table")
        || ["inline-block", "inline-table", ...flexGrid].includes(css.display)
        || /(?:^|\s)(?:layout|paint|strict|content)(?:\s|$)/.test(css.contain)
        || (css.containerType && css.containerType !== "normal")
        || (css.contentVisibility && css.contentVisibility !== "visible") || css.columnSpan === "all"
        || (css.columnCount && css.columnCount !== "auto") || (css.columnWidth && css.columnWidth !== "auto")
      )) sameContext = false;
      if (element === boundary) withinParagraph = false;
      if (element.matches("section.peitho-slide") || (!withinParagraph && !sameContext)) break;
    }
    const retain = (node: Node, position: number): void => {
      if (node.nodeType !== Node.TEXT_NODE && !(node instanceof Element)) return;
      if (this.source.roots.some(root => root.contains(node))
        || (this.source.inlineRanges ?? this.source.ranges).some(range => range.intersectsNode(node))) return;
      const boxes = node instanceof Element ? [node, ...node.querySelectorAll("*")] : [node];
      for (const candidate of boxes) {
        const rects = this.measurement.retainedBoxRects(candidate);
        if (rects.length) retainedBoxes.push({ position, rects,
          element: candidate instanceof Element ? candidate : candidate.parentElement! });
      }
    };
    const retainSiblings = (element: Node, side: "previousSibling" | "nextSibling", position: number): void => {
      for (let node = element[side]; node; node = node[side]) retain(node, position);
    };
    ancestors.filter(element => element !== boundary).forEach(element => retainSiblings(element, "previousSibling", 0));
    if (source.range && source.nodes[0]) retainSiblings(source.nodes[0], "previousSibling", 0);
    [...ancestors].reverse().forEach(element => generated(element, "::before"));
    const within = (candidate: Element): boolean => this.source.roots.some((root) => root.contains(candidate))
      || this.source.ranges.some((range) => {
        const container = range.commonAncestorContainer;
        return container instanceof Element && container.contains(candidate);
      });
    const style = (element: Element): MeasuredRunStyle => this.measurement.runStyle(element, undefined, boundary, within);
    const visit = (node: Node): void => {
      if (this.refusal || (source.range && !source.range.intersectsNode(node))) return;
      if (paragraphRanges && !paragraphRanges.some(range => range.intersectsNode(node))) {
        retain(node, glyphs.length);
        return;
      }
      const element = node.nodeType === Node.ELEMENT_NODE ? node as Element : node.parentElement!;
      if (element.closest(REVEAL_HIDDEN)) { revealSkipped = true; return; }
      if (node.nodeType === Node.ELEMENT_NODE) {
        if (!paragraphRanges) {
          this.refusal = this.measurement.textElementReason(element, this.root);
          if (this.refusal) return;
          this.elements.add(element);
        }
        if (element.matches("br")) {
          if (!element.getClientRects().length) return;
          if (!paragraphRanges) builder.lineBreak();
          const boxes = this.measurement.glyphRects(element);
          rects.push(...boxes);
          glyphs.push(...boxes);
        }
        generated(element, "::before");
        for (const child of element.childNodes) visit(child);
        if (!element.textContent && !element.matches("br")) {
          const rects = this.measurement.retainedBoxRects(element);
          if (rects.length) retainedBoxes.push({ position: glyphs.length, rects, element });
        }
        generated(element, "::after");
      } else if (node.nodeType === Node.TEXT_NODE) {
        if (!this.measurement.contentPainted(element)) {
          if (!paragraphRanges && node.nodeValue?.trim()) this.refusal = { kind: "partiallyHidden" };
          return;
        }
        const target = hasDisplacedInlineAncestor(element, source, this.measurement) ? excludedRects : rects;
        const boxes = this.measurement.glyphRects(node);
        target.push(...boxes);
        glyphs.push(...boxes);
        if (node.nodeValue?.trim() || source.code || ["preserve", "break-spaces", "preserve-spaces"]
          .includes(this.measurement.style(element).whiteSpaceCollapse)) {
          textGlyphs.push(...boxes);
          if (boxes.some(box => box.width > GEOMETRY_TOLERANCE_PX && box.height > 0)) {
            firstTextElement ??= element;
            lastTextElement = element;
          }
        }
        if (!paragraphRanges) builder.text(node.nodeValue ?? "", style(element), element.closest("a[href]")?.getAttribute("href") ?? null,
          this.measurement.style(element).whiteSpaceCollapse, source.code);
      }
    };
    source.nodes.forEach(visit);
    ancestors.filter(element => element !== boundary).forEach(element => retainSiblings(element, "nextSibling", glyphs.length));
    if (source.range && source.nodes.at(-1)) retainSiblings(source.nodes.at(-1)!, "nextSibling", glyphs.length);
    ancestors.forEach(element => generated(element, "::after"));
    const ink = textGlyphs.filter(box => box.width > GEOMETRY_TOLERANCE_PX && box.height > 0);
    const first = glyphs.indexOf(ink[0]), last = glyphs.indexOf(ink.at(-1)!);
    return { runs: builder.finish(() => style(source.element),
      (runStyle) => this.styles.push(runStyle)), rects, excludedRects, glyphs,
      textGlyphs, retainedBoxes: retainedBoxes.filter(box => {
        if (!box.pseudo) return true;
        const { element, selector } = box.pseudo;
        if (box.position <= first) return selector === "::before" && !!firstTextElement && element.contains(firstTextElement);
        if (box.position > last) return selector === "::after" && !!lastTextElement && element.contains(lastTextElement);
        return !this.measurement.emptyInlinePseudo(element, selector);
      }), revealSkipped };
  }

  private add(source: ParagraphSource, listOwnership = true): void {
    if (this.refusal) return;
    this.refusal = this.measurement.paragraphRasterReason(source);
    if (this.refusal) return;
    const { runs, rects, excludedRects, glyphs, textGlyphs, retainedBoxes, revealSkipped } = this.readRuns(source);
    if (this.refusal) return;
    const paragraph = this.measurement.paragraph(source, runs);
    const forcedLines = 1 + runs.reduce((total, run) => total + run.breakBefore, 0);
    const { count: lines, ambiguous } = textLineGeometry(rects, excludedRects);
    // Missing/non-finite geometry cannot prove the absence of a soft wrap.
    const uncertain = ambiguous || glyphs.some((rect) => ![rect.top, rect.bottom, rect.height].every(Number.isFinite))
      || (runs.length > 0 && lines < forcedLines);
    paragraph.softWrapped = uncertain || lines > forcedLines;
    // The renderer joins inline fragments with whitespace outside every Range.
    // Read their exported glyphs as one paragraph solely for horizontal gap
    // decisions; native runs, probes and reasons still use each original Range.
    const paragraphRanges = source.range && this.source.multiFragment
      ? this.source.inlineRanges?.filter(range => range.startContainer === source.element) : undefined;
    let slotParagraph = this.source.inlineParagraphs?.get(source.element);
    if (!slotParagraph && paragraphRanges && paragraphRanges.length > 1) {
      slotParagraph = this.readRuns({ ...source, range: undefined, nodes: Array.from(source.element.childNodes) }, paragraphRanges);
      this.source.inlineParagraphs?.set(source.element, slotParagraph);
    }
    if (source.range) this.rangeGeometry.set(source.range, {
      rects: revealSkipped ? glyphs : Array.from(source.range.getClientRects()), top: 0, bottom: 0
    });
    this.pending.push({ source, paragraph, rects, excludedRects, glyphs, textGlyphs, retainedBoxes,
      multiFragment: this.source.multiFragment ?? false, slotParagraph });
    if (listOwnership) this.assignList(paragraph, source.element);
    // The li's marker can be left-aligned while a child paragraph is centered.
    // Such a native marker would fail Rust's alignment invariant.
    if (paragraph.list?.marker.style !== undefined && paragraph.list.marker.style !== "none"
      && paragraph.align !== "left") this.refusal = { kind: "nonLeftListMarker" };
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
