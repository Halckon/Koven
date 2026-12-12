#!/usr/bin/env python3
"""Replay a real kovenc source set through lang-lsp, including unsaved edits."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from check_agent_pilot import COMMAND_TIMEOUT, ROOT, invoke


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


def calibrate(cli, lsp, root):
    manifest = root / "project.toml"
    manifest.write_text('schema = "koven.project"\nversion = 1\n[project]\nname = "agent"\n'
                        'language-version = "1"\nsource-roots = ["src"]\n', encoding="utf-8")
    provider = root / "src/p/api.ko"
    consumer = root / "src/q/use.ko"
    for path in (provider, consumer):
        path.parent.mkdir(parents=True)
    disk = "package p\nfun make(): Int = 1\n"
    prefix = "fun use(): Int = /* 界é😀 */ "
    provider.write_text(disk, encoding="utf-8")
    consumer.write_text(f"package q\nimport p.make as Make\n{prefix}Make()\n", encoding="utf-8")
    raw, _ = invoke([cli, "source-set", "--project", manifest], root)
    unit = json.loads(raw)
    uris = {item["logicalPath"]: item["uri"] for item in unit["sources"]}
    lib = {"uri": uris["p/api.ko"]}
    pos = {"line": 2, "character": len(prefix.encode("utf-16-le")) // 2}
    query = {"textDocument": {"uri": uris["q/use.ko"]}, "position": pos}
    options = {"koven": {"sourceSet": unit}}
    frames = [frame("initialize", {"capabilities": {}, "initializationOptions": options}, 1),
              frame("initialized", {})]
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
    frames.extend([frame("shutdown", None, 99), frame("exit", None)])
    output = subprocess.check_output([lsp, "--diagnostic-context"], input=b"".join(frames),
                                     cwd=root, timeout=COMMAND_TIMEOUT)
    replies = results(output)
    if set(replies) != {1, 99, *range(2, 2 * len(states) + 2)} or replies[99] is not None:
        raise ValueError(f"unexpected response sequence: {list(replies)}")
    for index, (state, _, line) in enumerate(states, 1):
        definition = location(lib, line, 4)
        if replies[index * 2] != definition:
            raise ValueError(f"{state} definition: {replies[index * 2]!r}")
        user = query["textDocument"]
        expected = [definition, location(user, 1, 9), location(user, 1, 17),
                    location(user, 2, pos["character"])]
        refs = replies[index * 2 + 1]
        if not isinstance(refs, list) or len(refs) != len(expected) or any(
                item not in refs for item in expected):
            raise ValueError(f"{state} references: {refs!r}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    parser.add_argument("--lsp", type=Path, default=ROOT / "target/debug/lang-lsp")
    args = parser.parse_args()
    try:
        with tempfile.TemporaryDirectory(prefix="koven navigation ") as directory:
            calibrate(args.cli.resolve(), args.lsp.resolve(), Path(directory))
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        parser.exit(1, f"agent navigation failed: {error}\n")
    print("Agent navigation passed: source-set, alias, UTF-16, edit, stale version and close.")


if __name__ == "__main__":
    main()
