#!/usr/bin/env python3
"""Replay a real kovenc source set through lang-lsp, including unsaved edits."""

import argparse
import json
from io import BytesIO
from pathlib import Path
import subprocess
import tempfile
from threading import Timer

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


def results(stream, until=None):
    replies = {}
    batches = {}
    pending = []
    while header := stream.readline():
        fields = {}
        while header != b"\r\n":
            name, value = header.split(b":", 1)
            fields[name.lower()] = value
            header = stream.readline()
        size = int(fields[b"content-length"])
        if size <= 0:
            raise ValueError("invalid LSP frame length")
        body = stream.read(size)
        if len(body) != size:
            raise ValueError("truncated LSP frame")
        message = json.loads(body)
        if "id" in message:
            key = message["id"]
            if key in replies or "result" not in message or "error" in message:
                raise ValueError(f"unexpected LSP reply: {message!r}")
            replies[key] = message["result"]
            if pending:
                batches[key] = pending
                pending = []
            if until is not None and key == until:
                break
        elif message.get("method") == "textDocument/publishDiagnostics":
            params = message["params"]
            pending.append({"uri": params["uri"], "version": params.get("version"),
                            "diagnostics": params["diagnostics"]})
    if pending:
        raise ValueError("unexpected diagnostics after shutdown")
    return replies, batches


def location(document, line, column):
    # Both the original name and its alias span four UTF-16 code units.
    return {**document, "range": {"start": {"line": line, "character": column},
                                  "end": {"line": line, "character": column + 4}}}


def source_set(cli, manifest):
    raw, _ = invoke([cli, "source-set", "--project", manifest], manifest.parent)
    unit = json.loads(raw)
    return unit, {item["logicalPath"]: item["uri"] for item in unit["sources"]}


def workspace_init(root):
    return {"capabilities": {}, "workspaceFolders": [{"uri": root.resolve().as_uri(), "name": "agent"}]}


def check_workspace_sync(init):
    sync = init["capabilities"]["textDocumentSync"]
    if not matches_fields(sync, {"openClose": True, "change": 2}):
        raise ValueError("expected workspace open/close and incremental sync")
    # The save notification used here omits the document text.
    save = sync.get("save")
    if save is not True and not (isinstance(save, dict) and save.get("includeText", False) is False):
        raise ValueError("expected workspace save notifications without text")


def session(lsp, root, unit, requests, last_id):
    command = [lsp, "--diagnostic-context"]
    if unit is None:
        command.append("--workspace-manifest")
        init = workspace_init(root)
    else:
        init = {"capabilities": {}, "initializationOptions": {"koven": {"sourceSet": unit}}}
    frames = [frame("initialize", init, 1),
              frame("initialized", {})]
    frames.extend(requests)
    frames.extend([frame("shutdown", None, 99), frame("exit", None)])
    # A working-directory fallback must not mask missing workspaceFolders discovery.
    cwd = root.parent if unit is None else root
    output = subprocess.check_output(command, input=b"".join(frames),
                                     cwd=cwd, timeout=COMMAND_TIMEOUT)
    replies, batches = results(BytesIO(output))
    if set(replies) != {99, *range(1, last_id + 1)} or replies[99] is not None:
        raise ValueError(f"unexpected response sequence: {list(replies)}")
    if unit is None:
        check_workspace_sync(replies[1])
    return replies, batches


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
    # A stale full replacement must not move the target back to its disk location.
    states = [
        ("disk", b"", 1),
        ("open", opened(lib, 5, "\n" + disk), 2),
        ("edit", change(lib, 7, "\n\n" + disk), 3),
        ("stale", change(lib, 6, disk), 3),
        ("close", frame("textDocument/didClose", {"textDocument": lib}), 1),
    ]
    for index, (_, event, _) in enumerate(states, 1):
        frames.extend([event, frame("textDocument/definition", query, index * 2),
                       frame("textDocument/references", {**query, "context": {
                           "includeDeclaration": True}}, index * 2 + 1)])
    replies, _ = session(lsp, root, unit, frames, 2 * len(states) + 1)
    for index, (state, _, line) in enumerate(states, 1):
        definition = location(lib, line, 4)
        if replies[index * 2] != definition:
            raise ValueError(f"{state} definition: {replies[index * 2]!r}")
        user = query["textDocument"]
        expected = [definition, location(user, 1, 9), location(user, 1, 17),
                    location(user, 2, pos["character"])]
        check_references(state, replies[index * 2 + 1], expected)


