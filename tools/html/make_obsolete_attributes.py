#!/usr/bin/env python3
"""Builds crates/weep-syntax/data/html/obsolete-attributes.txt: the
attributes the HTML Standard lists as obsolete on elements that are still
part of the language (its section "Non-conforming features"), for the
obsolete attribute inspection (`crates/weep-syntax/src/obsolete.rs`).

The list is the HTML Standard's (html.spec.whatwg.org), by WHATWG (Apple,
Google, Mozilla, Microsoft), under CC BY 4.0. An entry the standard gives
with an exception ("except as noted in the previous section": `border` on
`img`, `name` on `a`) is left out: the inspection says only what is sure.
Run by hand, with the network; WEEP itself fetches nothing.

    python3 tools/html/make_obsolete_attributes.py
"""
import datetime, html, re, urllib.request
from pathlib import Path

URL = "https://html.spec.whatwg.org/multipage/obsolete.html"
OUT = Path(__file__).resolve().parents[2] / "crates/weep-syntax/data/html/obsolete-attributes.txt"
START = "The following attributes are obsolete"
END = "requirements-for-implementations"
ENTRY = re.compile(r"([a-z][a-z0-9-]*) on ((?:[a-z][a-z0-9]*(?:, (?:and )?| and )?)+) elements")


def main():
    request = urllib.request.Request(URL, headers={"User-Agent": "docs-build"})
    with urllib.request.urlopen(request, timeout=60) as r:
        page = r.read().decode("utf-8")
    start = page.index(START)
    part = page[start:page.index(END, start)]
    found, left_out = {}, []
    for dt in part.split("<dt>")[1:]:
        text = html.unescape(re.sub(r"<[^>]+>", "", dt.split("<dd>")[0]))
        text = re.sub(r"\s+", " ", text).strip()
        # "h1—h6": each of them.
        text = re.sub(
            r"h(\d)—h(\d)",
            lambda m: " and ".join(f"h{n}" for n in range(int(m.group(1)), int(m.group(2)) + 1)),
            text,
        )
        m = ENTRY.fullmatch(text)
        if not m:
            left_out.append(text)
            continue
        elements = re.split(r", and |, | and ", m.group(2))
        found.setdefault(m.group(1), set()).update("*" if e == "all" else e for e in elements)
    lines = [
        "# The attributes the HTML Standard lists as obsolete, each with the",
        "# elements it is obsolete on (`*`: on every element).",
        f"# Source: {URL} (\"Non-conforming features\"), read {datetime.date.today()}.",
        "# Licence: CC BY 4.0, WHATWG (Apple, Google, Mozilla, Microsoft).",
        "# Built by tools/html/make_obsolete_attributes.py; do not edit by hand.",
    ]
    lines += [f"{a}: {' '.join(sorted(found[a]))}" for a in sorted(found)]
    OUT.write_text("\n".join(lines) + "\n")
    pairs = sum(len(v) for v in found.values())
    print(len(found), "attributes,", pairs, "pairs,", OUT.stat().st_size, "bytes")
    for text in left_out:
        print("left out:", text)


main()
