import json
import math
import os
import tempfile
import unittest

from context_engine import (
    BlobStore,
    ContextItem,
    ContextStore,
    TeamBoardEntry,
    render_board,
    select_context,
    summarize_text,
    token_estimate,
)


class TokenTests(unittest.TestCase):
    def test_estimate_is_at_least_one_and_roughly_quarter_length(self):
        self.assertEqual(token_estimate(""), 1)
        self.assertEqual(token_estimate("abcd"), 1)
        self.assertEqual(token_estimate("a" * 400), 100)
        self.assertGreaterEqual(token_estimate("hello world"), 1)


class BlobTests(unittest.TestCase):
    def test_same_bytes_are_stored_once(self):
        with tempfile.TemporaryDirectory() as root:
            store = BlobStore(root)
            a = store.put(b"hello context")
            b = store.put(b"hello context")
            self.assertEqual(a, b)
            self.assertEqual(store.get(a), b"hello context")
            self.assertTrue(store.has(a))
            self.assertEqual(store.size(a), len(b"hello context"))
            files = [p for p in os.listdir(root) if os.path.isfile(os.path.join(root, p))]
            self.assertEqual(len(files), 1)

    def test_missing_blob_raises_key_error(self):
        with tempfile.TemporaryDirectory() as root:
            with self.assertRaises(KeyError):
                BlobStore(root).get("0" * 64)

    def test_invalid_digest_is_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            store = BlobStore(root)
            self.assertFalse(store.has("../escape"))
            with self.assertRaises(ValueError):
                store.get("../escape")


class SelectionTests(unittest.TestCase):
    def items(self):
        return [
            ContextItem("a", "user", "alpha", importance=1, created=1),
            ContextItem("b", "tool", "bravo", importance=9, created=2),
            ContextItem("c", "assistant", "charlie", importance=5, created=3),
            ContextItem("d", "tool", "delta", importance=9, created=9),
        ]

    def test_budget_and_importance(self):
        chosen = select_context(self.items(), 4)
        self.assertLessEqual(sum(i.tokens for i in chosen), 4)
        self.assertEqual([i.id for i in chosen], ["b", "d"])

    def test_pinned_first_and_dedupe_text(self):
        items = self.items() + [ContextItem("e", "tool", "alpha", importance=0, created=99)]
        chosen = select_context(items, 4, pinned_ids=("a",))
        ids = [i.id for i in chosen]
        self.assertIn("a", ids)
        self.assertEqual(ids.count("a"), 1)
        self.assertNotIn("e", ids)
        self.assertEqual(ids, ["a", "b"])

    def test_multiple_pinned_items_still_respect_the_budget(self):
        items = [
            ContextItem("a", "user", "aaaa", importance=0, created=1),
            ContextItem("b", "user", "bbbb", importance=0, created=2),
        ]
        chosen = select_context(items, 1, pinned_ids=("a", "b"))
        self.assertEqual(len(chosen), 1)
        self.assertLessEqual(sum(item.tokens for item in chosen), 1)

    def test_order_is_original_input_order(self):
        chosen = select_context(self.items(), 20)
        self.assertEqual([i.id for i in chosen], ["a", "b", "c", "d"])


class BoardTests(unittest.TestCase):
    def test_dependencies_come_before_recent_entries(self):
        entries = [
            TeamBoardEntry("r1", "architect", "research", "old plan", created=1),
            TeamBoardEntry("w1", "builder", "implement", "new work", created=9),
        ]
        text = render_board(entries, task="w2", dependencies=("r1",), max_tokens=40)
        self.assertLess(text.index("old plan"), text.index("new work"))

    def test_board_respects_budget_and_dedupes(self):
        entries = [
            TeamBoardEntry("a", "x", "implement", "same", created=1),
            TeamBoardEntry("b", "y", "implement", "same", created=2),
            TeamBoardEntry("c", "z", "review", "other", created=3),
        ]
        text = render_board(entries, max_tokens=12)
        self.assertLessEqual(token_estimate(text), 12)
        self.assertEqual(text.count("same"), 1)

    def test_empty_board(self):
        self.assertEqual(render_board([]), "(no board context)")

    def test_newest_first_within_the_same_priority(self):
        entries = [
            TeamBoardEntry("old", "a", "research", "old", created=1),
            TeamBoardEntry("new", "b", "research", "new", created=9),
        ]
        text = render_board(entries, max_tokens=50)
        self.assertLess(text.index("new"), text.index("old"))

    def test_rendered_text_stays_within_budget_including_separators(self):
        entries = [
            TeamBoardEntry(f"t{i}", "a", "research", "a", created=i)
            for i in range(10)
        ]
        text = render_board(entries, max_tokens=40)
        self.assertLessEqual(token_estimate(text), 40)


class StoreTests(unittest.TestCase):
    def test_round_trip_and_compact(self):
        with tempfile.TemporaryDirectory() as root:
            store = ContextStore(root)
            store.append_item(ContextItem("a", "user", "one", created=1))
            store.append_item(ContextItem("b", "user", "one", created=2))
            store.append_item(ContextItem("c", "user", "two", created=3))
            store.append_board(TeamBoardEntry("t1", "builder", "implement", "work"))
            self.assertEqual(len(store.load_items()), 3)
            self.assertEqual(len(store.load_board()), 1)
            removed = store.compact_items()
            self.assertEqual(removed, 1)
            items = store.load_items()
            self.assertEqual(len(items), 2)
            self.assertEqual({i.text for i in items}, {"one", "two"})
            newest = next(i for i in items if i.text == "one")
            self.assertEqual(newest.created, 2)
            stats = store.stats()
            self.assertEqual(stats["items"], 2)
            self.assertEqual(stats["board"], 1)
            self.assertGreater(stats["bytes"], 0)


class SummaryTests(unittest.TestCase):
    def test_summary_keeps_the_first_lines_and_marks_truncation(self):
        text = "\n\n# Heading\n\nbody " + "x" * 400
        out = summarize_text(text, 40)
        self.assertIn("# Heading", out)
        self.assertLessEqual(len(out), 43)
        self.assertTrue(out.endswith("..."))

    def test_long_first_line_is_marked_truncated(self):
        out = summarize_text("z" * 100, 20)
        self.assertTrue(out.endswith("..."))
        self.assertLessEqual(len(out), 20)


if __name__ == "__main__":
    unittest.main()