def definition(call, request_id):
    query = {"textDocument": {"uri": call["uri"]}, "position": call["range"]["start"]}
    return frame("textDocument/definition", query, request_id)


def references(document, request_id, line=1):
    query = {"textDocument": document, "position": {"line": line, "character": 4},
             "context": {"includeDeclaration": True}}
    return frame("textDocument/references", query, request_id)


def opened(document, version, text):
    return frame("textDocument/didOpen", {"textDocument": {
        **document, "languageId": "koven", "version": version, "text": text,
    }})


def change(document, version, text):
    return frame("textDocument/didChange", {
        "textDocument": {**document, "version": version}, "contentChanges": [{"text": text}],
    })


def check_batches(batches, expected):
    if batches.keys() != expected.keys():
        raise ValueError(f"diagnostic batch boundaries: expected {list(expected)}, got {list(batches)}")
    for key, wanted in expected.items():
        if not matches_fields(batches[key], wanted):
            raise ValueError(f"unexpected diagnostics before reply {key}: {batches[key]!r}")


def line_changes(document, version, before, after, lines):
    """Replace distinct lines without their newlines. LSP columns count UTF-16 units."""
    old, new = before.splitlines(), after.splitlines()
    changes = []
    for line in lines:
        end = len(old[line].encode("utf-16-le")) // 2
        span = {"start": {"line": line, "character": 0}, "end": {"line": line, "character": end}}
        changes.append({"range": span, "text": new[line]})
    return frame("textDocument/didChange", {
        "textDocument": {**document, "version": version}, "contentChanges": changes,
    })


def independent_versions(lsp, root, unit, uris, calls, errors, *, incremental):
    """Only the contract changes. All definition and reference positions stay fixed."""
    app = {"uri": uris["app/Wrap.ko"]}
    lib = {"uri": uris["lib/Leaf.ko"]}
    other = {"uri": uris["other/Helper.ko"]}
    sources = {item["uri"]: item["text"] for item in unit["sources"]}
    caller = sources[app["uri"]]
    provider = sources[lib["uri"]]
    changed = provider.replace("from spare = spare", "from selected = selected")
    repaired = caller.replace("spare = source, selected = second", "spare = second, selected = source")

    def edit(document, version, before, after, lines):
        if incremental:
            return line_changes(document, version, before, after, lines)
        return change(document, version, after)

    # Versions are scoped to the document. Caller v8 must be accepted after library v9.
    states = [
        (b"", None, None, []),
        (opened(app, 7, caller), 7, None, []),
        (opened(lib, 7, provider), 7, 7, []),
        (edit(lib, 9, provider, changed, [1]), 7, 9, errors),
        (edit(lib, 9, changed, provider, [1]), 7, 9, None),  # Duplicate version: no publication.
        (edit(app, 8, caller, repaired, [3, 4]), 8, 9, []),
        (frame("textDocument/didClose", {"textDocument": app}), None, 9, errors),
        (frame("textDocument/didClose", {"textDocument": lib}), None, None, []),
    ]
    frames = []
    expected = {}
    for index, (event, app_version, lib_version, diagnostics) in enumerate(states):
        first = 2 + index * 3
        frames.extend([event, definition(calls[0], first), definition(calls[1], first + 1),
                       references(lib, first + 2)])
        if diagnostics is not None:
            expected[first] = [
                {**app, "version": app_version, "diagnostics": diagnostics},
                {**lib, "version": lib_version, "diagnostics": []},
                {**other, "version": None, "diagnostics": []},
            ]

    replies, batches = session(lsp, root, None if incremental else unit, frames, 1 + 3 * len(states))
    target = location(lib, 1, 4)
    refs = [target, location(app, 1, 11), location(app, 1, 19), *calls]
    for index in range(len(states)):
        first = 2 + index * 3
        if replies[first] != target or replies[first + 1] != target:
            raise ValueError(f"unexpected definition after document event {index}")
        check_references(f"document event {index}", replies[first + 2], refs)
    check_batches(batches, expected)


