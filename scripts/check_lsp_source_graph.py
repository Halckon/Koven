#!/usr/bin/env python3
"""Exercise explicit and automatically discovered project graphs through the LSP stdio protocol."""

import argparse
from contextlib import contextmanager
import json
from pathlib import Path
from shutil import copytree
import subprocess
from tempfile import TemporaryDirectory
from threading import Timer


ROOT = Path(__file__).resolve().parents[1]
WORKSPACE = ROOT / "crates/lang-cli/tests/fixtures/local-workspace"
MANIFEST = WORKSPACE / "apps/report/project.toml"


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


def definition(server, request_id, app_uri, line=7):
    # Both apps call message() inside println at the same position.
    send(server, "textDocument/definition", {
        "textDocument": {"uri": app_uri}, "position": {"line": line, "character": 19}
    }, request_id)
    publications = {}
    while True:
        message = receive(server)
        if "id" in message:
            assert message["id"] == request_id and "result" in message, message
            return message["result"], publications
        assert message["method"] == "textDocument/publishDiagnostics", message
        params = message["params"]
        assert params["uri"] not in publications, params
        publications[params["uri"]] = params


@contextmanager
def session(lsp_command, folder, settings):
    with subprocess.Popen(lsp_command, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as server:
        deadline = Timer(60, server.kill)
        deadline.start()
        try:
            send(server, "initialize", {"capabilities": {}, "workspaceFolders": [
                {"uri": folder.as_uri(), "name": folder.name}
            ], "initializationOptions": {"koven": settings}}, 1)
            initialized = receive(server)
            assert initialized.get("id") == 1 and "result" in initialized, initialized
            send(server, "initialized", {})
            yield server
            send(server, "shutdown", None, 99)
            response = receive(server)
            assert response["id"] == 99 and response["result"] is None, response
            send(server, "exit", None)
            assert server.wait(timeout=10) == 0
        finally:
            deadline.cancel()
            if server.poll() is None:
                server.kill()


def message_location(uri, line):
    return {"uri": uri, "range": {"start": {"line": line, "character": 11},
                                  "end": {"line": line, "character": 18}}}


def check(graph, lsp_command):
    sources = {source["project"]: source for source in graph["sources"]}
    app_uri, lib = sources["report"]["uri"], sources["textkit"]
    lib_doc = {"uri": lib["uri"]}
    target = message_location(lib["uri"], 4)
    with session(lsp_command, MANIFEST.parent, {"sourceGraph": graph}) as server:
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


def select_member(server, member):
    send(server, "workspace/didChangeConfiguration", {"settings": {"koven": {"member": member}}})


def update_manifest(server, manifest, text):
    manifest.write_text(text, encoding="utf-8")
    send(server, "workspace/didChangeWatchedFiles", {"changes": [
        {"uri": manifest.as_uri(), "type": 2}
    ]})


def expect_reload_error(server):
    message = receive(server)
    assert message["method"] == "window/showMessage", message
    assert message["params"]["type"] == 1 and message["params"]["message"], message


def check_discovery(lsp, root):
    command = [lsp, "--workspace-manifest"]
    report = root / "apps/report"
    report_uri = (report / "src/report/Main.ko").as_uri()
    audit_uri = (root / "apps/audit/src/audit/Main.ko").as_uri()
    lib = root / "libs/textkit/src/textkit/Message.ko"
    manifest = root / "libs/textkit/project.toml"
    extra = root / "libs/textkit/extra/textkit/Extra.ko"

    def verify(request_id, app_uri, expected, overlay=True):
        # One unsaved leading newline moves the definition without changing its name.
        location, publications = definition(server, request_id, app_uri)
        assert location == message_location(lib.as_uri(), 5 if overlay else 4), location
        assert set(publications) == expected, publications
        for uri, params in publications.items():
            version = 7 if overlay and uri == lib.as_uri() else None
            assert params.get("version") == version and params["diagnostics"] == [], params

    report_graph = {report_uri, lib.as_uri()}
    with session(command, root, {"member": "report"}) as server:
        verify(2, report_uri, report_graph, overlay=False)
        send(server, "textDocument/didOpen", {"textDocument": {
            "uri": lib.as_uri(), "text": "\n" + lib.read_text(encoding="utf-8"),
            "version": 7, "languageId": "koven"
        }})
        verify(3, report_uri, report_graph)
        select_member(server, "audit")
        # The closed report must get a final empty publication.
        verify(4, audit_uri, report_graph | {audit_uri})

        original = manifest.read_text(encoding="utf-8")
        update_manifest(server, manifest, "[project")
        expect_reload_error(server)
        verify(5, audit_uri, set())

        # Only the dependency manifest is notified. A fresh graph must include Extra.ko.
        extra.parent.mkdir(parents=True)
        extra.write_text("package textkit\n\npublic fun extra(): Int = 7\n", encoding="utf-8")
        update_manifest(server, manifest, original.replace('["src"]', '["src", "extra"]'))
        verify(6, audit_uri, {audit_uri, lib.as_uri(), extra.as_uri()})
        select_member(server, "missing")
        expect_reload_error(server)
        verify(7, audit_uri, set())
        select_member(server, "report")
        verify(8, report_uri, report_graph | {audit_uri, extra.as_uri()})
        update_manifest(server, manifest, original)
        verify(9, report_uri, report_graph | {extra.as_uri()})
        send(server, "textDocument/didClose", {"textDocument": {"uri": lib.as_uri()}})
        verify(10, report_uri, report_graph, overlay=False)

        # Repointing an edge must change the definition URI, even if package and text match.
        moved = copytree(root / "libs/textkit", root / "libs/replacement")
        replacement = (moved / "src/textkit/Message.ko").as_uri()
        app_manifest = report / "project.toml"
        changed = app_manifest.read_text(encoding="utf-8").replace("libs/textkit", "libs/replacement")
        update_manifest(server, app_manifest, changed)
        location, updated = definition(server, 11, report_uri)
        assert location == message_location(replacement, 4), location
        assert set(updated) == report_graph | {replacement}, updated
        assert all(not p["diagnostics"] for p in updated.values()), updated

        select_member(server, None)
        verify(12, audit_uri, report_graph | {replacement, audit_uri}, overlay=False)
        update_manifest(server, app_manifest, changed.replace("libs/replacement", "libs/textkit"))
        verify(13, audit_uri, {audit_uri, lib.as_uri()}, overlay=False)

        # A document outside the current member retains its version across reattachment.
        text = (report / "src/report/Main.ko").read_text(encoding="utf-8")
        send(server, "textDocument/didOpen", {"textDocument": {
            "uri": report_uri, "text": text, "version": 7, "languageId": "koven"
        }})
        assert receive(server)["params"]["version"] == 7
        send(server, "textDocument/didChange", {"textDocument": {"uri": report_uri, "version": 8},
            "contentChanges": [{"range": {"start": {"line": 0, "character": 0},
                                          "end": {"line": 0, "character": 0}}, "text": "// edited\n"}]})
        assert receive(server)["params"]["version"] == 8
        send(server, "textDocument/didChange", {"textDocument": {"uri": report_uri, "version": 7},
            "contentChanges": [{"text": "package report\n"}]})
        select_member(server, "report")
        location, restored = definition(server, 14, report_uri, line=8)
        assert restored[report_uri]["version"] == 8 and not restored[report_uri]["diagnostics"], restored
        assert location == message_location(lib.as_uri(), 4), location

    with session(command, report, {}) as server:
        verify(2, report_uri, report_graph, overlay=False)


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
    with TemporaryDirectory() as temp:
        check_discovery(args.lsp.resolve(), copytree(WORKSPACE, Path(temp).resolve() / "workspace"))
    print("LSP graphs: explicit input, automatic discovery, member switching and reload verified")
