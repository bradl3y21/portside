import os
import tempfile
import threading
import unittest

from context_engine import (
    ContextItem,
    ContextStore,
    TeamBoardEntry,
    render_board,
    select_context,
)


class BlobStorageTests(unittest.TestCase):
    def test_store_writes_hashes_and_rehydrates(self):
        with tempfile.TemporaryDirectory() as root:
            store = ContextStore(root)
            store.append_item(ContextItem("a", "user", "shared text", created=1))
            store.append_item(ContextItem("b", "user", "shared text", created=2))
            raw = open(os.path.join(root, "items.jsonl"), encoding="utf-8").read()
            self.assertNotIn("shared text", raw)
            self.assertIn("text_hash", raw)
            items = store.load_items()
            self.assertEqual([item.text for item in items], ["shared text", "shared text"])
            blob_files = [
                path
                for path in os.listdir(os.path.join(root, "blobs"))
                if os.path.isfile(os.path.join(root, "blobs", path))
            ]
            self.assertEqual(len(blob_files), 1)

    def test_gc_removes_only_unreferenced_blobs(self):
        with tempfile.TemporaryDirectory() as root:
            store = ContextStore(root)
            store.append_item(ContextItem("a", "user", "kept text", created=1))
            orphan = store.blobs.put(b"orphan bytes")
            removed = store.gc()
            self.assertGreaterEqual(removed, 1)
            self.assertFalse(store.blobs.has(orphan))
            self.assertEqual(len(store.load_items()), 1)
            self.assertIn("blob_bytes", store.stats())

    def test_inline_old_records_still_load(self):
        with tempfile.TemporaryDirectory() as root:
            store = ContextStore(root)
            with open(os.path.join(root, "items.jsonl"), "w", encoding="utf-8") as fh:
                fh.write('{"id":"old","role":"user","text":"legacy text","created":1}\n')
            items = store.load_items()
            self.assertEqual(len(items), 1)
            self.assertEqual(items[0].text, "legacy text")


class ConcurrentAppendTests(unittest.TestCase):
    def test_concurrent_appends_remain_valid(self):
        with tempfile.TemporaryDirectory() as root:
            store = ContextStore(root)

            def work(n):
                for i in range(20):
                    store.append_item(
                        ContextItem(f"{n}-{i}", "user", f"text {n} {i}", created=i)
                    )

            threads = [threading.Thread(target=work, args=(n,)) for n in range(4)]
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join()
            self.assertEqual(len(store.load_items()), 80)


class RelevanceTests(unittest.TestCase):
    def items(self):
        return [
            ContextItem("a", "tool", "alpha", importance=9, tags=("db",), created=1),
            ContextItem("b", "tool", "beta", importance=0, tags=("ui",), created=2),
        ]

    def test_query_can_outrank_importance(self):
        chosen = select_context(self.items(), 2, query="ui")
        self.assertEqual([item.id for item in chosen], ["b"])

    def test_tags_can_outrank_importance(self):
        chosen = select_context(self.items(), 2, wanted_tags=("db",))
        self.assertEqual([item.id for item in chosen], ["a"])

    def test_explicit_task_files_drive_board_relevance(self):
        entries = [
            TeamBoardEntry("a", "x", "implement", "alpha", files=("app.js",), created=1),
            TeamBoardEntry("b", "y", "implement", "beta", files=("other.js",), created=9),
        ]
        text = render_board(
            entries, task="current", task_files=("app.js",), max_tokens=50
        )
        self.assertLess(text.index("alpha"), text.index("beta"))


if __name__ == "__main__":
    unittest.main()
