#!/usr/bin/env python3
"""Builds crates/weep-lsp/data/mdn/html-elements.json: the opening
paragraphs of MDN's page for each HTML element, as Markdown, for the
documentation card (`crates/weep-lsp/src/mdn.rs`).

The text is MDN's (github.com/mdn/content), by Mozilla Contributors, under
CC BY-SA 2.5; the card says so with every text it shows. Run by hand, with
the network; WEEP itself fetches nothing.

    python3 tools/mdn/make_html_docs.py [commit]
"""
import json, re, sys, urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

REPO = "mdn/content"
DIR = "files/en-us/web/html/reference/elements"
SITE = "https://developer.mozilla.org"
OUT = Path(__file__).resolve().parents[2] / "crates/weep-lsp/data/mdn/html-elements.json"


def get(url):
    request = urllib.request.Request(url, headers={"User-Agent": "docs-build"})
    with urllib.request.urlopen(request, timeout=60) as r:
        return r.read().decode("utf-8")


def args_of(body):
    return [a.strip().strip("\"'") for a in re.findall(r'"[^"]*"|\'[^\']*\'|[^,]+', body)]


def macro(m):
    name, a = m.group(1).lower(), args_of(m.group(2) or "")
    first = a[0] if a else ""
    shown = a[1] if len(a) > 1 and a[1] else first
    if name == "htmlelement":
        return f"[`<{first}>`]({SITE}/en-US/docs/Web/HTML/Reference/Elements/{first})"
    if name == "glossary":
        return f"[{shown}]({SITE}/en-US/docs/Glossary/{first.replace(' ', '_')})"
    if name in ("domxref", "cssxref", "jsxref", "svgelement", "mathmlelement", "httpheader", "htmlattrxref"):
        return f"`{shown}`"
    if name in ("deprecated_inline", "experimental_inline", "non-standard_inline", "optional_inline"):
        return ""
    return shown if name in ("rfc",) else ""


def intro(text, slug):
    """The paragraphs between the front matter and the first heading, macro
    block or code fence."""
    body = text.split("\n---\n", 1)[1] if text.startswith("---\n") else text
    found = []
    for block in re.split(r"\n\s*\n", body.strip()):
        block = block.strip()
        if not block:
            continue
        if block.startswith(("#", "```", "|", "- ", "> ")) or re.fullmatch(r"\{\{[^}]*\}\}", block):
            if found:
                break
            continue
        block = re.sub(r"\{\{\s*([\w-]+)\s*(?:\(([^}]*)\))?\s*\}\}", macro, block)
        block = re.sub(r"\]\((/en-US/[^)]*)\)", lambda m: f"]({SITE}{m.group(1)})", block)
        block = re.sub(r"\]\((#[^)]*)\)", lambda m: f"]({SITE}/en-US/docs/{slug}{m.group(1)})", block)
        block = re.sub(r"\s+", " ", block).strip()
        if block:
            found.append(block)
        if len(found) == 2:
            break
    return "\n\n".join(found)


def main():
    commit = sys.argv[1] if len(sys.argv) > 1 else json.loads(
        get(f"https://api.github.com/repos/{REPO}/commits/main"))["sha"]
    listing = json.loads(get(f"https://api.github.com/repos/{REPO}/contents/{DIR}?ref={commit}"))
    names = sorted(e["name"] for e in listing if e["type"] == "dir")

    def page(name):
        text = get(f"https://raw.githubusercontent.com/{REPO}/{commit}/{DIR}/{name}/index.md")
        slug = re.search(r"^slug:\s*(\S+)", text, re.M).group(1)
        return name, {"slug": slug, "text": intro(text, slug)}

    with ThreadPoolExecutor(8) as pool:
        pages = dict(pool.map(page, names))
    pages = {k: v for k, v in pages.items() if v["text"]}
    out = {
        "source": f"https://github.com/{REPO}/tree/{commit}/{DIR}",
        "licence": "CC BY-SA 2.5, Mozilla Contributors",
        "elements": pages,
    }
    OUT.write_text(json.dumps(out, ensure_ascii=False, indent=1, sort_keys=True) + "\n")
    print(len(pages), "elements,", OUT.stat().st_size, "bytes, commit", commit)


main()
