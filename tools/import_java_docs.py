#!/usr/bin/env python3
"""Build a Java 25 Javadoc pack from the official online API docs.

Oracle's docs zip requires the license flow; this importer uses the public
Javadoc search indexes and crawls core packages only.
"""
import argparse
import concurrent.futures
import datetime as dt
import html
import json
import os
import re
import time
import urllib.request
from html.parser import HTMLParser
from pathlib import Path

BASE = "https://docs.oracle.com/en/java/javase/25/docs/api/"
PACKAGES = [
    "java.lang",
    "java.lang.annotation",
    "java.lang.invoke",
    "java.lang.management",
    "java.lang.reflect",
    "java.util",
    "java.util.concurrent",
    "java.util.concurrent.atomic",
    "java.util.concurrent.locks",
    "java.util.function",
    "java.util.regex",
    "java.util.stream",
    "java.util.zip",
    "java.io",
    "java.nio",
    "java.nio.channels",
    "java.nio.charset",
    "java.nio.file",
    "java.net",
    "java.net.http",
    "java.time",
    "java.time.format",
    "java.time.temporal",
    "java.math",
    "java.text",
    "java.security",
    "java.security.cert",
    "java.sql",
    "javax.crypto",
    "javax.net.ssl",
    "java.awt",
    "java.awt.color",
    "java.awt.datatransfer",
    "java.awt.dnd",
    "java.awt.event",
    "java.awt.font",
    "java.awt.geom",
    "java.awt.image",
    "java.awt.print",
    "javax.accessibility",
    "javax.imageio",
    "javax.imageio.stream",
    "javax.swing",
    "javax.swing.border",
    "javax.swing.event",
    "javax.swing.table",
    "javax.swing.text",
    "javax.swing.text.html",
    "javax.swing.tree",
]
BLOCK = {"p", "div", "section", "h1", "h2", "h3", "h4", "h5", "h6", "li", "tr", "pre", "br"}
SKIP = {"script", "style", "nav", "header", "footer", "aside", "svg"}


class Main(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.in_main = False
        self.depth = 0
        self.skip = 0
        self.out = []

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "main" and attrs.get("role") == "main":
            self.in_main = True
            self.depth = 1
            self.out.append("\n")
            return
        if self.in_main and tag == "main":
            self.depth += 1
        if tag in SKIP:
            self.skip += 1
            return
        if self.skip:
            return
        if tag in BLOCK:
            self.out.append("\n")

    def handle_endtag(self, tag):
        if self.in_main and tag == "main":
            self.depth -= 1
            if self.depth <= 0:
                self.in_main = False
                self.out.append("\n")
        if tag in SKIP and self.skip:
            self.skip -= 1
            return
        if tag in BLOCK:
            self.out.append("\n")

    def handle_data(self, data):
        if not self.skip and self.in_main:
            self.out.append(data)


def clean(text):
    text = html.unescape(text).replace("\u00b6", "").replace("\ufffd", "")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    text = re.sub(r"[ \t]+\n", "\n", text)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.strip()


def fetch(url, tries=3):
    last = None
    for attempt in range(tries):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
            with urllib.request.urlopen(req, timeout=45) as r:
                return r.read().decode("utf-8", "replace")
        except Exception as e:
            last = e
            time.sleep(1.0 + attempt)
    raise last


def load_js_index(name):
    raw = fetch(BASE + name)
    start = raw.find("[")
    end = raw.rfind("]")
    return json.loads(raw[start : end + 1])


def page(url):
    raw = fetch(url)
    p = Main()
    p.feed(raw)
    text = clean("".join(p.out))
    m = re.search(r'<h1[^>]*class="title"[^>]*>(.*?)</h1>', raw, re.S)
    title = clean(re.sub(r"<[^>]+>", "", m.group(1))) if m else ""
    kind = "class"
    for k in ("Annotation Interface", "Interface", "Enum Class", "Enum", "Record Class", "Exception", "Error", "Class"):
        if title.startswith(k):
            kind = k.lower()
            title = title[len(k) :].strip()
            break
    return title, kind, text


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default="")
    ap.add_argument("--limit", type=int, default=0)
    ap.add_argument("--workers", type=int, default=8)
    args = ap.parse_args()
    out = Path(
        args.out
        or os.path.join(os.environ.get("LOCALAPPDATA", "."), "llm-client", "docs", "java-25")
    )
    out.mkdir(parents=True, exist_ok=True)
    packages = load_js_index("package-search-index.js")
    modules = {x["l"]: x["m"] for x in packages if x.get("l") and x.get("m")}
    types = load_js_index("type-search-index.js")
    wanted = []
    seen = set()
    for t in types:
        pkg = t.get("p") or ""
        label = t.get("l") or ""
        if pkg not in PACKAGES or not label:
            continue
        mod = modules.get(pkg)
        if not mod:
            continue
        key = (mod, pkg, label)
        if key in seen:
            continue
        seen.add(key)
        url = f"{BASE}{mod}/{pkg.replace('.', '/')}/{label}.html"
        wanted.append((mod, pkg, label, url))
    if args.limit:
        wanted = wanted[: args.limit]
    print(f"types: {len(wanted)} in {len(PACKAGES)} packages")

    def one(item):
        mod, pkg, label, url = item
        try:
            title, kind, text = page(url)
            if len(text) < 40:
                return None
            return {
                "id": f"java-25/{mod}/{pkg}/{label}",
                "title": title or label,
                "text": text,
                "kind": kind,
                "source": url,
                "version": "25",
                "tags": ["java", mod, pkg, label],
            }
        except Exception as e:
            print(f"  skip {url}: {e}")
            return None

    docs = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as ex:
        for i, doc in enumerate(ex.map(one, wanted), 1):
            if doc:
                docs.append(doc)
            if i % 100 == 0:
                print(f"  {i}/{len(wanted)} pages, {len(docs)} docs")

    with open(out / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for d in docs:
            f.write(json.dumps(d, ensure_ascii=False) + "\n")
    manifest = {
        "id": "java-25",
        "title": "Java SE 25 & JDK 25 API",
        "version": "25",
        "source": BASE,
        "license": "Oracle Java documentation; see source",
        "kind": "download",
        "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "items": len(docs),
        "smoke": ["String", "ArrayList", "CompletableFuture"],
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(f"wrote {len(docs)} docs, {(out / 'docs.jsonl').stat().st_size/1e6:.1f} MB -> {out}")


if __name__ == "__main__":
    main()
