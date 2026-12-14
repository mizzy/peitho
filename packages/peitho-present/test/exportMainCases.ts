/** Originally frozen by running main 80eb2118e61fc8d60184e31d78142997ffce1013 with the
 * layout stubs in exportMeasure.test.ts (no Chrome). Regenerate from this package:
 * node test/recordExportMain.mjs
 * The command archives that revision's sources and records every case below.
 * transparent-hr-with-empty-own-overflow was recorded separately from main
 * 811e15f2b5e37c5c70fe2d5f73ef1d06e981d081; see the #906 design record. */
type MainRect = [x: number, y: number, width: number, height: number];
export type MainMeasurementCase = {
  name: string; html: string; zeroAdvance?: boolean; probeRewrap?: boolean; styles?: Array<[string, Record<string, string>]>;
  slideRect?: MainRect;
  slideStyle?: Record<string, string>;
  pseudos?: Array<[string, Record<string, Record<string, string>>]>;
  boxes?: Array<[string, MainRect]>;
  scroll?: Array<[string, number]>;
  lines?: Array<[string, MainRect[]]>;
  childLines?: Array<[selector: string, child: number, boxes: MainRect[]]>;
  probeBoxes?: Array<[string, { top: number; bottom: number; startBottom?: number }]>;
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
  {
    name: "transparent-hr-with-empty-own-overflow",
    html: '<div data-peitho-slot="body" data-peitho-accepts="blocks"><hr data-peitho-frag="body:0"></div>',
    slideRect: [0, 0, 1280, 720],
    boxes: [["hr", [110, 220, 200, 2]]],
    // Chrome's UA hr has overflow:hidden and 1px borders around a zero-height
    // padding box. A theme making those borders transparent hides no content.
    styles: [["hr", { overflowX: "hidden", overflowY: "hidden", height: "0px",
      ...Object.fromEntries(["Top", "Right", "Bottom", "Left"].flatMap(side => [
        [`border${side}Width`, "1px"], [`border${side}Style`, "inset"],
        [`border${side}Color`, "rgba(0, 0, 0, 0)"],
      ])) }]],
  },
  ...["left", "center", "right"].map(textAlign => {
    const x = textAlign === "left" ? 100 : textAlign === "center" ? 337 : 574;
    return {
      name: `two-heading-inline-slot-${textAlign}`,
      html: '<h1><span class="slot" data-peitho-slot="title" data-peitho-accepts="inline">'
        + '<!--peitho-frag title:0-->First<!--peitho-frag--> <!--peitho-frag title:1-->Second<!--peitho-frag--></span></h1>',
      slideRect: [0, 0, 1280, 720],
      boxes: [["h1,.slot", [100, 100, 600, 30]]],
      styles: [["h1,.slot", { textAlign }]],
      childLines: [[".slot", 1, [[x, 103, 50, 24]]], [".slot", 3, [[x + 50, 103, 6, 24]]],
        [".slot", 5, [[x + 56, 103, 70, 24]]]],
    } as MainMeasurementCase;
  }),
  {
    name: "retained-prefix-main-inline-mid-line-wrap",
    html: '<h1><span class="slot" data-peitho-slot="title" data-peitho-accepts="inline"><span class="prefix">// </span>'
      + '<!--peitho-frag title:0--><em>Title wraps</em><!--peitho-frag--></span></h1>',
    boxes: [[".prefix", [110, 48, 40, 48]]],
    lines: [["em", [[150, 52, 80, 45], [250, 100, 80, 45]]]],
    probeBoxes: [[".slot", { top: 48, startBottom: 96, bottom: 144 }]],
  },
  {
    name: "retained-prefix-main-ambiguous-inline-start",
    html: '<h1><span class="slot" data-peitho-slot="title" data-peitho-accepts="inline"><span class="prefix">// </span>'
      + '<!--peitho-frag title:0--><sup>1</sup><em>Title</em><!--peitho-frag--></span></h1>',
    styles: [["sup", { verticalAlign: "super" }]],
    boxes: [[".prefix", [110, 48, 40, 48]]],
    lines: [["sup", [[150, 90, 12, 8]]], ["em", [[150, 88, 100, 64]]]],
    probeBoxes: [[".slot", { top: 48, startBottom: 96, bottom: 144 }]],
  },
  {
    name: "retained-prefix-main-inline-probe-rewrap",
    html: '<h1><span class="slot" data-peitho-slot="title" data-peitho-accepts="inline"><span class="prefix">// </span>'
      + '<!--peitho-frag title:0--><em>Tight edge</em><!--peitho-frag--></span></h1>',
    styles: [["h1,.slot", { textAlign: "center" }]],
    boxes: [[".prefix", [110, 220, 40, 30]]],
    lines: [["em", [[150, 223, 80, 24], [250, 253, 80, 24]]]],
    probeBoxes: [[".slot", { top: 220, startBottom: 250, bottom: 280 }]],
    probeRewrap: true,
  },
  ...["h1", ".slot"].map(selector => ({
    name: `block-underline-after-${selector === "h1" ? "heading" : "slot"}`,
    html: '<h1><span class="slot" data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0-->Heading<!--peitho-frag--></span></h1>',
    pseudos: [[selector, { "::after": { content: '\"\"', display: "block", width: "72px", height: "1px",
      backgroundColor: "rgb(0, 0, 0)" } }]],
  } as MainMeasurementCase)),
  {
    name: "zero-width-pseudo-between-code-line-runs",
    html: '<pre data-peitho-slot="body" data-peitho-accepts="code" data-peitho-frag="body:0"><code>'
      + Array.from({ length: 20 }, () => '<span class="code-line">code</span>').join("\n") + '</code></pre>',
    styles: [[".code-line", { display: "inline-block", backgroundImage: "linear-gradient(red, blue)" }]],
    pseudos: [[".code-line", { "::before": { content: '\"\"' } }]],
  },
  {
    name: "none-inside-wrapped-list-item",
    html: '<ul data-peitho-slot="body" data-peitho-accepts="list"><li data-peitho-frag="body:0">First second third</li></ul>',
    styles: [["li", { listStyleType: "none", listStylePosition: "inside" }]],
    boxes: [["li", [110, 220, 200, 60]]],
    lines: [["li", [[110, 223, 180, 24], [110, 253, 100, 24]]]],
  },
  ...["<br>", "<span></span>"].map((sibling, index) => ({
    name: `centered-wrapped-title-beside-${index === 0 ? "br" : "empty-span"}`,
    html: `<h1>${sibling}<span class="slot" data-peitho-slot="title" data-peitho-accepts="inline"><!--peitho-frag title:0--><em>First second third</em><!--peitho-frag--></span></h1>`,
    styles: [["h1,.slot", { textAlign: "center" }]],
    boxes: [["h1,.slot", [110, 220, 600, 60]]],
    lines: [["em", [[110, 223, 600, 24], [310, 253, 200, 24]]]],
    probeBoxes: [["h1", { top: 220, bottom: 280 }]],
  } as MainMeasurementCase)),
  {
    // Main's uncovered #814 behavior; Issue #904 changes this one recording to
    // a fragment raster (author decision, 2026-12-11).
    name: "mid-line-empty-sized-span",
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">Text <span class="icon"></span> more</p>',
    styles: [[".icon", { display: "inline-block", width: "30px", height: "24px" }]],
    boxes: [[".icon", [160, 223, 30, 24]]],
    childLines: [["p", 0, [[110, 223, 50, 24]]], ["p", 2, [[190, 223, 50, 24]]]],
  },
  {
    name: "mid-line-padded-inline-code",
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><span>First </span><code>code</code><em> last</em></p>',
    styles: [["code", { paddingLeft: "4px", paddingRight: "4px" }]],
    lines: [["span", [[110, 223, 50, 24]]], ["code", [[164, 223, 40, 24]]], ["em", [[208, 223, 50, 24]]]],
  },
  {
    name: "mid-line-padded-code-with-empty-before",
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><span>text </span><code>x</code></p>',
    styles: [["code", { paddingLeft: "6px", paddingRight: "6px" }]],
    pseudos: [["code", { "::before": { content: '\"\"', display: "inline" } }]],
    lines: [["span", [[110, 223, 50, 24]]], ["code", [[166, 223, 12, 24]]]],
  },
  {
    name: "ruby-above-first-visual-line",
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><ruby>base<rt>reading</rt></ruby><span> text</span></p>',
    styles: [["ruby", { display: "ruby" }], ["rt", { display: "ruby-text", fontSize: "12px" }]],
    lines: [["ruby", [[110, 223, 50, 24]]], ["rt", [[120, 201, 30, 12]]], ["span", [[160, 223, 50, 24]]]],
  },
  {
    name: "superscript-raised-above-first-visual-line",
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><span>Text</span><sup>1</sup></p>',
    styles: [["sup", { verticalAlign: "super", position: "relative", top: "-1em" }]],
    lines: [["span", [[110, 223, 50, 24]]], ["sup", [[160, 201, 10, 8]]]],
  },
  ...["sup", "sub"].flatMap(tag => ["left", "right"].map(textAlign => ({
    name: `skipped-${tag}-${textAlign === "left" ? "first-line-start" : "last-line-end"}`,
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
      + (textAlign === "left" ? `<${tag}>1</${tag}><span>Text</span>` : `<span>Text</span><${tag}>1</${tag}>`) + '</p>',
    styles: [["p", { textAlign }], [tag, { verticalAlign: tag === "sup" ? "super" : "sub",
      position: "relative", top: tag === "sup" ? "-1em" : "1em" }]],
    lines: [["span", [[textAlign === "left" ? 120 : 250, 223, 50, 24]]],
      [tag, [[textAlign === "left" ? 110 : 300, tag === "sup" ? 201 : 263, 10, 8]]]],
  } as MainMeasurementCase))),
  ...["::before", "::after"].map(selector => ({
    name: `skipped-exported-glyph-beside-retained-${selector.slice(2)}`,
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0">'
      + '<span>Text</span><sup>1</sup><em>tail</em></p>',
    styles: [["p", { textAlign: selector === "::before" ? "justify" : "right" }],
      ["sup", { position: "relative", verticalAlign: "super" }]],
    lines: [["span", [[150, 223, 50, 24]]], ["sup", [[200, selector === "::before" ? 201 : 263, 10, 8]]],
      ["em", [[210, 223, 60, 24]]]],
    pseudos: [["p", { [selector]: { content: '\"// \"', display: "inline" } }]],
  } as MainMeasurementCase)),
  {
    name: "superscript-midpoint-at-line-bottom",
    html: '<p data-peitho-slot="body" data-peitho-accepts="blocks" data-peitho-frag="body:0"><span>Text</span><sup>1</sup></p>',
    styles: [["sup", { verticalAlign: "super" }]],
    lines: [["span", [[110, 223, 50, 24]]], ["sup", [[160, 243, 10, 8]]]],
  },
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
