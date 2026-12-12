#!/usr/bin/env python3
"""Replay the public borrow-return pilot calibration against a built kovenc."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

from conformance_runner import run_command_raw


ROOT = Path(__file__).resolve().parents[1]
COMMAND_TIMEOUT = 60
FIXTURES = ROOT / "crates/lang-codegen/tests/fixtures/multi_borrow"
DIRECT = "fun view(source: String, other: String): borrow String from source = "
CALLEE = "fun view(aux: String, source: String): borrow String from source = source\n"
WRAPPER = "fun wrap(source: String, other: String): borrow String from source = "
WRONG_CALL = "view(source = other, aux = source)"
RIGHT_CALL = "view(source = source, aux = other)"


def invoke(command, cwd, expected_exit=0):
    argv = list(map(str, command))
    result = run_command_raw(argv, cwd, COMMAND_TIMEOUT)
    if result["timed_out"]:
        raise ValueError(f"command timed out after {COMMAND_TIMEOUT}s: {argv!r}")
    if result["exit"] != expected_exit:
        raise ValueError(f"{argv!r}: expected exit {expected_exit}, got {result['exit']}; "
                         f"stderr={result['stderr_bytes']!r}")
    return result["stdout_bytes"], result["stderr_bytes"]


def check_output(command, cwd, stdout=b""):
    actual = invoke(command, cwd)
    if actual != (stdout, b""):
        raise ValueError(f"{command!r}: expected {(stdout, b'')!r}, got {actual!r}")


def expected_view(raw, number, content):
    """Build the presentation oracle from the observed compiler record and exact input."""
    def snippet(location):
        start, end = location["byte_start"], location["byte_end"]
        return {"source": location["source"], "byte_start": start, "byte_end": end,
                "snippet": content[start:end].decode()}

    labels = [
        {"detail_index": i, "message": detail["message"], "location": snippet(detail["location"])}
        for i, detail in enumerate(raw["details"]) if detail["kind"] == "label"
    ]
    return {"record": number, "code": raw["code"], "primary": snippet(raw["primary"]), "labels": labels}


def rejected(cli, path, source, count):
    """Keep every record of one invocation in wire order, including repeated codes."""
    path.write_bytes(source.encode())
    name = "./" + path.name
    stdout, raw = invoke([cli, "--message-format=json", "check", name], path.parent, 1)
    if stdout or not raw.endswith(b"\n"):
        raise ValueError(f"expected JSONL on stderr for {source!r}: {(stdout, raw)!r}")
    records = [json.loads(line) for line in raw.splitlines()]
    if len(records) != count or any(
        (r["schema"], r["version"], r["severity"], r["code"])
        != ("koven.diagnostic", 1, "error", "L0162") for r in records
    ):
        raise ValueError(f"expected {count} L0162 records, got {records!r}")
    display, forwarded = invoke(
        [sys.executable, ROOT / "scripts/agent_check.py", "--cli", cli, name], path.parent, 1
    )
    if forwarded != raw:
        raise ValueError(f"presentation changed the raw JSONL: {forwarded!r}")
    view = json.loads(display)
    content = source.encode()
    expected = [expected_view(row, i, content) for i, row in enumerate(records, 1)]
    if view["status"] != "diagnostics" or view["records"] != expected:
        raise ValueError(f"presentation drifted from raw records: {view!r}")
    return records


def location(path, source, line_number, prefix, spelling):
    """Anchor to a known line and prefix so repeated identifiers cannot substitute."""
    lines = source.splitlines(keepends=True)
    line = lines[line_number - 1]
    if not line.startswith(prefix + spelling):
        raise ValueError(f"calibration anchor missing on line {line_number}: {prefix + spelling!r}")
    start = len(("".join(lines[:line_number - 1]) + prefix).encode())
    return {
        "source": "./" + path.name, "byte_start": start, "byte_end": start + len(spelling.encode()),
        "start": {"line": line_number, "column": len(prefix) + 1},
        "end": {"line": line_number, "column": len(prefix + spelling) + 1},
    }


def matches_fields(actual, expected):
    """ADR-0014 v1 permits added object fields. Array order and length remain significant."""
    if type(actual) is not type(expected):
        return False
    if isinstance(expected, dict):
        return all(key in actual and matches_fields(actual[key], value)
                   for key, value in expected.items())
    if isinstance(expected, list):
        return len(actual) == len(expected) and all(
            matches_fields(item, wanted) for item, wanted in zip(actual, expected)
        )
    return actual == expected


def check_mismatch(path, source, record, line, prefix, signature, expression):
    primary = location(path, source, line, prefix + signature, expression)
    declaration_prefix = prefix + signature[:signature.index("(") + 1]
    label = location(path, source, line, declaration_prefix, "source")
    details = [{"kind": "label", "location": label, "message": "required borrow source declared here"}]
    if not matches_fields(record, {"primary": primary, "details": details}):
        raise ValueError(f"wrong diagnostic instance or occurrence: {record!r}")


def signatures(cli, path):
    stdout, stderr = invoke([cli, "doc", path], path.parent)
    document = json.loads(stdout)
    if stderr or document["validation"] != "syntax-only" or not document["functions"]:
        raise ValueError(f"expected syntax-only declarations: {document!r}")
    return [function["signature"] for function in document["functions"]]


def calibrate(cli, path):
    for source_prefix, signature, wrong, right, line in (
        ("", DIRECT, "other", "source", 1),
        (CALLEE, WRAPPER, WRONG_CALL, RIGHT_CALL, 2),
    ):
        bad = source_prefix + signature + wrong
        record, = rejected(cli, path, bad, 1)
        check_mismatch(path, bad, record, line, "", signature, wrong)
        original = signatures(cli, path)
        path.write_bytes((source_prefix + signature + right).encode())
        check_output([cli, "--message-format=json", "check", path], path.parent)
        if signatures(cli, path) != original:
            raise ValueError("body repair changed a public signature")
        if line == 1:
            path.write_bytes(bad.replace("from source", "from other").encode())
            check_output([cli, "--message-format=json", "check", path], path.parent)
            if signatures(cli, path) == original:
                raise ValueError("signature oracle accepted the wrong declared origin")

    # Both records share code and spelling. Unicode before both locations makes byte
    # offsets differ from scalar columns, and the emoji also distinguishes UTF-16.
    prefix = "/* 中文😀 */ "
    declarations = (DIRECT, WRAPPER)
    two = "\n".join(prefix + signature + "other" for signature in declarations)
    records = rejected(cli, path, two, 2)
    for line, (record, signature) in enumerate(zip(records, declarations), 1):
        check_mismatch(path, two, record, line, prefix, signature, "other")

    # Repair either occurrence in the original snapshot. The survivor becomes
    # record 1 and its byte offsets must reflect the new, longer expression.
    content = two.encode()
    for selected, remaining in ((0, 1), (1, 0)):
        span = records[selected]["primary"]
        edited = content[:span["byte_start"]] + b"source" + content[span["byte_end"]:]
        text = edited.decode()
        survivor, = rejected(cli, path, text, 1)
        check_mismatch(path, text, survivor, remaining + 1, prefix, declarations[remaining], "other")

    missing_from = "fun view(source: String): borrow String "
    source = missing_from + "= source"
    record, = rejected(cli, path, source, 1)
    expected = {"primary": location(path, source, 1, missing_from, ""), "details": []}
    if not matches_fields(record, expected):
        raise ValueError(f"missing-from parser diagnostic drifted: {record!r}")

    # These fixtures and stdout match native_multi_borrow_cases in lang-codegen.
    for name in ("first_parameter", "wrapper_changes_index"):
        check_output([cli, "run", FIXTURES / f"{name}.ko", "--entry", "entry"],
                     path.parent, b"other\nkept\nkept\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    args = parser.parse_args()
    try:
        with tempfile.TemporaryDirectory(prefix="koven-agent-pilot-") as directory:
            calibrate(args.cli.resolve(), Path(directory) / "sample.ko")
    except (OSError, ValueError) as error:
        parser.exit(1, f"agent pilot calibration failed: {error}\n")
    print("Public A/B calibration passed: raw JSONL and snippets, direct and named repairs, "
          "selective Unicode repairs, missing from, changed-signature control, and two native runs.")


if __name__ == "__main__":
    main()
