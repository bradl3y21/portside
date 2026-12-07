#!/usr/bin/env python3
"""Import a local project's Markdown docs into a Portside docs pack.

Unlike import_markdown_docs.py, which reads a downloaded zip, this reads a
directory in place: the project's own docs. Source paths point at the real
files, so docs_read provenance opens the working copy, not a mirror.
"""
import argparse
import datetime as dt
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_markdown_docs import sections  # noqa: E402


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dir", required=True, help="folder of .md files")
    ap.add_argument("--pack-id", required=True)
    ap.add_argument("--title", required=True)
    ap.add_argument("--version", default="working")
    ap.add_argument("--source", default="", help="defaults to the docs folder")
    ap.add_argument("--license", default="project-private")
    ap.add_argument("--out", default="")
    ap.add_argument("--exclude", action="append", default=[])
    ap.add_argument("--tag", action="append", default=[])
    ap.add_argument("--smoke", action="append", default=[])
    args = ap.parse_args()

    root = Path(args.dir).resolve()
    if not root.is_dir():
        raise SystemExit(f"not a folder: {root}")
    out = Path(
        args.out
        or os.path.join(os.environ.get("LOCALAPPDATA", "."), "llm-client", "docs", args.pack_id)
    )
    out.mkdir(parents=True, exist_ok=True)
    source_base = args.source or root.as_posix()

    files = sorted(p for p in root.rglob("*.md") if p.is_file())
    docs = []
    seen = set()
    for path in files:
        rel = path.relative_to(root).as_posix()
        if any(rel == e or rel.startswith(e.rstrip("/") + "/") for e in args.exclude):
            continue
        raw = path.read_text(encoding="utf-8", errors="replace")
        fragment = path.as_uri()
        for title, body, key in sections(rel, raw, args.pack_id, source_base, args.tag):
            doc_id = f"{args.pack_id}/{key}"
            if doc_id in seen:
                continue
            seen.add(doc_id)
            tags = [args.pack_id, "docs", "project", *args.tag]
            docs.append(
                {
                    "id": doc_id,
                    "title": title,
                    "text": body,
                    "kind": "project-doc",
                    "source": fragment + ("#" + key.split("#", 1)[1] if "#" in key else ""),
                    "version": args.version,
                    "tags": tags,
                }
            )

    with open(out / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for d in docs:
            f.write(json.dumps(d, ensure_ascii=False) + "\n")
    manifest = {
        "id": args.pack_id,
        "title": args.title,
        "version": args.version,
        "source": source_base,
        "license": args.license,
        "kind": "project-docs",
        "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "items": len(docs),
        "smoke": args.smoke,
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    size = (out / "docs.jsonl").stat().st_size
    print(f"wrote {len(docs)} docs from {len(files)} files, {size / 1e6:.2f} MB -> {out}")


if __name__ == "__main__":
    main()
