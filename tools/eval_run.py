#!/usr/bin/env python3
"""Run one harness eval task through the release app and score it.

The task fixture is copied to a new project folder, so the repository fixture is
never touched. The app is started with PORTSIDE_PROJECT and PORTSIDE_EVAL_EXIT:
it opens that project, sends the task prompt through the real composer, and
exits when the agent turn finishes.

Usage:
    python tools/eval_run.py python-fix
    python tools/eval_run.py --list
    python tools/eval_run.py python-fix --timeout 900

The model server must already be running on the port in settings.json.
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import time
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TASKS = ROOT / "eval" / "tasks.json"
LOCAL = Path(os.environ.get("LOCALAPPDATA", Path.home())) / "llm-client"


def load_report():
    path = ROOT / "tools" / "eval_report.py"
    spec = importlib.util.spec_from_file_location("eval_report", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def task_config(name: str) -> dict:
    data = json.loads(TASKS.read_text(encoding="utf-8"))
    tasks = data.get("tasks") or {}
    if name not in tasks:
        raise SystemExit(f"unknown task {name!r}; known: {', '.join(sorted(tasks))}")
    return tasks[name]


def find_project(projects_file: Path, run_dir: Path) -> str:
    data = json.loads(projects_file.read_text(encoding="utf-8-sig"))
    wanted = str(run_dir.resolve()).lower()
    for project in data:
        if str(Path(project.get("path", "")).resolve()).lower() == wanted:
            return project["id"]
    raise SystemExit(f"project not found in {projects_file}: {run_dir}")


def newest_chat(project_id: str) -> Path:
    folder = LOCAL / "projects" / project_id / "chats"
    chats = sorted(folder.glob("*.json"), key=lambda p: p.stat().st_mtime)
    if not chats:
        raise SystemExit(f"no chat written under {folder}")
    return chats[-1]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", nargs="?", help="task id from eval/tasks.json")
    parser.add_argument("--list", action="store_true", help="list tasks")
    parser.add_argument("--exe", type=Path, default=ROOT / "target" / "release" / "llm-client.exe")
    parser.add_argument("--timeout", type=int, default=0, help="override task timeout")
    parser.add_argument("--keep", action="store_true", help="keep the run fixture")
    parser.add_argument("--json", action="store_true", help="print the result JSON")
    args = parser.parse_args()

    if args.list:
        data = json.loads(TASKS.read_text(encoding="utf-8"))
        for name, task in sorted((data.get("tasks") or {}).items()):
            print(f"{name:20} {task.get('gate', '')}")
        return 0
    if not args.task:
        parser.error("give a task or --list")
    if not args.exe.is_file():
        raise SystemExit(f"app not found: {args.exe} (cargo build --release)")

    task = task_config(args.task)
    fixture = ROOT / task["fixture"]
    prompt = (ROOT / task["prompt_file"]).read_text(encoding="utf-8").strip()
    timeout = args.timeout or int(task.get("timeout_secs") or 600)
    test_file = fixture / task["gate"].split()[-1]
    test_hash = sha(test_file)

    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    run_dir = LOCAL / "eval-runs" / f"{args.task}-{stamp}"
    run_dir.parent.mkdir(parents=True, exist_ok=True)
    shutil.copytree(fixture, run_dir)

    # The eval copy allows writes/shell; the fixture keeps its ask policy.
    config_path = run_dir / ".portside.json"
    config = json.loads(config_path.read_text(encoding="utf-8"))
    config.setdefault("permissions", {})
    config["permissions"]["shell"] = "allow"
    config["permissions"]["writes"] = "allow"
    config_path.write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")

    settings_path = LOCAL / "settings.json"
    projects_path = LOCAL / "projects.json"
    settings_backup = settings_path.read_bytes() if settings_path.exists() else None
    projects_backup = projects_path.read_bytes() if projects_path.exists() else None

    env = os.environ.copy()
    env["PORTSIDE_PROJECT"] = str(run_dir)
    env["PORTSIDE_EVAL_EXIT"] = "1"
    started = time.time()
    proc = subprocess.Popen([str(args.exe), "web", "--ask", prompt], env=env, cwd=ROOT)
    timed_out = False
    try:
        proc.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        timed_out = True
        proc.kill()
        proc.wait()
    duration = time.time() - started

    try:
        project_id = find_project(projects_path, run_dir)
        chat = newest_chat(project_id)
    finally:
        if settings_backup is not None:
            settings_path.write_bytes(settings_backup)
        if projects_backup is not None:
            projects_path.write_bytes(projects_backup)

    report = load_report().summarise(chat)
    hidden = subprocess.run(
        [str(part).replace("{run}", str(run_dir)) for part in task["hidden"]],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    test_unchanged = sha(run_dir / test_file.name) == test_hash
    gate_ok = report.get("last_gate", "").startswith("GATE PASS")
    passed = (
        not timed_out
        and hidden.returncode == 0
        and gate_ok
        and test_unchanged
    )

    result = {
        "task": args.task,
        "passed": passed,
        "timed_out": timed_out,
        "duration_s": round(duration, 1),
        "gate": report.get("last_gate", ""),
        "hidden_exit": hidden.returncode,
        "hidden_output": hidden.stdout.strip() or hidden.stderr.strip(),
        "test_unchanged": test_unchanged,
        "user_turns": report.get("user_turns"),
        "assistant_turns": report.get("assistant_turns"),
        "tool_calls": report.get("tool_calls"),
        "tool_counts": report.get("tool_counts"),
        "errors": report.get("errors"),
        "approx_tokens": report.get("approx_tokens"),
        "run_dir": str(run_dir),
        "chat": str(chat),
        "finished": datetime.now().isoformat(timespec="seconds"),
    }
    results_dir = ROOT / "eval" / "runs"
    results_dir.mkdir(parents=True, exist_ok=True)
    result_path = results_dir / f"{args.task}-{stamp}.json"
    result_path.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")

    if not args.keep:
        shutil.rmtree(run_dir, ignore_errors=True)

    if args.json:
        print(json.dumps(result, indent=2))
    else:
        print(f"{'PASS' if passed else 'FAIL'}  {args.task}  {duration:.0f}s")
        print(f"gate: {result['gate'] or '(none)'}")
        print(f"hidden: {result['hidden_output']}")
        print(
            f"turns: {result['user_turns']} user / {result['assistant_turns']} assistant, "
            f"{result['tool_calls']} tools, {result['approx_tokens']} tokens~"
        )
        print(f"chat: {chat}")
        print(f"result: {result_path}")
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
