#!/usr/bin/env python3
"""Generate a small pack from Blender's installed Python modules.

The official API bundle does not document internal helpers such as
bpy_extras.keyconfig_utils.addon_keymap_register. This pack indexes the
installed source for those modules and splits at top-level defs/classes.
"""
import datetime as dt
import json
import os
import re
from pathlib import Path

BLENDER = Path(
    r"C:\Program Files\Blender Foundation\Blender 5.2\5.2\scripts\modules"
)
OUT = Path(os.environ.get("LOCALAPPDATA", ".")) / "llm-client" / "docs" / "blender-modules-5.2"

TARGETS = [
    "bpy_extras",
    "bl_keymap_utils",
    "bpy",
    "bpy_types.py",
    "bpy_restrict_state.py",
    "bpy_utils.py",
    "bl_math.py",
]

DEF = re.compile(r"^(?:async\s+)?def\s+([A-Za-z_]\w*)|^class\s+([A-Za-z_]\w*)")


def chunks(rel, text):
    lines = text.splitlines()
    starts = []
    for i, line in enumerate(lines):
        m = DEF.match(line)
        if m:
            name = m.group(1) or m.group(2)
            start = i
            # include immediately preceding decorators
            j = i - 1
            while j >= 0 and lines[j].lstrip().startswith("@"):
                start = j
                j -= 1
            starts.append((start, name))
    if not starts:
        return []
    out = []
    for idx, (start, name) in enumerate(starts):
        end = starts[idx + 1][0] if idx + 1 < len(starts) else len(lines)
        body = "\n".join(lines[start:end]).strip()
        if len(body) < 20:
            continue
        out.append(
            {
                "id": f"blender-modules-5.2/{rel}#{name}",
                "title": f"{name} ({rel})",
                "text": body,
                "kind": "function" if not body.lstrip().startswith("class ") else "class",
                "source": f"{BLENDER / rel}:{start + 1}",
                "version": "5.2.2",
                "tags": ["blender", "python", "module", rel],
            }
        )
    return out


def main():
    if not BLENDER.exists():
        raise SystemExit(f"Blender modules not found: {BLENDER}")
    docs = []
    for target in TARGETS:
        path = BLENDER / target
        if path.is_dir():
            files = sorted(path.rglob("*.py"))
        elif path.is_file():
            files = [path]
        else:
            continue
        for file in files:
            if "__pycache__" in file.parts:
                continue
            rel = file.relative_to(BLENDER).as_posix()
            text = file.read_text(encoding="utf-8", errors="replace")
            header = f"{rel}\n\n" + "\n".join(text.splitlines()[:40])
            docs.append(
                {
                    "id": f"blender-modules-5.2/{rel}",
                    "title": rel,
                    "text": header,
                    "kind": "module",
                    "source": str(file),
                    "version": "5.2.2",
                    "tags": ["blender", "python", "module", rel],
                }
            )
            docs.extend(chunks(rel, text))

    OUT.mkdir(parents=True, exist_ok=True)
    with open(OUT / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for d in docs:
            f.write(json.dumps(d, ensure_ascii=False) + "\n")
    manifest = {
        "id": "blender-modules-5.2",
        "title": "Blender 5.2 installed Python modules",
        "version": "5.2.2",
        "source": str(BLENDER),
        "license": "Blender source (GPL); local use",
        "kind": "generate",
        "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "items": len(docs),
        "smoke": ["addon_keymap_register", "WorkSpaceTool", "register_tool"],
    }
    (OUT / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(f"wrote {len(docs)} docs to {OUT}")
    print(f"size: {(OUT / 'docs.jsonl').stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
