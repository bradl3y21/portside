# Convert the generated Slint cat art into a JS global for the web shell.
#
#   python tools/cat_to_js.py
#
# Source: ui-web/cat-art.slint (written by
# raea/portside/projects/brand/tools/ascii_from_image.py). The .slint extension
# is only the generator's output format; the file holds the strings, not a UI.
# Output: ui-web/cat.js
#
# The art stays text. This only changes the container: a .slint string becomes
# a JS string, and the renderer becomes a <pre> in the webview.

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
SRC = ROOT / "ui-web" / "cat-art.slint"
OUT = ROOT / "ui-web" / "cat.js"

PATTERN = re.compile(r'out property <string> ([\w-]+): "((?:[^"\\]|\\.)*)";')

def main() -> int:
    if not SRC.exists():
        print(f"missing {SRC}", file=sys.stderr)
        return 1

    text = SRC.read_text(encoding="utf-8")
    variants = {
        name: bytes(body, "utf-8").decode("unicode_escape")
        for name, body in PATTERN.findall(text)
    }
    if not variants:
        print(f"no variants found in {SRC}", file=sys.stderr)
        return 1

    OUT.parent.mkdir(parents=True, exist_ok=True)
    body = json.dumps(variants, ensure_ascii=False, separators=(",", ":"))
    OUT.write_text(
        "// Generated from ui-web/cat-art.slint by tools/cat_to_js.py - do not hand-edit.\n"
        f"window.CAT = {body};\n",
        encoding="utf-8",
    )

    for name, art in variants.items():
        lines = art.splitlines()
        cols = max(len(line) for line in lines)
        print(f"{name:10s} {cols:3d} cols x {len(lines):3d} rows")
    print(f"wrote {OUT.relative_to(ROOT)}")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
