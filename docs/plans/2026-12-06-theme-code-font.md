# Theme code font reaches the `<code>` element (Issue #806)

Date: 2026-12-06.

## Problem

The built-in theme set its code font stack (JetBrains Mono first) on
`.slot-code, .slot-body pre`. Code renders as
`<pre class="slot-code"><code>…</code></pre>`, and the browser's own
stylesheet gives `<code>` `font-family: monospace`, which beats the value
inherited from `<pre>`. Code text was therefore drawn in the platform's
generic monospace font in every output. The pptx export records the font
Chrome drew, which made it visible: a `lang: ja` deck on macOS wrote `Osaka`.

Measured on main (real Chrome, pptx export): `Osaka` appeared in the exports
of `code-images`, `code-walkthrough`, `custom-fonts`, `footnotes`,
`layout-pin` and `live-showcase`.

## Fix

Theme CSS only; the exporter reports Chrome faithfully.

- `themes/base.css`: one rule, `.peitho-slide code { font-family: <code
  stack>; }`. Every slide root carries `peitho-slide`, so the rule reaches
  fenced code in any slot, code inside `.slot-body pre`, inline code in
  titles, bodies, tables and footnotes, and code in `.code-title`. The
  existing `pre` rule stays (the `<pre>`'s own strut uses it). `peitho new`
  embeds the same file.
- The example themes with the same gap get the same rule with their own
  font variable or stack: `code-images`, `code-walkthrough`, `custom-fonts`,
  `footnotes`, `layout-pin`, `live-showcase`, `vue`. The rule sits before each
  theme's more specific `code` rules, so those keep winning.

## Measured after the fix

No export contains `Osaka`; code text is written as JetBrains Mono.

Side effect, measured: with the built-in theme and a custom layout, code in a
slot the theme gives no font size grows from 13px to 16px. Chrome shrinks the
default size only while the family is the bare generic `monospace`; a named
family removes that. The default layouts size every slot, so they do not
change size.

## Tests

- The pinned theme text in `crates/peitho/tests/build.rs` includes the rule.
- Real-Chrome tests in `crates/peitho/tests/export_pptx.rs`: a default-theme
  `lang: ja` deck writes its fenced and inline code as JetBrains Mono, and
  each affected example writes only its theme's fonts.
