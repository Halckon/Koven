#!/usr/bin/env python3
"""Check an existing kovenc test JSONL stream against an explicit selection."""

import argparse
import json
import sys


def reject_constant(value):
    raise ValueError(f"invalid JSON constant {value}")


def unique_fields(pairs):
    row = dict(pairs)
    if len(row) != len(pairs):
        raise ValueError("duplicate JSON field")
    return row


def verify(raw, exit_code, expected):
    """Accept only a complete successful run of exactly the requested tests."""
    if exit_code != 0:
        raise ValueError(f"kovenc exited with {exit_code}")
    if not expected or len(set(expected)) != len(expected) or not all(expected):
        raise ValueError("expected distinct, nonempty test names")
    if not raw.endswith(b"\n"):
        raise ValueError("missing or incomplete test stream")
    rows = [json.loads(line.decode("utf-8"), object_pairs_hook=unique_fields,
                       parse_constant=reject_constant)
            for line in raw[:-1].split(b"\n")]
    for row in rows:
        if (not isinstance(row, dict) or row.get("schema") != "koven.test-event"
                or type(row.get("version")) is not int or row["version"] != 1):
            raise ValueError("unsupported test event")

    summary = rows.pop()
    if (summary.get("event"), summary.get("mode"), summary.get("status")) != (
            "summary", "run", "passed"):
        raise ValueError("missing terminal run/passed summary")
    for field in ("selected", "passed", "failed", "not_run", "filtered_out"):
        if type(summary.get(field)) is not int or summary[field] < 0:
            raise ValueError(f"invalid summary field {field}")
    if (summary["selected"], summary["passed"], summary["failed"], summary["not_run"]) != (
            len(expected), len(expected), 0, 0):
        raise ValueError("summary does not cover the expected selection")

    remaining = set(expected)
    for row in rows:
        name = row.get("name")
        if (row.get("event") != "test" or row.get("outcome") != "passed"
                or type(row.get("exit_code")) is not int or row["exit_code"] != 0
                or row.get("signal", False) is not None or row.get("timeout_seconds", False) is not None):
            raise ValueError("expected a successful test event")
        if not isinstance(name, str) or name not in remaining:
            raise ValueError(f"unexpected or repeated test {name!r}")
        remaining.remove(name)
    if remaining:
        raise ValueError(f"missing tests: {sorted(remaining)!r}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exit-code", type=int, required=True, help="original kovenc exit code")
    parser.add_argument("expected", nargs="+", help="fully qualified test names")
    args = parser.parse_args()
    try:
        verify(sys.stdin.buffer.read(), args.exit_code, args.expected)
    except ValueError as error:
        parser.exit(1, f"test pass unconfirmed: {error}\n")
    print(f"Verified {len(args.expected)} passing tests.")


if __name__ == "__main__":
    main()
