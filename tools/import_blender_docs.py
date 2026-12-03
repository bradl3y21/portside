#!/usr/bin/env python3
"""Import the official Blender Python API HTML bundle into a Portside docs pack.

Usage:
    python tools/import_blender_docs.py --zip path\\to\\blender_python_reference_5_2.zip
    python tools/import_blender_docs.py --download

Output defaults to %LOCALAPPDATA%\\llm-client\\docs\\blender-5.2.
"""
import argparse
import datetime as dt
import html
import json
import os
import re
import urllib.request
import zipfile
from html.parser import HTMLParser
from pathlib import Path

ZIP_URL = "https://docs.blender.org/api/5.2/blender_python_reference_5_2.zip"
BLOCK = {"p", "div", "section", "h1", "h2", "h3", "h4", "h5", "h6", "li", "tr", "pre", "br", "article"}
SKIP = {"script", "style", "nav", "header", "footer", "aside", "svg"}


class Extractor(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.title = ""
        self._title = False
        self._in_main = False
        self._depth = 0
        self._skip = 0
        self._fallback = False
        self._pre = 0
        self.out = []

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "title":
            self._title = True
            return
        if tag == "article" and attrs.get("role") == "main":
            self._in_main = True
            self._depth = 1
            self.out.append("\n")
            return
        if self._in_main and tag == "article":
            self._depth += 1
        if tag in SKIP:
            self._skip += 1
            return
        if self._skip:
            return
        if tag == "pre":
            self._pre += 1
            self.out.append("\n")
        if tag in BLOCK:
            self.out.append("\n")
        if tag == "br":
            self.out.append("\n")

    def handle_endtag(self, tag):
        if tag == "title":
            self._title = False
            return
        if self._in_main and tag == "article":
            self._depth -= 1
            if self._depth <= 0:
                self._in_main = False
                self._depth = 0
                self.out.append("\n")
        if tag in SKIP and self._skip:
            self._skip -= 1
            return
        if tag == "pre" and self._pre:
            self._pre -= 1
            self.out.append("\n")
        if tag in BLOCK:
            self.out.append("\n")

    def handle_data(self, data):
        if self._title:
            self.title += data
            return
        if self._skip:
            return
        if self._in_main or self._fallback:
            self.out.append(data)


def clean(text):
    text = html.unescape(text)
    text = text.replace("\u00b6", "").replace("\ufffd", "")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    text = re.sub(r"[ \t]+\n", "\n", text)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.strip()


def page_text(raw):
    ex = Extractor()
    ex.feed(raw)
    title = re.sub(r"\s*[-|]\s*Blender Python API\s*$", "", ex.title).strip()
    text = clean("".join(ex.out))
    if not text:
        # Some pages have no article marker; retry with a body fallback.
        ex = Extractor()
        ex._fallback = True
        ex.feed(raw)
        text = clean("".join(ex.out))
        if not title:
            title = re.sub(r"\s*[-|]\s*Blender Python API\s*$", "", ex.title).strip()
    return title, text


def kind_for(rel):
    if rel.startswith("bpy.ops.") or rel.startswith("bmesh.ops."):
        return "operator"
    if rel.startswith("bpy.types.") or rel.startswith("bmesh.types.") or rel.startswith("mathutils."):
        return "type"
    if rel.startswith("info_"):
        return "guide"
    if rel.startswith("bpy_extras") or rel.startswith("bl_keymap_utils"):
        return "module"
    return "reference"


def source_url(rel):
    return "https://docs.blender.org/api/5.2/" + rel


def download(url, dest):
    req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(req, timeout=120) as r, open(dest, "wb") as f:
        f.write(r.read())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--zip", default="")
    ap.add_argument("--download", action="store_true")
    ap.add_argument("--url", default=ZIP_URL)
    ap.add_argument("--out", default="")
    ap.add_argument("--limit", type=int, default=0)
    args = ap.parse_args()

    out = Path(args.out or os.path.join(os.environ.get("LOCALAPPDATA", "."), "llm-client", "docs", "blender-5.2"))
    out.mkdir(parents=True, exist_ok=True)
    zip_path = Path(args.zip) if args.zip else Path(os.environ.get("TEMP", ".")) / "blender_python_reference_5_2.zip"
    if args.download or not zip_path.exists():
        print(f"downloading {args.url}")
        download(args.url, zip_path)
    print(f"zip: {zip_path} ({zip_path.stat().st_size / 1e6:.1f} MB)")

    docs = []
    seen = set()
    with zipfile.ZipFile(zip_path) as z:
        names = [n for n in z.namelist() if n.endswith(".html")]
        names.sort()
        for name in names:
            rel = name.split("/", 1)[1] if "/" in name else name
            if not rel or rel.startswith("_") or rel in {"genindex.html", "py-modindex.html", "search.html"}:
                continue
            if rel.startswith("genindex") or rel.startswith("py-modindex"):
                continue
            raw = z.read(name).decode("utf-8", "replace")
            title, text = page_text(raw)
            if not text or len(text) < 80:
                continue
            doc_id = "blender-5.2/" + rel[:-5].replace("/", ".")
            if doc_id in seen:
                continue
            seen.add(doc_id)
            docs.append(
                {
                    "id": doc_id,
                    "title": title or rel[:-5],
                    "text": text,
                    "kind": kind_for(rel),
                    "source": source_url(rel),
                    "version": "5.2.2",
                    "tags": ["blender", "python", "5.2"],
                }
            )
            if args.limit and len(docs) >= args.limit:
                break

    gotchas = Path(__file__).with_name("blender_5_2_gotchas.md")
    if gotchas.exists():
        docs.append(
            {
                "id": "blender-5.2/portside/gotchas",
                "title": "Blender 5.2 API gotchas (Portside verified)",
                "text": gotchas.read_text(encoding="utf-8"),
                "kind": "guide",
                "source": "Portside Blender 5.2 eval",
                "version": "5.2.2",
                "tags": ["blender", "gotchas", "matrix", "keymap"],
            }
        )

    with open(out / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for d in docs:
            f.write(json.dumps(d, ensure_ascii=False) + "\n")

    manifest = {
        "id": "blender-5.2",
        "title": "Blender 5.2 Python API",
        "version": "5.2.2",
        "source": "https://docs.blender.org/api/5.2/",
        "license": "Blender documentation; see source",
        "kind": "download",
        "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "items": len(docs),
        "smoke": ["Object.bound_box", "addon_keymap_register", "WorkSpaceTool"],
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(f"wrote {len(docs)} docs to {out}")
    print(f"size: {(out / 'docs.jsonl').stat().st_size / 1e6:.1f} MB")
    for d in docs[:3]:
        print(" -", d["id"])


if __name__ == "__main__":
    main()
