+++
title = "Layouts"
weight = 30
template = "guide-page.html"
description = "Design Peitho slides with HTML slot contracts, CSS overrides, and predictable layout selection."
+++

## Layout as schema

Layouts are plain HTML. The `<slot>` tags inside the layout define the schema:
slot name, accepted content type, and arity live in the layout itself rather
than in a separate contract file.

Peitho checks Markdown content against that schema. Slot excess, slot
deficiency, type mismatches, broken references, and unassigned content are
build errors with line numbers and help.

## Slot contract syntax

A layout can declare slots like this:

```html
<slot name="title" accepts="inline" arity="1"></slot>
<slot name="body" accepts="blocks" arity="0..*"></slot>
<slot name="code" accepts="code" arity="0..1"></slot>
```

The same shape appears in the built-in `title-body-code` layout.

## Accepted content and arity

`accepts` describes the kind of Markdown content the slot can receive. The six
supported variants are `inline`, `blocks`, `text`, `code`, `image`, and `list`.

`arity` describes how many items the slot can receive. The four supported
arity literals are exactly `1`, `0..1`, `1..*`, and `0..*`. Any other literal,
such as `2` or `0..3`, is an `unknown arity value` build error. If a slide
gives a slot too much content, too little content, or the wrong kind of
content, the build fails with a line-numbered error instead of dropping the
content.

![peitho build refusing a deck with two code blocks against a slot that allows 0..1](/guide-shots/build-error.png)

## Styling empty slot wrappers

Rendered slide roots list empty slots in `data-empty-slots`, so CSS can hide
their wrappers without relying on whitespace-sensitive `:empty` matching:

```css
.peitho-slide[data-empty-slots~="quote"] .quote { display: none; }
```

Here, `.quote` is whatever class the layout author put on the wrapper element;
`quote` in the attribute selector is the slot name, and Peitho does not tie the
two together.

## Hybrid dispatch

When multiple layouts are available, Peitho chooses a layout in this order:

1. An explicit page setting such as `<!-- {"layout":"name"} -->`.
2. The single available layout, unconditionally.
3. Exactly one structural match between the slide's content and a layout's slot
   contract.

An unknown explicit layout name is a build error. With structural dispatch,
zero matches and multiple matches are also build errors; Peitho does not pick a
layout silently.

Code-image conversion runs before layout dispatch. Built-in `mermaid` and
`qrcode` fences, as well as fences covered by `code_images:` entries, are image
fragments by the time dispatch runs, so they route to `accepts="image"` slots
rather than `accepts="code"` slots. Layouts intended for rendered diagrams
should expose an image slot. Source panes that must stay visible should wrap
the fence in a four-backtick ``` ````md ``` block (as in the [Code Images
example](@/examples/code-images.md)) or use a different language tag.

## Inspecting layouts

Use `peitho layouts deck.md` to print the resolved layout source and each
slot contract. Add `--json` when another tool needs the same information.

When dispatch is unclear, use `peitho layouts deck.md --explain <slide-key>`.
The trace shows the resolved layout source, the addressed slide, each structural
candidate, and the final dispatch result. A missing slide key exits with status
2 and prints the known keys; a dispatch failure trace exits with status 1.
Explicit and sole-layout no-match failures include a `reason:` line, such as
`reason: no slot in layout 'cover' accepts this image`, with the underlying
mapping error.

## Keyed CSS overrides

Give a slide a stable key in its page settings comment:

```markdown
<!-- {"key":"arch-1"} -->
# Peitho Architecture
```

Then target it from CSS:

```css
[data-slide-key="arch-1"] .slot-code {
  grid-column: 2 / 3;
  width: 60%;
}
```

The key survives title edits. Peitho validates keyed selectors against the
slots of that slide's layout, and a keyed override that points at a missing
slide key stops the build.

## Asset placement

Put custom layout HTML and CSS next to the deck, or point at them from
[frontmatter](@/guide/frontmatter.md).

For layouts and CSS, asset resolution is: explicit frontmatter path, then a
deck-adjacent `layouts/` or `css/` directory, then the built-in default. A
frontmatter path can point at a file or a directory; layout directories read
`*.html`, and CSS directories read `*.css`.

## Files a layout references

A layout may name a file directly rather than going through Markdown:

```html
<video class="backdrop" src="media/loop.mp4" poster="media/poster.png"
       autoplay muted loop playsinline></video>
```

Peitho reads that reference at parse time, resolves it against the deck
directory, copies the file under a content-hashed name, and rewrites the
attribute to point at the copy. The same applies to `<img src>`,
`<script src>`, `<link href>`, `<object data>`, and the other attributes that
load a subresource. A missing path is a build error naming the layout and the
attribute, and while `peitho preview` runs, replacing the file rebuilds the
deck.

