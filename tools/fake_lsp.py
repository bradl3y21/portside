"""Tiny fake LSP server for Portside's harness test.

Speaks Content-Length framed JSON-RPC on stdin/stdout. It advertises diagnostics,
definition, references, hover and workspace symbols with fixed results.
"""
import json
import sys

ROOT_URI = "file:///C:/fake"


def read_message():
    length = 0
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.decode("utf-8", "replace").strip()
        if not line:
            break
        if line.lower().startswith("content-length:"):
            length = int(line.split(":", 1)[1].strip())
    body = sys.stdin.buffer.read(length)
    return json.loads(body)


def send(payload):
    body = json.dumps(payload).encode("utf-8")
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body))
    sys.stdout.buffer.write(body)
    sys.stdout.buffer.flush()


def diagnostics(uri):
    send(
        {
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": [
                    {
                        "range": {
                            "start": {"line": 1, "character": 4},
                            "end": {"line": 1, "character": 9},
                        },
                        "severity": 1,
                        "source": "fake-lsp",
                        "code": "E001",
                        "message": "the fake server found an error",
                    }
                ],
            },
        }
    )


while True:
    msg = read_message()
    if msg is None:
        break
    method = msg.get("method")
    rid = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        ROOT_URI = params.get("rootUri") or ROOT_URI
        send(
            {
                "jsonrpc": "2.0",
                "id": rid,
                "result": {
                    "capabilities": {
                        "textDocumentSync": 1,
                        "definitionProvider": True,
                        "referencesProvider": True,
                        "hoverProvider": True,
                        "workspaceSymbolProvider": True,
                        "renameProvider": True,
                        "documentFormattingProvider": True,
                        "codeActionProvider": True,
                    }
                },
            }
        )
    elif method == "textDocument/didOpen":
        diagnostics(params["textDocument"]["uri"])
    elif method == "textDocument/didChange":
        diagnostics(params["textDocument"]["uri"])
    elif method == "textDocument/definition":
        uri = params["textDocument"]["uri"]
        send(
            {
                "jsonrpc": "2.0",
                "id": rid,
                "result": [
                    {
                        "uri": uri,
                        "range": {
                            "start": {"line": 2, "character": 0},
                            "end": {"line": 2, "character": 12},
                        },
                    }
                ],
            }
        )
    elif method == "textDocument/references":
        uri = params["textDocument"]["uri"]
        send(
            {
                "jsonrpc": "2.0",
                "id": rid,
                "result": [
                    {
                        "uri": uri,
                        "range": {
                            "start": {"line": 1, "character": 0},
                            "end": {"line": 1, "character": 5},
                        },
                    },
                    {
                        "uri": uri,
                        "range": {
                            "start": {"line": 3, "character": 2},
                            "end": {"line": 3, "character": 7},
                        },
                    },
                ],
            }
        )
    elif method == "textDocument/hover":
        send(
            {
                "jsonrpc": "2.0",
                "id": rid,
                "result": {
                    "contents": {
                        "kind": "markdown",
                        "value": "**fake_hover**\n\nA fake signature.",
                    }
                },
            }
        )
    elif method == "workspace/symbol":
        uri = ROOT_URI.rstrip("/") + "/src/main.rs"
        send(
            {
                "jsonrpc": "2.0",
                "id": rid,
                "result": [
                    {
                        "name": "fake_symbol",
                        "kind": 12,
                        "containerName": "Fake",
                        "location": {
                            "uri": uri,
                            "range": {
                                "start": {"line": 0, "character": 0},
                                "end": {"line": 0, "character": 1},
                            },
                        },
                    }
                ],
            }
        )
    elif method == "textDocument/rename":
        uri = params["textDocument"]["uri"]
        send(
            {
                "jsonrpc": "2.0",
                "id": rid,
                "result": {
                    "changes": {
                        uri: [
                            {
                                "range": {
                                    "start": {"line": 0, "character": 3},
                                    "end": {"line": 0, "character": 6},
                                },
                                "newText": "renamed",
                            }
                        ]
                    }
                },
            }
        )
    elif method == "textDocument/formatting":
        uri = params["textDocument"]["uri"]
        send(
            {
                "jsonrpc": "2.0",
                "id": rid,
                "result": [
                    {
                        "range": {
                            "start": {"line": 0, "character": 0},
                            "end": {"line": 0, "character": 0},
                        },
                        "newText": "// formatted\n",
                    }
                ],
            }
        )
    elif method == "textDocument/codeAction":
        uri = params["textDocument"]["uri"]
        send(
            {
                "jsonrpc": "2.0",
                "id": rid,
                "result": [
                    {
                        "title": "Add fake header",
                        "kind": "quickfix",
                        "isPreferred": True,
                        "edit": {
                            "changes": {
                                uri: [
                                    {
                                        "range": {
                                            "start": {"line": 0, "character": 0},
                                            "end": {"line": 0, "character": 0},
                                        },
                                        "newText": "// header\n",
                                    }
                                ]
                            }
                        },
                    },
                    {"title": "Run fake command", "kind": "quickfix", "command": "fake.command"},
                ],
            }
        )
    elif method == "shutdown":
        send({"jsonrpc": "2.0", "id": rid, "result": None})
    elif method == "exit":
        break
