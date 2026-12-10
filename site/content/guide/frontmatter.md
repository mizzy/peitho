+++
title = "Frontmatter"
weight = 40
template = "guide-page.html"
description = "Use deck frontmatter for time, canvas, PDF, layout, CSS, syntax, font, and code image settings."
+++

## Frontmatter belongs at the top

Deck-level settings live in YAML frontmatter at the top of the deck. The body
is restricted to flat `key:` lines, plus one nested `code_images:` mapping
level, with trailing stylistic blank lines allowed. Settings anywhere but the
top are not accepted as deck settings.

Invalid or misplaced settings are line-numbered build errors with help. A
leading `---` without valid frontmatter, malformed YAML, and Markdown swallowed
by a missing closing `---` all stop the build.

## Keys

Supported keys are `time`, `aspect_ratio`, `resolution`, `breaks`,
`page_numbers`, `public_reveal`, `pointer_color`, `lang`, `layouts`, `css`,
`syntaxes`, `fonts`, and `code_images`.

| Key | Purpose |
| --- | --- |
| `time` | Planned presentation time: `15m`, `90s`, `1h30m`, or a bare integer in minutes. |
| `aspect_ratio` | Slide canvas aspect ratio: `16:9` (default) or `4:3`. |
| `resolution` | PDF-only physical page size in `WxH` CSS pixels. |
| `breaks` | Render single newlines in slide body Markdown as hard line breaks: `true` or `false` (default). |
| `page_numbers` | Show a page number on every slide: `current` or `current_of_total`. Omitted means no page numbers. |
| `public_reveal` | Published distribution, PDF, and PowerPoint reveal behavior: `final` (default) or `steps`. |
| `pointer_color` | Color of the laser pointer overlay driven from the phone remote: `#RGB`, `#RRGGBB`, `#RGBA`, `#RRGGBBAA`, or a CSS named color. |
| `lang` | Deck language as a BCP 47 tag, emitted as `<html lang>` on every page that renders slides: `en` (default), `ja`, `zh-Hans`, … Language-sensitive CSS such as `word-break: auto-phrase` keys off this. |
| `layouts` | Layout HTML file or directory. |
| `css` | Theme CSS file or directory. |
| `syntaxes` | Custom `.sublime-syntax` grammar file or directory, augmenting the built-in set. See [Syntax highlighting](@/guide/writing-decks.md#syntax-highlighting). |
| `fonts` | Font asset file or directory, copied verbatim for your own `@font-face` rules. |
| `code_images` | External commands or overrides that turn matching fenced code blocks into SVG images. |

Examples in the repository include:

```yaml
time: 8m
```

```yaml
aspect_ratio: 16:9
resolution: 1920x1080
```

## Page numbers

`page_numbers` turns on a page number for the whole deck. `current` renders the
slide's own number; `current_of_total` renders it against the deck total:

```yaml
page_numbers: current_of_total
```

Individual slides opt out in their page settings comment with
`"page_number":false` — useful for a cover or a closing slide:

```markdown
<!-- {"page_number":false} -->

# Title slide
```

Only `false` is accepted there; `"page_number":true` is a build error, because
the deck-level key is what turns numbering on. Using `"page_number":false`
without a deck-level `page_numbers` is also a line-numbered error rather than a
silent no-op.

## Public reveal steps

`public_reveal` controls the viewer written by `peitho build` and reveal-page
expansion in `peitho export pdf`. The default is `final`: the published viewer
moves one whole slide at a time, and PDF writes one fully revealed page per
slide. Use `steps` to make the viewer walk incremental reveal and stepped
code-emphasis states:

```yaml
public_reveal: steps
```

In `steps` mode, the viewer walks positions 0 through N for a slide with N
reveal steps, while PDF exports the same N + 1 positions as pages. A slide
without steps still exports one page. Every expanded PDF page keeps its own
slide number and the logical slide total, so three pages for slide 2 still
display `2`, or `2 / total`, rather than being renumbered as PDF pages.

`peitho export pptx` follows the same key: `final` writes one PowerPoint slide
per slide, and `steps` writes one per position. A deck exported with step
copies has literal page numbers that do not renumber when slides are reordered
in PowerPoint, and the total of `current_of_total` is literal in both modes; see [Editable PowerPoint](@/guide/cli.md).

Only `final` and `steps` are accepted. `peitho present` keeps its normal step
navigation in either mode. Preview ignores `public_reveal`: its single-slide
stage always walks steps, while its filmstrip and overview grid remain fully
revealed. Lint remains fully revealed.

## Remote pointer color

`pointer_color` sets the color of the laser pointer overlay driven from the
phone remote:

```yaml
pointer_color: "#38bdf8"
```

Accepted values are `#RGB`, `#RRGGBB`, `#RGBA`, `#RRGGBBAA`, and CSS named
colors such as `cyan`. See [CLI](@/guide/cli.md) for turning the pointer on
during a talk.

## Code images

Fenced `math` blocks are rendered by Peitho's built-in KaTeX renderer into
HTML+MathML body content. They need no frontmatter. When a deck uses math,
Peitho places KaTeX CSS after the theme's leading `@charset`, `@import`, and
statement-form `@layer` rules, but before the rest of the theme, and writes
fonts under `katex-fonts/`.

Fenced `mermaid` and `qrcode` blocks are rendered by Peitho's built-in
renderers and then treated as images (see
[Writing decks](@/guide/writing-decks.md) for the `qrcode` body rules).

An `embed` block containing one X status URL defaults to a cached PNG
screenshot. A fence option selects X card mode:

````markdown
```embed mode=card
https://x.com/gosukenator/status/2074821309259973046
```
````

Card mode fetches raw oEmbed JSON with system `curl` on a cache miss, regenerates
escaped HTML on every build, and never invokes Chrome. Cards are body content
for `accepts="blocks"` slots; default or explicit `mode=screenshot` embeds are
images for `accepts="image"` slots.

A bare non-X HTTP(S) URL instead uses generic oEmbed discovery:

````markdown
```embed
https://www.youtube.com/watch?v=dQw4w9WgXcQ
```
````

Generic embeds are always static body cards for `accepts="blocks"` slots. If
oEmbed supplies a thumbnail, Peitho downloads and validates it at build time,
then publishes it through the normal hashed-image pipeline; otherwise the card
contains the available title, author, and provider text. Provider HTML is never
injected, and `mode=` is rejected because its values are X-only.

Generic discovery page, JSON endpoint, and thumbnail fetches use bounded
system `curl` requests with HTTP(S)-only redirects. The discovery page is not
cached. Raw JSON and validated image bytes are cached separately under
`.peitho/embeds-cache/`, so complete hits need neither curl nor Chrome; errors
name the exact files to delete to refresh metadata or the complete card.

Use `code_images` for other diagram tags, or when a deck needs to override the
built-in Mermaid, QR code, math, or embed renderer with an external command.

Each `code_images` entry maps a language tag to a command string. Peitho
shell-splits the string into argv and executes the program directly; it does
not run the command through `sh -c`.

````markdown
---
code_images:
  dot: dot -Tsvg
  mermaid: mmdc -i - -o - -e svg  # optional override
  math: latex-to-svg              # optional override
  embed: tweet-to-svg             # optional override; receives the full body
---

# Flow

```mermaid
graph TD
  A[Write Markdown] --> B[Build SVG]
```
````

The command receives the code block text verbatim on stdin, including its
trailing newline, and must write an SVG document to stdout. The generated SVG is
cached under `.peitho/code-images-cache/` and then flows through the normal image
resolver, so layouts should provide an `accepts="image"` slot. This also applies
to `code_images.math` overrides; the built-in math renderer is the body-inline
HTML path. An explicit `code_images.embed` override also uses the external
SVG/image path and rejects `mode=` fence options.

Bare boolean values such as `mermaid: false`, `qrcode: false`, and `math: true`
are reserved for possible future built-in opt-out syntax and are rejected with
a line-numbered error. Use a command string when you want an override.

Preview watches the deck, author-referenced images, layout, CSS, syntax, and
font roots. It does not watch files read by the command itself, such as Mermaid
theme files or config JSON. Restart preview or touch the deck after changing
those command inputs.

See [Code Images](@/examples/code-images.md) for a complete built-in Mermaid,
QR code, and Graphviz example deck, [Math](@/examples/math.md) for built-in
math, and [Tweet Embed](@/examples/tweet-embed.md) for X and generic embeds.

## Asset resolution order

For asset keys, Peitho resolves assets in this order:

1. Explicit frontmatter path.
2. Deck-adjacent auto-detect: `layouts/`, `css/`, `syntaxes/`, or `fonts/`
   next to the deck.
3. Built-in defaults for layouts, CSS, and syntaxes; no extra asset for fonts.

An explicit path that does not exist is a line-numbered build error, not a
silent fallback to auto-detect or built-ins.

## File and directory behavior

Each asset key may point at a file or a directory. Directories are read in
deterministic filename order.

Layouts read `*.html`. CSS reads `*.css`. Syntaxes read
`*.sublime-syntax` and augment the built-in syntax set. Fonts copy files
verbatim without an extension filter, so `.woff2`, `.ttf`, and `@font-face` CSS
files can live side by side.

## Using custom fonts

Peitho copies font assets; it does not declare them. Put the files in a
`fonts/` directory next to the deck (or point `fonts:` at a file or directory),
then write the `@font-face` rule yourself in your theme CSS.

The copied `fonts/` directory sits next to the emitted `peitho.css`, so a
relative URL resolves:

```css
@font-face {
  font-family: "Playfair Display";
  src: url("fonts/playfair-display-latin.woff2") format("woff2");
  font-weight: 400 700;
  font-display: swap;
}

.slot-title {
  font-family: "Playfair Display", serif;
}
```

Because fonts are copied without an extension filter, a font license or an
`@font-face` stylesheet can sit in `fonts/` alongside the `.woff2` files and is
copied too. See the
[Custom Fonts example](https://peitho.gosu.ke/examples/custom-fonts/) for a
complete deck.

## Referencing files from CSS

A `url()` resolves only when Peitho already emits the directory it names, at a
path that is stable by construction. That is true of the font directories, and
nothing else:

- `fonts/`, copied verbatim from your own font assets.
- `theme-fonts/`, the bundled Inter and JetBrains Mono faces, written on every
  build and used by the built-in theme.
- `katex-fonts/`, written only when a deck contains math.

All three sit next to the emitted `peitho.css`, which is what makes the
relative URL above resolve.

Peitho checks only the theme CSS's leading `@import` statements with relative
path URLs against the output root. Missing targets and paths outside the output
produce a warning naming the CSS file and URL; the PowerPoint and Keynote
exports skip them. The imports remain in `peitho.css`: browsers ignore missing
targets, and outside paths load only where those paths are served.

Paths ending in `/`, `/.`, or `/..` name directories and are reported as missing
unless they point outside the output.

Imports nested inside an imported stylesheet are unchecked. Other unchecked
forms include CSS-escaped URLs, rooted paths (`/x.css`), network/scheme URLs,
query/fragment-only URLs, malformed percent escapes, non-UTF-8 paths, and
encoded separators (`%2F`/`%5C`, any case). This list is not exhaustive: any
import whose URL the prelude scanner does not read as a plain path is unchecked,
including CSS escapes, unquoted `url()` values containing whitespace, quotes,
or parentheses, and `var()`. Missing targets in these other forms can still make
`export pptx` or `export keyx` fail with "Unable to load STYLE" without a warning.

Other CSS `url()` references are not resolved, copied, or checked. A stylesheet
that names an image directly leaves nothing in the output to point at:

```css
/* Not resolved: the file is never copied, and the build does not warn. */
.cover {
  background: url("media/hero.jpg");
}
```

Reference such a file from the layout instead, where Peitho resolves it
against the deck directory, copies it under a content-hashed name, and fails
the build if it is missing:

```html
<section class="cover">
  <img class="backdrop" src="media/hero.jpg" alt="">
  <div class="content">…</div>
</section>
```

```css
.cover {
  position: relative;
}

.cover .backdrop {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
}
```

The CSS still owns the design; only the reference moves. See
[Files a layout references](@/guide/layouts.md#files-a-layout-references) and
the [Video Background example](https://peitho.gosu.ke/examples/video-background/).

## Error behavior

Unknown keys, bad values, missing explicit paths, invalid `time`, and malformed
frontmatter stop the build with line-numbered errors and help. Time validation
requires nonzero values, rejects overflow, and keeps values within JavaScript's
safe integer range before they reach the manifest.
