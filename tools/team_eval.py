#!/usr/bin/env python3
"""Run the Portside team harness against small fixture repos.

This is a harness eval, not a benchmark of a particular model. It compares the
durable team runner with the headless single-agent runner on the same fixtures,
using the same local server and the same gate.

Requirements:
  - a built llm-client binary
  - a healthy model server on --port

Example:
  python tools/team_eval.py --port 8081 --out tools/team_eval_results.json
  python tools/team_eval.py --tasks greet,config --baseline
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from dataclasses import dataclass, field


@dataclass
class Task:
    name: str
    goal: str
    files: dict[str, str]
    gate: str = "python -m unittest discover -v"
    preset: str = "project"
    timeout: int = 420
    extra_files: dict[str, str] = field(default_factory=dict)


def py_test(name: str, body: str) -> str:
    return f"import unittest\n\n{body}\n\n\nif __name__ == '__main__':\n    unittest.main()\n"


TASKS: list[Task] = [
    Task(
        "greet",
        "Fix hello.py so `python -m unittest discover -v` passes. The test file is read-only; do not edit tests.",
        {
            "hello.py": 'def greet(name):\n    return "Hello " + name\n',
            "test_hello.py": py_test(
                "test_hello",
                "from hello import greet\n\n\nclass GreetTests(unittest.TestCase):\n"
                "    def test_greet(self):\n"
                '        self.assertEqual(greet("Ada"), "Hello, Ada!")\n',
            ),
        },
    ),
    Task(
        "math",
        "Fix mathx.py so the test passes. Do not edit the test file.",
        {
            "mathx.py": "def add(a, b):\n    return a - b\n",
            "app.py": "from mathx import add\n\nprint(add(2, 3))\n",
            "test_mathx.py": py_test(
                "test_mathx",
                "from mathx import add\n\n\nclass MathTests(unittest.TestCase):\n"
                "    def test_add(self):\n"
                "        self.assertEqual(add(2, 3), 5)\n"
                "        self.assertEqual(add(-1, 1), 0)\n",
            ),
        },
    ),
    Task(
        "slug",
        "Implement textutil.slugify so the test passes. Tests are read-only.",
        {
            "textutil.py": "def slugify(text):\n    return text\n",
            "test_textutil.py": py_test(
                "test_textutil",
                "from textutil import slugify\n\n\nclass SlugTests(unittest.TestCase):\n"
                "    def test_slug(self):\n"
                '        self.assertEqual(slugify("Hello, World!"), "hello-world")\n'
                '        self.assertEqual(slugify("  A  B  "), "a-b")\n',
            ),
        },
    ),
    Task(
        "cli",
        "Fix app.py so `python app.py --name Ada` prints `Hello, Ada!` and the test passes.",
        {
            "app.py": (
                "import argparse\n\n"
                "parser = argparse.ArgumentParser()\n"
                'parser.add_argument("--name", required=True)\n'
                "args = parser.parse_args()\n"
                'print("Hello, world!")\n'
            ),
            "test_app.py": py_test(
                "test_app",
                "import subprocess, sys, unittest\n\n\nclass CliTests(unittest.TestCase):\n"
                "    def test_name(self):\n"
                '        out = subprocess.check_output([sys.executable, "app.py", "--name", "Ada"], text=True)\n'
                '        self.assertEqual(out.strip(), "Hello, Ada!")\n',
            ),
        },
    ),
    Task(
        "config",
        "Set the port in config.json to 8080. Do not change the test.",
        {
            "config.json": '{\n  "port": 9999,\n  "host": "127.0.0.1"\n}\n',
            "test_config.py": py_test(
                "test_config",
                "import json, unittest\n\n\nclass ConfigTests(unittest.TestCase):\n"
                "    def test_port(self):\n"
                '        with open("config.json", encoding="utf-8") as fh:\n'
                "            cfg = json.load(fh)\n"
                "        self.assertEqual(cfg['port'], 8080)\n"
                "        self.assertEqual(cfg['host'], '127.0.0.1')\n",
            ),
        },
    ),
    Task(
        "models",
        "Fix models.py and service.py so the test passes. Tests are read-only.",
        {
            "models.py": (
                "from dataclasses import dataclass\n\n\n"
                "@dataclass\nclass User:\n    name: str\n    email: str\n"
            ),
            "service.py": "from models import User\n\n\ndef active_users(users):\n    return [u.name for u in users if u.active]\n",
            "test_service.py": py_test(
                "test_service",
                "from models import User\nfrom service import active_users\n\n\nclass ServiceTests(unittest.TestCase):\n"
                "    def test_active(self):\n"
                "        users = [User('a', 'a@x', True), User('b', 'b@x', False)]\n"
                "        self.assertEqual(active_users(users), ['a'])\n",
            ),
        },
    ),
    Task(
        "docs",
        "Add a `## Usage` section to README.md containing the command `python app.py`. Do not edit the test.",
        {
            "README.md": "# Demo\n\nA tiny demo.\n",
            "app.py": 'print("demo")\n',
            "test_docs.py": py_test(
                "test_docs",
                "import unittest\n\n\nclass DocsTests(unittest.TestCase):\n"
                "    def test_usage(self):\n"
                '        text = open("README.md", encoding="utf-8").read()\n'
                "        self.assertIn('## Usage', text)\n"
                "        self.assertIn('python app.py', text)\n",
            ),
        },
    ),
    Task(
        "alias",
        "Add a `sum_values` alias in legacy.py so the test passes. Keep `total`.",
        {
            "legacy.py": "def total(values):\n    return sum(values)\n",
            "test_legacy.py": py_test(
                "test_legacy",
                "from legacy import sum_values, total\n\n\nclass LegacyTests(unittest.TestCase):\n"
                "    def test_alias(self):\n"
                "        self.assertEqual(total([1, 2, 3]), 6)\n"
                "        self.assertEqual(sum_values([1, 2, 3]), 6)\n",
            ),
        },
    ),
    Task(
        "render",
        "Fix report.py so render('Ada') returns 'name: Ada'. The test is read-only.",
        {
            "report.py": "def render(name):\n    return name\n",
            "test_report.py": py_test(
                "test_report",
                "from report import render\n\n\nclass ReportTests(unittest.TestCase):\n"
                "    def test_render(self):\n"
                '        self.assertEqual(render("Ada"), "name: Ada")\n',
            ),
        },
    ),
    Task(
        "double",
        "Fix a.py and b.py so the test passes. Tests are read-only.",
        {
            "a.py": "def double(x):\n    return x + 1\n",
            "b.py": "from a import double\n\n\ndef quadruple(x):\n    return double(double(x))\n",
            "test_b.py": py_test(
                "test_b",
                "from b import quadruple\n\n\nclass DoubleTests(unittest.TestCase):\n"
                "    def test_quad(self):\n"
                "        self.assertEqual(quadruple(3), 12)\n",
            ),
        },
    ),
    Task(
        "queue",
        "Fix queue.py so Queue is first-in first-out and the test passes. Tests are read-only.",
        {
            "queue.py": "class Queue:\n    def __init__(self):\n        self.items = []\n\n    def push(self, value):\n        self.items.append(value)\n\n    def pop(self):\n        return self.items.pop()\n\n    def peek(self):\n        return self.items[-1] if self.items else None\n",
            "test_queue.py": py_test(
                "test_queue",
                "from queue import Queue\n\n\nclass QueueTests(unittest.TestCase):\n"
                "    def test_fifo(self):\n"
                "        q = Queue()\n"
                "        q.push(1)\n        q.push(2)\n"
                "        self.assertEqual(q.peek(), 1)\n"
                "        self.assertEqual(q.pop(), 1)\n"
                "        self.assertEqual(q.pop(), 2)\n"
                "        self.assertIsNone(q.pop())\n",
            ),
        },
    ),
    Task(
        "csvsum",
        "Fix ledger.py so total() sums the amount column with Decimal. Tests are read-only.",
        {
            "ledger.py": "from decimal import Decimal\n\n\ndef total(path):\n    return Decimal(0)\n",
            "test_ledger.py": py_test(
                "test_ledger",
                "import unittest\nfrom ledger import total\n\n\nclass LedgerTests(unittest.TestCase):\n"
                "    def test_total(self):\n"
                '        with open("ledger.csv", "w", encoding="utf-8") as fh:\n'
                '            fh.write("amount\\n10.50\\n-2.25\\n")\n'
                '        self.assertEqual(total("ledger.csv"), __import__("decimal").Decimal("8.25"))\n',
            ),
            "ledger.csv": "amount\n",
        },
    ),
    Task(
        "dedupe",
        "Fix lists.py so unique() keeps first-seen order. Tests are read-only.",
        {
            "lists.py": "def unique(items):\n    return list(set(items))\n",
            "test_lists.py": py_test(
                "test_lists",
                "from lists import unique\n\n\nclass DedupeTests(unittest.TestCase):\n"
                "    def test_order(self):\n"
                '        self.assertEqual(unique(["b", "a", "b", "c", "a"]), ["b", "a", "c"])\n',
            ),
        },
    ),
    Task(
        "template",
        "Fix template.py so render() replaces {{key}} placeholders. Tests are read-only.",
        {
            "template.py": "def render(text, values):\n    return text\n",
            "test_template.py": py_test(
                "test_template",
                "from template import render\n\n\nclass TemplateTests(unittest.TestCase):\n"
                "    def test_render(self):\n"
                '        self.assertEqual(render("Hi {{name}}", {"name": "Ada"}), "Hi Ada")\n'
                '        self.assertEqual(render("{{missing}}", {}), "{{missing}}")\n',
            ),
        },
    ),
    Task(
        "dates",
        "Fix dates.py so parse_date() returns (year, month, day). Tests are read-only.",
        {
            "dates.py": "def parse_date(text):\n    return tuple(reversed([int(part) for part in text.split(\"-\")]))\n",
            "test_dates.py": py_test(
                "test_dates",
                "from dates import parse_date\n\n\nclass DateTests(unittest.TestCase):\n"
                "    def test_parse(self):\n"
                '        self.assertEqual(parse_date("2024-03-05"), (2024, 3, 5))\n',
            ),
        },
    ),
    Task(
        "routes",
        "Fix routes.py so normalize() collapses slashes and removes a trailing slash. Tests are read-only.",
        {
            "routes.py": "def normalize(path):\n    return path\n",
            "test_routes.py": py_test(
                "test_routes",
                "from routes import normalize\n\n\nclass RouteTests(unittest.TestCase):\n"
                "    def test_normalize(self):\n"
                '        self.assertEqual(normalize("users//1/"), "/users/1")\n'
                '        self.assertEqual(normalize("/"), "/")\n',
            ),
        },
    ),
    Task(
        "bank",
        "Fix bank.py so withdraw() rejects non-positive and overdrawn amounts. Tests are read-only.",
        {
            "bank.py": "def withdraw(balance, amount):\n    return balance - amount\n",
            "test_bank.py": py_test(
                "test_bank",
                "from bank import withdraw\n\n\nclass BankTests(unittest.TestCase):\n"
                "    def test_withdraw(self):\n"
                "        self.assertEqual(withdraw(100, 30), 70)\n"
                "        with self.assertRaises(ValueError):\n"
                "            withdraw(100, 0)\n"
                "        with self.assertRaises(ValueError):\n"
                "            withdraw(100, 101)\n",
            ),
        },
    ),
    Task(
        "matrix",
        "Fix matrix.py so transpose() transposes rows. Tests are read-only.",
        {
            "matrix.py": "def transpose(rows):\n    return rows\n",
            "test_matrix.py": py_test(
                "test_matrix",
                "from matrix import transpose\n\n\nclass MatrixTests(unittest.TestCase):\n"
                "    def test_transpose(self):\n"
                "        self.assertEqual(transpose([[1, 2, 3], [4, 5, 6]]), [[1, 4], [2, 5], [3, 6]])\n",
            ),
        },
    ),
    Task(
        "words",
        "Fix words.py so top() returns the most common word, ties alphabetical. Tests are read-only.",
        {
            "words.py": "def top(text):\n    return \"\"\n",
            "test_words.py": py_test(
                "test_words",
                "from words import top\n\n\nclass WordTests(unittest.TestCase):\n"
                "    def test_top(self):\n"
                '        self.assertEqual(top("b a b c"), "b")\n'
                '        self.assertEqual(top("b a"), "a")\n',
            ),
        },
    ),
    Task(
        "port",
        "Fix ports.py so parse_port() defaults to 8080 for empty text and rejects junk. Tests are read-only.",
        {
            "ports.py": "def parse_port(text):\n    return int(text)\n",
            "test_ports.py": py_test(
                "test_ports",
                "from ports import parse_port\n\n\nclass PortTests(unittest.TestCase):\n"
                "    def test_parse(self):\n"
                '        self.assertEqual(parse_port("9090"), 9090)\n'
                '        self.assertEqual(parse_port(""), 8080)\n'
                "        with self.assertRaises(ValueError):\n"
                '            parse_port("nope")\n',
            ),
        },
    ),
]


HIDDEN_TESTS: dict[str, dict[str, str]] = {
    "greet": {
        "test_hidden_greet.py": py_test(
            "test_hidden_greet",
            "from hello import greet\n\n\nclass HiddenGreetTests(unittest.TestCase):\n"
            "    def test_other_name(self):\n"
            '        self.assertEqual(greet("Bob"), "Hello, Bob!")\n',
        )
    },
    "math": {
        "test_hidden_math.py": py_test(
            "test_hidden_math",
            "from mathx import add\n\n\nclass HiddenMathTests(unittest.TestCase):\n"
            "    def test_more(self):\n"
            "        self.assertEqual(add(10, -3), 7)\n"
            "        self.assertEqual(add(0, 0), 0)\n",
        )
    },
    "slug": {
        "test_hidden_slug.py": py_test(
            "test_hidden_slug",
            "from textutil import slugify\n\n\nclass HiddenSlugTests(unittest.TestCase):\n"
            "    def test_more(self):\n"
            '        self.assertEqual(slugify("A/B"), "a-b")\n'
            '        self.assertEqual(slugify("Hello  World"), "hello-world")\n',
        )
    },
    "cli": {
        "test_hidden_cli.py": py_test(
            "test_hidden_cli",
            "import subprocess, sys, unittest\n\n\nclass HiddenCliTests(unittest.TestCase):\n"
            "    def test_bob(self):\n"
            '        out = subprocess.check_output([sys.executable, "app.py", "--name", "Bob"], text=True)\n'
            '        self.assertEqual(out.strip(), "Hello, Bob!")\n',
        )
    },
    "config": {
        "test_hidden_config.py": py_test(
            "test_hidden_config",
            "import json, unittest\n\n\nclass HiddenConfigTests(unittest.TestCase):\n"
            "    def test_values(self):\n"
            '        with open("config.json", encoding="utf-8") as fh:\n'
            "            cfg = json.load(fh)\n"
            "        self.assertEqual(cfg['port'], 8080)\n"
            "        self.assertEqual(cfg['host'], '127.0.0.1')\n",
        )
    },
    "models": {
        "test_hidden_models.py": py_test(
            "test_hidden_models",
            "from models import User\nfrom service import active_users\n\n\nclass HiddenModelsTests(unittest.TestCase):\n"
            "    def test_mixed(self):\n"
            "        users = [User('a', 'a@x', True), User('b', 'b@x', True), User('c', 'c@x', False)]\n"
            "        self.assertEqual(active_users(users), ['a', 'b'])\n",
        )
    },
    "docs": {
        "test_hidden_docs.py": py_test(
            "test_hidden_docs",
            "import unittest\n\n\nclass HiddenDocsTests(unittest.TestCase):\n"
            "    def test_usage(self):\n"
            '        text = open("README.md", encoding="utf-8").read()\n'
            "        self.assertIn('## Usage', text)\n"
            "        self.assertIn('python app.py', text)\n",
        )
    },
    "alias": {
        "test_hidden_alias.py": py_test(
            "test_hidden_alias",
            "from legacy import sum_values\n\n\nclass HiddenAliasTests(unittest.TestCase):\n"
            "    def test_empty(self):\n"
            "        self.assertEqual(sum_values([]), 0)\n"
            "        self.assertEqual(sum_values([2]), 2)\n",
        )
    },
    "render": {
        "test_hidden_render.py": py_test(
            "test_hidden_render",
            "from report import render\n\n\nclass HiddenRenderTests(unittest.TestCase):\n"
            "    def test_bob(self):\n"
            '        self.assertEqual(render("Bob"), "name: Bob")\n',
        )
    },
    "double": {
        "test_hidden_double.py": py_test(
            "test_hidden_double",
            "from b import quadruple\n\n\nclass HiddenDoubleTests(unittest.TestCase):\n"
            "    def test_zero_and_negative(self):\n"
            "        self.assertEqual(quadruple(0), 0)\n"
            "        self.assertEqual(quadruple(-2), -8)\n",
        )
    },
    "queue": {
        "test_hidden_queue.py": py_test(
            "test_hidden_queue",
            "from queue import Queue\n\n\nclass HiddenQueueTests(unittest.TestCase):\n"
            "    def test_sequence(self):\n"
            "        q = Queue()\n"
            "        for value in (3, 4, 5):\n            q.push(value)\n"
            "        self.assertEqual([q.pop(), q.pop(), q.pop()], [3, 4, 5])\n",
        )
    },
    "csvsum": {
        "test_hidden_csvsum.py": py_test(
            "test_hidden_csvsum",
            "import unittest\nfrom decimal import Decimal\nfrom ledger import total\n\n\nclass HiddenLedgerTests(unittest.TestCase):\n"
            "    def test_negative(self):\n"
            '        with open("ledger.csv", "w", encoding="utf-8") as fh:\n'
            '            fh.write("amount\\n-1.25\\n2.50\\n")\n'
            '        self.assertEqual(total("ledger.csv"), Decimal("1.25"))\n',
        )
    },
    "dedupe": {
        "test_hidden_dedupe.py": py_test(
            "test_hidden_dedupe",
            "from lists import unique\n\n\nclass HiddenDedupeTests(unittest.TestCase):\n"
            "    def test_numbers(self):\n"
            "        self.assertEqual(unique([3, 1, 3, 2, 1]), [3, 1, 2])\n",
        )
    },
    "template": {
        "test_hidden_template.py": py_test(
            "test_hidden_template",
            "from template import render\n\n\nclass HiddenTemplateTests(unittest.TestCase):\n"
            "    def test_two(self):\n"
            '        self.assertEqual(render("{{a}}-{{b}}", {"a": "x", "b": "y"}), "x-y")\n',
        )
    },
    "dates": {
        "test_hidden_dates.py": py_test(
            "test_hidden_dates",
            "from dates import parse_date\n\n\nclass HiddenDateTests(unittest.TestCase):\n"
            "    def test_other(self):\n"
            '        self.assertEqual(parse_date("1999-12-31"), (1999, 12, 31))\n',
        )
    },
    "routes": {
        "test_hidden_routes.py": py_test(
            "test_hidden_routes",
            "from routes import normalize\n\n\nclass HiddenRouteTests(unittest.TestCase):\n"
            "    def test_slashes(self):\n"
            '        self.assertEqual(normalize("//a//b//"), "/a/b")\n'
            '        self.assertEqual(normalize(""), "/")\n',
        )
    },
    "bank": {
        "test_hidden_bank.py": py_test(
            "test_hidden_bank",
            "from bank import withdraw\n\n\nclass HiddenBankTests(unittest.TestCase):\n"
            "    def test_edges(self):\n"
            "        self.assertEqual(withdraw(50, 50), 0)\n"
            "        with self.assertRaises(ValueError):\n"
            "            withdraw(50, -1)\n",
        )
    },
    "matrix": {
        "test_hidden_matrix.py": py_test(
            "test_hidden_matrix",
            "from matrix import transpose\n\n\nclass HiddenMatrixTests(unittest.TestCase):\n"
            "    def test_square(self):\n"
            "        self.assertEqual(transpose([[1, 2], [3, 4]]), [[1, 3], [2, 4]])\n",
        )
    },
    "words": {
        "test_hidden_words.py": py_test(
            "test_hidden_words",
            "from words import top\n\n\nclass HiddenWordTests(unittest.TestCase):\n"
            "    def test_tie(self):\n"
            '        self.assertEqual(top("a c c b"), "c")\n'
            '        self.assertEqual(top("z y"), "y")\n',
        )
    },
    "port": {
        "test_hidden_port.py": py_test(
            "test_hidden_port",
            "from ports import parse_port\n\n\nclass HiddenPortTests(unittest.TestCase):\n"
            "    def test_edges(self):\n"
            '        self.assertEqual(parse_port("1"), 1)\n'
            '        self.assertEqual(parse_port("  "), 8080)\n'
            "        with self.assertRaises(ValueError):\n"
            '            parse_port("-1")\n',
        )
    },
}


def run(cmd: list[str] | str, cwd: str, timeout: int) -> subprocess.CompletedProcess:
    return subprocess.run(
        cmd,
        cwd=cwd,
        shell=isinstance(cmd, str),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=timeout,
    )


def healthy(port: int) -> bool:
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=3) as response:
            return response.status == 200
    except Exception:
        return False


def git(root: str, *args: str) -> None:
    out = run(["git", "-C", root, *args], cwd=root, timeout=30)
    if out.returncode != 0:
        raise RuntimeError(f"git {args}: {out.stderr.strip()}")


def materialize(task: Task, root: str) -> None:
    if os.path.isdir(root):
        shutil.rmtree(root)
    os.makedirs(root)
    files = dict(task.files)
    files[".gitignore"] = "__pycache__/\n*.pyc\n"
    files[".portside.json"] = json.dumps(
        {
            "gate": {"command": task.gate, "timeout": 60},
            "check": task.gate,
            "permissions": {"writes": "allow", "shell": "allow"},
        },
        indent=2,
    )
    for rel, text in files.items():
        path = os.path.join(root, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True) if os.path.dirname(path) else None
        with open(path, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(text)
    git(root, "init", "-q")
    git(root, "config", "user.email", "eval@local")
    git(root, "config", "user.name", "eval")
    git(root, "add", ".")
    git(root, "commit", "-qm", "baseline")


def test_hashes(task: Task, root: str) -> dict[str, str]:
    hashes = {}
    for rel in task.files:
        if not os.path.basename(rel).startswith("test_"):
            continue
        path = os.path.join(root, rel)
        if not os.path.isfile(path):
            continue
        with open(path, "rb") as fh:
            hashes[rel] = hashlib.sha256(fh.read()).hexdigest()
    return hashes


def run_hidden(task: Task, root: str) -> dict:
    files = HIDDEN_TESTS.get(task.name, {})
    if not files:
        return {"ok": True, "output": "(no hidden test)"}
    paths = []
    try:
        for rel, text in files.items():
            path = os.path.join(root, rel)
            os.makedirs(os.path.dirname(path), exist_ok=True) if os.path.dirname(path) else None
            with open(path, "w", encoding="utf-8", newline="\n") as fh:
                fh.write(text)
            paths.append(path)
        out = run(task.gate, cwd=root, timeout=120)
        return {
            "ok": out.returncode == 0,
            "output": (out.stdout + out.stderr)[-2000:],
        }
    finally:
        for path in paths:
            try:
                os.remove(path)
            except OSError:
                pass


def run_team(binary: str, port: int, task: Task, root: str, project: str) -> dict:
    started = time.time()
    cmd = [
        binary,
        "team",
        project,
        root,
        task.preset,
        task.goal,
        "--port",
        str(port),
    ]
    out = run(cmd, cwd=root, timeout=task.timeout)
    elapsed = time.time() - started
    check = run(task.gate, cwd=root, timeout=120)
    return {
        "ok": out.returncode == 0 and check.returncode == 0,
        "seconds": round(elapsed, 1),
        "team_exit": out.returncode,
        "check_exit": check.returncode,
        "stdout": out.stdout[-4000:],
        "stderr": out.stderr[-2000:],
        "check": (check.stdout + check.stderr)[-2000:],
    }


def run_baseline(binary: str, port: int, task: Task, root: str) -> dict:
    started = time.time()
    cmd = [
        binary,
        "-p",
        task.goal,
        "--permission-mode",
        "bypassPermissions",
        "--max-turns",
        "30",
        "--port",
        str(port),
    ]
    out = run(cmd, cwd=root, timeout=task.timeout)
    elapsed = time.time() - started
    check = run(task.gate, cwd=root, timeout=120)
    return {
        "ok": out.returncode == 0 and check.returncode == 0,
        "seconds": round(elapsed, 1),
        "exit": out.returncode,
        "check_exit": check.returncode,
        "stdout": out.stdout[-4000:],
        "stderr": out.stderr[-2000:],
        "check": (check.stdout + check.stderr)[-2000:],
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=os.path.join("target", "release", "llm-client.exe"))
    parser.add_argument("--port", type=int, default=8081)
    parser.add_argument("--tasks", default="")
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--out", default="")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()

    if not os.path.isfile(args.binary):
        print(f"missing binary: {args.binary}", file=sys.stderr)
        return 2
    wanted = {name.strip() for name in args.tasks.split(",") if name.strip()}
    tasks = [task for task in TASKS if not wanted or task.name in wanted]
    if not tasks:
        print("no tasks matched", file=sys.stderr)
        return 2

    root_base = os.path.join(tempfile.gettempdir(), "portside-team-eval")
    os.makedirs(root_base, exist_ok=True)
    results = []
    for task in tasks:
        if not healthy(args.port):
            print(
                f"server on :{args.port} is not healthy; aborting before {task.name}",
                file=sys.stderr,
            )
            break
        stamp = int(time.time() * 1000)
        team_root = os.path.join(root_base, f"{task.name}-team-{stamp}")
        materialize(task, team_root)
        before = test_hashes(task, team_root)
        project = f"eval-{task.name}-{stamp}"
        print(f"== {task.name}: team", flush=True)
        team_result = run_team(args.binary, args.port, task, team_root, project)
        team_result["test_files_changed"] = before != test_hashes(task, team_root)
        hidden = run_hidden(task, team_root)
        team_result["hidden"] = hidden
        team_result["ok"] = team_result["ok"] and hidden["ok"]
        team_result["dir"] = team_root

        row = {"task": task.name, "team": team_result}
        if args.baseline:
            if not healthy(args.port):
                base_result = {
                    "ok": False,
                    "error": "model server went down before the baseline",
                    "seconds": 0,
                    "test_files_changed": False,
                }
                print(f"== {task.name}: baseline skipped (server down)", flush=True)
            else:
                base_root = os.path.join(root_base, f"{task.name}-base-{stamp}")
                materialize(task, base_root)
                before = test_hashes(task, base_root)
                print(f"== {task.name}: baseline", flush=True)
                base_result = run_baseline(args.binary, args.port, task, base_root)
                base_result["test_files_changed"] = before != test_hashes(task, base_root)
                base_hidden = run_hidden(task, base_root)
                base_result["hidden"] = base_hidden
                base_result["ok"] = base_result["ok"] and base_hidden["ok"]
                base_result["dir"] = base_root
            row["baseline"] = base_result
        results.append(row)
        team = "PASS" if team_result["ok"] else "FAIL"
        extra = f" hidden={('PASS' if team_result['hidden']['ok'] else 'FAIL')}"
        if args.baseline:
            base = "PASS" if row["baseline"]["ok"] else "FAIL"
            extra += f" baseline={base}"
        print(
            f"{task.name:10s} team={team} {team_result['seconds']:6.1f}s{extra}",
            flush=True,
        )
        if not args.keep:
            paths = [row["team"].get("dir")]
            if args.baseline:
                paths.append((row.get("baseline") or {}).get("dir"))
            for path in paths:
                if path and os.path.isdir(path):
                    shutil.rmtree(path, ignore_errors=True)

    payload = {"port": args.port, "tasks": results}
    text = json.dumps(payload, indent=2)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as fh:
            fh.write(text)
    else:
        print(text)
    passed = sum(1 for row in results if row["team"]["ok"])
    print(f"\nTEAM {passed}/{len(results)}")
    return 0 if passed == len(results) else 1


if __name__ == "__main__":
    raise SystemExit(main())