def workspace_refresh(cli, lsp, manifest, uris, calls, errors):
    """Synchronize disk writes with replies so the server cannot read a future edit."""
    root = manifest.parent
    app = {"uri": uris["app/Wrap.ko"]}
    lib = {"uri": uris["lib/Leaf.ko"]}
    other = {"uri": uris["other/Helper.ko"]}
    provider = root / "src/lib/Leaf.ko"
    before = provider.read_text(encoding="utf-8")
    after = before.replace("from spare = spare", "from selected = selected")
    caller = (root / "src/app/Wrap.ko").read_text(encoding="utf-8")
    check = [cli, "--message-format=json", "check", "--project", manifest]
    watched = frame("workspace/didChangeWatchedFiles", {"changes": [{**lib, "type": 2}]})
    close = frame("textDocument/didClose", {"textDocument": lib})
    command = [lsp, "--workspace-manifest", "--diagnostic-context"]
    with subprocess.Popen(command, cwd=root.parent, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as proc:
        def request(data, key):
            proc.stdin.write(data)
            proc.stdin.flush()
            replies, batches = results(proc.stdout, until=key)
            if set(replies) != {key}:
                raise ValueError(f"unexpected workspace replies: {list(replies)}")
            return replies[key], batches

        def step(key, event, version, diagnostics, line=1):
            target, batches = request(event + definition(calls[0], key), key)
            if target != location(lib, line, 4):
                raise ValueError(f"workspace reply {key}: wrong dependency definition {target!r}")
            expected = {} if diagnostics is None else {key: [
                {**app, "version": 7, "diagnostics": diagnostics},
                {**lib, "version": version, "diagnostics": []},
                {**other, "version": None, "diagnostics": []},
            ]}
            check_batches(batches, expected)

        deadline = Timer(COMMAND_TIMEOUT, proc.kill)
        deadline.start()
        try:
            init, batches = request(frame("initialize", workspace_init(root), 1), 1)
            check_workspace_sync(init)
            check_batches(batches, {})
            # Consume the initial unversioned batch before opening the caller.
            target, batches = request(frame("initialized", {}) + definition(calls[0], 2), 2)
            if target != location(lib, 1, 4):
                raise ValueError("workspace did not load the expected project")
            check_batches(batches, {2: [{**doc, "version": None, "diagnostics": []}
                                        for doc in (app, lib, other)]})
            step(3, opened(app, 7, caller), None, [])
            step(4, opened(lib, 7, before), 7, [])
            step(5, line_changes(lib, 9, before, after, [1]), 9, errors)
            check_output(check, root)

            provider.write_text(after, encoding="utf-8")
            step(6, frame("textDocument/didSave", {"textDocument": lib}), 9, errors)
            step(7, close, None, errors)
            stdout, raw = invoke(check, root, 1)
            expected = [{"code": "L0162", "primary": {"source": "src/app/Wrap.ko",
                                                       "start": {"line": line}}} for line in (4, 5)]
            if stdout or not matches_fields([json.loads(row) for row in raw.splitlines()], expected):
                raise ValueError(f"unexpected saved project diagnostics: {raw!r}")

            # External changes refresh a closed document immediately. For an open
            # document they update only the base that will be used on close.
            provider.write_text(before, encoding="utf-8")
            step(8, watched, None, [])
            step(9, opened(lib, 10, after), 10, errors)
            provider.write_text("\n" + before, encoding="utf-8")
            step(10, watched, 10, None)
            step(11, close, None, [], line=2)
            check_output(check, root)
            if request(frame("shutdown", None, 99), 99) != (None, {}):
                raise ValueError("invalid workspace shutdown")
            proc.stdin.write(frame("exit", None))
            proc.stdin.close()
            if proc.stdout.read(1):
                raise ValueError("unexpected workspace output after shutdown")
            if proc.wait() != 0:
                raise ValueError("workspace server exited unsuccessfully")
        finally:
            deadline.cancel()
            if proc.poll() is None:
                proc.kill()


def import_overlay(cli, lsp, manifest, source, expression):
    """Keep the caller at v7 while an independent v7 overlay changes its diagnostics."""
    unit, uris = source_set(cli, manifest)
    app = {"uri": uris["app/Wrap.ko"]}
    lib = {"uri": uris["lib/Leaf.ko"]}
    other = {"uri": uris["other/Helper.ko"]}
    switched = source.replace("import lib.leaf", "import other.leaf")
    # Move the definition and change its borrow source. Keep the local caller valid.
    dependency = (
        "\npackage other\n"
        "fun leaf(spare: String, selected: String): borrow String from spare = spare\n"
        "fun passthrough(source: String, second: String): borrow String from source = "
        "leaf(spare = source, selected = second)\n"
    )

    # Expected versions belong to individual URIs. Stale writes must publish nothing.
    states = [
        ("disk", b"", None, None),
        ("open", opened(app, 5, source), 5, None),
        ("rebind", change(app, 7, switched), 7, None),
        ("stale caller", change(app, 6, source), 7, None),
        ("dependency", opened(other, 7, dependency), 7, 7),
        ("stale dependency", change(other, 6, "package other\n"), 7, 7),
        ("close dependency", frame("textDocument/didClose", {"textDocument": other}), 7, None),
        ("close caller", frame("textDocument/didClose", {"textDocument": app}), None, None),
    ]
    calls = [location(app, 3, 23), location(app, 4, 11)]
    frames = []
    for index, (_, event, _, dependency_version) in enumerate(states):
        first = 2 + index * 4
        frames.append(event)
        for offset, call in enumerate(calls):
            frames.append(definition(call, first + offset))
        line = 2 if dependency_version is not None else 1
        frames.extend([references(lib, first + 2), references(other, first + 3, line)])

    replies, batches = session(lsp, manifest.parent, unit, frames, 1 + 4 * len(states))
    # ADR-0021: only accepted edits publish. Close restores unversioned base diagnostics.
    errors = []
    for call in calls:
        start = call["range"]["start"]
        end = {**start, "character": start["character"] + len(expression)}
        errors.append({"code": "L0162", "severity": 1, "range": {"start": start, "end": end}})

    expected = {}
    for index, (state, _, caller_version, dependency_version) in enumerate(states):
        first = 2 + index * 4
        rebound = caller_version == 7
        line = 2 if dependency_version is not None else 1
        target = location(other, line, 4) if rebound else location(lib, 1, 4)
        if any(replies[first + offset] != target for offset in range(2)):
            raise ValueError(f"{state}: alias resolved to the wrong definition")
        column = 13 if rebound else 11
        uses = [location(app, 1, column), location(app, 1, column + 8), *calls]
        check_references(state + " lib", replies[first + 2],
                         [location(lib, 1, 4)] + ([] if rebound else uses))
        check_references(state + " other", replies[first + 3],
                         [location(other, line, 4), location(other, line + 1, 77)] + (uses if rebound else []))

        # The synchronous server publishes before the next query reply (ADR-0021).
        if state in ("stale caller", "stale dependency"):
            continue
        invalid = rebound and dependency_version is None
        expected[first] = [
            {**app, "version": caller_version, "diagnostics": errors if invalid else []},
            {**lib, "version": None, "diagnostics": []},
            {**other, "version": dependency_version, "diagnostics": []},
        ]
    check_batches(batches, expected)

    for incremental in (False, True):
        independent_versions(lsp, manifest.parent, unit, uris, calls, errors, incremental=incremental)
    workspace_refresh(cli, lsp, manifest, uris, calls, errors)


def project_repairs(cli, lsp, root, *, named=False, twin=False):
    """Trace a changed library contract to both branches of a broken caller."""
    named = named or twin
    alias = " as pick" if named else ""
    wrong = "pick(spare = second, selected = source)" if named else "leaf(second, source)"
    right = "pick(spare = source, selected = second)" if named else "leaf(source, second)"
    provider = root / "src/lib/Leaf.ko"
    caller = root / "src/app/Wrap.ko"
    unrelated = root / "src/other/Helper.ko"
    for path in (provider, caller, unrelated):
        path.parent.mkdir(parents=True)
    leaf = "fun leaf(spare: String, selected: String): borrow String from spare = spare\n"
    provider.write_text("package lib\n" + leaf, encoding="utf-8")
    files = {"lib/Leaf.ko", "app/Wrap.ko", "other/Helper.ko"}
    if twin:
        vendor = root / "src/vendor/Api.ko"
        vendor.parent.mkdir()
        vendor.write_text("package vendor\n" + leaf, encoding="utf-8")
        files.add("vendor/Api.ko")
        helper = ("package other\nimport vendor.leaf as pick\n"
                  "fun copyOf(source: String, second: String): borrow String from second = ")
        unrelated.write_bytes((helper + wrong + "\n").encode())
    else:
        unrelated.write_text(
            "package other\nfun leaf(spare: String, selected: String): "
            "borrow String from selected = selected\n"
            "fun passthrough(source: String, second: String): borrow String from source = "
            "leaf(spare = second, selected = source)\n", encoding="utf-8",
        )
    manifest = root / "project.toml"
    manifest.write_text(MANIFEST, encoding="utf-8")
    check = [cli, "--message-format=json", "check", "--project", manifest]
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
    if set(uris) != files:
        raise ValueError(f"incomplete project comparison: {list(uris)}")
    lib = {"uri": uris["lib/Leaf.ko"]}
    app = {"uri": uris["app/Wrap.ko"]}
    calls = [location(app, 3, 23), location(app, 4, 11)]
    requests = [references(lib, 2)]
    if twin:
        other = {"uri": uris["other/Helper.ko"]}
        api = {"uri": uris["vendor/Api.ko"]}
        independent = location(other, 2, 72)
        requests.extend([references(api, 3), definition(calls[0], 4), definition(calls[1], 5),
                         definition(independent, 6)])
    replies, _ = session(lsp, root, unit, requests, len(requests) + 1)
    expected = [location(lib, 1, 4), location(app, 1, 11), *calls]
    if named:
        expected.append(location(app, 1, 19))
    check_references("broken project", replies[2], expected)
    if twin:
        check_references("vendor", replies[3], [
            location(api, 1, 4), location(other, 1, 14), location(other, 1, 22),
            independent,
        ])
        targets = [location(lib, 1, 4), location(lib, 1, 4), location(api, 1, 4)]
        if [replies[4], replies[5], replies[6]] != targets:
            raise ValueError("same-alias calls resolved to the wrong definitions")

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
        span = records[0]["primary"]
        content = source.encode()
        source = (content[:span["byte_start"]] + right.encode() + content[span["byte_end"]:]).decode()
        caller.write_bytes(source.encode())
    if signatures(cli, caller) != original:
        raise ValueError("project repair changed a caller signature")
    check_output(check, root)
    check_output([cli, "run", "--project", manifest, "--entry", "app.main"],
                 root, b"left\nright\n")

    if named and not twin:
        import_overlay(cli, lsp, manifest, source, right)
    if twin:
        # Replacing all three identical expressions breaks the independent caller.
        if unrelated.read_bytes() != (helper + wrong + "\n").encode():
            raise ValueError("selective repair changed the vendor caller")
        broken = helper + right + "\n"
        unrelated.write_bytes(broken.encode())
        stdout, raw = invoke(check, root, 1)
        primary = diagnostic_location(unrelated, broken, 3, helper.splitlines()[-1], right)
        primary["source"] = "src/other/Helper.ko"
        if stdout or not matches_fields(json.loads(raw), {"code": "L0162", "primary": primary}):
            raise ValueError(f"global replacement did not isolate the vendor caller: {raw!r}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    parser.add_argument("--lsp", type=Path, default=ROOT / "target/debug/lang-lsp")
    args = parser.parse_args()
    try:
        with tempfile.TemporaryDirectory(prefix="koven navigation ") as directory:
            cli, lsp = args.cli.resolve(), args.lsp.resolve()
            calibrate(cli, lsp, Path(directory))
            project_repairs(cli, lsp, Path(directory) / "positional")
            project_repairs(cli, lsp, Path(directory) / "named", named=True)
            project_repairs(cli, lsp, Path(directory) / "twins", twin=True)
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        parser.exit(1, f"agent navigation failed: {error}\n")
    print("Agent navigation passed: source-set, alias, UTF-16, edit, stale version, "
          "close and project repairs. Same-signature alias isolation passed."
          " Import overlay passed. Two-document invalidation passed."
          " Per-document versions passed. Incremental workspace passed."
          " Save and disk refresh passed.")


if __name__ == "__main__":
    main()
