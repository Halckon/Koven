#!/usr/bin/env python3
"""Experimental single-file view of the original kovenc check JSONL on stderr."""

import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile


def position(value):
    line, column = value["line"], value["column"]
    if not all(type(n) is int and n >= 1 for n in (line, column)):
        raise ValueError("invalid diagnostic position")
    return line, column


def location_view(location, checked_name, content):
    source = location["source"]
    start, end = location["byte_start"], location["byte_end"]
    first, last = position(location["start"]), position(location["end"])
    if not isinstance(source, str) or not (
        type(start) is int and type(end) is int and 0 <= start <= end
        and first <= last and (start == end) == (first == last)
    ):
        raise ValueError("invalid diagnostic location")
    view = {"source": source, "byte_start": start, "byte_end": end}
    if source != checked_name:
        return {**view, "status": "unavailable"}
    if end > len(content):
        raise ValueError("invalid byte range in the checked source")
    for offset, declared in ((start, first), (end, last)):
        # SourceMap starts a new line immediately after LF and counts scalars.
        line = content.count(b"\n", 0, offset) + 1
        line_start = content.rfind(b"\n", 0, offset) + 1
        column = len(content[line_start:offset].decode("utf-8")) + 1
        if (line, column) != declared:
            raise ValueError("diagnostic position disagrees with the checked bytes")
    return {**view, "snippet": content[start:end].decode("utf-8")}


def valid_message(value):
    return isinstance(value, str) and bool(value) and "\n" not in value and "\r" not in value


def reject_json_constant(value):
    raise ValueError(f"invalid JSON constant {value}")


def record_view(number, line, checked_name, content):
    row = json.loads(line.decode("utf-8"), parse_constant=reject_json_constant)
    if not isinstance(row, dict) or (
        row.get("schema") != "koven.diagnostic"
        or type(row.get("version")) is not int or row["version"] != 1
        or row.get("severity") not in ("error", "warning")
        or not isinstance(row.get("code"), str) or not re.fullmatch(r"L[0-9]{4}", row["code"])
        or not valid_message(row.get("message"))
        or not isinstance(row.get("details"), list)
    ):
        raise ValueError("unsupported diagnostic record")
    primary = location_view(row["primary"], checked_name, content)
    labels = []
    for index, detail in enumerate(row["details"]):
        if not isinstance(detail, dict) or (
            detail.get("kind") not in ("label", "note", "help")
            or not valid_message(detail.get("message"))
        ):
            raise ValueError("invalid diagnostic detail")
        if detail["kind"] == "label":
            labels.append({
                "detail_index": index, "message": detail["message"],
                "location": location_view(detail["location"], checked_name, content),
            })
    return {"record": number, "code": row["code"], "primary": primary, "labels": labels}


def check(cli, source):
    compiler = shutil.which(cli)
    if compiler is None:
        raise ValueError(f"cannot find executable {cli}")
    compiler = Path(compiler).absolute()
    content = source.read_bytes()
    # A single-file package is checked against literal trailing path components.
    # Mirror that suffix inside the private directory, including package folders.
    parts = []
    for part in reversed(source.parts):
        if part in (source.anchor, ".."):
            break
        parts.append(part)
    relative = Path(*reversed(parts))
    checked_name = "./" + relative.as_posix()
    with tempfile.TemporaryDirectory(prefix="koven-agent-check-") as directory:
        snapshot = Path(directory) / relative
        snapshot.parent.mkdir(parents=True, exist_ok=True)
        snapshot.write_bytes(content)
        try:
            result = subprocess.run(
                [compiler, "--message-format=json", "check", checked_name],
                cwd=directory, capture_output=True, timeout=60,
            )
        except subprocess.TimeoutExpired as error:
            sys.stderr.buffer.write(error.stderr or b"")
            raise ValueError("kovenc check timed out") from error
    sys.stderr.buffer.write(result.stderr)
    if result.returncode not in (0, 1):
        raise ValueError(f"kovenc check exited with status {result.returncode}")
    if result.stdout or (result.returncode == 1) != bool(result.stderr):
        raise ValueError("unexpected output for kovenc check exit status")
    lines = result.stderr.split(b"\n")
    if lines.pop() != b"":
        raise ValueError("unterminated diagnostic record")
    records = [
        record_view(index, line, checked_name, content)
        for index, line in enumerate(lines, start=1)
    ]
    return result.returncode, {
        "status": "accepted" if result.returncode == 0 else "diagnostics",
        "input": str(source), "checked_source": checked_name, "records": records,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", required=True, help="kovenc executable")
    parser.add_argument("source", type=Path, help="single .ko file, without a source root")
    args = parser.parse_args()
    try:
        status, view = check(args.cli, args.source)
    except (OSError, ValueError, KeyError, TypeError) as error:
        status, view = 2, {"status": "error", "message": str(error)}
    print(json.dumps(view, separators=(",", ":")))
    return status


if __name__ == "__main__":
    sys.exit(main())
