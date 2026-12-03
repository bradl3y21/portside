"""A small, dependency-free context management/storage engine.

All code lives in this single file. Uses only the Python standard library.
Python 3.10+.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import threading
from dataclasses import dataclass, asdict


def token_estimate(text: str) -> int:
    """Cheap deterministic estimate: at least 1, roughly ``ceil(len(text) / 4)``."""
    return max(1, math.ceil(len(text) / 4))


class BlobStore:
    """Store arbitrary bytes keyed by their lowercase hex SHA-256 digest."""

    def __init__(self, root: str) -> None:
        self.root = root
        os.makedirs(root, exist_ok=True)

    def _path(self, digest: str) -> str:
        if len(digest) != 64 or any(ch not in "0123456789abcdef" for ch in digest):
            raise ValueError("invalid sha256 digest")
        return os.path.join(self.root, digest)

    def put(self, data: bytes) -> str:
        digest = hashlib.sha256(data).hexdigest()
        path = self._path(digest)
        if not os.path.exists(path):
            tmp = os.path.join(self.root, f".{digest}.tmp")
            with open(tmp, "wb") as fh:
                fh.write(data)
            os.replace(tmp, path)
        return digest

    def get(self, digest: str) -> bytes:
        path = self._path(digest)
        if not os.path.exists(path):
            raise KeyError(digest)
        with open(path, "rb") as fh:
            return fh.read()

    def has(self, digest: str) -> bool:
        try:
            return os.path.exists(self._path(digest))
        except ValueError:
            return False

    def size(self, digest: str) -> int:
        path = self._path(digest)
        if not os.path.exists(path):
            raise KeyError(digest)
        return os.path.getsize(path)


@dataclass
class ContextItem:
    id: str
    role: str
    text: str
    importance: int = 0
    tags: tuple = ()
    created: int = 0
    tokens: int = 0

    def __post_init__(self) -> None:
        if not self.tags:
            self.tags = ()
        if self.tokens == 0:
            self.tokens = token_estimate(self.text)


@dataclass
class TeamBoardEntry:
    task: str
    owner: str
    phase: str
    summary: str
    files: tuple = ()
    evidence: tuple = ()
    created: int = 0


def _query_score(item, query):
    """Relevance of an item to a query string.

    Counts query words that appear in ``item.text`` (word overlap) plus query
    words that match one of ``item.tags``. This lets a query such as ``"ui"``
    rank a tagged item above a higher-importance item whose text lacks the term.
    """
    if not query:
        return 0
    text_words = set(item.text.lower().split())
    query_words = query.lower().split()
    item_tags = {str(t).lower() for t in item.tags}
    return (
        sum(1 for w in query_words if w in text_words)
        + sum(1 for w in query_words if w in item_tags)
    )


def _tag_score(item, wanted_tags):
    """Number of ``item.tags`` that match the wanted tag set."""
    if not wanted_tags:
        return 0
    item_tags = set(item.tags)
    return sum(1 for t in wanted_tags if t in item_tags)


def select_context(items, max_tokens, pinned_ids=(), query="", wanted_tags=()):
    """Choose a subset of ``items`` for a model request.

    Never exceeds ``max_tokens``; pinned items first; then relevance (query word
    overlap and tag matches) when ``query``/``wanted_tags`` are provided, then
    highest importance, newest ``created``, stable input order; dedupe identical
    ``text``; return in original input order.
    """
    indexed = list(enumerate(items))
    query = query or ""
    wanted_tags = tuple(wanted_tags)

    def sort_key(entry):
        _idx, item = entry
        relevance = _query_score(item, query) + _tag_score(item, wanted_tags)
        return (-relevance, -item.importance, item.created, _idx)

    # Pinned items first (in input order), then the rest by relevance/importance.
    # Combine so pinned items keep their original input order while the remaining
    # pass still runs in sorted order.
    ordered = sorted(indexed, key=sort_key)
    pinned = [e for e in ordered if e[1].id in pinned_ids]
    rest = [e for e in ordered if e[1].id not in pinned_ids]
    ordered = pinned + rest

    chosen = []
    seen_texts = set()
    used = 0

    # Pinned first (in input order).
    for idx, item in ordered:
        if item.id not in pinned_ids:
            continue
        if (
            item.tokens <= max_tokens
            and used + item.tokens <= max_tokens
            and item.text not in seen_texts
        ):
            chosen.append((idx, item))
            seen_texts.add(item.text)
            used += item.tokens

    # Remaining candidates by relevance/importance order (pinned already taken).
    for idx, item in ordered:
        if item.id in pinned_ids:
            continue
        if item.tokens > max_tokens:
            # Single item larger than budget: skip.
            continue
        if item.text in seen_texts:
            continue
        if used + item.tokens <= max_tokens:
            chosen.append((idx, item))
            seen_texts.add(item.text)
            used += item.tokens

    # Re-sort pinned items to original input order relative to the rest.
    chosen.sort(key=lambda e: e[0])
    return [item for _idx, item in chosen]


def render_board(entries, task=None, dependencies=(), task_files=(), max_tokens=240) -> str:
    """Render a compact shared board for one task prompt."""
    if not entries:
        return "(no board context)"

    dep_set = set(dependencies)
    explicit_files = set(task_files)
    derived_files = set()
    for e in entries:
        if e.task == task:
            derived_files.update(e.files)
    task_files = set(explicit_files) | derived_files

    def sort_key(entry):
        if entry.task in dep_set:
            priority = 0
        elif any(f in task_files for f in entry.files):
            priority = 1
        else:
            priority = 2
        return (priority, -entry.created)

    ordered = sorted(entries, key=sort_key)

    blocks = []
    used_tokens = 0
    seen_summaries = set()

    for entry in ordered:
        if entry.summary in seen_summaries:
            continue
        block = f"## {entry.task} ({entry.owner}, {entry.phase})\n{entry.summary}"
        if entry.files:
            block += f"\nfiles: {', '.join(entry.files)}"
        block_tokens = token_estimate(block)
        if used_tokens + block_tokens > max_tokens:
            continue
        seen_summaries.add(entry.summary)
        blocks.append(block)
        used_tokens += block_tokens

    if not blocks:
        return "(no board context)"
    joined = "\n\n".join(blocks)
    while blocks and token_estimate(joined) > max_tokens:
        blocks.pop()
        joined = "\n\n".join(blocks)
    if not blocks:
        return "(no board context)"
    return joined


class ContextStore:
    """Persist context items and board entries as JSON Lines.

    Item text and board summaries are stored as blobs keyed by their SHA-256
    digest; the JSONL records carry ``text_hash`` / ``summary_hash`` instead of
    the full text. Old records with inline ``text`` / ``summary`` still load.
    """

    def __init__(self, root: str) -> None:
        self.root = root
        self.items_path = os.path.join(root, "items.jsonl")
        self.board_path = os.path.join(root, "board.jsonl")
        self.blobs = BlobStore(os.path.join(root, "blobs"))
        self._lock = threading.Lock()
        os.makedirs(root, exist_ok=True)

    @staticmethod
    def _digest(text: str) -> str:
        return hashlib.sha256(text.encode("utf-8")).hexdigest()

    def append_item(self, item) -> None:
        with self._lock:
            digest = self.blobs.put(item.text.encode("utf-8"))
            record = asdict(item)
            record["text_hash"] = digest
            record.pop("text", None)
            with open(self.items_path, "a") as fh:
                fh.write(json.dumps(record) + "\n")

    def append_board(self, entry) -> None:
        with self._lock:
            digest = self.blobs.put(entry.summary.encode("utf-8"))
            record = asdict(entry)
            record["summary_hash"] = digest
            record.pop("summary", None)
            with open(self.board_path, "a") as fh:
                fh.write(json.dumps(record) + "\n")

    def load_items(self):
        items = []
        if not os.path.exists(self.items_path):
            return items
        with open(self.items_path) as fh:
            for line in fh:
                line = line.strip()
                if not line:
                    continue
                try:
                    data = json.loads(line)
                    text = self._load_blob_text(data)
                    items.append(
                        ContextItem(
                            id=data["id"],
                            role=data["role"],
                            text=text,
                            importance=data.get("importance", 0),
                            tags=tuple(data.get("tags", ())),
                            created=data.get("created", 0),
                            tokens=data.get("tokens", 0),
                        )
                    )
                except (json.JSONDecodeError, KeyError, TypeError):
                    continue
        return items

    def load_board(self):
        entries = []
        if not os.path.exists(self.board_path):
            return entries
        with open(self.board_path) as fh:
            for line in fh:
                line = line.strip()
                if not line:
                    continue
                try:
                    data = json.loads(line)
                    summary = self._load_blob_summary(data)
                    entries.append(
                        TeamBoardEntry(
                            task=data["task"],
                            owner=data["owner"],
                            phase=data["phase"],
                            summary=summary,
                            files=tuple(data.get("files", ())),
                            evidence=tuple(data.get("evidence", ())),
                            created=data.get("created", 0),
                        )
                    )
                except (json.JSONDecodeError, KeyError, TypeError):
                    continue
        return entries

    def _load_blob_text(self, data: dict) -> str:
        """Rehydrate item text from a blob, falling back to inline ``text``."""
        digest = data.get("text_hash")
        if digest:
            try:
                return self.blobs.get(digest).decode("utf-8")
            except (KeyError, ValueError):
                pass
        return data.get("text", "")

    def _load_blob_summary(self, data: dict) -> str:
        """Rehydrate board summary from a blob, falling back to inline ``summary``."""
        digest = data.get("summary_hash")
        if digest:
            try:
                return self.blobs.get(digest).decode("utf-8")
            except (KeyError, ValueError):
                pass
        return data.get("summary", "")

    def _referenced_hashes(self):
        referenced = set()
        if os.path.exists(self.items_path):
            with open(self.items_path) as fh:
                for line in fh:
                    line = line.strip()
                    if not line:
                        continue
                    try:
                        data = json.loads(line)
                    except json.JSONDecodeError:
                        continue
                    if data.get("text_hash"):
                        referenced.add(data["text_hash"])
        if os.path.exists(self.board_path):
            with open(self.board_path) as fh:
                for line in fh:
                    line = line.strip()
                    if not line:
                        continue
                    try:
                        data = json.loads(line)
                    except json.JSONDecodeError:
                        continue
                    if data.get("summary_hash"):
                        referenced.add(data["summary_hash"])
        return referenced

    def gc(self) -> int:
        """Remove blobs not referenced by any item or board entry.

        Returns the number of blob files removed.
        """
        referenced = self._referenced_hashes()
        removed = 0
        blob_dir = self.blobs.root
        if not os.path.isdir(blob_dir):
            return removed
        for name in os.listdir(blob_dir):
            if name.startswith("."):
                continue
            path = os.path.join(blob_dir, name)
            if not os.path.isfile(path):
                continue
            if name not in referenced:
                os.remove(path)
                removed += 1
        return removed

    def compact_items(self) -> int:
        items = self.load_items()
        best = {}
        for item in items:
            if item.text not in best:
                best[item.text] = item
            else:
                if item.created > best[item.text].created:
                    best[item.text] = item
        removed = len(items) - len(best)
        kept = sorted(best.values(), key=lambda i: i.id)
        tmp = self.items_path + ".tmp"
        with open(tmp, "w") as fh:
            for item in kept:
                digest = self.blobs.put(item.text.encode("utf-8"))
                record = asdict(item)
                record["text_hash"] = digest
                record.pop("text", None)
                fh.write(json.dumps(record) + "\n")
        os.replace(tmp, self.items_path)
        return removed

    def stats(self) -> dict:
        items_bytes = os.path.getsize(self.items_path) if os.path.exists(self.items_path) else 0
        board_bytes = os.path.getsize(self.board_path) if os.path.exists(self.board_path) else 0
        blob_bytes = 0
        blob_dir = self.blobs.root
        if os.path.isdir(blob_dir):
            for name in os.listdir(blob_dir):
                path = os.path.join(blob_dir, name)
                if os.path.isfile(path) and not name.startswith("."):
                    blob_bytes += os.path.getsize(path)
        return {
            "items": len(self.load_items()),
            "board": len(self.load_board()),
            "bytes": items_bytes + board_bytes,
            "blob_bytes": blob_bytes,
        }


def summarize_text(text: str, max_chars: int = 240) -> str:
    """Deterministic extractive summary: first non-empty lines/headings trimmed
    to ``max_chars``, ending with ``...`` when shortened."""
    lines = text.splitlines()
    collected = []
    for line in lines:
        stripped = line.strip()
        if not stripped:
            continue
        collected.append(stripped)

    if not collected:
        return ""

    result = ""
    for line in collected:
        if len(result) + len(line) > max_chars:
            # This line (and any following) don't fit: mark truncation.
            if result:
                prefix = result[: max_chars - 3]
                return prefix + "..."
            # Even the first line doesn't fit.
            if max_chars > 3:
                return collected[0][: max_chars - 3] + "..."
            return collected[0][:max_chars]

        result = line if not result else result + "\n" + line

    if len(result) <= max_chars:
        return result

    # Shorten: take a prefix and mark truncation.
    prefix = result[: max_chars - 3]
    return prefix + "..."
