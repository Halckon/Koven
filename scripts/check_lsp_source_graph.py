#!/usr/bin/env python3
"""Exercise an exported report/textkit graph through the LSP stdio protocol."""

import argparse
import json
from pathlib import Path
import subprocess
from threading import Timer


ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "crates/lang-cli/tests/fixtures/local-workspace/apps/report/project.toml"


def send(server, method, params, request_id=None):
    message = {"jsonrpc": "2.0", "method": method, "params": params}
    if request_id is not None:
        message["id"] = request_id
    body = json.dumps(message).encode("utf-8")
    server.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body)
    server.stdin.flush()


def receive(server):
    headers = {}
    while (line := server.stdout.readline()) != b"\r\n":
        if not line:
            raise RuntimeError("LSP closed stdout before the expected message")
        name, value = line.split(b":", 1)
        headers[name.lower()] = value.strip()
    return json.loads(server.stdout.read(int(headers[b"content-length"])))


def definition(server, request_id, app_uri):
    # report/Main.ko, the call to message() inside println.
    send(server, "textDocument/definition", {
        "textDocument": {"uri": app_uri}, "position": {"line": 7, "character": 19}
    }, request_id)
    publications = {}
    while True:
        message = receive(server)
        if "id" in message:
            assert message["id"] == request_id, message
            return message["result"], publications
        assert message["method"] == "textDocument/publishDiagnostics", message
        params = message["params"]
        assert params["uri"] not in publications, params
        publications[params["uri"]] = params


def check(graph, lsp_command):
    sources = {source["project"]: source for source in graph["sources"]}
    app_uri, lib = sources["report"]["uri"], sources["textkit"]
    lib_doc = {"uri": lib["uri"]}
    target = {**lib_doc, "range": {"start": {"line": 4, "character": 11},
                                   "end": {"line": 4, "character": 18}}}
    with subprocess.Popen(lsp_command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as server:
        deadline = Timer(60, server.kill)
        deadline.start()
        try:
            send(server, "initialize", {"capabilities": {}, "workspaceFolders": [
                {"uri": MANIFEST.parent.as_uri(), "name": "report"}
            ], "initializationOptions": {
                "koven": {"sourceGraph": graph}
            }}, 1)
            initialized = receive(server)
            assert initialized.get("id") == 1 and "result" in initialized, initialized
            send(server, "initialized", {})
            location, base = definition(server, 2, app_uri)
            assert location == target, (location, target)
            assert set(base) == {app_uri, lib["uri"]}, base
            assert all(p["diagnostics"] == [] and p.get("version") is None
                       for p in base.values()), base

            send(server, "textDocument/didOpen", {"textDocument": {
                **lib_doc, "text": lib["text"], "version": 1, "languageId": "koven"
            }})
            location, opened = definition(server, 3, app_uri)
            assert location == target and opened[lib["uri"]]["version"] == 1, (location, opened)
            assert opened[app_uri] == base[app_uri], opened

            # Removing cross-project visibility must invalidate the untouched report.
            internal = lib["text"].replace("public fun message()", "internal fun message()")
            assert internal != lib["text"]
            send(server, "textDocument/didChange", {"textDocument": {**lib_doc, "version": 2},
                                                   "contentChanges": [{"text": internal}]})
            _, changed = definition(server, 4, app_uri)
            diagnostics = changed[app_uri]["diagnostics"]
            assert changed[lib["uri"]]["version"] == 2, changed
            assert any(d["code"] == "L0149" and d["range"] == {
                "start": {"line": 3, "character": 15}, "end": {"line": 3, "character": 22}
            } for d in diagnostics), diagnostics

            if "--workspace-manifest" in lsp_command:
                # A save and a watched manifest must not replace the explicit graph baseline.
                send(server, "textDocument/didSave", {"textDocument": lib_doc, "text": internal})
                send(server, "workspace/didChangeWatchedFiles", {"changes": [
                    {"uri": MANIFEST.as_uri(), "type": 2}
                ]})
            send(server, "textDocument/didClose", {"textDocument": lib_doc})
            location, restored = definition(server, 5, app_uri)
            assert location == target and restored == base, (location, restored)
            send(server, "shutdown", None, 6)
            response = receive(server)
            assert response["id"] == 6 and response["result"] is None, response
            send(server, "exit", None)
            assert server.wait(timeout=10) == 0
        finally:
            deadline.cancel()
            if server.poll() is None:
                server.kill()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="freshly built kovenc binary")
    parser.add_argument("lsp", type=Path, help="freshly built lang-lsp binary")
    args = parser.parse_args()
    graph = json.loads(subprocess.check_output(
        [args.cli.resolve(), "source-set", "--project", MANIFEST, "--graph"], timeout=30
    ))
    for options in ([], ["--workspace-manifest"]):
        check(graph, [args.lsp.resolve(), *options])
    print("LSP report/textkit graph: cross-project definition, edit diagnostics and close verified")
