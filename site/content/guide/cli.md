+++
title = "CLI"
weight = 50
template = "guide-page.html"
description = "Scaffold, preview, lint, present, export, and publish a deck — plus inspection commands, offline docs, and shell completions."
+++

Start a deck with `peitho new`; the day-to-day commands are `preview`,
`lint`, `present`, `export`, and `publish`. Each command that reads a deck takes a
deck path and defaults to `deck.md` in the current directory, so the argument
can be omitted when the file follows the convention:

```sh
peitho preview slides.md
```

## `peitho new`

Scaffold a starter deck into a directory (the current directory when omitted):

```sh
peitho new my-deck
```

The scaffold writes `deck.md`, `layouts/`, `css/base.css`, and a `.gitignore`.
Pick a layout variant with `--layouts default|split|cover` and a theme with
`--theme light|dark`. In a non-empty directory, `--force` overwrites the
scaffold-owned files and leaves everything else alone.

## `peitho preview`

Preview is the daily editing loop: watch, serve, open, and reload on every
successful rebuild.

```sh
peitho preview
```

It watches the deck, its referenced images, and its assets, serves locally,
and reloads while preserving the current slide, reveal step, and overview
state. The single-slide stage always walks incremental-reveal and stepped
emphasis positions, independently of `public_reveal`. ArrowRight/ArrowLeft and
PageDown/PageUp move through that sequence; next-entry starts at step 0 and
previous-entry lands fully revealed. Direct single-slide landings all start at
step 0, including Up/Down navigation to the next or previous non-skipped slide,
filmstrip clicks, grid opens, Home, End, and key/index navigation. Entering and
moving within the grid stays fully revealed. The filmstrip thumbnails and
overview grid always show the final state. The single-slide view keeps that
filmstrip on the left and shows the current slide's speaker notes in an editable
panel below the slide, headed by
the slide's position (`3 / 25`); the overview grid shows neither. The position
row shows one hint at a time: a save failure silences it; otherwise a restore
offer wins while focus is outside the notes textarea, then an open editor's
saving state or keys, then the focused notes panel's keys, then the
click-to-edit, `e`, and notes affordance. That affordance omits `e` when
Markdown editing is unavailable for the slide. See
[Editing speaker notes in preview](#editing-speaker-notes-in-preview); text on
the slide itself can be fixed in place too — see
[Editing slide text in preview](#editing-slide-text-in-preview), or
[Editing a whole slide in preview](#editing-a-whole-slide-in-preview) to rework
the entire slide body at once. Every thumbnail
and grid tile carries its slide number in the bottom-left corner. These
numbers are preview chrome only; a page number on the slide itself comes from
the `page_numbers` frontmatter key.

`--port <PORT>` pins the server port, which is otherwise an ephemeral port
chosen at startup. `--no-open` starts the server without launching a browser —
useful when a browser is already pointed at a pinned port, or when nothing
should open a window:

```sh
peitho preview --port 5173 --no-open
```

### Editing speaker notes in preview

[Watch the 45-second preview tour: overview, single-slide view, editing a speaker note, editing slide text in place, and rewriting a whole slide's Markdown with the e key](/guide-videos/preview-demo.mp4)

The notes panel is an editable textarea. Type into it and the note is saved
when the panel loses focus (click away), when you move to another slide, and
when the page is reloaded or closed. While the textarea has focus, arrows,
Home, End, and every other key edit text; only PageUp and PageDown still
request the previous or next reveal position. A same-slide step move does not
flush the note; crossing a slide saves it first. Esc leaves the textarea so that
a second Esc enters the overview. The other direction is symmetric: Enter in
the overview opens the selected slide, and Enter in the single-slide view
focuses the textarea with the caret at the end, so the whole loop works
without a mouse. A slide change (or entering the overview)
waits for the save and is cancelled if it fails, so unsaved text is never left
behind; the reason appears in red next to the position line and the text
stays in the panel until a later save succeeds. A rebuild triggered by the
save reloads the preview with the caret and focus where they were.

What a save writes:

- A slide without a note comment gets one appended after its last non-blank
  line, separated by a blank line. A single-line note becomes `<!-- text -->`,
  a multi-line note becomes `<!--` / text / `-->`.
- If the slide's first note comment sits on its own line, not indented, it
  is replaced in place. A first comment anywhere else (inline in a paragraph,
  indented under a list item, or inside a blockquote) is removed and the note
  is appended at the end of the slide instead.
- Any further note comments in the slide are also removed, so several
  note comments collapse into one after the first save. Where a removed
  comment sat between two non-blank lines, a blank line (a bare `>` inside a
  blockquote) is left in its place so the neighbours are never joined.
- Leading and trailing whitespace is trimmed; an empty or whitespace-only
  note removes the comment and inserts nothing. Saving the same text twice
  leaves the file byte-identical.
- A CRLF file stays CRLF.
- A slide that comes from an `include` is written to the included file, not
  to the deck that includes it.
- Text containing `-->` cannot be represented in a comment, and text starting
  with `{` would be read as page settings on the next build; both are
  refused, and the textarea keeps the draft.
- While the deck does not build (an edit in progress in your editor), a save
  is refused and the reason is shown. The text stays in the panel, survives
  the reload that the next successful build triggers, and is saved on the
  next click-away or slide change.

Edits go to the Markdown source only; notes never enter `dist/`.

### Editing slide text in preview

Click a paragraph, heading, tight list item, table cell, or footnote in single view to
replace its rendering with its inline Markdown source. Enter or blur saves,
Shift+Enter inserts a newline, and Escape cancels. Markdown is the only source
of truth; Peitho never converts rendered HTML back to Markdown.

It is meant for the small fixes — a typo, a reworded sentence — that are not
worth a trip to the editor. The clicked block shows exactly what is in the
file (`Peitho is a *fast* tool`), so inline syntax such as `**bold**`,
`` `code` ``, and links can be added, changed, and removed. A footnote
reference is editable text too, but the deck must still build: removing the
last reference to a footnote, or referencing one that has no definition, is
refused with the parser's own message. The save writes that text back into the deck, the ordinary rebuild
runs, and the preview reloads on the same slide.

- **Where it works.** The single-slide view, on the current slide only. The
  overview grid keeps its click-to-open meaning and the filmstrip thumbnails
  stay inert. A click on a link edits the block it sits in, so the link text
  and URL can be changed too; Cmd+click (Ctrl+click) opens the link instead.
  A direct landing starts at step 0, so text revealed by a later step cannot be
  clicked for inline editing until you step to it; whole-slide `e` editing is
  unaffected.
- **Keys.** Enter saves and Shift+Enter inserts a newline (with
  `breaks: true` that is a visible line break). A heading written as `# Title`
  or `## Title` cannot hold a newline, so saving one rewrites the heading to
  its multi-line (setext) form — the text, then a `====` (H1) or `----` (H2)
  underline. A heading that is already in that form keeps it. H3 to H6 have
  no multi-line form, so a newline there is refused. To show the newline on
  the slide, give the heading's slot `white-space: pre-line` in layout CSS. Escape discards the inline
  edit immediately and puts the rendered block back; see
  [Restoring a discarded slide edit](#restoring-a-discarded-slide-edit). The
  notes panel is different: Escape only leaves its textarea and keeps the text.
  Only a currently revealed block can be clicked; content from a future step
  is not an edit target. While a block is being edited the other preview
  shortcuts are off; only PageUp and PageDown still request the previous or
  next reveal position, possibly crossing a slide. An actual move saves the
  edit before the step state changes; a boundary no-op leaves it open. The Enter
  that confirms an IME conversion never saves.
- **Text only, not structure.** An edit may change the words and the inline
  syntax of that one block. Anything that would change the slide's structure
  is refused with the reason and the edit stays open: emptying the block,
  starting it with a list or heading marker, a blank line that would split
  it, a newline inside a heading or a table cell, a slide separator, a `:::` fence, a note comment, a `|` that would add
  a table cell, or leading spaces that would re-nest a list. Make structural
  changes in your editor.
- **A failed save blocks the way out.** The reason appears next to the
  position line, the text stays in the block, and changing slides or entering
  the overview is cancelled until the save succeeds or Escape cancels the
  edit — the same rule as the notes panel.
- **Headings and slide keys.** The heading's level cannot be edited (the `#`
  markers are outside the editable text). Editing a heading may change that
  slide's derived key; an explicit `{"key": …}` never changes. If a keyed CSS
  selector still names the old key, the next build fails — see the banner
  below.
- **Build errors show in the page.** When a rebuild fails while the preview is
  open — after an inline edit or after a save from your editor — the
  diagnostic appears in a banner across the top and the last good build stays
  on screen underneath. The banner disappears with the next successful build.
- **Your editor wins.** A rebuild that arrives while a block is open does not
  reload the page and throw the text away; the reload waits until the edit is
  saved or cancelled. If the source changes at or before the edited block (in
  your editor or another preview tab), saving is refused with "the preview is
  out of date (the deck changed after this view was built); reload and retry".
  The editor keeps your draft and the message. Press Escape to discard the edit
  and let the pending reload happen, then edit again. Until the rebuild lands,
  an edit below an earlier change is refused this way, even if that change kept
  the same byte length; an edit above it still saves. An inline save can still
  receive "the deck changed on disk; reload and retry" only when a change after
  the block changes its span or the slide's key, such as text appended to the
  same block in another editor or a key-carrying settings comment below it.
  Restarting preview also reloads the tab automatically, waiting for Escape if
  an edit is open.
- **What is written.** Only the bytes of that block. A CRLF file stays CRLF,
  a leading BOM is kept, and a block that comes from an `include` is written
  to the included file, not to the deck that includes it.

Headings sharing an `accepts="inline" arity="1..*"` slot can be clicked
separately, keeping the spaces between them during editing. In preview, comment
nodes mark the headings and separator spaces; layout scripts see these comments
through `childNodes` or `firstChild`, while CSS selectors and element
parent-child relationships stay the same.

Not editable, by design: code blocks, generated `code_images` output
(diagrams, math, embeds), images, a footnote definition's `[^label]:` marker
(its text is editable), raw HTML, page
settings and frontmatter, any block that contains a speaker-note comment
(edit the note in the notes panel) or other inline HTML, and anything that comes
from the layout HTML rather than the Markdown. Inline editing exists only in `peitho preview`;
`peitho present`, `peitho build`, and `dist/` never see it.

### Editing a whole slide in preview

Press `e` in single mode to replace the rendered slide with its body Markdown.
Cmd/Ctrl+Enter or blur saves; plain Enter inserts a newline; Escape discards
immediately and restores the same reveal step. PageUp/PageDown request the
previous or next reveal position and save an actual move before changing the
stage. The same one-shot restoration described under
[Restoring a discarded slide edit](#restoring-a-discarded-slide-edit) applies.

Where clicking a block is for a typo, this is for reworking the slide: the
textarea holds the whole body, so you can add a list, split a paragraph, move
a code block, or rewrite the slide from scratch. The caret starts at the
beginning of the text, and changing slides saves first, like the notes panel.

- **Body only.** The textarea contains the slide's body Markdown and nothing
  else. The page settings comment and the speaker notes are not in it, are not
  shown, and cannot be changed from here — edit notes in the panel below and
  settings in your editor. A note comment that sits in the middle of the body is
  spliced out of the text you see, and the body is shown with LF line endings
  and without its leading and trailing blank lines, whatever the file uses — the
  original line endings and a leading BOM are restored when it is written back.
- **Where it works.** The single-slide view, on the current slide. The overview
  grid has no whole-slide editor.
- **When `e` does nothing.** It is a no-op while another edit is open or a slide
  change is still settling. Some slides cannot be edited this way at all, and
  those say so next to the position line instead of opening: a deck containing a
  lone CR (an old Mac line ending) makes every slide unavailable, since Peitho
  will not guess how to rewrite it, and a slide whose recorded spans no longer
  match the source asks you to reload. Inline block editing and the notes panel
  still work on such a deck.
- **Structure is allowed, inside one slide.** Unlike a click-to-edit block, this
  edit may change the slide's structure freely. What it may not do is change the
  deck around it: adding or removing a slide separator, changing the sections, or
  touching another slide's content is refused, and so is anything that would
  alter this slide's own settings or notes. Every refusal is reported with its
  reason and the editor stays open with your text.
- **Markdown that does not parse is refused** with the parser's message (422),
  and nothing is written. Markdown that parses but fails a later check — two
  code blocks where the layout allows one, say — is written to the file, and
  then the rebuild fails: the last good slide stays on screen with the error
  banner above it. Press `e` again and the editor reopens with the body you
  saved, not the one still rendered, so you can fix it in place.
- **Headings and slide keys.** Editing the heading may change a derived key, and
  the save answers with the key the deck now has. The editor keeps using that
  key, so if the rebuild is failing — a keyed CSS selector still naming the old
  key, for instance — the next save from the same stale page still lands on the
  right slide and can repair it.
- **Two known tradeoffs.** The notes panel beside a renamed slide can still show
  the previous key's note until the next successful rebuild. And after an inline
  edit or an external change followed by a failed rebuild, a save against the
  stale source map returns an honest 409 ("the deck changed on disk; reload and
  retry") rather than writing over something it cannot see; the open editor keeps
  your draft and the message until a successful generation reload.
- **What is written.** The slide's body bytes. A CRLF file stays CRLF, a leading
  BOM is kept, and a slide that comes from an `include` is written to the
  included file, not to the deck that includes it.

Like the other preview editors, this exists only in `peitho preview`.

### Restoring a discarded slide edit

Escape in either slide editor discards the edit immediately. When the discarded
text differs from the last server version, the notes panel offers
`Draft discarded · Press u to restore`. Press `u` to reopen the same editor —
the whole-slide textarea or the clicked block — with the discarded text. The
offer can be used once. Opening either editor, changing slides, reveal steps,
or modes, or a rebuild drops it silently. The retained text exists only in this page's memory
and does not survive a reload.

This does not change the notes textarea: Escape there leaves the textarea
without discarding its text.

## `peitho lint`

Lint renders every slide in headless Chrome and warns when layout content
overflows the slide box by more than 1px horizontally or vertically. It also
warns when non-footnote text renders below the recommended 24pt.

```sh
peitho lint
```

Overflow warnings include the slide number, axis, and overflow delta in pixels.
Slide numbers match the ones `peitho preview` shows: draft slides are not
counted, and `present_only` slides are counted and checked. A deck that
`peitho build` would refuse also fails lint with the same error, and because
present-only slides are checked, a problem only they have (one `peitho present`
would also report) fails lint even though `peitho build` drops them.
Text truncated by CSS `text-overflow` is reported as a `note:` and does not
affect the exit code.
Font-size warnings appear once per slide and report the smallest size in pt
with a short excerpt. The command exits 1 when either warning kind is found and
0 when the deck is clean. It requires Chrome or Chromium, using the same
discovery rules as PDF export and `PEITHO_CHROME_PATH`.

Text that is small on purpose, such as a caption or a source line, can lower
its own floor from the layout CSS with `--peitho-lint-min-font-size`. The
property inherits, so it can target a slot, one slide through a keyed
selector, or the whole deck:

```css
.slot-caption { font-size: 14pt; --peitho-lint-min-font-size: 12pt; }
[data-slide-key="stats"] .slot-body { --peitho-lint-min-font-size: 16pt; }
```

Text at or above its floor is reported as a `note:` and does not affect the
exit code; text below the floor is still a warning that names the floor. The
value is a length in `pt` or `px`, or `0` to accept any size; any other value
stops lint with an error naming the slide.

Decoration that deliberately bleeds off the slide edge belongs in an element
that clips it and holds no slot:

```html
<div class="decoration-clip" aria-hidden="true"><div class="decoration"></div></div>
```

```css
.peitho-slide { position: relative; }
.decoration-clip { position: absolute; inset: 0; overflow: hidden; }
.decoration {
  position: absolute;
  width: 40rem;
  height: 40rem;
  right: -2rem;
  bottom: -8rem;
}
```

Lint ignores what that element hides with `overflow: hidden` or `clip` because
deck content enters the layout only through slots. Scrollable clippers
(`overflow: auto` or `scroll`), `clip` with a nonzero `overflow-clip-margin`,
and clippers that hold a slot still report overflow, as do decoration clipped
only by the slide and a slot-free clipper whose own box leaves the slide.

## `peitho present`

Present generates a volatile cache, starts a local server, launches the browser,
and places full-screen slides plus the presenter view across displays.

On macOS, `caffeinate` holds off display and idle sleep until present exits;
closing the lid or choosing Sleep still sleeps the Mac.

While serving, present always writes a diagnostic log to
`.peitho/logs/present-YYYYMMDD-HHMMSS.jsonl` in the current directory. It records
timestamped display and window placement, fullscreen stages, HTTP requests
(except pointer and successful diagnostic requests), sync state changes, and
page boot, swap, visibility and error events. It never records slide bodies or
speaker notes; `slides/` and `assets/` request paths are masked and home paths
redacted. Page error messages are kept as reported (up to 500 characters; 50
`error` events per page load) and can name a slide file or quote a layout script's
error. Each session is capped at 5 MiB, and the ten newest logs are retained.
Attach the session's log to a bug report when something goes wrong during a talk.

```sh
peitho present
```

Use windowed presenter mode while debugging:

```sh
peitho present --presenter-windowed
```

### Keys during a talk

| Key | Action |
| --- | --- |
| Space | Next step; in the presenter, starts or pauses the timer |
| Arrows, PageUp / PageDown | Previous and next |
| Home / End | First and last slide |
| `f` | Fullscreen the current window |
| `X` or `S` | Swap the slides and presenter displays |
| Esc | Close the presentation and stop the server |

`X` (Keynote's key) or `S` is the escape hatch for a misidentified display: each window navigates to
its counterpart, so the windows stay where they are and only their roles swap.
The presenter also exposes it as a Swap button. After a swap the slides window
sits windowed, so press `f` to go back to fullscreen. The timer keeps running:
the new presenter page adopts the timer position the server holds. What does
start over is everything the old presenter page measured itself — the agenda's
per-section actuals and, under `--rehearsal`, the slide timeline — so a swap in
the middle of a rehearsal leaves a record that only describes the part after
the swap (the time before it shows up as `(before first entry)`). With
`--audio` the swap also starts a new recording that replaces the old one, and
the other window belongs to a different Chrome profile, which needs its own
microphone permission: swap before you start a rehearsal, not during one. The
shortcut is available only while the presenter is open, so a solo slides
window cannot swap itself away.

Keys combined with Cmd, Ctrl, or Alt are ignored, so browser shortcuts such as
Cmd+F keep their usual meaning.

### Controlling what opens

| Flag | Effect |
| --- | --- |
| `--port <PORT>` | Pin the server port. Plain local runs otherwise use a random port; with `--host` or `--audio` the port is fixed at 6173. |
| `--no-open` | Start the server without launching Chrome. |
| `--no-presenter` | Open the slides window only, without the presenter view. |
| `--no-serve` | Build the present cache and exit without serving. |
| `--shell <PATH>` | Swap in a different present shell bundle. A development and debugging override; the built-in shell ships with the binary. |

Use a phone as a clicker by exposing the present server on a reachable IP:

```sh
peitho present --host 100.64.0.5
```

The local slides and presenter windows still use loopback. A specific
`--host <IP>` adds a listener for that address and prints exactly one
`/remote` URL; bare `--host` picks the best non-loopback address
automatically with VPN (e.g. Tailscale) preferred, then binds only that
address plus loopback. Wildcard binding is explicit via `--host 0.0.0.0` or
`--host ::`; with the bare form, a token immediately after `--host` is read
as the IP value, so use `peitho present deck.md --host` rather than
`peitho present --host deck.md`. Peitho renders a terminal QR code for the
top-ranked remote URL, and the top line plus QR prefer VPN (e.g. Tailscale)
when available.

For Add to Home Screen, run `peitho present --host` so the remote keeps a
stable `http://<ip>:6173/remote` URL. Scan the QR once, open the share sheet,
choose Add to Home Screen, and later `peitho present --host` runs reuse the
same home-screen URL. The remote opens full-screen without the Safari address
bar, in portrait or landscape, with iOS safe-area insets already accounted for:

<div class="remote-shots">

![Peitho remote in portrait: preview on top, speaker notes and stacked Previous/Next below](/guide-shots/remote-portrait.png)

![Peitho remote in landscape: preview on the left, notes in the center, Previous and Next on the right edge rail](/guide-shots/remote-landscape.png)

</div>

### Jumping with the progress bar

Drag a finger along the remote's progress bar (the rabbit marks the current
slide) to jump to another slide. While you drag, only the remote moves: its
preview, title, and counter follow your finger, and the slides window stays
put. Lifting the finger jumps there at the slide's first reveal step. Skipped
slides are never a target, and releasing on the current slide changes nothing.

### Laser pointer

The remote's Off / Pointer toggle turns its slide preview into a laser pointer.
In Pointer mode, dragging a finger across the preview moves a pointer dot on the
slide display; lifting the finger clears it. Switch back to Off to use the
preview normally.

Set the dot's color with the deck's
[`pointer_color`](@/guide/frontmatter.md) frontmatter key:

```yaml
pointer_color: "#38bdf8"
```

Rehearse a talk with `--rehearsal` on a deck that declares
`{"section":...}` markers, and Peitho records each section's actual time plus
an absolute per-slide timeline into
`.peitho/rehearsals/rehearsal-YYYYMMDD-HHMMSS.json` as you present:

```sh
peitho present --rehearsal
```

Add explicit microphone recording with both flags:

```sh
peitho present --rehearsal --audio
```

`--audio` requires `--rehearsal` and a presenter view. It is also the privacy
boundary: without it, the presenter does not touch the browser media APIs and
the server does not accept audio. With it, the presenter asks for microphone
permission immediately and shows one compact status beside the clock. Browser
microphone permission is scoped to the complete origin, including its port, so
audio mode defaults to stable port 6173 rather than a random port. An explicit
`--port` wins. If 6173 is occupied, Peitho reports that another presentation is
probably running and asks you to pass `--port`; it never silently changes the
origin.

The timer uses one state pill with a `REC` segment. The segment's dot reports
capture state without inheriting the timer state's color:

- hollow, dim dot — waiting for microphone permission or microphone ready
- pulsing warning-color dot — timer running and audio recording
- pause-color dot — timer paused and recording paused

Any error changes the segment label to `ERR`. Its full reason is clamped to two
lines above the pill, with the unclamped text available on hover, and is
positioned out of flow so the clock row never changes height:

- `ERR` plus `mic unavailable: ...` — permission, device, or recorder failure;
  the dot is hollow
- `ERR` plus `audio upload failed: ... (retrying)` — capture continues, the dot
  keeps its recording or paused color, the current chunk is retained and
  retried, and Peitho never skips ahead to a later chunk
- `ERR` plus `audio upload failed: server returned N` — a `400`, `404`, or `413`
  response cannot succeed unchanged, so the chunk remains queued and that take
  stops retrying until reset
- `ERR` plus `audio upload failed: another window took over the recording (retrying)`
  — another presenter owns the current take
- `ERR` plus `audio upload failed: recording out of order; restart the run (retrying)`
  — the current take's sequence no longer matches the server

Below a 440px clock-card width, the state word hides while the `REC`/`ERR`
segment remains visible so it cannot overlap the non-wrapping timer.

When a run starts in this presenter or is adopted at `0:00`, the timeline
records the current slide at `0:00`. If the presenter adopts an already-running
timer, its first entry is the current slide at the adopted timer position.
After that, the timeline records the timer position whenever a different slide
is entered. Reveal steps add no entry; returning to a slide adds another entry,
so time from all visits can be totalled later. Reset clears both timing
accumulators for the current record. In audio mode it also stops the current
take and removes that session's WebM; the next timer start begins a fresh take.
Every saved snapshot is the complete absolute state, and the server checks each
recorded slide index/key against the deck it built before writing it.

Once the server accepts the first audio chunk, the files share one stem:

```text
.peitho/rehearsals/rehearsal-20260918-120000.json
.peitho/rehearsals/rehearsal-20260918-120000.webm
```

Audio start, pause, resume, and reset follow the timer's actual state. A take
can nevertheless begin after timer position zero when the presenter opens late
or microphone permission is still pending. The record therefore stores
`audio.startMs`: for an entry at or after that offset, the WebM seek position is
`atMs - audio.startMs`; earlier entries have no audio. When the offset rounds
to at least one second, `peitho rehearsal` prints it and a ready-to-use `seek`
column beside the WebM path. Chrome's WebM carries no duration metadata;
`ffmpeg -i in.webm -c copy out.webm` adds it for players that require one. The
JSON and WebM are rehearsal data and are never copied into `dist/`.

Records accumulate over runs (nothing is pruned automatically). During a talk
the agenda's live Actual / Planned and delta are enough for pacing; review the
recorded actuals afterward with `peitho rehearsal`.

## `peitho rehearsal`

Print the most recent rehearsal as an aligned section / planned / actual /
delta table with a total row, followed by per-slide timing:

```sh
peitho rehearsal
```

```
rehearsal-20260719-135241  (recorded 2026-07-19 13:52)

  section     planned   actual    delta
  Setup          1:00     0:52    -0:08
  Problem        1:00     1:10    +0:10
  Approach       2:00     1:45    -0:15
  Wrap-up        1:00     0:48    -0:12
  total          5:00     4:35    -0:25

  slide   key        entered      seek   visits   total
  #1      setup         0:00      0:00        1    0:48
  #2      problem       0:48      0:40        1    1:07
  #3      approach      1:55      1:47        1    2:40
  total                                           4:35
  audio   .peitho/rehearsals/rehearsal-20260719-135241.webm
  offset  0:08
```

`key` is the recorded slide key, `entered` is the timer position of its first
entry, `seek` is the ready-to-use position in the WebM, and `visits` is the
number of timeline entries for that slide. A `-` seek means the slide's first
visit ended at or before the audio began; when audio begins during that visit,
the seek is `0:00`. For example, jump directly to Approach with:

```sh
ffplay -ss 1:47 .peitho/rehearsals/rehearsal-20260719-135241.webm
```

The terminal intentionally shows only each slide's first entry. Every revisit
is retained in the JSON `timeline`; calculate its audio position as
`atMs - audio.startMs`. `total` adds every visit to the recorded index/key,
ending each visit at the next timeline entry and the final visit at the saved
elapsed time. If the presenter adopted an already-running timer, a
`(before first entry)` row accounts for the leading gap. The final slide-table
total therefore matches the run's elapsed time. The command uses the recorded
index and key without reopening the deck, so later title or deck edits cannot
rewrite history. A reset record with no entries prints `(no slide entries)`.
Version 1 records created by older Peitho releases remain readable and keep
their original section-only output exactly. The `audio` line appears only when
that v2 record has accepted audio; rehearsal runs without audio and older
records omit it. An offset that rounds to at least one second adds the `seek`
column and `offset` line. If the record names its correct same-stem WebM but the
file is missing, the command prints a `note:` naming that path. A mismatched
audio filename instead makes the record corrupt and produces a file-named hard
error without opening an unrelated path.

Pass `--all` to list every record oldest first, one table per run:

```sh
peitho rehearsal --all
```

Records live in the current directory's `.peitho/rehearsals/`; the
command needs no deck argument. When there are no records it prints a
short pointer at `peitho present --rehearsal` and exits 0. A corrupt or
future-version record is a hard error naming the file so it can be
moved or deleted.

## `peitho export`

### PDF

Export a PDF:

```sh
peitho export pdf
```

`-o` / `--out` is optional; without it the PDF takes the deck's own path with a
`.pdf` extension, so `deck.md` becomes `deck.pdf`:

```sh
peitho export pdf slides.md -o handout.pdf
```

The PDF destination cannot overwrite a build input, such as the deck or a CSS
file, or lie inside the recursively copied fonts directory. Paths and symlink
destinations are checked before Chrome starts.

Page size comes from the deck's [`resolution`](@/guide/frontmatter.md)
frontmatter key when set. Export needs Chrome or Chromium, using the same
discovery rules as `peitho lint` and `PEITHO_CHROME_PATH`.

When Chrome fails during PDF or PowerPoint export, OG capture, lint, or an X
screenshot embed, peitho keeps its working directory in the system temporary
directory and reports it as `workspace kept at ...`. Chrome's own output is
never printed with the error: when peitho captured it, it is saved to
`chrome-stderr.log` in that directory, and the help names the file. Most of
that log is routine Chrome logging unrelated to the failure, so start with
what the help names first.
Peitho does not delete kept directories; the operating system's temporary-file
cleanup does.

### Scrollable HTML

Export one scrollable HTML page with every slide:

```sh
peitho export html slides.md -o handout
```

`-o` / `--out` names an output directory; without it the directory is `html/`
next to the deck, so `deck.md` writes `html/index.html`. Open that file. Each
slide fills one window, scaled to fit both its width and its height, and shows
its final state, with no reveal steps and no speaker notes. Unlike PDF export,
it does not need Chrome, except when you ask for a preview image.

Open `html/index.html` directly through `file://`; no server is needed. Share
the output directory together with its assets and fonts. JavaScript is required,
but the page fetches no manifest or slide fragments. Animated GIFs keep playing.
Layout scripts run once per slide at load, with classic inline declarations
scoped to that script, and receive `peitho:shadow-mounted` after fitting.

Clicking a slide, or pressing Space, PageDown, or ArrowRight, scrolls to the
next slide. PageUp and ArrowLeft go back; if the current slide is partway
scrolled, they first return to its top. Home and End go to the first and last
slides.

Links, buttons, form fields, and selected text keep their click behavior.
Keyboard ownership follows the distribution viewer: text entry keeps its keys
except unshifted PageUp/PageDown, buttons keep Space, and range controls keep
their arrows, Home/End, and PageUp/PageDown.

An output directory cannot contain the deck, included Markdown, referenced
assets, or configured asset sources. It also cannot be inside the fonts
directory, which is copied recursively. Layouts, CSS, and syntaxes read only
direct-child files, so settings such as `css: .` and `layouts: ..` allow the
default `html/` output. Peitho checks paths and symlink destinations before
writing or clearing output and names the conflicting input on failure.
`-o .` beside the deck is an error; choose another output directory.

`--title` sets the page title; without it the title is "Peitho Scroll Export".

To make link previews on social sites show a slide, pass a slide number and the
address the directory will be served from:

```sh
peitho export html --og-slide 2 --base-url https://example.com/slides/talk/
```

`--og-slide` takes a 1-based slide number that counts only published slides. It
renders that slide to `og.png` in the output directory and adds the Open Graph
and Twitter card tags to `index.html`, including the title when `--title` is
set. `--base-url` must be an absolute `http(s)` URL; invalid values fail during
argument parsing. URLs containing a username or password are rejected because
those credentials would be published in `og:url`. HTTP/HTTPS scheme casing is
accepted, fragments are removed, and the directory path is normalized to end
in `/` before any query. The image URL resolves `og.png` against that directory,
without the page's query.

The two flags go together and need Chrome, like PDF export. Capture uses CDP
and waits for the page to report that layout scripts, fonts, and images are
ready before taking the PNG. Initialization or requested-image failures fail
the export. Exporting again without the OG flags removes a stale `og.png` and preserves
unrelated output files.

### Editable PowerPoint

Export a `.pptx` whose text can be edited in PowerPoint:

```sh
peitho export pptx
```

`-o` / `--out` is optional; without it the file takes the deck's own path with
a `.pptx` extension, so `deck.md` becomes `deck.pptx`:

```sh
peitho export pptx slides.md -o handout.pptx
```

The output has the same input-overwrite rules as PDF export and needs Chrome or
Chromium with the same discovery. Like the other public outputs it leaves out
draft and `present_only` slides. Peitho renders the deck in Chrome, measures
where everything landed, and writes PowerPoint shapes at those positions, so
the layout HTML and CSS stay the only design source: there is no PowerPoint
template to maintain.

If a leading theme `@import` has a relative target that is missing or points
outside the output, Peitho warns and skips it during PPTX export, allowing the
export to succeed.

What you can edit in PowerPoint:

- Slot text, lists, and code blocks are text boxes. The first text of each slot
  is a placeholder of a PowerPoint layout derived from your HTML layout, so
  formatting is inherited from the layout and master, and changing the master
  changes whatever the slides inherit from it (a slide that differs from its
  layout carries its own position and formatting).
- Block boxes with solid fills and borders are separate native shapes,
  including code boxes with or without a title. Rounded boxes need uniform
  borders and radii; square boxes can have different solid borders on each side.
  You can select, move and restyle these fixed-size shapes; editing text does
  not move or resize them.
- Markdown tables are PowerPoint tables.
- Markdown images are pictures (PNG, JPEG, and GIF as they are, animation
  included). The exception is a JPEG or PNG whose EXIF orientation tag makes
  the browser turn or mirror it (a phone photo stored sideways), or whose
  orientation data cannot be read: PowerPoint ignores the tag, so the export
  embeds a picture of what the browser drew instead, and says so in a `note:`.
- Speaker notes become the slide's notes. They are in the `.pptx` even though
  `peitho build` and `peitho export pdf` leave them out; delete them in
  PowerPoint before handing the file to someone who should not read them.
- External `http(s)`, `mailto:`, and `tel:` links are hyperlinks.

What becomes a picture or stays in the background:

- Everything the layout draws that is not slot content — static layout text,
  logos, rules, gradients, shadows, borders, list bullets that are images or
  generated content — is one background image per slide. It looks right, and it
  does not move when you edit the text on top of it.
- On slot content, shadows, gradients, non-solid borders, non-uniform radii,
  rounded boxes with non-uniform borders, rounded or filled boxes that are not
  block-level (`inline-block`, `inline-flex`, table parts), bordered inline boxes,
  `::before` / `::after` content and image bullets on native text stay in the
  background image with a `note:` and do not follow edited text. Keep decoration
  that must track text simple (a plain colour and size are carried as text
  formatting), or accept that it is fixed.
- Math, embed cards, Mermaid and other `code_images` output, and SVG or WebP
  images are pictures.
  Raster picture bounds use the paint decisions recorded during measurement,
  so hidden descendants such as KaTeX's MathML do not enlarge a picture.
- A fragment that PowerPoint text cannot represent (right-to-left text,
  justified text, paragraphs laid out side by side or overlapping, a first
  paragraph starting above the fragment's box, an embedded element, a table with
  borders PowerPoint cannot draw, and similar) is exported as a picture by
  itself. The rest of the slide stays editable.
- In-flow content that is not exported as text between a paragraph's exported
  glyphs also makes that fragment a picture with a `note:` when it shares a
  line with exported ink. Boxes on their own line and absolutely or
  fixed-positioned boxes do not trigger this fallback. Inline generated pseudos
  count even across a line wrap, because their line cannot be measured separately.
  This includes generated footnote separators and icons before later links in
  a row. A multi-fragment `inline` slot becomes one whole-slot picture. Empty
  pseudos proven to occupy no inline space and paint nothing do not count;
  a leading icon alone keeps its measured first-line indent.
  An ancestor's `left` or `inline-start` float in the paragraph's block
  formatting context also makes a wrapped paragraph a picture with the same
  note when it occupies the measured first-line gap and the displacement
  cannot be represented as native text.
  Known uncovered cases can still mismatch native text: right floats,
  float pseudos not on the paragraph's ancestor path,
  floats nested inside a box-generating sibling, an element float whose top
  margin keeps its box below the first line, mid-paragraph `display: block`
  pseudos that force a line break, and `visibility: hidden` spacer pseudos.
- Content the layout's CSS hides is not exported, with a `note:` naming the
  fragment. This includes a `clip-path` whose resolved region is empty, such
  as `inset(50%)`, on the content or an ancestor. Legacy `clip` with an empty
  rect on an absolutely positioned box (`position: absolute` or `fixed`)
  also hides the box and all its descendants, including positioned descendants.
  Legacy `clip` has no effect on boxes that are not absolutely positioned
  (static, relative, sticky).
  When an empty clip hides a whole fragment of a multi-fragment `inline` slot,
  that fragment exports nothing and its visible sibling fragments stay editable,
  as with `visibility: hidden`.
  When an empty clip hides some content inside a fragment while other content
  in that same fragment paints, the fragment becomes a picture with the note
  `content was exported as an image because CSS hides part of its content`.
  An overflow clipper with an empty padding box on a clipped axis (for
  example, `display:inline-block; width:0; overflow:hidden`) is also an empty
  clip; a run hidden this way inside a paragraph makes the paragraph a picture
  with the same note. An empty, contentless block under an empty clip inside
  a fragment also makes the fragment a picture with that note, as does an
  empty `display:none` block.
  For such a partially hidden fragment in an `inline` slot, one picture covers
  the whole slot; a rasterized list item includes its marker. The picture's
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

The layout's own background needs no report. Everything that happens to slot
content is reported once per slide and fragment as a `note:`, with the reason
when there is one to give (math, cards, and SVG or WebP images just say
`content is rasterized as a picture`), for example:

```text
note: slide 'pricing' step 0, slot 'body', fragment 'body:2' at source line 41: table was exported as an image because adjacent cells draw different borders on one edge
note: slide 'intro' step 0, slot 'title', fragment 'title:0' at source line 3: gradient text remains in the background; editing the text in PowerPoint will not change its visible ink
note: slide 'links' step 0, slot 'body', fragment 'body:0' at source line 12: link "#appendix" is kept as plain text
```

Relative links, fragment-only links, and links with a scheme PowerPoint does
not support stay styled text without a hyperlink.

Fonts are not embedded. Peitho starts with the font Chrome actually drew and
checks webfonts against the deck's copied font files. Only a **variable webfont**
can have its family corrected from the file's own metadata, removing a default
instance name such as `Noto Sans JP Thin` to write `Noto Sans JP`.
Matching static webfonts keep Chrome's name without a note: `Inter SemiBold`
names a weight and must stay `Inter SemiBold`.
If no readable file matches, a variable font cannot establish a family, or
matching files disagree, Peitho keeps Chrome's name and prints a `note:` once
for that family. This includes fonts loaded only from a data or network URL
with no matching readable file in the output. Confirmed unchanged names add no note.
Installed fonts keep their reported names. Peitho still warns for every web
font the theme loads with `@font-face`, using the corrected family:

```text
warning: slide 'intro' step 0, slot 'title', fragment 'title:0' at source line 1: font "Inter" is not embedded; recipients without it will see substitution and different line breaks
```

On a machine without that font PowerPoint substitutes another one, widths
change, and lines can wrap differently or leave their box. Install the deck's
fonts where the file will be opened, or choose fonts the recipients have. A
font that is installed on your machine but not on the recipient's is
substituted the same way, without a warning: the export cannot know what
another machine has. On macOS a `system-ui` family resolves to a private
system font that PowerPoint cannot use at all; the export warns, and naming a
real font in the theme avoids it.

Page numbers are read from the theme's page-number pseudo-element. When
`page_numbers` is on and the number cannot be measured on some page (a theme
that draws it another way), the export warns and that number stays in the
background image.
A page number that fits on one line in the browser is written so that
PowerPoint never wraps it. If the recipient's font is wider, the number runs
past its box instead: to the right when the theme's `text-align` is left, to
the left when it is right, and on both sides when it is centred.

[`public_reveal`](@/guide/frontmatter.md) decides how reveal steps export, as
in PDF. With `final` (the default) each slide is one PowerPoint slide, fully
revealed, and the page number is a PowerPoint slide-number field that follows
the slide when you reorder. With `steps`, a slide with N steps becomes N + 1
PowerPoint slides. Those copies are independent: an edit must be repeated on
each copy, notes are repeated on each, and because PowerPoint numbers slides by
position, every page number in such a deck is written as literal text. Reorder
or delete slides and those numbers do not renumber. In both modes the total in
`current_of_total` is literal text: add or delete a slide in PowerPoint and
every "/ total" is stale.

PowerPoint's Reset Slide returns a slide to its layout: text keeps its
content, direct formatting is dropped (including bold, italic, underline,
strike, and highlight inside placeholder text; links keep their colour and
underline), a slide whose position or formatting
differed from the layout takes the layout's values, and every placeholder of
the layout the slide did not use appears as an empty placeholder (not shown in
a slide show).

Layout scripts run before measuring. The export waits for the network and the
page to become quiet; a page that keeps changing (an animation that rewrites
the DOM without pause) cannot be exported, and any script error on the page
fails the export. Video and animated backgrounds are captured as a still at
that moment, except for the CSS animations covered by the pinning rule below.

PowerPoint and Keynote exports pin only CSS animations with
`animation-iteration-count: infinite` on the document's default timeline at
animation time zero, including pseudo-elements and reveal-step copies.
Authored delays are preserved: a positive delay stays before the active interval
(fill mode decides what is visible), and a negative delay starts that far into
the animation.
Finite animations are unchanged: they run and usually finish during the settle
wait, so entrance animations can leave editable text.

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
animated images are not pinned either. Transition suppression during measurement
probes and capture is unchanged.

`resolution` is PDF-only and does not affect the `.pptx`; the slide size
follows `aspect_ratio`.

Keynote opens `.pptx` files too: open the `.pptx` in Keynote and save it to
get a `.key` file. That is the route for Keynote versions before 16; for
Keynote 16 use [`peitho export keyx`](#editable-keynote), which is measured
against real Keynote the way this export is measured against real PowerPoint.
The `.pptx` route was checked once by hand with Keynote 14.3 and Keynote 16.0
(not part of the automated tests): the layouts arrive as Keynote slide layouts
under their names, slot text arrives as title and body placeholders, Markdown
tables arrive as Keynote tables, and speaker notes arrive as presenter notes.
In Keynote 14.3 the placeholders followed an edit of their slide layout. The
only warning was about missing fonts, and the background colour of inline code
is not shown.

### Editable Keynote

Export a `.keyx` whose text can be edited in Keynote:

```sh
peitho export keyx
peitho export keyx slides.md
peitho export keyx slides.md -o out.keyx
```

Those are all the forms: an optional deck (default `deck.md`) and an optional
`-o` / `--out`. Without `-o` the file takes the deck's own path with a `.keyx`
extension. `.keyx` is the open file format of Keynote 16; earlier Keynote
versions do not open it (Keynote 14.3 was tried), so for those export a
`.pptx` and open that. Open the `.keyx` in Keynote 16 and save it to get a
`.key` file.

The export works like the PowerPoint one and shares its machinery: Peitho
renders the deck in Chrome, measures where everything landed, and writes
Keynote objects at those positions. It needs Chrome or Chromium, has the same
input-overwrite rules, leaves out draft and `present_only` slides, and reports
with the same `note:` and `warning:` lines. The layout HTML and CSS stay the
only design source: there is no Keynote theme to maintain.

What you can edit in Keynote:

- Each HTML layout becomes a Keynote slide layout under its name. The first
  text of a slot is a placeholder of that layout: one slot is the title,
  the first other text slot is the body, and every further slot is a
  placeholder tagged with its slot name. An image slot's first picture is an
  image placeholder.
- Placeholders follow their slide layout. Measured in Keynote 16: after a
  layout's items were moved and restyled, the title, body, tagged text and
  image placeholders of its slides took the new position, font, size and
  colour, on existing slides and on new ones. A slide that differs from its
  layout keeps what it carries itself (a slide with its own title position
  kept that position and still took the new font). Later text groups of a
  slot, and pictures after the first, are free objects and do not follow.
- A new slide made from a layout has the layout's placeholders and
  background. Its title and body are empty; a tagged text placeholder shows
  its slot name as text, which you replace.
- Lists are Keynote lists. Numbers follow your edits: an item added in the
  middle renumbers the items after it, and a list that starts at another
  number keeps its start. A list nested deeper than nine levels is written at
  level nine with its numbers intact, with a `note:`.
- Code blocks are text; their boxes, and other block boxes with solid fills
  and borders, are separate shapes (rounded ones included).
- Markdown tables are Keynote tables. Keynote's cell padding cannot go below
  2 pt on the left and right; when the measured padding is smaller the export
  raises it and says so in a `note:`.
- Markdown images are pictures, cropped and rounded as the browser drew them.
  An animated GIF or PNG is written as a looping movie, because Keynote drops
  the animation of an animated image. Keynote movies have no mask, so an
  animated image that the layout crops or rounds cannot be exported: the
  export stops with an error naming the image.
- External links are hyperlinks with the colour and underline the browser
  drew. Relative links, fragment-only links and links with an unsupported
  scheme stay styled text, with a `note:`.
- Speaker notes become presenter notes, in Keynote's own note style. They are
  in the `.keyx` even though `peitho build` and `peitho export pdf` leave them
  out; delete them in Keynote before handing the file to someone who should
  not read them.

What becomes a picture or stays in the background is decided by the same
measurement as for PowerPoint, so the list in
[Editable PowerPoint](#editable-powerpoint) applies unchanged: everything the
layout draws that is not slot content is one background image per slide;
shadows, gradients and generated content on native slot text stay in that image
with a `note:`; math, embed cards, `code_images` output, SVG and WebP images,
and anything Keynote text cannot represent are pictures by themselves; content
the layout's CSS hides is not exported.

Paragraphs within a list or blockquote must stack vertically in source order to
stay editable. A fragment whose paragraphs sit side by side or overlap becomes
one picture with a `note:`, as in the PowerPoint export. A fragment whose
first paragraph starts above the fragment's box also becomes a picture with a `note:`;
other fragments stay editable.
Generated separators or icons between exported glyphs likewise make the
fragment a picture; a multi-fragment `inline` slot becomes one whole-slot
picture. An ancestor's `left` or `inline-start` float in the paragraph's block
formatting context also makes a wrapped paragraph a picture with the same
note when it occupies the measured first-line gap and the displacement
cannot be represented as native text.
The same known uncovered cases apply: right floats,
float pseudos not on the paragraph's ancestor path, floats nested inside a
box-generating sibling, an element float whose top margin keeps its box below
the first line, mid-paragraph `display: block` pseudos that force a line break,
and `visibility: hidden` spacer pseudos.

Three things stop the export with an error that names the slide and fragment:

- a border thinner than 0.25 pt or thicker than 100 pt on a box or table cell
  (the file format's limits); change the border in the layout CSS;
- an animated image that is cropped or has rounded corners;
- text that contains a raw line or paragraph separator character (U+2028,
  U+2029, U+000B, U+000C, U+0085); remove it from the Markdown. Ordinary line
  breaks are not affected.

Fonts are not embedded. Keynote uses the same variable webfont family correction
as [PowerPoint](#editable-powerpoint): names are confirmed from the deck's
copied fonts, and an unconfirmed family keeps Chrome's name with a `note:`.
Matching static webfonts keep their reported names, including weight-specific
families such as `Inter SemiBold`, without a note. Confirmed unchanged variable
fonts add no note, and installed fonts are untouched.
A Keynote text style has one font, so when the theme
pairs a Latin font with a different East Asian one, the export writes the
East Asian font on the East Asian stretches of the text and the Latin font on
the rest. Punctuation and symbols that are not East Asian characters
(`…`, `※`, `→`) take the Latin font. Peitho warns for every web font the theme
loads with `@font-face`:

```text
warning: slide 'intro' step 0, slot 'title', fragment 'title:0' at source line 1: font "Inter" is not embedded in the .keyx; Keynote shows a substitute font on a computer without it
```

Keynote lists the same fonts as missing when it opens the file, and draws the
text in a substitute; widths change, and lines can wrap differently.

Page numbers. With `public_reveal: final` (the default) the number is
Keynote's own slide number, which follows the slide when you reorder, as long
as the theme draws the bare number, optionally followed by text (`3`, `3 / 12`).
Keynote puts its number first, so a theme that draws text before the number
(`Page 3`) gets literal text instead, with a `note:`; literal numbers do not
renumber. With `public_reveal: steps`, a slide with N steps becomes N + 1
Keynote slides that repeat the slide's notes, and every page number is literal
text, because Keynote numbers slides by position. In both modes the total in
`current_of_total` is literal text. A page number the browser drew on one
line stays on one line.

PowerPoint and Keynote use the same measurement and capture steps. Their
errors name “export measurement” or “export capture”; a kept workspace
contains `export-measure.html` and its assets.

`resolution` is PDF-only and does not affect the `.keyx`; the slide size
follows `aspect_ratio`.

## `peitho publish`

Publish inspects the built output, then delegates deployment to a command you
already use.

```sh
peitho publish -- aws s3 sync dist/ s3://your-bucket/
```

`peitho publish` itself prints nothing on success — the output you see comes
from the deploy command you passed after `--`, so you keep whatever progress
reporting that command already gives you.

`--dist <DIR>` inspects a directory other than `dist`. The inspection is a
contamination check: it fails if presentation-shell or speaker-notes files
reached the distributable output, so a deploy never ships notes.

The deploy command runs with `PEITHO_DIST` set to the inspected directory, so a
script can find the built output without hardcoding a path — useful together
with `--dist`:

```sh
peitho publish -- sh -c 'aws s3 sync "$PEITHO_DIST" s3://your-bucket/'
```

## `peitho docs`

This guide is embedded in the binary, so it is readable offline and by agents
driving Peitho without network access. With no argument, `peitho docs` lists the
topic slugs and their descriptions:

```sh
peitho docs
```

Pass a slug to print one page as plain Markdown on stdout, or `--all` to print
every page in guide order:

```sh
peitho docs writing-decks
peitho docs --all
```

Output is unpaged plain Markdown with no ANSI escapes, so it pipes cleanly into
a pager, a file, or another tool. An unknown topic exits non-zero and lists the
valid slugs.

## `peitho completions`

Generate shell completion scripts for bash, zsh, fish, powershell, or elvish.

```sh
peitho completions zsh
```

## `peitho build`

`peitho build` is a lower-level command that writes the distributable `dist/`
directory. The daily commands above invoke it internally, so authors rarely
call it directly. Use it when you need a one-shot build for an external
pipeline:

```sh
peitho build --watch
```

`--watch` rebuilds on every change to the deck, its referenced images, or its
assets. `--out <DIR>` writes somewhere other than `dist`. The output directory
cannot contain any build input or lie inside the recursively copied fonts
directory. Layouts/CSS/syntaxes read only direct-child files: `css: .` and
`layouts: ..` allow the default `dist/` output. Symlink aliases are checked,
and overlap is refused before output is written or cleared, including during
watch rebuilds. `--out .` beside the deck is an error.

## `peitho layouts`

Print the resolved layouts and their slot contracts, and explain layout
dispatch for a slide:

```sh
peitho layouts
peitho layouts --explain intro
```

`--json` prints the same information for programmatic use. See
[Layouts](@/guide/layouts.md) for the dispatch rules.

## `peitho doctor`

Diagnose the runtime environment — Chrome discovery, display enumeration, the
embedded shells, and (when the deck file exists) deck asset resolution — as
pass/warn/fail checks with remediation hints:

```sh
peitho doctor
```

`--json` emits machine-readable output. The exit code is non-zero when any
check fails; warnings (such as a single display) do not fail it.
