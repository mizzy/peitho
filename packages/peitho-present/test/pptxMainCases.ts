/** Frozen by running main d76c2e83fe521e216567de549658ec43f5a2c219 with the
 * layout stubs in pptxMeasure.test.ts (no Chrome). Regenerate from this package:
 * node test/recordPptxMain.mjs
 * The command archives that revision's sources and records every case below. */
type MainRect = [x: number, y: number, width: number, height: number];
export type MainMeasurementCase = {
  name: string; html: string; zeroAdvance?: boolean; styles?: Array<[string, Record<string, string>]>;
  slideRect?: MainRect;
  slideStyle?: Record<string, string>;
  boxes?: Array<[string, MainRect]>;
  scroll?: Array<[string, number]>;
  lines?: Array<[string, MainRect[]]>;
  probeBoxes?: Array<[string, { top: number; bottom: number }]>;
};

// examples/peitho-tour/css/base.css: .code-panel pre. At 19px * 1.6,
// two lines plus 24px padding and 1px borders make a 110.8px border box.
const tourPreStyle = (overflow: string): Record<string, string> => ({
  display: "block", paddingTop: "24px", paddingBottom: "24px", paddingLeft: "30px", paddingRight: "30px",
  overflowX: overflow, overflowY: overflow,
  borderTopWidth: "1px", borderBottomWidth: "1px", borderLeftWidth: "1px", borderRightWidth: "1px",
  borderTopStyle: "solid", borderBottomStyle: "solid", borderLeftStyle: "solid", borderRightStyle: "solid",
  borderTopColor: "rgb(34, 48, 82)", borderBottomColor: "rgb(34, 48, 82)",
  borderLeftColor: "rgb(34, 48, 82)", borderRightColor: "rgb(34, 48, 82)",
  borderTopLeftRadius: "12px", borderTopRightRadius: "12px", borderBottomLeftRadius: "12px", borderBottomRightRadius: "12px",
  backgroundColor: "rgba(9, 14, 28, 0.85)",
});
const tourCodeStyle = { fontSize: "19px", lineHeight: "30.4px", color: "rgb(219, 229, 245)",
  fontFamily: '"JetBrains Mono", ui-monospace, "SF Mono", Menlo, Consolas, monospace',
  whiteSpace: "pre", whiteSpaceCollapse: "preserve" };

