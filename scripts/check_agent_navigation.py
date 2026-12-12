#!/usr/bin/env python3
"""Replay a real kovenc source set through lang-lsp, including unsaved edits."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from check_agent_pilot import (COMMAND_TIMEOUT, ROOT, check_output, invoke,
                               location as diagnostic_location, matches_fields, signatures)


MANIFEST = ('schema = "koven.project"\nversion = 1\n[project]\nname = "agent"\n'
            'language-version = "1"\nsource-roots = ["src"]\n')


def frame(method, params, request_id=None):
    message = {"jsonrpc": "2.0", "method": method, "params": params}
    if request_id is not None:
        message["id"] = request_id
    body = json.dumps(message, ensure_ascii=False).encode()
    return f"Content-Length: {len(body)}\r\n\r\n".encode() + body


def results(stream):
    replies = {}
    while stream:
        header, stream = stream.split(b"\r\n\r\n", 1)
        fields = dict(line.split(b":", 1) for line in header.lower().split(b"\r\n"))
        size = int(fields[b"content-length"])
        if not 0 < size <= len(stream):
            raise ValueError("invalid LSP frame length")
        message = json.loads(stream[:size])
        stream = stream[size:]
        if "id" in message:
            key = message["id"]
            if key in replies or "result" not in message or "error" in message:
                raise ValueError(f"unexpected LSP reply: {message!r}")
            replies[key] = message["result"]
    return replies


def location(document, line, column):
    # Both the original name and its alias span four UTF-16 code units.
    return {**document, "range": {"start": {"line": line, "character": column},
                                  "end": {"line": line, "character": column + 4}}}


def source_set(cli, manifest):
    raw, _ = invoke([cli, "source-set", "--project", manifest], manifest.parent)
    unit = json.loads(raw)
    return unit, {item["logicalPath"]: item["uri"] for item in unit["sources"]}


def session(lsp, root, unit, requests, last_id):
    options = {"koven": {"sourceSet": unit}}
    frames = [frame("initialize", {"capabilities": {}, "initializationOptions": options}, 1),
              frame("initialized", {})]
    frames.extend(requests)
    frames.extend([frame("shutdown", None, 99), frame("exit", None)])
    output = subprocess.check_output([lsp, "--diagnostic-context"], input=b"".join(frames),
                                     cwd=root, timeout=COMMAND_TIMEOUT)
    replies = results(output)
    if set(replies) != {99, *range(1, last_id + 1)} or replies[99] is not None:
        raise ValueError(f"unexpected response sequence: {list(replies)}")
    return replies


def check_references(state, refs, expected):
    if not isinstance(refs, list) or len(refs) != len(expected) or any(
            item not in refs for item in expected):
        raise ValueError(f"{state} references: {refs!r}")


def calibrate(cli, lsp, root):
    manifest = root / "project.toml"
    manifest.write_text(MANIFEST, encoding="utf-8")
    provider = root / "src/p/api.ko"
    consumer = root / "src/q/use.ko"
    for path in (provider, consumer):
        path.parent.mkdir(parents=True)
    disk = "package p\nfun make(): Int = 1\n"
    prefix = "fun use(): Int = /* 界é😀 */ "
    provider.write_text(disk, encoding="utf-8")
    consumer.write_text(f"package q\nimport p.make as Make\n{prefix}Make()\n", encoding="utf-8")
    unit, uris = source_set(cli, manifest)
    lib = {"uri": uris["p/api.ko"]}
    pos = {"line": 2, "character": len(prefix.encode("utf-16-le")) // 2}
    query = {"textDocument": {"uri": uris["q/use.ko"]}, "position": pos}
    frames = []
    opened = {"textDocument": {**lib, "version": 5, "languageId": "koven", "text": "\n" + disk}}

    def change(version, text):
        return {"textDocument": {**lib, "version": version}, "contentChanges": [{"text": text}]}

    # A stale full replacement must not move the target back to its disk location.
    states = [
        ("disk", b"", 1),
        ("open", frame("textDocument/didOpen", opened), 2),
        ("edit", frame("textDocument/didChange", change(7, "\n\n" + disk)), 3),
        ("stale", frame("textDocument/didChange", change(6, disk)), 3),
        ("close", frame("textDocument/didClose", {"textDocument": lib}), 1),
    ]
    for index, (_, event, _) in enumerate(states, 1):
        frames.extend([event, frame("textDocument/definition", query, index * 2),
                       frame("textDocument/references", {**query, "context": {
                           "includeDeclaration": True}}, index * 2 + 1)])
    replies = session(lsp, root, unit, frames, 2 * len(states) + 1)
    for index, (state, _, line) in enumerate(states, 1):
        definition = location(lib, line, 4)
        if replies[index * 2] != definition:
            raise ValueError(f"{state} definition: {replies[index * 2]!r}")
        user = query["textDocument"]
        expected = [definition, location(user, 1, 9), location(user, 1, 17),
                    location(user, 2, pos["character"])]
        check_references(state, replies[index * 2 + 1], expected)


def project_repairs(cli, lsp, root):
    """Trace a changed library contract to both branches of a broken caller."""
    provider = root / "src/lib/Leaf.ko"
    caller = root / "src/app/Wrap.ko"
    unrelated = root / "src/other/Helper.ko"
    for path in (provider, caller, unrelated):
        path.parent.mkdir(parents=True)
    provider.write_text("package lib\nfun leaf(spare: String, selected: String): "
                        "borrow String from spare = spare\n", encoding="utf-8")
    # The same parameter list and argument order are valid under the other contract.
    unrelated.write_text(
        "package other\nfun leaf(spare: String, selected: String): "
        "borrow String from selected = selected\n"
        "fun passthrough(source: String, second: String): borrow String from source = "
        "leaf(spare = second, selected = source)\n", encoding="utf-8",
    )
    manifest = root / "project.toml"
    manifest.write_text(MANIFEST, encoding="utf-8")
    check = [cli, "--message-format=json", "check", "--project", manifest]
    for alias, wrong, right in [
        ("", "leaf(second, source)", "leaf(source, second)"),
        (" as pick", "pick(spare = second, selected = source)",
         "pick(spare = source, selected = second)"),
    ]:
        source = f"""package app
