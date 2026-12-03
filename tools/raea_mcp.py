#!/usr/bin/env python3
"""Minimal raea MCP server: CPU-only helpers for local agents.

Tools that render (raea check/render/bake) are deliberately absent: they need
the GPU the local model is holding. `raea_request_render` writes the lease
request instead, so an external supervisor can stop the model, render, and
restart it.

Stdio JSON-RPC only, standard library only.
"""
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

if hasattr(sys.stdout, "reconfigure"):
    sys.stdin.reconfigure(encoding="utf-8", errors="replace")
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")

SERVER = {"name": "raea", "version": "0.1.0"}
PROTOCOL = "2024-11-05"
RAEA = (
    os.environ.get("RAEA_EXE")
    or shutil.which("raea")
    or os.path.join(os.environ.get("USERPROFILE", ""), ".raea", "bin", "raea.exe")
)
CAP = 24_000


def text_result(text: str, error: bool = False) -> dict:
    if len(text) > CAP:
        text = text[:CAP] + f"\n... truncated ({len(text)} chars)"
    return {
        "content": [{"type": "text", "text": text}],
        "isError": error,
    }


def project_dir(args: dict) -> Path:
    raw = (args.get("project") or os.environ.get("PORTSIDE_PROJECT") or "").strip()
    if not raw:
        raise ValueError("project is required (the raea project folder)")
    path = Path(raw).expanduser().resolve()
    if not path.is_dir():
        raise ValueError(f"not a folder: {path}")
    return path


def inside(root: Path, rel: str) -> Path:
    rel = (rel or "").strip()
    if not rel:
        raise ValueError("path is required")
    path = (root / rel).resolve()
    try:
        path.relative_to(root)
    except ValueError:
        raise ValueError(f"{rel} escapes the project")
    return path


def run(root: Path, argv: list[str], timeout: int = 180) -> tuple[str, bool]:
    if not RAEA or not Path(RAEA).is_file():
        return (f"raea executable not found (tried {RAEA!r})", True)
    try:
        proc = subprocess.run(
            [RAEA, *argv],
            cwd=str(root),
            capture_output=True,
            text=True,
            timeout=timeout,
            encoding="utf-8",
            errors="replace",
        )
    except subprocess.TimeoutExpired:
        return (f"raea {' '.join(argv)} timed out after {timeout}s", True)
    except OSError as exc:
        return (f"raea failed to start: {exc}", True)
    output = proc.stdout or ""
    if proc.stderr:
        output = (output + "\n" + proc.stderr).strip()
    if not output:
        output = f"raea {' '.join(argv)} exited {proc.returncode} with no output"
    return (output, proc.returncode != 0)


def tools() -> list[dict]:
    return [
        {
            "name": "raea_context",
            "description": "Read the project's brief, look, and the guides its modes need, in order. CPU-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string", "description": "Absolute raea project folder"}
                },
                "required": ["project"],
            },
        },
        {
            "name": "raea_skill",
            "description": "Print the installed raea agent skill, or one topic (bevy, blender, raea, threejs, video-decompiler). CPU-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "topic": {"type": "string", "description": "Optional skill topic"}
                },
            },
        },
        {
            "name": "raea_solid_info",
            "description": "Inspect a raea Manifold solid .ts file: volume, bounds, pieces, genus. CPU-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "file": {"type": "string", "description": "Project-relative .ts solid file"},
                    "json": {"type": "boolean", "description": "Request JSON output"}
                },
                "required": ["project", "file"],
            },
        },
        {
            "name": "raea_solid_export",
            "description": "Export a raea Manifold solid .ts file to a GLB inside the project. CPU-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "file": {"type": "string"},
                    "out": {"type": "string", "description": "Project-relative .glb path"},
                    "part": {"type": "string", "description": "Optional part name"}
                },
                "required": ["project", "file", "out"],
            },
        },
        {
            "name": "raea_gen_check",
            "description": "Check a GLB/GLTF model's size, triangles and origin with raea gen check. CPU-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "file": {"type": "string"},
                    "height": {"type": "number", "description": "Expected height in metres"}
                },
                "required": ["project", "file"],
            },
        },
        {
            "name": "raea_findings",
            "description": "Read raea's recorded findings for the project. CPU-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "query": {"type": "string", "description": "Optional search text"}
                },
                "required": ["project"],
            },
        },
        {
            "name": "raea_request_audio",
            "description": "Write out/audio-request.json for the external audio lease. Uses raea's local SAO foley model after the model stops; does not run the GPU now. Use as the last action, then end the turn.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "prompt": {"type": "string", "description": "Physical sound description, no music"},
                    "seconds": {"type": "number", "description": "0.5 to 47, default 4"},
                    "seed": {"type": "integer", "description": "Optional seed"},
                    "out": {"type": "string", "description": "Project-relative .wav path"}
                },
                "required": ["project", "prompt", "out"],
            },
        },
        {
            "name": "raea_request_render",
            "description": "Write out/render-request.json for the external render lease. Does not render or use the GPU. Use as the last action, then end the turn.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": {"type": "string"},
                    "config": {"type": "string", "description": "Project-relative lease config, e.g. tools/render-lease.road-section.json"},
                    "request": {"type": "string", "description": "Optional request path, default out/render-request.json"}
                },
                "required": ["project", "config"],
            },
        },
    ]


