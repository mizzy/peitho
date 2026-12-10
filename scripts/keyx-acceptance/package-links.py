#!/usr/bin/env python3
"""Print package hyperlinks and optionally compare them with pdflinks.swift output."""

import argparse
import difflib
import json
from pathlib import Path
import sys
import zipfile


def hyperlink_targets(value):
    # Text boxes and table-cell rich text both contain hyperlink.target.url.
    if isinstance(value, dict):
        for key, child in value.items():
            if key == "hyperlink":
                yield child["target"]["url"]
            else:
                yield from hyperlink_targets(child)
    elif isinstance(value, list):
        for child in value:
            yield from hyperlink_targets(child)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out_keyx", type=Path, metavar="OUT_KEYX")
    parser.add_argument(
        "pdflinks_output", type=Path, nargs="?", metavar="PDFLINKS_OUTPUT",
        help="compare against a saved pdflinks.swift listing",
    )
    args = parser.parse_args()
    with zipfile.ZipFile(args.out_keyx) as archive:
        with archive.open("main.json") as source:
            document = json.load(source)
    links = [
        f"page {page}: {url}"
        for page, slide in enumerate(document["slides"], 1)
        for url in hyperlink_targets(slide)
    ]
    for line in links:
        print(line)
    if args.pdflinks_output is None:
        return 0

    pdf_links = sorted(args.pdflinks_output.read_text(encoding="utf-8").splitlines())
    package_links = sorted(links)
    if pdf_links == package_links:
        print(f"links {args.out_keyx.stem}: match ({len(links)} targets)")
        return 0

    print(f"links {args.out_keyx.stem}: MISMATCH")
    for line in difflib.unified_diff(
        pdf_links, package_links, fromfile="Keynote PDF", tofile="main.json", lineterm="",
    ):
        print(line)
    return 1


if __name__ == "__main__":
    sys.exit(main())
