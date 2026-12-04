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
