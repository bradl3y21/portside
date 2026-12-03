#!/usr/bin/env python3
"""Audit local documentation packs before publishing a knowledge hub.

Reads each pack's manifest.json, reports the upstream source and license, and
classifies packs that must not be redistributed. Generated packs are not part
of the client repository; this script is the publication gate for any external
knowledge-hub repository.

Usage:
    python tools/audit_packs.py
    python tools/audit_packs.py --format markdown
    python tools/audit_packs.py --format csv > pack-audit.csv
"""

import argparse
import csv
import json
import os
import sys
from collections import Counter

RESTRICTED_HINTS = (
    "personal-use",
    "do not redistribute",
    "not redistribut",
    "oracle java",
    "apple documentation",
)
LINK_ONLY_HINTS = ("link-only",)
VERIFY_HINTS = ("see source", "mixed")


def default_dir() -> str:
    base = os.environ.get("LOCALAPPDATA") or os.path.expanduser("~")
    return os.path.join(base, "llm-client", "docs")


def classify(license_text: str) -> str:
    lower = license_text.strip().lower()
    if any(hint in lower for hint in RESTRICTED_HINTS):
        return "RESTRICTED"
    if any(hint in lower for hint in LINK_ONLY_HINTS):
        return "LINK-ONLY"
    if not lower:
        return "MISSING"
    if any(hint in lower for hint in VERIFY_HINTS):
        return "VERIFY"
    return "OK"


def read_packs(base: str):
    rows = []
    for name in sorted(os.listdir(base)):
        directory = os.path.join(base, name)
        manifest_path = os.path.join(directory, "manifest.json")
        docs_path = os.path.join(directory, "docs.jsonl")
        if not os.path.isfile(manifest_path):
            continue
        try:
            manifest = json.load(open(manifest_path, encoding="utf-8"))
        except (OSError, ValueError) as error:
            rows.append(
                {
                    "status": "BROKEN",
                    "id": name,
                    "title": "",
                    "version": "",
                    "license": str(error),
                    "source": "",
                    "items": 0,
                    "mib": 0.0,
                }
            )
            continue
        size = os.path.getsize(docs_path) if os.path.isfile(docs_path) else 0
        license_text = str(manifest.get("license") or "").strip()
        rows.append(
            {
                "status": classify(license_text),
                "id": str(manifest.get("id") or name),
                "title": str(manifest.get("title") or ""),
                "version": str(manifest.get("version") or ""),
                "license": license_text,
                "source": str(manifest.get("source") or ""),
                "items": manifest.get("items") or 0,
                "mib": round(size / (1024 * 1024), 1),
            }
        )
    return rows


def print_csv(rows):
    writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0].keys()))
    writer.writeheader()
    writer.writerows(rows)


def print_markdown(rows):
    print("| Status | Pack | Version | License | Source | Items | MiB |")
    print("| --- | --- | --- | --- | --- | ---: | ---: |")
    for row in rows:
        license_text = row["license"].replace("|", "\\|")
        source = row["source"].replace("|", "\\|")
        print(
            f"| {row['status']} | `{row['id']}` | {row['version']} | "
            f"{license_text} | {source} | {row['items']} | {row['mib']} |"
        )


def print_table(rows):
    for row in rows:
        print(
            f"{row['status']:10} {row['id']:24} {row['mib']:6.1f} MiB  "
            f"{row['license']}"
        )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dir", default=default_dir(), help="pack store")
    parser.add_argument(
        "--format",
        choices=("table", "markdown", "csv"),
        default="table",
        help="output format",
    )
    parser.add_argument(
        "--fail-on-restricted",
        action="store_true",
        help="exit 1 when a restricted or broken pack is present",
    )
    args = parser.parse_args()
    if not os.path.isdir(args.dir):
        print(f"pack store not found: {args.dir}", file=sys.stderr)
        return 2
    rows = read_packs(args.dir)
    if not rows:
        print(f"no packs found under {args.dir}", file=sys.stderr)
        return 2
    if args.format == "csv":
        print_csv(rows)
    elif args.format == "markdown":
        print_markdown(rows)
    else:
        print_table(rows)
    counts = Counter(row["status"] for row in rows)
    print("\nsummary: " + ", ".join(f"{k}={v}" for k, v in sorted(counts.items())))
    if args.fail_on_restricted and any(
        row["status"] in ("RESTRICTED", "BROKEN") for row in rows
    ):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
