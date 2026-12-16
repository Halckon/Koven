#!/usr/bin/env python3
"""Check an existing kovenc test JSONL stream against an explicit selection."""

import argparse
import json
import signal
import sys


def reject_constant(value):
    raise ValueError(f"invalid JSON constant {value}")


def unique_fields(pairs):
    row = dict(pairs)
    if len(row) != len(pairs):
        raise ValueError("duplicate JSON field")
    return row


def check_outcome(row):
    code, sig, limit = (row.get(key, False) for key in ("exit_code", "signal", "timeout_seconds"))
    if not ((type(code) is int and 0 <= code <= 255 and sig is None)
            or (code is None and type(sig) is int and sig > 0)):
        raise ValueError("invalid child exit evidence")
    outcome = row.get("outcome")
    if outcome == "timeout":
        # A timeout takes precedence even when only draining output exceeded the limit.
        if type(limit) is int and limit > 0:
            return
    elif limit is None:
        if ((outcome == "passed" and code == 0)
                or (outcome == "exited" and code is not None)
                or (outcome == "returned-error" and code == 1)
                or (outcome == "aborted" and sig == signal.SIGABRT)
                or (outcome == "crashed" and code != 0 and sig != signal.SIGABRT)):
            return
    raise ValueError("inconsistent test outcome")


def assess(raw, exit_code, expected):
    """Cross-check the terminal summary and project only trusted event fields."""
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
    mode, status = summary.get("mode"), summary.get("status")
    if summary.get("event") != "summary" or mode not in ("list", "run"):
        raise ValueError("missing terminal summary")
    for field in ("selected", "passed", "failed", "not_run", "filtered_out"):
        if type(summary.get(field)) is not int or summary[field] < 0:
            raise ValueError(f"invalid summary field {field}")

    seen, failures = set(), []
    listing = mode == "list"
    for row in rows:
        name = row.get("name")
        if not isinstance(name, str) or not name or name in seen:
            raise ValueError("invalid or repeated test name")
        seen.add(name)
        if row.get("event") != ("listed" if listing else "test"):
            raise ValueError("unexpected event for summary mode")
        if not listing:
            check_outcome(row)
            if row["outcome"] != "passed":
                failures.append({key: row[key] for key in
                                 ("name", "outcome", "exit_code", "signal", "timeout_seconds")})

    selected = summary["selected"]
    completed = 0 if listing else len(rows)
    if (len(rows) > selected or summary["passed"] != completed - len(failures)
            or summary["failed"] != len(failures) or summary["not_run"] != selected - completed):
        raise ValueError("inconsistent summary counts")
    if status == "interrupted":
        valid = exit_code in (130, 143)
    elif status == "error":
        valid = not listing and exit_code == 2 and completed < selected
    else:
        terminal = ("listed" if listing else "no-tests" if not selected else
                    "failed" if failures else "passed")
        valid = (len(rows) == selected and status == terminal
                 and exit_code == int(terminal in ("failed", "no-tests")))
    if not valid:
        raise ValueError("inconsistent terminal status or exit code")

    wanted = set(expected)
    if status == "passed" and seen != wanted:
        status = "selection-mismatch"
    return {"mode": mode, "status": status, "passed": summary["passed"],
            "not_run": summary["not_run"], "failures": failures,
            "missing": sorted(wanted - seen), "unexpected": sorted(seen - wanted)}


def verify(raw, exit_code, expected):
    report = assess(raw, exit_code, expected)
    if report["status"] != "passed":
        raise ValueError(report["status"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exit-code", type=int, required=True, help="original kovenc exit code")
    parser.add_argument("expected", nargs="+", help="fully qualified test names")
    parser.add_argument("--json", action="store_true", help="report observed failures and selection gaps")
    args = parser.parse_args()
    try:
        report = assess(sys.stdin.buffer.read(), args.exit_code, args.expected)
    except ValueError as error:
        if args.json:
            print(json.dumps({"status": "unconfirmed"}))
        parser.exit(1, f"test pass unconfirmed: {error}\n")
    if args.json:
        print(json.dumps(report))
        parser.exit(int(report["status"] != "passed"))
    if report["status"] != "passed":
        parser.exit(1, f"test pass unconfirmed: {report['status']}\n")
    print(f"Verified {len(args.expected)} passing tests.")


if __name__ == "__main__":
    main()
