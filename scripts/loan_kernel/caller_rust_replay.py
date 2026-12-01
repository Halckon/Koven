"""批量运行 Rust 分支宿主，完整校验 JSONL 后再向三方对照交付结果。"""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys

MANIFEST = Path(__file__).resolve().parent / "phase2_replay" / "Cargo.toml"


def _unique_keys(pairs):
    row = dict(pairs)
    if len(row) != len(pairs):
        raise ValueError("duplicate JSON object key")
    return row


def _index(value):
    # bool 与 int 相等，但不能充当 Rust usize。
    return type(value) is int and 0 <= value <= 2 * sys.maxsize + 1


def _span(value, size):
    return (isinstance(value, list) and len(value) == 2
            and all(_index(offset) for offset in value) and value[0] < value[1] <= size)


def _outcome(row, size):
    if not isinstance(row, dict) or not _index(row.get("local")):
        return False
    kind, verdict = row.get("kind"), row.get("verdict")
    if verdict == "REJECT":
        return (kind in ("owner", "borrow")
                and row.keys() == {"kind", "local", "verdict", "code", "primary", "origin", "parameter"}
                and row["code"] in (("L0131", "L0135") if kind == "borrow" else ("L0131", "L0132"))
                and all(_span(row[key], size) for key in ("primary", "origin", "parameter")))
    if kind == "borrow":
        return (verdict == "ACCEPT" and row.keys() == {"kind", "local", "verdict", "field", "end"}
                and _index(row["field"]) and _index(row["end"]) and 0 < row["end"] <= size)
    return (kind == "owner" and verdict in ("RETAINED", "TRANSFERRED")
            and row.keys() == {"kind", "local", "verdict"})


def _arm(rows, size):
    if not isinstance(rows, list) or not rows or not all(_outcome(r, size) for r in rows):
        return False
    if rows[0]["kind"] == "borrow":
        return len(rows) == 1
    return all(r["kind"] == "owner" and r["local"] == i for i, r in enumerate(rows))


def _parse(stdout, sources):
    lines = stdout.decode("utf-8").split("\n")
    if lines[-1] == "":
        lines.pop()
    if len(lines) != len(sources):
        raise ValueError("unexpected number of result lines")
    rows = []
    for i, (line, path) in enumerate(zip(lines, sources)):
        row = json.loads(line, object_pairs_hook=_unique_keys)
        if not isinstance(row, dict) or not _index(row.get("index")) or row["index"] != i:
            raise ValueError(f"invalid result index on line {i + 1}")
        if row.get("status") in ("READ_ERROR", "HOST_ERROR"):
            valid = row.keys() == {"index", "status"}
        elif row.get("status") == "OK" and row.keys() == {"index", "status", "then", "else"}:
            size = path.stat().st_size
            valid = all(_arm(row[key], size) for key in ("then", "else"))
            valid = valid and any(row[key][0]["kind"] == "borrow" for key in ("then", "else"))
        else:
            valid = False
        if not valid:
            raise ValueError(f"invalid result on line {i + 1}")
        rows.append(row)
    return rows


def run(sources: list[Path]) -> tuple[str, list[dict]]:
    """返回整批传输状态；源码级失败保留原始行并继续与后续输入关联。"""
    command = ["cargo", "run", "--quiet", "--locked", "--offline", "--manifest-path", str(MANIFEST),
               "--example", "caller_branches", "--", *map(str, sources)]
    try:
        result = subprocess.run(command, capture_output=True, timeout=600)
    except subprocess.TimeoutExpired as error:
        print(error, file=sys.stderr)
        return "TIMEOUT", []
    except OSError as error:
        print(error, file=sys.stderr)
        return "TOOL_ERROR", []
    if result.stderr:
        print(result.stderr.decode("utf-8", errors="replace").rstrip(), file=sys.stderr)
    if result.returncode != 0:
        return "TOOL_ERROR", []
    try:
        return "OK", _parse(result.stdout, sources)
    except (ValueError, RecursionError, OSError) as error:
        print(f"caller_branches protocol: {error}", file=sys.stderr)
        return "PROTOCOL_ERROR", []