def call(name: str, args: dict) -> dict:
    try:
        if name == "raea_skill":
            topic = (args.get("topic") or "").strip()
            root = Path.cwd()
            out, err = run(root, ["skill"] + ([topic] if topic else []), timeout=60)
            return text_result(out, err)
        if name == "raea_request_audio":
            root = project_dir(args)
            prompt = str(args.get("prompt") or "").strip()
            if not prompt:
                raise ValueError("prompt is required")
            out = inside(root, str(args.get("out") or ""))
            if out.suffix.lower() != ".wav":
                raise ValueError("out must be a .wav path")
            out.parent.mkdir(parents=True, exist_ok=True)
            request = root / "out" / "audio-request.json"
            request.parent.mkdir(parents=True, exist_ok=True)
            payload = {
                "config": "tools/render-lease.audio.json",
                "kind": "sao",
                "prompt": prompt,
                "seconds": float(args.get("seconds") or 4),
                "seed": int(args.get("seed") or 0),
                "out": out.relative_to(root).as_posix(),
            }
            request.write_text(json.dumps(payload, indent=2), encoding="utf-8")
            return text_result(
                f"audio request written to {request.relative_to(root).as_posix()} -> "
                f"{out.relative_to(root).as_posix()}. The external audio lease will stop the "
                "model, run SAO, and restart it. End the turn now."
            )
        if name == "raea_request_render":
            root = project_dir(args)
            config = inside(root, str(args.get("config") or ""))
            if not config.is_file():
                raise ValueError(f"lease config not found: {config}")
            rel = (args.get("request") or "out/render-request.json").strip()
            request = inside(root, rel)
            request.parent.mkdir(parents=True, exist_ok=True)
            request.write_text(
                json.dumps({"config": config.relative_to(root).as_posix()}, indent=2),
                encoding="utf-8",
            )
            return text_result(
                f"render request written to {request.relative_to(root).as_posix()} "
                f"with {config.relative_to(root).as_posix()}. The external lease will stop "
                "the model, run raea check and render, then restart it. End the turn now."
            )
        root = project_dir(args)
        if name == "raea_context":
            out, err = run(root, ["context", "."], timeout=60)
        elif name == "raea_solid_info":
            file = inside(root, str(args.get("file") or ""))
            argv = ["solid", "info", str(file)]
            if args.get("json"):
                argv.append("--json")
            out, err = run(root, argv, timeout=180)
        elif name == "raea_solid_export":
            file = inside(root, str(args.get("file") or ""))
            out = inside(root, str(args.get("out") or ""))
            out.parent.mkdir(parents=True, exist_ok=True)
            argv = ["solid", "export", str(file), "-o", str(out)]
            part = str(args.get("part") or "").strip()
            if part:
                argv.extend(["--part", part])
            text, err = run(root, argv, timeout=180)
            if out.is_file():
                text += f"\nwrote {out.relative_to(root).as_posix()} ({out.stat().st_size} bytes)"
            out, err = text, err
        elif name == "raea_gen_check":
            file = inside(root, str(args.get("file") or ""))
            argv = ["gen", "check", str(file)]
            if args.get("height") is not None:
                argv.extend(["--h", str(args["height"])])
            out, err = run(root, argv, timeout=180)
        elif name == "raea_findings":
            query = str(args.get("query") or "").strip()
            out, err = run(root, ["findings"] + ([query] if query else []), timeout=60)
        else:
            return text_result(f"unknown raea tool {name}", True)
        return text_result(out, err)
    except Exception as exc:  # noqa: BLE001 - report to the agent as a tool error
        return text_result(f"{name} failed: {exc}", True)


def respond(msg_id, result=None, error=None) -> None:
    payload = {"jsonrpc": "2.0", "id": msg_id}
    if error is not None:
        payload["error"] = error
    else:
        payload["result"] = result
    sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def main() -> None:
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError as exc:
            respond(None, error={"code": -32700, "message": f"parse error: {exc}"})
            continue
        method = msg.get("method")
        msg_id = msg.get("id")
        if method == "initialize":
            respond(
                msg_id,
                {
                    "protocolVersion": msg.get("params", {}).get("protocolVersion", PROTOCOL),
                    "capabilities": {"tools": {}},
                    "serverInfo": SERVER,
                },
            )
        elif method in ("notifications/initialized", "notifications/cancelled"):
            continue
        elif method == "ping":
            respond(msg_id, {})
        elif method == "tools/list":
            respond(msg_id, {"tools": tools()})
        elif method == "tools/call":
            params = msg.get("params") or {}
            name = params.get("name") or ""
            args = params.get("arguments") or {}
            respond(msg_id, call(name, args))
        else:
            respond(msg_id, error={"code": -32601, "message": f"unknown method {method}"})


if __name__ == "__main__":
    main()
