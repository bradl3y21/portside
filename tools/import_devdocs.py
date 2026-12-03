#!/usr/bin/env python3
"""Import DevDocs documentation sets into Portside packs.

Usage:
    python tools/import_devdocs.py --core
    python tools/import_devdocs.py --slugs javascript,typescript,python~3.13

DevDocs exposes a JSON catalog and a per-set db.json:
    https://devdocs.io/docs.json
    https://documents.devdocs.io/<slug>/index.json
    https://documents.devdocs.io/<slug>/db.json
"""
import argparse
import datetime as dt
import html
import json
import os
import re
import urllib.request
from html.parser import HTMLParser
from pathlib import Path

DOCS_URL = "https://devdocs.io/docs.json"
DOC_URL = "https://documents.devdocs.io/{slug}/{part}.json"
CORE = [
    "javascript",
    "typescript",
    "node",
    "css",
    "html",
    "python~3.13",
    "go",
    "c",
    "sqlite",
    "bash",
    "git",
    "ruby~4.0",
    "postgresql~18",
]
BLOCK = {"p", "div", "section", "h1", "h2", "h3", "h4", "h5", "h6", "li", "tr", "pre", "br"}
SKIP = {"script", "style", "nav", "header", "footer", "aside", "svg"}


class Text(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.skip = 0
        self.pre = 0
        self.out = []

    def handle_starttag(self, tag, attrs):
        if tag in SKIP:
            self.skip += 1
            return
        if self.skip:
            return
        if tag == "pre":
            self.pre += 1
            self.out.append("\n")
        if tag in BLOCK:
            self.out.append("\n")

    def handle_endtag(self, tag):
        if tag in SKIP and self.skip:
            self.skip -= 1
            return
        if tag == "pre" and self.pre:
            self.pre -= 1
            self.out.append("\n")
        if tag in BLOCK:
            self.out.append("\n")

    def handle_data(self, data):
        if not self.skip:
            self.out.append(data)


def clean(text):
    text = html.unescape(text).replace("\u00b6", "").replace("\ufffd", "")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    text = re.sub(r"[ \t]+\n", "\n", text)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.strip()


def text_of(fragment):
    p = Text()
    p.feed(fragment)
    return clean("".join(p.out))


def fetch_json(url):
    req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(req, timeout=120) as r:
        return json.load(r)


def strip_html(value):
    return re.sub(r"\s+", " ", re.sub(r"<[^>]+>", "", value or "")).strip()


def import_set(meta, root):
    slug = meta["slug"]
    name = meta.get("name") or slug
    release = meta.get("release") or meta.get("version") or ""
    print(f"fetching {slug} ({name} {release}, {meta.get('db_size', 0)/1e6:.1f} MB)")
    index = fetch_json(DOC_URL.format(slug=slug, part="index"))
    db = fetch_json(DOC_URL.format(slug=slug, part="db"))
    titles = {}
    kinds = {}
    for entry in index.get("entries", []):
        path = entry.get("path") or ""
        if path:
            titles[path] = entry.get("name") or path
            kinds[path] = (entry.get("type") or "").lower()
    docs = []
    for path, fragment in db.items():
        if path == "index":
            title = f"{name} overview"
            kind = "index"
        else:
            title = titles.get(path) or path.replace("/", " ").replace("_", " ").title()
            kind = kinds.get(path) or "reference"
        if not isinstance(fragment, str):
            continue
        text = text_of(fragment)
        if len(text) < 30:
            continue
        docs.append(
            {
                "id": f"devdocs-{slug}/{path}",
                "title": title,
                "text": text,
                "kind": kind,
                "source": f"https://devdocs.io/{slug}/{path}",
                "version": release,
                "tags": ["devdocs", slug, kind],
            }
        )
    if not docs:
        print(f"  no docs for {slug}")
        return
    out = root / f"devdocs-{slug}"
    out.mkdir(parents=True, exist_ok=True)
    with open(out / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for d in docs:
            f.write(json.dumps(d, ensure_ascii=False) + "\n")
    manifest = {
        "id": f"devdocs-{slug}",
        "title": f"DevDocs {name}",
        "version": release or "current",
        "source": f"https://devdocs.io/{slug}/",
        "license": strip_html(meta.get("attribution", "")),
        "kind": "download",
        "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "items": len(docs),
        "smoke": [],
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(f"  wrote {len(docs)} docs, {(out / 'docs.jsonl').stat().st_size/1e6:.1f} MB -> {out}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--slugs", default="", help="comma-separated DevDocs slugs")
    ap.add_argument("--core", action="store_true", help="install the curated core set")
    ap.add_argument("--out", default="")
    args = ap.parse_args()
    root = Path(
        args.out
        or os.path.join(os.environ.get("LOCALAPPDATA", "."), "llm-client", "docs")
    )
    root.mkdir(parents=True, exist_ok=True)
    catalog = fetch_json(DOCS_URL)
    by_slug = {x["slug"]: x for x in catalog}
    slugs = CORE if args.core else [s.strip() for s in args.slugs.split(",") if s.strip()]
    if not slugs:
        ap.error("pass --core or --slugs")
    for slug in slugs:
        meta = by_slug.get(slug)
        if not meta:
            print(f"unknown DevDocs slug: {slug}")
            continue
        import_set(meta, root)


if __name__ == "__main__":
    main()
