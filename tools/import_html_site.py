#!/usr/bin/env python3
"""Import a bounded HTML documentation site into a Portside pack."""
import argparse
import concurrent.futures
import datetime as dt
import html
import json
import os
import re
import time
import urllib.parse
import urllib.request
from html.parser import HTMLParser
from pathlib import Path

BLOCK = {"p", "div", "section", "h1", "h2", "h3", "h4", "h5", "h6", "li", "tr", "pre", "br"}
SKIP = {"script", "style", "nav", "header", "footer", "aside", "svg"}


class Page(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.title = ""
        self._title = False
        self.in_main = False
        self.in_body = False
        self.seen_main = False
        self.depth = 0
        self.skip = 0
        self.out = []
        self.body = []
        self.links = []

    def emit(self, text):
        if self.in_main:
            self.out.append(text)
        elif self.in_body and not self.seen_main:
            self.body.append(text)

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "title":
            self._title = True
            return
        if tag == "a":
            href = attrs.get("href")
            if href:
                self.links.append(href)
        if tag == "body":
            self.in_body = True
            return
        if tag in SKIP:
            self.skip += 1
            return
        if self.skip:
            return
        if not self.in_main and (
            (tag == "main" and attrs.get("role") == "main")
            or tag == "main"
            or (tag in ("div", "article") and attrs.get("role") == "main")
            or (tag == "div" and "body" in (attrs.get("class") or "").split())
        ):
            self.in_main = True
            self.seen_main = True
            self.depth = 1
            self.out.append("\n")
            return
        if self.in_main and tag in ("div", "article", "main", "section"):
            self.depth += 1
        if (self.in_main or (self.in_body and not self.seen_main)) and tag in ("h1", "h2", "h3"):
            self.emit("\n" + "#" * int(tag[1]) + " ")
        elif (self.in_main or (self.in_body and not self.seen_main)) and tag in BLOCK:
            self.emit("\n")

    def handle_endtag(self, tag):
        if tag == "title":
            self._title = False
            return
        if tag == "body":
            self.in_body = False
            return
        if tag in SKIP and self.skip:
            self.skip -= 1
            return
        if self.in_main and tag in ("div", "article", "main", "section"):
            self.depth -= 1
            if self.depth <= 0:
                self.in_main = False
        if (self.in_main or (self.in_body and not self.seen_main)) and tag in BLOCK:
            self.emit("\n")

    def handle_data(self, data):
        if self._title:
            self.title += data
        elif not self.skip and (self.in_main or (self.in_body and not self.seen_main)):
            self.emit(data)


def clean(text):
    text = html.unescape(text).replace("\u00b6", "").replace("\ufffd", "")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    text = re.sub(r"[ \t]+\n", "\n", text)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.strip()


def fetch(url):
    req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(req, timeout=45) as r:
        raw = r.read()
        return raw.decode("utf-8", "replace")


def slug(text):
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-") or "page"


def sections(title, text):
    parts = re.split(r"(?m)^##\s+", text)
    if len(parts) <= 1:
        return [(title, text, "page")]
    out = []
    intro = parts[0].strip()
    if len(intro) >= 40:
        out.append((title, intro, "intro"))
    for block in parts[1:]:
        lines = block.splitlines()
        if not lines:
            continue
        heading = lines[0].strip()
        body = "\n".join(lines[1:]).strip()
        if len(body) >= 40:
            out.append((f"{title} — {heading}", body, slug(heading)))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--start", action="append", required=True)
    ap.add_argument("--prefix", required=True)
    ap.add_argument("--pack-id", required=True)
    ap.add_argument("--title", required=True)
    ap.add_argument("--version", default="current")
    ap.add_argument("--source", default="")
    ap.add_argument("--license", default="see source")
    ap.add_argument("--out", default="")
    ap.add_argument("--max", type=int, default=300)
    ap.add_argument("--workers", type=int, default=6)
    ap.add_argument("--split-headings", action="store_true")
    args = ap.parse_args()
    out = Path(
        args.out
        or os.path.join(os.environ.get("LOCALAPPDATA", "."), "llm-client", "docs", args.pack_id)
    )
    out.mkdir(parents=True, exist_ok=True)
    queue = list(args.start)
    seen = set()
    docs = []
    host = urllib.parse.urlparse(args.prefix).netloc
    while queue and len(seen) < args.max:
        batch = []
        while queue and len(batch) < args.workers * 2 and len(seen) + len(batch) < args.max:
            url = queue.pop(0).split("#")[0]
            if url in seen:
                continue
            seen.add(url)
            batch.append(url)
        if not batch:
            break
        with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as ex:
            futures = {ex.submit(fetch, u): u for u in batch}
            for fut in concurrent.futures.as_completed(futures):
                url = futures[fut]
                try:
                    raw = fut.result()
                except Exception as e:
                    print(f"  skip {url}: {e}")
                    continue
                p = Page()
                p.feed(raw)
                title = re.sub(r"\s*[-\u2013\u2014|].*$", "", p.title).strip() or url.rstrip("/").rsplit("/", 1)[-1]
                text = clean("".join(p.out if p.seen_main else p.body))
                if len(text) < 40:
                    text = clean(re.sub(r"<[^>]+>", " ", raw))
                for sub_title, body, key in (sections(title, text) if args.split_headings else [(title, text, "page")]):
                    if len(body) < 40:
                        continue
                    docs.append(
                        {
                            "id": f"{args.pack_id}/{url_key(url)}#{key}",
                            "title": sub_title,
                            "text": body,
                            "kind": "guide",
                            "source": url,
                            "version": args.version,
                            "tags": [args.pack_id, "docs"],
                        }
                    )
                for href in p.links:
                    link = urllib.parse.urljoin(url, href).split("#")[0]
                    parsed = urllib.parse.urlparse(link)
                    if parsed.netloc != host or not link.startswith(args.prefix):
                        continue
                    if link.endswith((".pdf", ".png", ".jpg", ".gif", ".zip", ".gz")):
                        continue
                    if link not in seen and link not in queue:
                        queue.append(link)
        print(f"  {len(docs)} docs, {len(seen)} pages, queue {len(queue)}")
    with open(out / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for d in docs:
            f.write(json.dumps(d, ensure_ascii=False) + "\n")
    manifest = {
        "id": args.pack_id,
        "title": args.title,
        "version": args.version,
        "source": args.source or args.prefix,
        "license": args.license,
        "kind": "download",
        "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "items": len(docs),
        "smoke": [],
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(f"wrote {len(docs)} docs, {(out / 'docs.jsonl').stat().st_size/1e6:.1f} MB -> {out}")


def url_key(url):
    return re.sub(r"[^a-zA-Z0-9._~-]+", "_", url)


if __name__ == "__main__":
    main()
