#!/usr/bin/env python3
"""Merge several Portside packs into one pack."""
import argparse
import datetime as dt
import json
import os
import shutil
from pathlib import Path


def read_manifest(path):
    return json.loads((path / "manifest.json").read_text(encoding="utf-8-sig"))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--title", required=True)
    ap.add_argument("--packs", nargs="+", required=True)
    ap.add_argument("--version", default="current")
    ap.add_argument("--remove", action="store_true")
    args = ap.parse_args()
    root = Path(os.environ.get("LOCALAPPDATA", ".")) / "llm-client" / "docs"
    out = root / args.out
    out.mkdir(parents=True, exist_ok=True)
    sources = []
    total = 0
    with open(out / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for name in args.packs:
            src = root / name
            if not src.exists():
                print(f"skip missing {src}")
                continue
            m = read_manifest(src)
            sources.append({"id": m.get("id", name), "title": m.get("title", name), "version": m.get("version", "")})
            for line in (src / "docs.jsonl").read_text(encoding="utf-8").splitlines():
                if line.strip():
                    f.write(line + "\n")
                    total += 1
    manifest = {
        "id": args.out,
        "title": args.title,
        "version": args.version,
        "source": "multiple; see sources",
        "license": "mixed; see each source pack",
        "kind": "download",
        "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "items": total,
        "sources": sources,
        "smoke": ["OWASP", "WCAG", "performance budget"],
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(f"merged {len(sources)} packs, {total} docs, {(out / 'docs.jsonl').stat().st_size/1e6:.1f} MB -> {out}")
    if args.remove:
        for name in args.packs:
            shutil.rmtree(root / name, ignore_errors=True)


if __name__ == "__main__":
    main()
