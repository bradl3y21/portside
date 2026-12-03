#!/usr/bin/env python3
"""Import the Swift standard library from Apple's DocC JSON endpoint."""
import argparse
import concurrent.futures
import datetime as dt
import json
import os
import re
import time
import urllib.request
from pathlib import Path
from urllib.parse import urlparse

ROOT = "https://developer.apple.com/tutorials/data"
START = "/documentation/swift/swift-standard-library"


def fetch(path):
    url = ROOT + path + ".json"
    last = None
    for attempt in range(3):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
            with urllib.request.urlopen(req, timeout=45) as r:
                return json.load(r)
        except Exception as e:
            last = e
            time.sleep(0.8 + attempt)
    raise last


def inline(items):
    if not items:
        return ""
    out = []
    for item in items:
        if not isinstance(item, dict):
            continue
        if item.get("type") == "text":
            out.append(item.get("text", ""))
        elif item.get("type") == "codeVoice":
            out.append("`" + item.get("code", "") + "`")
        elif item.get("type") == "reference":
            out.append(item.get("identifier", "").split("/")[-1])
        elif "inlineContent" in item:
            out.append(inline(item["inlineContent"]))
    return "".join(out)


def block(item):
    if not isinstance(item, dict):
        return ""
    t = item.get("type")
    if t == "heading":
        return "\n" + "#" * int(item.get("level", 2)) + " " + item.get("text", "") + "\n"
    if t == "paragraph":
        return "\n" + inline(item.get("inlineContent")) + "\n"
    if t == "codeListing":
        return "\n```\n" + "\n".join(item.get("code", [])) + "\n```\n"
    if t in ("aside", "note", "warning", "important"):
        return "\n" + block(item.get("content", [{}])[0]) + "\n"
    if t in ("unorderedList", "orderedList"):
        out = []
        for li in item.get("items", []):
            out.append("- " + " ".join(block(x) for x in li.get("content", [])))
        return "\n" + "\n".join(out) + "\n"
    if t == "termList":
        out = []
        for it in item.get("items", []):
            out.append("- " + inline(it.get("term", {}).get("inlineContent")) + ": " + " ".join(block(x) for x in it.get("definition", {}).get("content", [])))
        return "\n" + "\n".join(out) + "\n"
    if "content" in item and isinstance(item["content"], list):
        return " ".join(block(x) for x in item["content"])
    return ""


def page_text(d):
    title = (d.get("metadata") or {}).get("title") or ""
    parts = [title]
    abstract = inline(d.get("abstract"))
    if abstract:
        parts.append(abstract)
    for section in d.get("primaryContentSections", []) or []:
        for decl in section.get("declarations", []) or []:
            sig = "".join(t.get("text", "") for t in decl.get("tokens", []) or [])
            if sig:
                parts.append("\n```swift\n" + sig + "\n```")
        for content in section.get("content", []) or []:
            parts.append(block(content))
    return title, "\n".join(parts).strip()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default="")
    ap.add_argument("--limit", type=int, default=1200)
    ap.add_argument("--workers", type=int, default=8)
    args = ap.parse_args()
    out = Path(
        args.out
        or os.path.join(os.environ.get("LOCALAPPDATA", "."), "llm-client", "docs", "swift-stdlib")
    )
    out.mkdir(parents=True, exist_ok=True)
    queue = [START]
    seen = set()
    docs = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as ex:
        while queue and len(docs) < args.limit:
            batch = []
            while queue and len(batch) < args.workers * 2:
                path = queue.pop(0)
                if path in seen:
                    continue
                seen.add(path)
                batch.append(path)
            futures = {ex.submit(fetch, p): p for p in batch}
            for fut in concurrent.futures.as_completed(futures):
                path = futures[fut]
                try:
                    d = fut.result()
                except Exception as e:
                    print(f"  skip {path}: {e}")
                    continue
                title, text = page_text(d)
                if len(text) < 40:
                    continue
                docs.append(
                    {
                        "id": "swift-stdlib" + path,
                        "title": title or path.rsplit("/", 1)[-1],
                        "text": text,
                        "kind": "api",
                        "source": "https://developer.apple.com" + path,
                        "version": "current",
                        "tags": ["swift", "stdlib"],
                    }
                )
                for ref in (d.get("references") or {}).values():
                    url = (ref or {}).get("url") or ""
                    if url.startswith("/documentation/swift/") and url not in seen and url not in queue:
                        queue.append(url)
            print(f"  {len(docs)} docs, queue {len(queue)}")
    with open(out / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for d in docs:
            f.write(json.dumps(d, ensure_ascii=False) + "\n")
    manifest = {
        "id": "swift-stdlib",
        "title": "Swift Standard Library",
        "version": "current",
        "source": "https://developer.apple.com/documentation/swift",
        "license": "Apple documentation; local use",
        "kind": "download",
        "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "items": len(docs),
        "smoke": ["Array", "String", "Optional", "Collection"],
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(f"wrote {len(docs)} docs, {(out / 'docs.jsonl').stat().st_size/1e6:.1f} MB -> {out}")


if __name__ == "__main__":
    main()