This is where a background image or video belongs. CSS `url()` is not
scanned, so a file named only from a stylesheet is never copied and never
checked — see
[Referencing files from CSS](@/guide/frontmatter.md#referencing-files-from-css).
Put the element in the layout and keep the styling in CSS:

```css
.cover .backdrop {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
}
```

External, protocol-relative, `data:`, fragment, and rooted values are left
untouched. `srcset` and `imagesrcset` are refused with a named error rather
than silently ignored.

## Scripts in a layout

A layout can carry its own `<script>`, which is how a slide gets interactive
behaviour: a counter, a chart drawn from a data island, a small widget. It
lives in layout HTML, so it is design, not content, and nothing changes in
Markdown.

### Where scripts run

| Surface | Runs | Notes |
|---|---|---|
| `peitho present`, slides window | yes | once per slide when the deck loads |
| presenter panes, remote preview | yes | mirrors: their slides are inert, so a click never operates a copy the audience does not see |
| `peitho preview` | stage only | filmstrip thumbnails never run scripts, so whatever a script draws is missing from them |
| `peitho build` (`dist/`) | yes | again on every visit to the slide |
| `peitho export html` | yes | once per slide at load; root is its light-DOM `.peitho-slide` section |
| `peitho export pdf`, `peitho lint` | yes | the page is parsed once; nothing re-runs |

### Finding your own slide

Present and preview mount each slide in its own shadow root, so
`document.querySelector` inside a layout script does not see its slide, and
`document.currentScript` is `null` there. Instead, peitho announces every
slide it mounts with a `peitho:shadow-mounted` event whose `detail` is
`{ root, key, index }`. `root` is the slide's shadow root, or the slide's
`<section class="peitho-slide">` element where there is no shadow root (the
distribution viewer, HTML export, PDF, lint). The same objects are also kept in the
`window.__peithoShadowRoots` array, which exists before any layout script
runs, so a script that loads later can still find every slide.

A layout script runs once for every slide that uses the layout, in every copy
of the deck that is mounted (the presenter window holds two: the current and
the next slide), while the event is global: it announces every
slide, including slides that use other layouts. So install the handler once,
drain the array, listen for later mounts, look up your own elements and return
early when they are missing, and mount each root at most once. A handler that
throws while draining stops the drain, so the remaining slides are never
mounted:

```html
<section class="peitho-slide">
  <h1><slot name="title" accepts="inline" arity="1"></slot></h1>
  <div class="body"><slot name="body" accepts="blocks" arity="0..*"></slot></div>
  <figure class="code"><slot name="code" accepts="code" arity="0..1"></slot></figure>
  <footer class="footnotes"><slot name="footnotes" accepts="blocks" arity="0..1"></slot></footer>
  <button class="counter" type="button">0</button>
  <script>
    if (!window.counterLayoutInstalled) {
      window.counterLayoutInstalled = true;
      const mount = ({ root }) => {
        const button = root.querySelector(".counter");
        if (!button || button.dataset.mounted) return;
        button.dataset.mounted = "true";
        let count = 0;
        button.addEventListener("click", () => {
          count += 1;
          button.textContent = String(count);
        });
      };
      window.__peithoShadowRoots.forEach(mount);
      document.addEventListener("peitho:shadow-mounted", (event) => mount(event.detail));
    }
  </script>
</section>
```

`key` and `index` in the detail tell a script which slide it is looking at
without reading the DOM. The event is a notification only: a slide may listen,
but it must not dispatch `peitho:navigate` or any other request.

### Scope and loading order

- Write every inline script so its declarations live inside a block, as the
  example does with its install guard. In `peitho present`, `peitho preview`,
  `dist/`, and `peitho export html`, peitho wraps each classic inline script
  in its own function scope, so a stray top-level `let` or `const` would not collide there — but
  `peitho export pdf` and `peitho lint` render the page as-is, where two slides
  sharing a layout run the same script twice at top level and the second
  declaration throws "already declared". Publish anything shared as
  `window.something = …`.
- An external classic `<script src>` is never wrapped. It runs once per mounted
  slide, and again on every visit in `dist/`, so a top-level `let`, `const`, or
  `class` in it throws "already declared" from the second run. Load libraries
  as `<script type="module">`, which the browser runs once per URL, or guard
  them.
- An inline script after a `<script src>` waits for it, as in a normal page.
- Module scripts run after the slides have mounted; they find every slide in
  `window.__peithoShadowRoots`. Leave that array as an array.
- External SVG `<script href>` files run in the order they load, not in
  document order.

### Controls on a slide

Keys and clicks aimed at a control on the slide go to the control, not to the
deck: typing in a text field, pressing Enter on a link, Space or Enter on a
button or summary, and arrow keys on a range or radio input do not change
slides. Clicking a link, button, summary, label, or form field does not
advance either; a click anywhere else on the slide still does, including on a
`<canvas>` or `<div>` a script listens to, so give clickable things a real
control. Unshifted PageUp and PageDown still navigate from a text field, so a
presentation clicker keeps working; on a focused range slider they, and Home
and End, move the slider instead. Escape inside a slide text field does not
close the presentation; move focus out of the field first, for example with
Tab.

### PDF export and lint

`peitho export pdf` and `peitho lint` render every slide in one ordinary page,
so layout scripts run there as well and receive the same event. With
`public_reveal: steps`, PDF step pages are copied immediately after that
announcement. The copies include DOM state and canvas bitmaps present at that
moment; later canvas drawing, even before `load`, and other script-held state
reach only the original fully revealed page. Only drawing that finishes
synchronously, or before the page's `load` event, is guaranteed to be in the
final PDF page or lint output, and both commands stop waiting for `load` after
two seconds: work after a `fetch` or an `await` races the print or the
measurement. A layout script must not duplicate or remove its own slide
section — moving it is fine — because both commands then fail with the slide's
key rather than printing a slide whose script never found its root.

### Repeatable output

Peitho runs a layout script as written, so a script that draws from
`Math.random()` or the current time draws something different on every run.
A PDF then differs from page load to page load, and a PowerPoint or Keynote
export of the same deck differs from run to run: when the drawing is part of
content exported as a picture, even the picture's size can change by a few
pixels. To get the same output every time, give the script a fixed seed (many
drawing libraries take one) instead of a random one.

## Layouts and PowerPoint export

`peitho export pptx` measures the rendered slide and rebuilds it from
PowerPoint shapes, so a layout needs nothing PowerPoint-specific. Keynote uses
the same measurements and captures with its own package writer.

PowerPoint and Keynote exports pin never-ending CSS animations
(`animation-iteration-count: infinite`) on the document's default timeline at
animation time zero, including pseudo-elements and reveal-step copies.
Delays keep their authored meaning: positive delays stay before the active
interval with the authored fill mode;
negative delays start that far into the animation. Finite animations are
unchanged and usually finish during the settle wait; an entrance animation such
as `animation: fade .4s both` can still export editable text.

Slot content whose pinned state has zero opacity exports nothing and gets a
`note:`. Layout decoration, including logos, glow elements and pseudo-elements,
is captured in the background as it appears, even if invisible or displaced,
without a hidden-content note. Moving slot content with `transform` or cutting
it with `clip-path` does not trigger the zero-opacity rule; the usual geometry
and clipping checks still apply. Make the animation's first keyframe the state
you want exported, or use a negative `animation-delay`.

Animations on scroll/view or other non-default timelines, animations without a
timeline, and animations inside shadow roots (including roots created by custom
elements or layout scripts) are not pinned. Script-created Web Animations, video and
animated images are not pinned either. Transitions keep their existing
suppression during probes and capture.

What the layout does decides how much of the result is editable:

- Only slot content becomes editable text. Text written in the layout HTML
  itself (a footer, a section label) is part of the slide's background image.
- CSS-hidden content exports nothing and gets a `note:`. An empty resolved
  `clip-path`, such as `inset(50%)`, hides the element and its descendants,
  including positioned descendants. Legacy `clip` with an empty rect does
  the same on an absolutely positioned box (`position: absolute` or `fixed`);
  it has no effect on boxes that are not absolutely positioned (static,
  relative, sticky).
  If an empty clip hides a whole fragment of a multi-fragment `inline` slot,
  that fragment exports nothing and its visible sibling fragments stay editable,
  as with `visibility: hidden`.
  If an empty clip hides some content inside a fragment while other content in
  that same fragment paints, that fragment becomes a picture with the note
  `content was exported as an image because CSS hides part of its content`.
  An overflow clipper with an empty padding box on a clipped axis (for
  example, `display:inline-block; width:0; overflow:hidden`) is also an empty
  clip; a run hidden this way inside a paragraph makes the paragraph a picture
  with the same note. An empty, contentless block under an empty clip inside
  a fragment also makes the fragment a picture with that note, as does an
  empty `display:none` block.
  For such a partially hidden fragment in an `inline` slot, one picture covers
  the whole slot; rasterized list items include their markers. The picture's
  description still carries the full source text, including words hidden by
  the clip, as for every raster fragment.
  A 1x1 `overflow:hidden` box alone has a nonempty clip and stays visible.
  This assumes no border or padding.
- Known limits, as with `visibility:hidden`: whitespace-only text under an
  empty clip is omitted from native runs, although Chrome keeps its advance.
  An in-flow, contentless box under an empty `clip-path` before or inside a line
  does not count as retained content when deciding the first-line gap.
- Known limit: a clip is undecidable
  and its content stays visible in the export if any box from the content up
  to the slide has a non-identity transform (for example, a wrapper centered
  with `transform: translateY(-50%)`), perspective, zoom or multi-column
  layout, or if the clipped box itself is fragmented (for example, an inline
  wrapping onto two lines). This applies even to shapes empty for every box,
  such as `clip: rect(0 0 0 0)` or `clip-path: inset(50%)`.
- Known limit: a nonempty legacy `clip`, for example
  `position: absolute; clip: rect(0 50px 50px 0)`, is not applied to editable
  exports: text, tables and pictures export unclipped. A nonempty `clip-path`
  rasterizes pictures and tables instead.
- Known limit: a page-number pseudo-element hidden by its own `clip` or
  `clip-path` still exports as a native number.
- Each HTML layout becomes a PowerPoint layout whose placeholders sit where the
  slots most often land, with the text style most slides share. A slot no slide
  fills gets no placeholder.
- Block boxes with solid fills and borders become separate native shapes,
  including code boxes with or without a title. Rounded boxes need uniform
  borders and radii; square boxes can have different solid borders on each side.
  You can select, move and restyle these fixed-size shapes; editing text does
  not move or resize them. Shadows, gradients, non-solid borders, non-uniform
  radii, rounded boxes with non-uniform borders, rounded or filled boxes that
  are not block-level (`inline-block`, `inline-flex`, table parts), bordered
  inline boxes,
  `::before` / `::after` content and image bullets on native text stay in the
  background with a `note:` and do not follow edited text. Keep decoration that
  must track text simple (a plain colour and size are carried as text formatting),
  or accept that it is fixed.
- A slot whose content cannot be laid out as PowerPoint text (for example an
  `inline` slot holding something that must be a picture) is exported as one
  picture.
- In-flow content that is not exported as text between a paragraph's exported
  glyphs makes that fragment a picture with a `note:` when it shares a line
  with exported ink. Boxes on their own line and absolutely or fixed-positioned
  boxes do not trigger this fallback. Inline generated pseudos count even
  across a line wrap, because their line cannot be measured separately.
  Examples include generated footnote separators and icons before later links
  in a row. A multi-fragment `inline` slot becomes one whole-slot picture.
  Empty pseudos proven to occupy no inline space and paint nothing do not count.
  A leading icon alone keeps the measured first-line indent.
  An ancestor's `left` or `inline-start` float in the paragraph's block
  formatting context also makes a wrapped paragraph a picture with the same
  note when it occupies the measured first-line gap and the displacement
  cannot be represented as native text.
  Known uncovered cases can still mismatch native text: right floats,
  float pseudos not on the paragraph's ancestor path,
  floats nested inside a box-generating sibling, an element float whose top
  margin keeps its box below the first line, mid-paragraph `display: block`
  pseudos that force a line break, and `visibility: hidden` spacer pseudos.
- Paragraphs within one fragment, such as a list or blockquote, must stack
  vertically in source order to stay editable. Side-by-side or overlapping
  paragraphs make that fragment a picture with a `note:`; the rest of the
  slide stays editable. A flex or grid container can stay native when its
  paragraphs still stack vertically.
- A fragment whose first paragraph starts above its own box becomes a picture
  with a `note:`, including when a negative margin or relative positioning
  moves the text upward. Other fragments stay editable.
- Inline code keeps its font and colour, but the padding around it does not
  exist in PowerPoint text, so the words after it sit slightly further left
  than in the browser.
- Name real font families. On macOS `system-ui` resolves to a private system
  font that PowerPoint cannot use. Put webfont files in the deck's `fonts:`
  assets so both editable exports can read their family names. A variable webfont's own
  metadata can correct a default-instance name such as `Noto Sans JP Thin`
  to `Noto Sans JP`; an unconfirmed name stays as Chrome reported with a
  `note:`. Matching static webfonts keep Chrome's reported name without a note,
  preserving weight-specific families such as `Inter SemiBold`.
  Fonts loaded only through a data or network URL may lack that
  evidence. Fonts are still not embedded; recipients need the named family.
- The measurement page runs layout scripts as PDF export does: slides are
  parsed, not re-executed, and inline scripts are not scope-wrapped. Keep
  top-level declarations inside a block, and let the page come to rest; a
  script that rewrites the DOM at least every half second prevents the export.

`peitho export keyx` uses the same measurement, so everything above about
what a layout needs holds for Keynote too. Each HTML layout becomes a Keynote
slide layout; see [Editable Keynote](@/guide/cli.md#editable-keynote) for how
slots map to Keynote's title, body and tagged placeholders.