import lib.leaf{alias}
fun nameOf(source: String, second: String, flag: Boolean): borrow String from source {{
    if (flag) {{ return {wrong} }}
    return {wrong}
}}

fun main(): Unit {{ val left = "left".clone()
    val right = "right".clone()
    borrow val a = nameOf(left, right, true)
    println(a)
    borrow val b = nameOf(right, left, false)
    println(b) }}
"""
        caller.write_bytes(source.encode())
        original = signatures(cli, caller)
        unit, uris = source_set(cli, manifest)
        if set(uris) != {"lib/Leaf.ko", "app/Wrap.ko", "other/Helper.ko"}:
            raise ValueError(f"incomplete project comparison: {list(uris)}")
        lib = {"uri": uris["lib/Leaf.ko"]}
        app = {"uri": uris["app/Wrap.ko"]}
        query = {"textDocument": lib, "position": {"line": 1, "character": 4},
                 "context": {"includeDeclaration": True}}
        replies = session(lsp, root, unit, [frame("textDocument/references", query, 2)], 2)
        expected = [location(lib, 1, 4), location(app, 1, 11),
                    location(app, 3, 23), location(app, 4, 11)]
        if alias:
            expected.append(location(app, 1, 19))
        check_references("broken project", replies[2], expected)

        # Repair one branch at a time. The other call must remain independently visible.
        for lines in ((4, 5), (5,)):
            stdout, raw = invoke(check, root, 1)
            records = [json.loads(line) for line in raw.splitlines()]
            if stdout or len(records) != len(lines):
                raise ValueError(f"expected project diagnostics on {lines}: {raw!r}")
            for record, line in zip(records, lines):
                prefix = "    if (flag) { return " if line == 4 else "    return "
                primary = diagnostic_location(caller, source, line, prefix, wrong)
                primary["source"] = "src/app/Wrap.ko"
                label = diagnostic_location(caller, source, 3, "fun nameOf(", "source")
                label["source"] = primary["source"]
                expected_record = {"code": "L0162", "primary": primary,
                                   "details": [{"kind": "label", "location": label}]}
                if not matches_fields(record, expected_record):
                    raise ValueError(f"wrong project call site: {record!r}")
            source = source.replace(wrong, right, 1)
            caller.write_bytes(source.encode())
        if signatures(cli, caller) != original:
            raise ValueError("project repair changed a caller signature")
        check_output(check, root)
        check_output([cli, "run", "--project", manifest, "--entry", "app.main"],
                     root, b"left\nright\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    parser.add_argument("--lsp", type=Path, default=ROOT / "target/debug/lang-lsp")
    args = parser.parse_args()
    try:
        with tempfile.TemporaryDirectory(prefix="koven navigation ") as directory:
            cli, lsp = args.cli.resolve(), args.lsp.resolve()
            calibrate(cli, lsp, Path(directory))
            project_repairs(cli, lsp, Path(directory) / "repairs")
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        parser.exit(1, f"agent navigation failed: {error}\n")
    print("Agent navigation passed: source-set, alias, UTF-16, edit, stale version, "
          "close and project repairs.")


if __name__ == "__main__":
    main()