export const mainMeasurementCases: MainMeasurementCase[] = [
  ...["\u200b", "\u2060", "\u00ad"].map((text, index) => ({
    name: `default-ignorable-spacer-${index}`,
    html: `<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">${text}</p>`,
    zeroAdvance: true,
  })),
  ...["inline-flex", "inline-grid"].map(display => ({
    name: `paragraph-${display}`,
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Press <kbd>K</kbd> now</p>',
    styles: [["kbd", { display }]] as MainMeasurementCase["styles"],
  })),
  ...["grid", "flex"].map(display => ({
    name: `emphasized-code-${display}`,
    html: '<figure class="code-block" data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0"><pre><code><span class="code-line">first</span>\n<span class="code-line code-emphasized">second</span>\n</code></pre></figure>',
    styles: [["code", { display, flexDirection: "column", whiteSpaceCollapse: "preserve" }],
      [".code-line", { display: "block" }], [".code-emphasized", { display: "block", fontWeight: "700", backgroundColor: "rgb(255, 255, 0)" }]] as MainMeasurementCase["styles"],
  })),
  {
    name: "rtl-span-in-ltr-paragraph",
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Left <span dir="rtl">right</span></p>',
    styles: [["span", { direction: "rtl", textAlign: "-webkit-center", textAlignLast: "right" }]],
  },
  ...["ul", "figure"].map(tag => ({
    name: `alignment-on-${tag}`,
    html: '<div data-peitho-slot="body" data-peitho-accepts="blocks">' + (tag === "ul"
      ? '<ul data-peitho-frag="body:0"><li><p>Left to right</p></li></ul>'
      : '<figure data-peitho-frag="body:0"><p>Left to right</p></figure>') + '</div>',
    styles: [[tag, { direction: "rtl", textAlign: "-webkit-center", textAlignLast: "right" }]] as MainMeasurementCase["styles"],
  })),
  {
    name: "ordinary-paragraph",
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Plain <strong>bold</strong> <em>italic</em> <code>code</code> <a href="https://example.com">link</a><br>next</p>',
  },
  {
    name: "ordinary-list",
    html: '<ol data-peitho-slot="body" data-peitho-accepts="list"><li data-peitho-frag="body:0">One<ul><li>Nested</li></ul></li><li data-peitho-frag="body:0"><p>Two</p></li></ol>',
  },
  {
    name: "ordinary-table",
    html: '<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><th>A</th><th>B</th></tr><tr><td>C</td><td>D</td></tr></table>',
  },
  {
    name: "ordinary-code",
    html: '<pre data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0"><code>first\nsecond\n</code></pre>',
    styles: [["code", { whiteSpaceCollapse: "preserve" }]],
  },
  {
    name: "ordinary-inline-heading",
    html: '<h1><span data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->Heading <strong>bold</strong><!--peitho-frag--></span></h1>',
  },
  {
    name: "css-clipped-native-image",
    html: '<div class="clip"><img src="assets/picture.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0"></div>',
    slideRect: [0, 0, 1280, 720],
    boxes: [[".clip", [84, 220, 160, 120]], ["img", [84, 220, 200, 120]]],
    styles: [[".clip", { overflowX: "hidden", overflowY: "hidden" }]],
  },
  {
    name: "default-theme-overflowing-flex-body",
    html: '<div class="body" data-peitho-slot="body" data-peitho-accepts="blocks"><p class="first" data-peitho-frag="body:0">First paragraph</p><p class="last" data-peitho-frag="body:1">Last overflowing paragraph</p></div>',
    slideRect: [0, 0, 1280, 720],
    slideStyle: { display: "flex", flexDirection: "column", overflowX: "hidden", overflowY: "hidden" },
    boxes: [[".body", [80, 200, 1120, 440]], [".first", [80, 200, 1120, 30]], [".last", [80, 760, 1120, 30]]],
    styles: [[".body", { minWidth: "0px", overflowX: "hidden", overflowY: "hidden" }]],
  },
  {
    name: "auto-scroll-out-of-view-fragment",
    html: '<div class="scroll" data-peitho-slot="body" data-peitho-accepts="blocks"><p data-peitho-frag="body:0">Scrolled out of view</p></div>',
    slideRect: [0, 0, 1280, 720],
    boxes: [[".scroll", [80, 200, 1120, 80]], ["p", [80, 100, 1120, 30]]],
    scroll: [[".scroll", 100]],
    styles: [[".scroll", { overflowX: "auto", overflowY: "auto" }]],
  },
  {
    name: "main-raster-image-outside-nonempty-clip",
    html: '<div class="clip"><img src="assets/picture.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0"></div>',
    slideRect: [0, 0, 1280, 720],
    boxes: [[".clip", [80, 200, 200, 120]], ["img", [80, 400, 200, 120]]],
    styles: [[".clip", { overflowX: "hidden", overflowY: "hidden" }]],
  },
  ...["image", "table"].flatMap(kind => ["absolute", "fixed", "contents", "inline", "clip-margin"].map(shape => ({
    name: `main-raster-${kind}-${shape}`,
    html: '<div class="clip">' + (kind === "image"
      ? '<img src="assets/picture.png" data-peitho-slot="image" data-peitho-accepts="image" data-peitho-frag="image:0">'
      : '<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td>Cell</td></tr></table>') + '</div>',
    slideRect: [0, 0, 1280, 720],
    boxes: [[".clip", shape === "clip-margin" ? [110, 180, 200, 30] : [0, 0, 1280, 0]]],
    styles: [[".clip", { overflowX: shape === "clip-margin" ? "clip" : "hidden",
      overflowY: shape === "clip-margin" ? "clip" : "hidden",
      ...(shape === "contents" || shape === "inline" ? { display: shape } : {}),
      ...(shape === "clip-margin" ? { overflowClipMargin: "60px" } : {}) }],
    ...(shape === "absolute" || shape === "fixed" ? [[kind === "image" ? "img" : "table", { position: shape }]] : [])],
  } as MainMeasurementCase))),
  ...["hidden", "auto"].flatMap(overflow => [false, true].map(horizontalOverflow => ({
    name: `tour-code-clipping-${overflow}-${horizontalOverflow ? "overflow" : "fits"}`,
    html: '<div class="code-panel"><pre data-peitho-slot="code" data-peitho-accepts="code" data-peitho-frag="code:0"><code>brew tap mizzy/peitho\n'
      + (horizontalOverflow ? 'brew install peitho # Install the CLI with the bundled layouts, base theme, fonts, and presenter shell.' : 'brew install peitho')
      + '\n</code></pre></div>',
    slideRect: [0, 0, 1280, 720],
    boxes: [[".code-panel", [84, 266, 1112, 110.8]], ["pre", [84, 266, 1112, 110.8]],
      ["code", [115, 291, 1050, 60.8]]],
    lines: [["code", [[115, 292, 300, 24], [115, 322.4, horizontalOverflow ? 1170 : 300, 24]]]],
    styles: [[".code-panel", { display: "flex", flexDirection: "column" }],
      ["pre", { ...tourPreStyle(overflow), ...tourCodeStyle }], ["code", tourCodeStyle]],
  } as MainMeasurementCase))),
  {
    name: "tour-container-code-border",
    html: '<div data-peitho-slot="body" data-peitho-accepts="blocks"><p class="intro" data-peitho-frag="body:0">A quoted fence stays highlighted.</p><blockquote data-peitho-frag="body:1"><p>A configuration example:</p><pre><code>[tour]\nversion = "1.23.0"\nformat = "markdown"\n</code></pre></blockquote></div>',
    slideRect: [0, 0, 1280, 720],
    boxes: [["[data-peitho-slot]", [84, 180, 1112, 210]], ["blockquote", [84, 220, 1112, 170]],
      [".intro", [84, 180, 1112, 30]], ["blockquote p", [110, 220, 1059, 30]],
      ["pre", [110, 260, 1059, 110.5]], ["code", [131, 277, 1017, 76.5]]],
    lines: [["code", [[131, 278, 300, 20], [131, 303.5, 300, 20], [131, 329, 300, 20]]]],
    // .slot-body pre uses 16px 20px padding and 17px * 1.5 line-height.
    styles: [["pre", { ...tourPreStyle("hidden"), paddingTop: "16px", paddingBottom: "16px",
      paddingLeft: "20px", paddingRight: "20px", fontSize: "17px", lineHeight: "25.5px" }],
    ["code", { ...tourCodeStyle, display: "block", fontSize: "17px", lineHeight: "25.5px" }]],
  },
  {
    name: "native-table-text-overflows-cell-bottom",
    html: '<table data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><tr><td><p>One<br>Two</p></td></tr></table>',
    slideRect: [0, 0, 1280, 720],
    boxes: [["p", [110, 220, 200, 60]]],
    probeBoxes: [["p", { top: 220, bottom: 280 }]],
  },
];
