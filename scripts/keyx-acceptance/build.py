#!/usr/bin/env python3
"""Build every acceptance package with the real CLI.

usage: scripts/keyx-acceptance/build.py OUT PEITHO_BIN
Writes OUT/<name>-source/ (the exact deck), OUT/<name>.keyx and OUT/<name>.log.
The matrix rows and their settings mirror tests/util/keyx_cli_fixtures.rs.
"""
import os
import re
import shutil
import subprocess
import sys

if len(sys.argv) != 3:
    sys.exit("usage: scripts/keyx-acceptance/build.py OUT PEITHO_BIN")

out, peitho = map(os.path.abspath, sys.argv[1:])
tools = os.path.dirname(os.path.realpath(__file__))
root = os.path.dirname(os.path.dirname(tools))
hand = os.path.join(tools, "decks")
if os.path.exists(out) and (not os.path.isdir(out) or os.listdir(out)):
    sys.exit(f"OUT must be new or empty: {out}")
ROWS = [
    ("minimal", "examples/minimal/deck.md"),
    ("two-column", "examples/two-column/deck.md"),
    ("code-emphasis", "examples/code-emphasis/deck.md"),
    ("math", "examples/math/deck.md"),
    ("image-showcase", "examples/image-showcase/deck.md"),
    ("footnotes", "examples/footnotes/deck.md"),
    ("incremental-reveal", "examples/incremental-reveal/deck.md"),
    ("notes", "crates/peitho/tests/fixtures/export-measure/notes.md"),
    ("mixed", "crates/peitho/tests/fixtures/export-measure/mixed.md"),
    ("cards", "crates/peitho/tests/fixtures/export-measure/cards.md"),
]


def with_setting(source, key, value):
    if source.startswith("---\n"):
        settings, body = source[4:].split("\n---\n", 1)
        lines = [l for l in settings.split("\n") if not l.startswith(key + ":")]
    else:
        lines, body = [], source
    lines.append(f"{key}: {value}")
    return "---\n" + "\n".join(lines) + "\n---\n" + body


def pinned(path, name):
    text = open(os.path.join(root, path)).read()
    return re.search(name + r': &str =\s*"([^"]+)"', text).group(1)


def seed_cards(deck_dir):
    cache = os.path.join(deck_dir, ".peitho/embeds-cache")
    os.makedirs(cache, exist_ok=True)
    fixtures = os.path.join(root, "crates/peitho-core/tests/fixtures")
    embed = "crates/peitho-core/tests/support/embed_card_cache_key.rs"
    generic = "crates/peitho-core/tests/support/generic_oembed_cache_key.rs"
    for key, ext, fixture in [
        (pinned(embed, "PINNED_BUILTIN_EMBED_CARD_CACHE_KEY"), "json", "x-oembed-response.json"),
        (pinned(generic, "PINNED_GENERIC_OEMBED_JSON_CACHE_KEY"), "json", "youtube-oembed-response.json"),
        (pinned(generic, "PINNED_GENERIC_OEMBED_THUMBNAIL_CACHE_KEY"), "jpg", "youtube-thumbnail.jpg"),
    ]:
        shutil.copy(os.path.join(fixtures, fixture), os.path.join(cache, f"{key}.{ext}"))


def export(name, deck_dir, deck="deck.md"):
    result = subprocess.run(
        [peitho, "export", "keyx", deck, "-o", os.path.join(out, name + ".keyx")],
        cwd=deck_dir, capture_output=True, text=True,
    )
    with open(os.path.join(out, name + ".log"), "w") as log:
        log.write(f"status={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}")
    print(name, result.returncode, flush=True)
    return result.returncode


os.makedirs(out, exist_ok=True)
failed = 0
for name, source in ROWS:
    for mode in ("final", "steps"):
        full = f"{name}-{mode}"
        deck_dir = os.path.join(out, full + "-source")
        shutil.copytree(os.path.dirname(os.path.join(root, source)), deck_dir)
        markdown = with_setting(open(os.path.join(root, source)).read(), "public_reveal", mode)
        if source.endswith("incremental-reveal/deck.md"):
            markdown = with_setting(markdown, "page_numbers", "current")
        open(os.path.join(deck_dir, "deck.md"), "w").write(markdown)
        if source.endswith("cards.md"):
            seed_cards(deck_dir)
        failed += export(full, deck_dir) != 0

links = os.path.join(root, "crates/peitho/tests/fixtures/export-links-numbers-notes")
for full, deck in (("links-numbers-notes-final", "deck-final.md"), ("links-numbers-notes-steps", "deck.md")):
    deck_dir = os.path.join(out, full + "-source")
    shutil.copytree(links, deck_dir)
    if deck != "deck.md":
        shutil.copy(os.path.join(deck_dir, deck), os.path.join(deck_dir, "deck.md"))
    failed += export(full, deck_dir) != 0

for name in ("pictures", "lists", "code-box"):
    deck_dir = os.path.join(out, name + "-source")
    shutil.copytree(os.path.join(hand, name), deck_dir)
    if name == "pictures":
        for source, destination in [
            ("crates/peitho-core/tests/fixtures/exif-jpeg/rot.jpg", "img/rot.jpg"),
            ("crates/peitho-core/tests/fixtures/exif-jpeg/rot.png", "img/rot.png"),
            ("examples/image-showcase/layouts/visual.html", "layouts/visual.html"),
            ("examples/image-showcase/css/base.css", "css/base.css"),
        ]:
            target = os.path.join(deck_dir, destination)
            os.makedirs(os.path.dirname(target), exist_ok=True)
            shutil.copy(os.path.join(root, source), target)
    elif name == "code-box":
        shutil.copy(os.path.join(root, "themes/base.css"), os.path.join(deck_dir, "css/a-base.css"))
    failed += export(name, deck_dir) != 0

sys.exit(1 if failed else 0)
