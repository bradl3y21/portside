#!/usr/bin/env python3
"""Create the MATLAB link-only pack (MathWorks docs are not redistributable)."""
import datetime as dt
import json
import os
from pathlib import Path

root = Path(os.environ.get("LOCALAPPDATA", ".")) / "llm-client" / "docs" / "matlab-links"
root.mkdir(parents=True, exist_ok=True)
docs = [
    {
        "id": "matlab-links/language",
        "title": "MATLAB Language Fundamentals",
        "text": "Official MATLAB documentation. MATLAB is proprietary; the hub stores only metadata and links. Use installed MATLAB help or the MathWorks site. GNU Octave (pack: octave) is an open, MATLAB-compatible reference for language syntax and many functions.",
        "kind": "link",
        "source": "https://www.mathworks.com/help/matlab/language-fundamentals.html",
        "version": "current",
        "tags": ["matlab", "mathworks", "link"],
    },
    {
        "id": "matlab-links/function-list",
        "title": "MATLAB Function Reference",
        "text": "Official MATLAB function reference. Link-only because MathWorks documentation is not redistributable. https://www.mathworks.com/help/matlab/functionlist.html",
        "kind": "link",
        "source": "https://www.mathworks.com/help/matlab/functionlist.html",
        "version": "current",
        "tags": ["matlab", "api", "link"],
    },
    {
        "id": "matlab-links/octave",
        "title": "GNU Octave (open MATLAB-compatible reference)",
        "text": "The installed octave pack contains the full GNU Octave manual, which documents MATLAB-compatible syntax and many functions. Use docs_search with scope octave for concrete syntax.",
        "kind": "guide",
        "source": "https://docs.octave.org/latest/",
        "version": "current",
        "tags": ["matlab", "octave", "guide"],
    },
]
with open(root / "docs.jsonl", "w", encoding="utf-8", newline="\n") as f:
    for d in docs:
        f.write(json.dumps(d, ensure_ascii=False) + "\n")
manifest = {
    "id": "matlab-links",
    "title": "MATLAB documentation (link-only)",
    "version": "current",
    "source": "https://www.mathworks.com/help/matlab/",
    "license": "MathWorks; link-only, not redistributed",
    "kind": "link",
    "updated": dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "items": len(docs),
    "smoke": ["MATLAB", "Octave"],
}
(root / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
print(root)
