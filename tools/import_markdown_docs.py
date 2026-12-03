#!/usr/bin/env python3
"""Import Markdown documentation repositories into a Portside pack."""
import argparse
import datetime as dt
import json
import os
import re
import zipfile
from pathlib import Path

BLOCK = {"p", "div", "section", "h1", "h2", "h3", "h4", "h5", "h6", "li", "tr", "pre", "br"}


def slug(text):
    text = text.lower().strip()
    text = re.sub(r"[^a-z0-9]+", "-", text)
    return text.strip("-") or "section"


def strip_frontmatter(text):
    if text.startswith("---"):
        end = text.find("\n---", 3)
        if end >= 0:
            return text[end + 4 :].lstrip("\n")
    return text


def sections(rel, text, pack, source_base, tags):
    text = strip_frontmatter(text)
    lines = text.splitlines()
    title = ""
    for line in lines:
        if line.startswith("# "):
            title = line[2:].strip()
            break
    if not title:
        title = Path(rel).stem.replace("-", " ").title()
    starts = []
    for i, line in enumerate(lines):
        if line.startswith("## ") and not line.startswith("### "):
            starts.append((i, line[3:].strip()))
    out = []
    if not starts:
        body = "\n".join(lines).strip()
        if len(body) >= 40:
            out.append((title, body, rel))
        return out
    intro = "\n".join(lines[: starts[0][0]]).strip()
    if len(intro) >= 40:
        out.append((title, intro, rel + "#intro"))
    for idx, (start, heading) in enumerate(starts):
        end = starts[idx + 1][0] if idx + 1 < len(starts) else len(lines)
        body = "\n".join(lines[start:end]).strip()
        if len(body) >= 40:
            out.append((f"{title} — {heading}", body, rel + "#" + slug(heading)))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--zip", required=True)
    ap.add_argument("--pack-id", required=True)
    ap.add_argument("--title", required=True)
    ap.add_argument("--version", default="current")
    ap.add_argument("--source", required=True)
    ap.add_argument("--license", default="see source repository")
    ap.add_argument("--out", default="")
    ap.add_argument("--include", action="append", default=[])
    ap.add_argument("--limit", type=int, default=0)
    args = ap.parse_args()
    out = Path(
        args.out
        or os.path.join(os.environ.get("LOCALAPPDATA", "."), "llm-client", "docs", args.pack_id)
    )
    out.mkdir(parents=True, exist_ok=True)
    docs = []
    seen = set()
    with zipfile.ZipFile(args.zip) as z:
        names = [n for n in z.namelist() if n.endswith(".md")]
        names.sort()
        for name in names:
            rel = name.split("/", 1)[1] if "/" in name else name
            if args.include and not any(rel.startswith(p) for p in args.include):
                continue
            if rel.startswith(".") or "/." in rel:
                continue
            if args.limit and len(docs) >= args.limit:
                break
            raw = z.read(name).decode("utf-8", "replace")
            for title, body, key in sections(rel, raw, args.pack_id, args.source, []):
                doc_id = f"{args.pack_id}/{key}"
                if doc_id in seen:
                    continue
                seen.add(doc_id)
                docs.append(
                    {
                        "id": doc_id,
                        "title": title,
                        "text": body,
                        "kind": "guide",
                        "source": args.source + "/blob/main/" + rel,
                        "version": args.version,
                        "tags": [args.pack_id, "docs"],
                    }
                )
    with open(out / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for d in docs:
            f.write(json.dumps(d, ensure_ascii=False) + "\n")
    manifest = {
        "id": args.pack_id,
        "title": args.title,
        "version": args.version,
        "source": args.source,
        "license": args.license,
        "kind": "download",
        "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "items": len(docs),
        "smoke": [],
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(f"wrote {len(docs)} docs, {(out / 'docs.jsonl').stat().st_size/1e6:.1f} MB -> {out}")


if __name__ == "__main__":
    main()
