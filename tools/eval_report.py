#!/usr/bin/env python3
"""Summarise Portside chat files for a model-quality run.

This is a measurement tool, not a runner. Run a task in the app, then point
this at the saved chat JSON (or a chats directory) and compare runs on turns,
tool calls, gate results, errors and approximate tokens.
"""

import argparse
import json
import sys
from pathlib import Path


def summarise(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8-sig"))
    msgs = data.get("msgs") or []
    call_names = {}
    for msg in msgs:
        for call in msg.get("tool_calls") or []:
            cid = call.get("id")
            name = (call.get("function") or {}).get("name")
            if cid and name:
                call_names[cid] = name

    tool_counts = {}
    gates = []
    errors = 0
    chars = 0
    for msg in msgs:
        content = msg.get("content") or ""
        chars += len(content)
        for call in msg.get("tool_calls") or []:
            chars += len(((call.get("function") or {}).get("arguments") or ""))
        if msg.get("role") != "tool":
            continue
        name = call_names.get(msg.get("tool_call_id"), "")
        if name:
            tool_counts[name] = tool_counts.get(name, 0) + 1
        if name == "run_gate":
            first = content.splitlines()[0] if content.splitlines() else "GATE ?"
            gates.append(first)
        elif (
            "Traceback (most recent call last)" in content
            or content.startswith("failed")
            or " failed:" in content
        ):
            errors += 1

    return {
        "file": str(path),
        "title": data.get("title") or "new chat",
        "updated": data.get("updated") or 0,
        "user_turns": sum(
            1 for m in msgs if m.get("role") == "user" and not m.get("context")
        ),
        "assistant_turns": sum(1 for m in msgs if m.get("role") == "assistant"),
        "tool_calls": sum(tool_counts.values()),
        "tool_counts": tool_counts,
        "gates": gates,
        "last_gate": gates[-1] if gates else "",
        "errors": errors,
        "approx_tokens": chars // 4,
    }


def print_table(rows: list[dict]) -> None:
    headers = [
        "user",
        "assistant",
        "tools",
        "errors",
        "tokens~",
        "last gate",
        "title",
    ]
    print(
        f"{'user':>4} {'assistant':>9} {'tools':>5} {'errors':>6} "
        f"{'tokens~':>8}  {'last gate':<20} title"
    )
    for row in rows:
        print(
            f"{row['user_turns']:>4} {row['assistant_turns']:>9} "
            f"{row['tool_calls']:>5} {row['errors']:>6} "
            f"{row['approx_tokens']:>8}  {row['last_gate'][:20]:<20} "
            f"{row['title'][:52]}"
        )
        if row["tool_counts"]:
            counts = ", ".join(
                f"{name}:{count}"
                for name, count in sorted(
                    row["tool_counts"].items(), key=lambda item: -item[1]
                )
            )
            print(f"     tools: {counts}")
        if len(row["gates"]) > 1:
            print(f"     gates: {' | '.join(row['gates'])}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="*", type=Path, help="chat JSON files")
    parser.add_argument("--dir", type=Path, help="a chats directory")
    parser.add_argument("--json", action="store_true", help="emit JSON")
    args = parser.parse_args()

    paths = list(args.files)
    if args.dir:
        paths.extend(sorted(args.dir.glob("*.json")))
    if not paths:
        parser.error("give chat JSON files or --dir")

    rows = []
    for path in paths:
        try:
            rows.append(summarise(path))
        except Exception as exc:  # noqa: BLE001 - a bad file should not stop the rest
            print(f"{path}: {exc}", file=sys.stderr)

    if args.json:
        print(json.dumps(rows, indent=2))
    else:
        print_table(rows)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
