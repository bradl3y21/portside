#!/usr/bin/env python3
"""Minimal OpenAI-compatible SSE server for exercising the Portside web shell.

    python tools/mock_openai.py 8000

Serves /health (llama-shaped) and /v1/chat/completions with a slow token stream
so the UI can be reviewed without loading a real model.
"""
import hashlib
import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

MODEL = "mock-7b"


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def _json(self, body, code=200):
        raw = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self):
        if self.path == "/health":
            self._json(
                {
                    "status": "ok",
                    "model": MODEL,
                    "max_context": 32768,
                    "images": True,
                    "loaded": True,
                    "service": "mock",
                }
            )
        elif self.path.startswith("/marker"):
            print("marker", self.path, flush=True)
            self._json({"ok": True})
        else:
            self._json({"error": "not found"}, 404)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        try:
            req = json.loads(self.rfile.read(length) or b"{}")
        except Exception:
            req = {}

        if self.path != "/v1/chat/completions":
            self._json({"error": "not found"}, 404)
            return

        print(
            "think",
            (req.get("chat_template_kwargs") or {}).get("enable_thinking"),
            "budget",
            req.get("reasoning_budget_tokens"),
            "cap",
            req.get("max_tokens"),
            "tools",
            bool(req.get("tools")),
            flush=True,
        )

        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Connection", "close")
        self.end_headers()

        def emit(delta, usage=None):
            chunk = {"choices": [{"delta": delta}]}
            if usage is not None:
                chunk["usage"] = usage
            self.wfile.write(("data: " + json.dumps(chunk) + "\n\n").encode())
            self.wfile.flush()

        last = ""
        msgs = req.get("messages") or []
        if msgs:
            last = msgs[-1].get("content") or ""
            if isinstance(last, list):
                last = " ".join(p.get("text", "") for p in last if isinstance(p, dict))
        system = ""
        if msgs and msgs[0].get("role") == "system":
            system = str(msgs[0].get("content") or "")
        child = (
            "you are an explore subagent" in system.lower()
            or "read-only code reviewer" in system.lower()
            or "general subagent" in system.lower()
        )
        review = "read-only code reviewer" in system.lower()
        todo = "current todo list" in system.lower()
        gate_failure = "active gate failure" in system.lower()
        gate_nudge = "project gate is still failing" in (last or "").lower()
        post_nudge = "you changed files and have not rerun the gate" in (last or "").lower()
        research_nudge = "you have spent eight tool rounds" in (last or "").lower()
        last_tool = next(
            (m.get("content") for m in reversed(msgs) if m.get("role") == "tool"), ""
        )
        docs_hit = isinstance(last_tool, str) and (
            "Local docs for" in last_tool or "gotchas" in last_tool
        )
        image = any(
            isinstance(m.get("content"), list)
            and any(p.get("type") == "image_url" for p in m["content"])
            for m in msgs
        )
        print(
            "child",
            child,
            "review",
            review,
            "image",
            image,
            "todo",
            todo,
            "gate",
            gate_failure,
            "nudge",
            gate_nudge,
            "post_nudge",
            post_nudge,
            "research_nudge",
            research_nudge,
            "docs_hit",
            docs_hit,
            flush=True,
        )

        if child:
            print("child-start", time.time(), flush=True)
            if "MOBILESHOT" in str(msgs).upper():
                time.sleep(0.2)
                answer = "VISUAL REVIEW: 1 screenshot attached. VERDICT: PASS"
                for word in answer.split(" "):
                    emit({"content": word + " "})
                emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()
                self.close_connection = True
                print("child-end", time.time(), flush=True)
                return
            if "EVALREVIEW" in str(msgs).upper():
                time.sleep(0.1)
                answer = "VERDICT: PASS\nno findings"
                for word in answer.split(" "):
                    emit({"content": word + " "})
                emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()
                self.close_connection = True
                return
            if review and "REVIEWTEST" in str(msgs).upper():
                time.sleep(0.4)
                first = "FIRST REVIEW" in str(msgs).upper()
                answer = (
                    "VERDICT: FAIL\nsrc/main.rs:1 high: the first review found a defect"
                    if first
                    else "VERDICT: PASS\nno findings"
                )
                for word in answer.split(" "):
                    emit({"content": word + " "})
                emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()
                self.close_connection = True
                print("child-end", time.time(), flush=True)
                return
            if "PARTEST" in str(msgs).upper():
                time.sleep(1.0)
                answer = "SUBAGENT REPORT: parallel probe complete."
                for word in answer.split(" "):
                    emit({"content": word + " "})
                emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()
                self.close_connection = True
                print("child-end", time.time(), flush=True)
                return
            if "BGTEST" in str(msgs).upper():
                time.sleep(1.0)
                answer = "BACKGROUND CHILD REPORT: delegated probe complete."
                for word in answer.split(" "):
                    emit({"content": word + " "})
                emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()
                self.close_connection = True
                print("child-end", time.time(), flush=True)
                return
            time.sleep(1.0)
            if review:
                answer = (
                    f"VISUAL REVIEW: {1 if image else 0} screenshot(s) attached. "
                    "Hierarchy and spacing look consistent; no obvious contrast defect. "
                    "VERDICT: PASS"
                )
                for word in answer.split(" "):
                    emit({"content": word + " "})
                emit({}, {"prompt_tokens": 40, "completion_tokens": 12})
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()
                self.close_connection = True
                print("child-end", time.time(), flush=True)
                return
            if "general subagent" in system.lower():
                if not any(m.get("role") == "tool" for m in msgs):
                    args = json.dumps(
                        {"path": "proof.txt", "content": "general worktree proof\n"}
                    )
                    emit(
                        {
                            "tool_calls": [
                                {
                                    "index": 0,
                                    "id": "general-write",
                                    "function": {"name": "write", "arguments": args},
                                }
                            ]
                        }
                    )
                else:
                    answer = (
                        "GENERAL SUBAGENT REPORT: wrote proof.txt in the worktree and ran no "
                        "extra commands. The diff is ready for parent review."
                    )
                    for word in answer.split(" "):
                        emit({"content": word + " "})
                        time.sleep(0.04)
                emit({}, {"prompt_tokens": 40, "completion_tokens": 14})
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()
                self.close_connection = True
                print("child-end", time.time(), flush=True)
                return
            if not any(m.get("role") == "tool" for m in msgs):
                args = json.dumps({"path": "tmp/nested/new-test.txt"})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "child-read",
                                "function": {"name": "read", "arguments": args},
                            }
                        ]
                    }
                )
            else:
                answer = (
                    "SUBAGENT REPORT: tmp/nested/new-test.txt contains the harness marker. "
                    "Source: workspace read."
                )
                for word in answer.split(" "):
                    emit({"content": word + " "})
                    time.sleep(0.04)
            emit({}, {"prompt_tokens": 40, "completion_tokens": 12})
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
            self.close_connection = True
            print("child-end", time.time(), flush=True)
            return

        user_text = " ".join(
            str(m.get("content")) for m in msgs if m.get("role") == "user"
        ).upper()
        last_user = next(
            (str(m.get("content")) for m in reversed(msgs) if m.get("role") == "user"),
            "",
        )
        last_user_text = last_user.upper()
        system_text = " ".join(
            str(m.get("content")) for m in msgs if m.get("role") == "system"
        )
        if last_user_text.startswith("ECHO:"):
            answer = last_user.strip()[5:].strip()
            if "ECHO: $ARGUMENTS" in system_text:
                answer = "COMMAND_LEAK"
            for word in answer.split(" "):
                emit({"content": word + " "})
            emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "AGENTPING" in last_user_text:
            answer = (
                "PLANNER_SEEN"
                if "Agent instructions (planner):" in system_text
                and "You are the planner." in system_text
                else "PLANNER_MISSING"
            )
            for word in answer.split(" "):
                emit({"content": word + " "})
            emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "AGENT_REVIEWER" in last_user_text and "Review only." in system_text:
            for word in "AGENT_REVIEWER_CHILD_OK".split(" "):
                emit({"content": word + " "})
            emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "PERMTEST" in last_user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                write_args = json.dumps({"path": "perm.txt", "content": "x\n"})
                shell_args = json.dumps({"command": "echo nope > perm.txt"})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "perm-write",
                                "function": {"name": "write", "arguments": write_args},
                            },
                            {
                                "index": 1,
                                "id": "perm-shell",
                                "function": {
                                    "name": "shell",
                                    "arguments": shell_args,
                                },
                            },
                        ]
                    }
                )
            else:
                results = [str(m.get("content") or "") for m in msgs if m.get("role") == "tool"]
                denied = sum(1 for result in results if "denied" in result.lower())
                answer = "PERM_DENIED_OK" if denied >= 2 else f"PERM_NOT_DENIED_{denied}"
                for word in answer.split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "AGENTTASK" in last_user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                args = json.dumps(
                    {
                        "agent": "reviewer",
                        "description": "reviewer check",
                        "prompt": "Return AGENT_REVIEWER.",
                    }
                )
                emit({"content": "Delegating to reviewer. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "agent-task-1",
                                "function": {"name": "task", "arguments": args},
                            }
                        ]
                    }
                )
            else:
                for word in "PARENT_AGENT_OK".split(" "):
                    emit({"content": word + " "})
                last = [m.get("content") or "" for m in msgs if m.get("role") == "tool"]
                print("AGENTTASK_RESULT", last[-1][:200] if last else "", flush=True)
            emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "THOUGHTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit({"reasoning_content": "first thought "})
                items = [{"text": "first step", "status": "in_progress"}]
            elif tool_count == 1:
                emit({"reasoning_content": "second thought "})
                items = [
                    {"text": "first step", "status": "completed"},
                    {"text": "second step", "status": "in_progress"},
                ]
            else:
                emit({"reasoning_content": "final thought "})
                for word in "Thought history complete.".split(" "):
                    emit({"content": word + " "})
                emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
                self.wfile.write(b"data\n")
                self.wfile.flush()
                self.close_connection = True
                return
            args = json.dumps({"items": items})
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": f"th-{tool_count}",
                            "function": {"name": "todo", "arguments": args},
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "GATEFAILTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "gate-1",
                                "function": {"name": "run_gate", "arguments": "{}"},
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit({"reasoning_content": "gate failed; checking the file "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "gate-read",
                                "function": {
                                    "name": "read",
                                    "arguments": json.dumps(
                                        {"path": "tmp/nested/new-test.txt"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            else:
                emit({"reasoning_content": "the gate is still failing "})
                for word in "The gate failure needs an edit, but this mock is stopping as a blocker.".split(
                    " "
                ):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "POSTWRITETEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "post-write",
                                "function": {
                                    "name": "write",
                                    "arguments": json.dumps(
                                        {
                                            "path": "tmp/post-write.txt",
                                            "content": "post write\n",
                                        }
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count < 3:
                emit({"reasoning_content": "checking the file again "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": f"post-read-{tool_count}",
                                "function": {
                                    "name": "read",
                                    "arguments": json.dumps(
                                        {"path": "tmp/nested/new-test.txt"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            else:
                emit({"reasoning_content": "the gate should be rerun "})
                for word in "I need to rerun the gate now.".split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "PROBETEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count < 9:
                emit({"reasoning_content": f"writing probe {tool_count} "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": f"probe-write-{tool_count}",
                                "function": {
                                    "name": "write",
                                    "arguments": json.dumps(
                                        {
                                            "path": f"probe{tool_count}.py",
                                            "content": "print('probe')\n",
                                        }
                                    ),
                                },
                            }
                        ]
                    }
                )
            else:
                emit({"reasoning_content": "I should stop writing probes "})
                for word in "I need to make a real edit or state a blocker.".split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "RESEARCHTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count < 9:
                emit({"reasoning_content": f"reading another slice {tool_count} "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": f"research-read-{tool_count}",
                                "function": {
                                    "name": "read",
                                    "arguments": json.dumps(
                                        {"path": "tmp/nested/new-test.txt"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            else:
                emit({"reasoning_content": "I should stop researching "})
                for word in "I need to make an edit or state a blocker.".split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERFINALTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bz-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "http://127.0.0.1:8794/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bz-2",
                                "function": {
                                    "name": "browser_comment",
                                    "arguments": json.dumps(
                                        {"ref": "e1", "note": "test note", "name": "name input"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 2:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bz-3",
                                "function": {
                                    "name": "browser_comments",
                                    "arguments": "{}",
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 3:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bz-4",
                                "function": {
                                    "name": "browser_handoff",
                                    "arguments": json.dumps({"reason": "2FA"}),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 4:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bz-5",
                                "function": {"name": "browser_snapshot", "arguments": "{}"},
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    str(m.get("content", ""))
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                comment_ok = any("test note" in t for t in all_tools)
                handoff_ok = any("user handoff" in t for t in all_tools)
                print(
                    "browser_final_ok",
                    comment_ok and handoff_ok,
                    "comment",
                    comment_ok,
                    "handoff",
                    handoff_ok,
                    flush=True,
                )
                for word in (
                    "Comments and handoff verified."
                    if comment_ok and handoff_ok
                    else "Comments or handoff failed."
                ).split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERVISIONTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bv-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "http://127.0.0.1:8794/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bv-2",
                                "function": {
                                    "name": "browser_screenshot",
                                    "arguments": "{}",
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 2:
                import re

                match = re.search(
                    r"saved:\s*(.+?)\s+\(\d+\s+bytes\)", str(last_tool or "")
                )
                path = match.group(1) if match else ""
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bv-3",
                                "function": {
                                    "name": "task",
                                    "arguments": json.dumps(
                                        {
                                            "agent": "review",
                                            "description": "visual review",
                                            "prompt": "Review this page for hierarchy, spacing and contrast.",
                                            "images": [path] if path else [],
                                        }
                                    ),
                                },
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    str(m.get("content", ""))
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                ok = any("VISUAL REVIEW" in t for t in all_tools)
                print("browser_vision_ok", ok, flush=True)
                for word in (
                    "Visual review completed."
                    if ok
                    else "Visual review missing."
                ).split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERUPLOADTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bu-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "http://127.0.0.1:8794/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bu-2",
                                "function": {"name": "browser_snapshot", "arguments": "{}"},
                            }
                        ]
                    }
                )
            elif tool_count == 2:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bu-3",
                                "function": {
                                    "name": "browser_upload",
                                    "arguments": json.dumps(
                                        {"ref": "e3", "path": "index.html"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 3:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bu-4",
                                "function": {
                                    "name": "browser_eval",
                                    "arguments": json.dumps(
                                        {
                                            "js": "document.getElementById('file').files[0].name"
                                        }
                                    ),
                                },
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    str(m.get("content", ""))
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                ok = any("index.html" in t for t in all_tools) and any(
                    "browser uploaded" in t for t in all_tools
                )
                print("browser_upload_ok", ok, flush=True)
                for word in (
                    "File upload verified."
                    if ok
                    else "File upload failed."
                ).split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERDOWNLOADTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bd-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "http://127.0.0.1:8794/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bd-2",
                                "function": {"name": "browser_snapshot", "arguments": "{}"},
                            }
                        ]
                    }
                )
            elif tool_count == 2:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bd-3",
                                "function": {
                                    "name": "browser_click",
                                    "arguments": json.dumps({"ref": "e3"}),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 3:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bd-4",
                                "function": {"name": "browser_console", "arguments": "{}"},
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    str(m.get("content", ""))
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                blocked = any("download blocked" in t for t in all_tools)
                print("browser_download_blocked", blocked, flush=True)
                for word in (
                    "Download blocked."
                    if blocked
                    else "Download was not blocked."
                ).split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERQUALITYTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bq-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "http://127.0.0.1:8794/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bq-2",
                                "function": {
                                    "name": "quality_report",
                                    "arguments": "{}",
                                },
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    str(m.get("content", ""))
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                report = next(
                    (t for t in all_tools if t.startswith("quality_report:")), ""
                )
                ok = (
                    "quality_report: PASS" in report
                    and "visual: pass" in report
                    and "desktop 1440x900" in report
                    and "mobile 375x800" in report
                )
                print("browser_quality_ok", ok, flush=True)
                for word in (
                    "Browser quality evidence verified."
                    if ok
                    else "Browser quality evidence incomplete."
                ).split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERRESPONSIVETEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "brr-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "http://127.0.0.1:8794/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "brr-2",
                                "function": {
                                    "name": "browser_viewport",
                                    "arguments": json.dumps(
                                        {"width": 375, "height": 800, "mobile": True}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 2:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "brr-3",
                                "function": {
                                    "name": "browser_eval",
                                    "arguments": json.dumps({"js": "window.innerWidth"}),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 3:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "brr-4",
                                "function": {
                                    "name": "browser_screenshot",
                                    "arguments": "{}",
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 4:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "brr-5",
                                "function": {
                                    "name": "browser_viewport",
                                    "arguments": json.dumps(
                                        {"width": 1440, "height": 900, "mobile": False}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 5:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "brr-6",
                                "function": {
                                    "name": "browser_eval",
                                    "arguments": json.dumps({"js": "window.innerWidth"}),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 6:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "brr-7",
                                "function": {
                                    "name": "browser_screenshot",
                                    "arguments": "{}",
                                },
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    str(m.get("content", ""))
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                join = " ".join(all_tools)
                ok = "browser eval: 375" in join and "browser eval: 1440" in join
                print("browser_responsive_ok", ok, flush=True)
                for word in (
                    "Responsive viewports verified."
                    if ok
                    else "Responsive viewports failed."
                ).split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERFEATURESTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bf-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "http://127.0.0.1:8794/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bf-2",
                                "function": {
                                    "name": "browser_wait_for",
                                    "arguments": json.dumps(
                                        {"selector": "#delayed", "timeout_ms": 4000}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 2:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bf-3",
                                "function": {
                                    "name": "browser_scroll",
                                    "arguments": json.dumps({"delta_y": 200}),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 3:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bf-4",
                                "function": {"name": "browser_network", "arguments": "{}"},
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    str(m.get("content", ""))
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                wait_ok = any("condition met" in t for t in all_tools)
                network_ok = any("style.css" in t for t in all_tools)
                print(
                    "browser_features_ok",
                    wait_ok and network_ok,
                    "wait",
                    wait_ok,
                    "network",
                    network_ok,
                    flush=True,
                )
                for word in (
                    "Browser features verified."
                    if wait_ok and network_ok
                    else "Browser features incomplete."
                ).split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERAPPROVETEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "ba-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "https://example.com/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    str(m.get("content", ""))
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                blocked = any(
                    "not approved" in t or "approval" in t.lower() for t in all_tools
                )
                print("browser_approval_blocked", blocked, flush=True)
                for word in (
                    "External origin was blocked."
                    if blocked
                    else "External origin was not blocked."
                ).split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERCONSOLETEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bc-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "http://127.0.0.1:8794/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bc-2",
                                "function": {
                                    "name": "browser_eval",
                                    "arguments": json.dumps(
                                        {"js": "console.error('boom')"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 2:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bc-3",
                                "function": {"name": "browser_console", "arguments": "{}"},
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    str(m.get("content", ""))
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                ok = any("boom" in tool for tool in all_tools)
                print("browser_console_ok", ok, flush=True)
                for word in (
                    "Console capture verified."
                    if ok
                    else "Console capture did not find the error."
                ).split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BROWSERTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            print("browser_tools", tool_count, flush=True)
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "br-1",
                                "function": {
                                    "name": "browser_navigate",
                                    "arguments": json.dumps(
                                        {"url": "http://127.0.0.1:8794/"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "br-2",
                                "function": {"name": "browser_snapshot", "arguments": "{}"},
                            }
                        ]
                    }
                )
            elif tool_count == 2:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "br-3",
                                "function": {
                                    "name": "browser_type",
                                    "arguments": json.dumps(
                                        {"ref": "e1", "text": "world"}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 3:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "br-4",
                                "function": {
                                    "name": "browser_click",
                                    "arguments": json.dumps({"ref": "e2"}),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 4:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "br-5",
                                "function": {
                                    "name": "browser_eval",
                                    "arguments": json.dumps(
                                        {
                                            "js": "document.getElementById('out').textContent"
                                        }
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 5:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "br-6",
                                "function": {
                                    "name": "browser_screenshot",
                                    "arguments": "{}",
                                },
                            }
                        ]
                    }
                )
            else:
                all_tools = [
                    m.get("content", "")
                    for m in msgs
                    if m.get("role") == "tool"
                ]
                says_hello = any("hello world" in (tool or "") for tool in all_tools)
                print("browser_result_ok", says_hello, flush=True)
                answer = (
                    "Browser result verified: hello world."
                    if says_hello
                    else "Browser result did not contain hello world."
                )
                for word in answer.split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "QUALITYNUDGETEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            nudged = "quality_report has not run" in (last or "").lower()
            print("quality_nudge_seen", nudged, "tools", tool_count, flush=True)
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "gate-q1",
                                "function": {"name": "run_gate", "arguments": "{}"},
                            }
                        ]
                    }
                )
            elif tool_count == 1 and not nudged:
                for word in "Done without a quality report.".split(" "):
                    emit({"content": word + " "})
            elif tool_count == 1:
                print("quality_nudge_hit", flush=True)
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "quality-q1",
                                "function": {"name": "quality_report", "arguments": "{}"},
                            }
                        ]
                    }
                )
            else:
                result = last_tool if isinstance(last_tool, str) else ""
                verdict = "FAIL" if "quality_report: FAIL" in result else (
                    "PASS" if "quality_report: PASS" in result else "INCOMPLETE"
                )
                print("quality_final", verdict, flush=True)
                for word in f"Quality {verdict}. Checks reported.".split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "QUALITYTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit({"reasoning_content": "running the quality report "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "quality-1",
                                "function": {"name": "quality_report", "arguments": "{}"},
                            }
                        ]
                    }
                )
            else:
                result = last_tool if isinstance(last_tool, str) else ""
                if "quality_report: FAIL" in result:
                    verdict = "FAIL"
                elif "quality_report: PASS" in result:
                    verdict = "PASS"
                else:
                    verdict = "INCOMPLETE"
                print("quality_verdict", verdict, flush=True)
                for word in f"Quality verdict: {verdict}. The report lists every check.".split(
                    " "
                ):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "DOCSTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit({"reasoning_content": "searching local docs "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "docs-search-1",
                                "function": {
                                    "name": "docs_search",
                                    "arguments": json.dumps(
                                        {"query": "Object.bound_box", "k": 3}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit({"reasoning_content": "reading the pack "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "docs-read-1",
                                "function": {
                                    "name": "docs_read",
                                    "arguments": json.dumps(
                                        {
                                            "id": "blender-5.2/portside/gotchas",
                                            "limit": 20,
                                        }
                                    ),
                                },
                            }
                        ]
                    }
                )
            else:
                emit({"reasoning_content": "docs lookup complete "})
                for word in "The local docs lookup completed.".split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "GENERALTEST" and not any(
            m.get("role") == "tool" for m in msgs
        ):
            emit({"content": "Delegating the isolated work. "})
            args = json.dumps(
                {
                    "agent": "general",
                    "description": "write a worktree proof",
                    "prompt": "Create proof.txt with the text 'general worktree proof' and report.",
                }
            )
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": "general-1",
                            "function": {"name": "task", "arguments": args},
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "SHELLSTOP" in user_text and not any(m.get("role") == "tool" for m in msgs):
            emit({"content": "Starting a long shell. "})
            args = json.dumps(
                {"command": "ping -n 120 127.0.0.1", "timeout_secs": 300}
            )
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": "stop-1",
                            "function": {"name": "shell", "arguments": args},
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BUILDLOOP" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count >= 3:
                for word in "Build loop scenario finished.".split(" "):
                    emit({"content": word + " "})
                emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
                self.wfile.write(b"data\n")
                self.wfile.flush()
                self.close_connection = True
                return
            version = "1.0" if tool_count % 2 == 0 else "1.1"
            content = f'plugins {{\n    id("example") version "{version}"\n}}\n'
            args = json.dumps({"path": "build.gradle.kts", "content": content})
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": f"bl-{tool_count}",
                            "function": {"name": "write", "arguments": args},
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 40, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "LOOPTEST" in user_text:
            line = "Actually, let me reconsider the same paragraph over and over again. "
            for _ in range(12):
                emit({"content": line + "\n\n"})
                time.sleep(0.05)
            emit({}, {"prompt_tokens": 50, "completion_tokens": 200})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "MISSIONPAUSE" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            if not tools:
                args = json.dumps(
                    {
                        "goal": "prove mission resume",
                        "steps": [{"text": "finish the resume test", "status": "in_progress"}],
                        "features": [{"id": "F1", "text": "resume prompt is seen", "passes": False}],
                        "progress": "waiting for restart",
                    }
                )
                emit({"content": "Setting a paused mission. "})
                emit({"tool_calls": [{"index": 0, "id": "mp-1", "function": {"name": "mission", "arguments": args}}]})
                emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            else:
                answer = "BLOCKED: paused for the resume test"
                for word in answer.split(" "):
                    emit({"content": word + " "})
                emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "CALC.PY" in user_text and "TEST_CALC.PY" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            n = len(tools)
            if n == 0:
                emit({"content": "Reading the fixture. "})
                emit({"tool_calls": [{"index": 0, "id": "ev-1", "function": {"name": "read", "arguments": json.dumps({"path": "calc.py"})}}]})
            elif n == 1:
                emit({"content": "Fixing add. "})
                emit({"tool_calls": [{"index": 0, "id": "ev-2", "function": {"name": "edit", "arguments": json.dumps({"path": "calc.py", "oldString": "    return a - b", "newString": "    return a + b"})}}]})
            elif n == 2:
                emit({"content": "Running the gate. "})
                emit({"tool_calls": [{"index": 0, "id": "ev-3", "function": {"name": "run_gate", "arguments": "{}"}}]})
            elif n == 3:
                emit({"content": "Independent review. "})
                emit({"tool_calls": [{"index": 0, "id": "ev-4", "function": {"name": "task", "arguments": json.dumps({"agent": "review", "description": "eval review", "prompt": "EVALREVIEW"})}}]})
            else:
                answer = "EVAL COMPLETE"
                for word in answer.split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "PROCTEST" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            plan = [
                ("process_start", {"name": "proctest", "command": "ping -n 60 127.0.0.1"}, "Starting a process. "),
                ("process_list", {}, "Listing. "),
                ("process_logs", {"name": "proctest", "tail": 5}, "Reading logs. "),
                ("process_stop", {"name": "proctest"}, "Stopping. "),
                ("process_list", {}, "Checking. "),
            ]
            n = len(tools)
            if n < len(plan):
                name, a, text = plan[n]
                emit({"content": text})
                emit({"tool_calls": [{"index": 0, "id": f"proc-{n}", "function": {"name": name, "arguments": json.dumps(a)}}]})
            else:
                answer = "PROCTEST COMPLETE"
                for word in answer.split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "LSPTEST" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            plan = [
                ("lsp_status", {}, "Checking LSP. "),
                ("lsp_diagnostics", {"path": "src/main.rs", "timeout_secs": 5}, "Diagnostics. "),
                ("lsp_definition", {"path": "src/main.rs", "line": 2, "column": 9}, "Definition. "),
                ("lsp_references", {"path": "src/main.rs", "line": 2, "column": 9}, "References. "),
                ("lsp_hover", {"path": "src/main.rs", "line": 2, "column": 9}, "Hover. "),
                ("lsp_symbols", {"query": "fake"}, "Symbols. "),
                ("repo_map", {"query": "fake_symbol", "limit": 10}, "Semantic map. "),
            ]
            n = len(tools)
            if n < len(plan):
                name, a, text = plan[n]
                emit({"content": text})
                emit({"tool_calls": [{"index": 0, "id": f"lsp-{n}", "function": {"name": name, "arguments": json.dumps(a)}}]})
            else:
                answer = "LSPTEST COMPLETE"
                for word in answer.split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "MOBILELOOP" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            n = len(tools)
            plan = [
                ("mobile_info", {}, "Checking the project. "),
                ("mobile_build", {"variant": "debug"}, "Building. "),
                ("mobile_install", {"serial": ""}, "Installing. "),
                ("mobile_launch", {"serial": "", "package": "com.example.app", "activity": ".MainActivity"}, "Launching. "),
                ("mobile_snapshot", {"serial": ""}, "Dumping the UI. "),
                ("mobile_click", {"serial": "", "x": 10, "y": 20}, "Clicking. "),
                ("mobile_screenshot", {"serial": ""}, "Capturing. "),
            ]
            if n < len(plan):
                name, a, text = plan[n]
                emit({"content": text})
                emit({"tool_calls": [{"index": 0, "id": f"ml-{n}", "function": {"name": name, "arguments": json.dumps(a)}}]})
            elif "mobile_screenshot" in str(tools[-1].get("content")):
                emit({"content": "Reviewing the screenshot. "})
                emit({"tool_calls": [{"index": 0, "id": "ml-r", "function": {"name": "task", "arguments": json.dumps({"agent": "review", "description": "mobile screenshot", "prompt": "MOBILESHOT review. Return VERDICT.", "images": []})}}]})
            else:
                answer = "MOBILELOOP COMPLETE"
                for word in answer.split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "MOBILETEST" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            if not tools:
                emit({"content": "Checking the mobile project. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "mob-1",
                                "function": {"name": "mobile_info", "arguments": "{}"},
                            }
                        ]
                    }
                )
            elif len(tools) == 1:
                emit({"content": "Capturing the screen. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "mob-2",
                                "function": {
                                    "name": "mobile_screenshot",
                                    "arguments": json.dumps({"serial": ""}),
                                },
                            }
                        ]
                    }
                )
            else:
                last_tool = str(tools[-1].get("content"))
                if "mobile_screenshot" in last_tool or "saved" in last_tool.lower():
                    emit({"content": "Asking for the visual review. "})
                    emit(
                        {
                            "tool_calls": [
                                {
                                    "index": 0,
                                    "id": "mob-3",
                                    "function": {
                                        "name": "task",
                                        "arguments": json.dumps(
                                            {
                                                "agent": "review",
                                                "description": "mobile visual review",
                                                "prompt": "MOBILESHOT review. Return VERDICT.",
                                                "images": [],
                                            }
                                        ),
                                    },
                                }
                            ]
                        }
                    )
                else:
                    answer = "MOBILETEST COMPLETE"
                    for word in answer.split(" "):
                        emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "REVIEWTEST" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            last_l = (last or "").lower()
            last_tool = str(tools[-1].get("content")) if tools else ""
            if not tools:
                args = json.dumps(
                    {"path": "tmp/review-proof.txt", "content": "review proof\n"}
                )
                emit({"content": "Writing the proof. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "rw-1",
                                "function": {"name": "create_file", "arguments": args},
                            }
                        ]
                    }
                )
            elif "returned verdict: fail" in last_l:
                emit({"content": "Fixing the finding and reviewing again. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "rv-2",
                                "function": {
                                    "name": "task",
                                    "arguments": json.dumps(
                                        {
                                            "agent": "review",
                                            "description": "second review",
                                            "prompt": "REVIEWTEST second review. Return VERDICT.",
                                        }
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif "independent review" in last_l:
                emit({"content": "Running the first review. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "rv-1",
                                "function": {
                                    "name": "task",
                                    "arguments": json.dumps(
                                        {
                                            "agent": "review",
                                            "description": "first review",
                                            "prompt": "REVIEWTEST first review. Return VERDICT.",
                                        }
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif "VERDICT: PASS" in last_tool:
                answer = "REVIEWTEST COMPLETE WITH PASS"
                for word in answer.split(" "):
                    emit({"content": word + " "})
            else:
                emit({"content": "Done; waiting for the review gate. "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "PARTEST" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            if not tools:
                calls = []
                for i in range(3):
                    calls.append(
                        {
                            "index": i,
                            "id": f"part-{i}",
                            "function": {
                                "name": "task",
                                "arguments": json.dumps(
                                    {
                                        "agent": "explore",
                                        "description": f"parallel probe {i}",
                                        "prompt": f"PARTEST probe {i}",
                                    }
                                ),
                            },
                        }
                    )
                emit({"content": "Running three probes in parallel. "})
                emit({"tool_calls": calls})
            else:
                answer = f"PARTEST RESULT {len(tools)} REPORTS"
                for word in answer.split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BGTEST2" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            if not tools:
                args = json.dumps(
                    {
                        "agent": "explore",
                        "description": "background probe two",
                        "prompt": "BGTEST2 probe: report the delegated marker.",
                        "background": True,
                    }
                )
                emit({"content": "Delegating without waiting. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bg2-1",
                                "function": {"name": "task", "arguments": args},
                            }
                        ]
                    }
                )
            elif len(tools) == 1:
                time.sleep(1.5)
                emit({"content": "Doing a short task while the child runs. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bg2-2",
                                "function": {
                                    "name": "todo",
                                    "arguments": json.dumps(
                                        {"items": [{"text": "keep working", "status": "in_progress"}]}
                                    ),
                                },
                            }
                        ]
                    }
                )
            else:
                seen = "BACKGROUND CHILD REPORT" in str(msgs)
                answer = "BG2 PARENT " + ("SAW REPORT" if seen else "MISSED REPORT")
                for word in answer.split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "BGTEST" in user_text:
            tools = [m for m in msgs if m.get("role") == "tool"]
            if not tools:
                args = json.dumps(
                    {
                        "agent": "explore",
                        "description": "background probe",
                        "prompt": "BGTEST probe: report the delegated marker.",
                        "background": True,
                    }
                )
                emit({"content": "Delegating in the background. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bg-1",
                                "function": {"name": "task", "arguments": args},
                            }
                        ]
                    }
                )
            elif "BACKGROUND SUBAGENT STARTED" in str(tools[-1].get("content")):
                emit({"content": "Waiting for the child. "})
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "bg-2",
                                "function": {
                                    "name": "task_wait",
                                    "arguments": json.dumps({"timeout_secs": 15}),
                                },
                            }
                        ]
                    }
                )
            else:
                seen = "BACKGROUND CHILD REPORT" in str(tools[-1].get("content"))
                answer = "BG PARENT " + ("SAW REPORT" if seen else "MISSED REPORT")
                for word in answer.split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "FEATURETEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if "feature list still has failing" in last.lower():
                args = json.dumps(
                    {
                        "features": [
                            {
                                "id": "F1",
                                "text": "the proof exists",
                                "passes": True,
                                "evidence": "tmp/feature-proof.txt created",
                            }
                        ],
                        "progress": "feature verified",
                    }
                )
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "feat-2",
                                "function": {"name": "mission", "arguments": args},
                            }
                        ]
                    }
                )
            elif tool_count == 0:
                args = json.dumps(
                    {
                        "goal": "prove the feature contract",
                        "acceptance": ["F1 passes with evidence"],
                        "features": [
                            {"id": "F1", "text": "the proof exists", "passes": False}
                        ],
                        "baseline": "feature-test",
                    }
                )
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "feat-1",
                                "function": {"name": "mission", "arguments": args},
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                args = json.dumps(
                    {"path": "tmp/feature-proof.txt", "content": "feature proof\n"}
                )
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "feat-3",
                                "function": {"name": "create_file", "arguments": args},
                            }
                        ]
                    }
                )
            else:
                for word in "Feature work is incomplete.".split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "independent review" in last.lower():
            emit({"content": "Running the independent review. "})
            args = json.dumps(
                {
                    "agent": "review",
                    "description": "independent evaluator",
                    "prompt": "Review the diff, the gate result, the quality verdict and the rubric. Return one report.",
                }
            )
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": "review-1",
                            "function": {"name": "task", "arguments": args},
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 60, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "SKILLTEST" and not any(
            m.get("role") == "tool" for m in msgs
        ):
            emit({"content": "Loading the deploy skill. "})
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": "skill-1",
                            "function": {
                                "name": "skill",
                                "arguments": json.dumps({"name": "deploy"}),
                            },
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "SKILLTEST":
            last_tool = next(
                (m.get("content") for m in reversed(msgs) if m.get("role") == "tool"), ""
            )
            answer = f"SKILL BODY: {str(last_tool)[:200]}"
            for word in answer.split(" "):
                emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 12})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "HTTPTEST" and not any(
            m.get("role") == "tool" for m in msgs
        ):
            emit({"content": "Calling the HTTP MCP echo tool. "})
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": "http-1",
                            "function": {
                                "name": "mcp__httptest__echo",
                                "arguments": json.dumps({"text": "hello-http"}),
                            },
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "CATALOGTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if tool_count == 0:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "cat-1",
                                "function": {
                                    "name": "mcp_tool_search",
                                    "arguments": json.dumps({"query": "hidden", "limit": 4}),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "cat-2",
                                "function": {
                                    "name": "mcp_tool_enable",
                                    "arguments": json.dumps(
                                        {"tools": ["mcp__httptest__hidden_tool"]}
                                    ),
                                },
                            }
                        ]
                    }
                )
            elif tool_count == 2:
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "cat-3",
                                "function": {
                                    "name": "mcp__httptest__hidden_tool",
                                    "arguments": json.dumps({"text": "catalog-ok"}),
                                },
                            }
                        ]
                    }
                )
            else:
                for word in "CATALOG TEST DONE: hidden tool enabled and called.".split(" "):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "REATEST" and not any(
            m.get("role") == "tool" for m in msgs
        ):
            emit({"content": "Inspecting the local PE with REA. "})
            args = json.dumps(
                {
                    "path": r"C:\Temp\portside\target\release\llm-client.exe"
                }
            )
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": "rea-1",
                            "function": {
                                "name": "mcp__rea__inspect_pe_imports",
                                "arguments": args,
                            },
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 80, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if "MISSIONTEST" in user_text:
            tool_count = sum(1 for m in msgs if m.get("role") == "tool")
            if "Mission mode: continue autonomously" in last:
                args = json.dumps(
                    {
                        "goal": "prove mission mode",
                        "steps": [
                            {"text": "write the proof", "status": "completed"},
                            {"text": "finish", "status": "completed"},
                        ],
                    }
                )
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "mission-done",
                                "function": {"name": "mission", "arguments": args},
                            }
                        ]
                    }
                )
            elif tool_count == 0:
                args = json.dumps(
                    {
                        "goal": "prove mission mode",
                        "steps": [
                            {"text": "write the proof", "status": "in_progress"},
                            {"text": "finish", "status": "pending"},
                        ],
                        "acceptance": ["the proof exists"],
                    }
                )
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "mission-start",
                                "function": {"name": "mission", "arguments": args},
                            }
                        ]
                    }
                )
            elif tool_count == 1:
                args = json.dumps(
                    {"path": "tmp/mission-proof.txt", "content": "mission proof\n"}
                )
                emit(
                    {
                        "tool_calls": [
                            {
                                "index": 0,
                                "id": "mission-write",
                                "function": {"name": "create_file", "arguments": args},
                            }
                        ]
                    }
                )
            else:
                for word in "Mission work is in progress; the plan still has an open step.".split(
                    " "
                ):
                    emit({"content": word + " "})
            emit({}, {"prompt_tokens": 60, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "SUBTEST" and not any(m.get("role") == "tool" for m in msgs):
            emit({"content": "Delegating the file read. "})
            args = json.dumps(
                {
                    "agent": "explore",
                    "description": "read the test file",
                    "prompt": "Read tmp/nested/new-test.txt and report its content.",
                }
            )
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": "t1",
                            "function": {"name": "task", "arguments": args},
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 60, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "SUBTEST2" and not any(m.get("role") == "tool" for m in msgs):
            emit({"content": "Launching two read-only researchers. "})
            calls = []
            for i, (path, label) in enumerate(
                (
                    ("tmp/nested/new-test.txt", "the test file"),
                    ("tmp", "the tmp folder"),
                )
            ):
                args = json.dumps(
                    {
                        "agent": "explore",
                        "description": label,
                        "prompt": f"Read {path} and report what you find.",
                    }
                )
                calls.append(
                    {
                        "index": i,
                        "id": f"t{i + 1}",
                        "function": {"name": "task", "arguments": args},
                    }
                )
            emit({"tool_calls": calls})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 10})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "TODOTEST" and not any(m.get("role") == "tool" for m in msgs):
            emit({"content": "Writing the plan. "})
            args = json.dumps(
                {
                    "items": [
                        {"text": "inspect the failure", "status": "in_progress"},
                        {"text": "edit the test", "status": "pending"},
                    ]
                }
            )
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": "d1",
                            "function": {"name": "todo", "arguments": args},
                        }
                    ]
                }
            )
            emit({}, {"prompt_tokens": 50, "completion_tokens": 8})
            self.wfile.write(b"data\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "CREATETEST" and not any(m.get("role") == "tool" for m in msgs):
            emit({"content": "I will create the addon file. "})
            time.sleep(0.15)
            args = '{"path":"tmp/nested/new-test.txt","content":"hello from harness\\n"}'
            emit({"tool_calls": [{"index": 0, "id": "n1", "function": {"name": "create_file", "arguments": args}}]})
            emit({}, {"prompt_tokens": 60, "completion_tokens": 8})
            self.wfile.write(b"data\n"); self.wfile.flush(); self.close_connection = True
            return

        if last.strip().upper() == "RUNTTEST" and not any(m.get("role") == "tool" for m in msgs):
            args = '{"command":"echo run-ok","timeout_secs":10}'
            emit({"tool_calls": [{"index": 0, "id": "r1", "function": {"name": "run_command", "arguments": args}}]})
            emit({}, {"prompt_tokens": 60, "completion_tokens": 8})
            self.wfile.write(b"data\n"); self.wfile.flush(); self.close_connection = True
            return

        if last.strip().upper() == "PATCHTEST" and not any(m.get("role") == "tool" for m in msgs):
            args = '{"path":"tmp/patch-test.txt","base_hash":"b6285c57e8797db5d4c51c80d6f11938afda9b11c6a003549709189e9b4b92a2","edits":[{"old":"two","new":"TWO"}]}'
            emit({"tool_calls": [{"index": 0, "id": "c1", "function": {"name": "apply_patch", "arguments": args}}]})
            emit({}, {"prompt_tokens": 70, "completion_tokens": 8})
            self.wfile.write(b"data\n"); self.wfile.flush(); self.close_connection = True
            return

        raw_user = " ".join(
            str(m.get("content")) for m in msgs[:3] if m.get("role") == "user"
        ).upper()
        followup = (
            ("CREATETEST" in raw_user or "PATCHTEST" in raw_user)
            and any(m.get("role") == "tool" for m in msgs)
        )

        # A reasoning block first, so the Thought chip is visible.
        # Harness probes below.
        if not followup:
            for piece in ("Let me ", "look at ", "this. "):
                if req.get("temperature") is not None:
                    emit({"reasoning_content": piece})
                    time.sleep(0.18)
        else:
            # Make the gap after an applied tool call visible, like a real
            # reasoning model; the UI must keep the prior round on screen.
            time.sleep(6)
            for i in range(24):
                emit({"reasoning_content": f"checking result {i}. "})
                time.sleep(0.25)

        # A tool round: the app advertises tools only when the web toggle is on.
        # Answer a tool call with an unknown tool so the round is exercised
        # without touching the network; the follow-up round sees role:"tool".
        if last.strip().upper() == "MCPTEST" and not any(m.get("role") == "tool" for m in msgs):
            names = [
                (t.get("function") or {}).get("name")
                for t in (req.get("tools") or [])
                if t.get("type") == "function"
            ]
            mcp = [name for name in names if name and name.startswith("mcp__")]
            print("mcptest", json.dumps(mcp), flush=True)
            answer = (
                f"MCP tools seen: {len(mcp)}. " + ", ".join(mcp)
                if mcp
                else "MCP tools seen: 0."
            )
            for word in answer.split(" "):
                emit({"content": word + " "})
            emit({}, {"prompt_tokens": 60, "completion_tokens": len(answer.split())})
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if last.strip().upper() == "TOOLTEST" and not any(m.get("role") == "tool" for m in msgs):
            emit({"reasoning_content": "I should use a tool. "})
            time.sleep(0.15)
            name = "read_file" if req.get("tools") else "no_such_tool"
            arguments = (
                json.dumps({"path": "src/web/app.rs", "start": 1, "end": 8})
                if name == "read_file"
                else "{}"
            )
            emit(
                {
                    "tool_calls": [
                        {
                            "index": 0,
                            "id": "call_1",
                            "function": {"name": name, "arguments": arguments},
                        }
                    ]
                }
            )
            time.sleep(0.1)
            emit({}, {"prompt_tokens": 30, "completion_tokens": 4})
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
            self.close_connection = True
            return

        if image:
            answer = "I can see the image you attached. It is a mock reply, so this proves the image went through the request body."
        elif last.strip():
            answer = f'You said "{last.strip()[:80]}". This is a mock stream: each word arrives as its own delta, so the bubble, stats and context meter all update.'
        else:
            answer = "This is a mock stream."

        for word in answer.split(" "):
            emit({"content": word + " "})
            time.sleep(0.055)

        emit({}, {"prompt_tokens": 42, "completion_tokens": len(answer.split())})
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()
        self.close_connection = True


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8000
    print(f"mock OpenAI on http://127.0.0.1:{port}", flush=True)
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
