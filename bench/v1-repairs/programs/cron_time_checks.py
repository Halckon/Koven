"""Compare fixed-offset starts, fractional seconds and invalid times with cronexpr."""
import os
from pathlib import Path
import sys

from cron_cases import execute, flags


def cases():
    # Go's zero value refers to an instant, not a wall-clock reading.
    for start in (
        "0001-01-01T00:00:00Z", "0001-01-01T05:45:00+05:45",
        "0000-12-31T20:30:00-03:30", "0001-01-01T00:00:00+01:00",
        "0001-01-01T00:00:00.000000001Z", "0001-01-01T00:00:00.0000000001Z",
        "0001-01-02T00:00:00+24:00", "0000-12-30T23:00:00-24:60",
    ):
        yield start, "@hourly", 0
    for start in (
        "1969-12-31T23:59:59.99Z", "2024-02-28T23:59:59.999999999+05:45",
        "2024-02-29T23:59:59,1-03:30", "2024-02-29T23:59:59.12345678901-00:00",
        "2024-12-31T23:59:59+08:60", "2099-12-31T23:59:58.9Z",
        "2099-12-31T23:59:59.9Z", "2099-12-31T23:59:59-12:00",
        "2024-02-29T23:59:58Z", "2024-02-29T23:59:59.1+14:00",
        "2024-02-29T23:59:59.0000000-06:00",
    ):
        yield start, "* * * * * * *", 0
    for start in (
        "2023-02-29", "2024-02-29T24", "2024-02-29T23:59:60Z",
        "2024-02-29T23:59:59.Z", "2024-02-29T23:59:59.5",
        "2024-02-29T23:59:59.1aZ", "2024-02-29T23:59:59+05:61",
        "2024-02-29T23:59:59+25:00", "2024-02-29T23:59:59++1:00",
        "2024-02-29T23:59:59+00:+1", "+001-01-01T00:00:00Z",
        "2024-+1-02T00:00:00Z", "2024-01-01T00:00:-0Z",
    ):
        yield start, "@daily", 1


def short_hours():
    # The upstream CLI selects a zoned layout only at 20 bytes or more.
    for clock in ("9:59:59.1Z", "0:00:00+05:45", "9:59:59,3-03:30"):
        yield ["-t", "2024-01-01T"+clock, "@daily"], 0
    for clock in ("9", "9:59", "9:59:59", "9:59:59Z", "9:59:59.1", "9:59:59.Z",
                  "9:59:59+3:00", "9:59:59+24:61", "9:60:59.1Z", "9:59:60.1Z",
                  "9:5:59.1Z", "9:59:5.1Z", "x:59:59.1Z"):
        yield ["-t", "2024-01-01T"+clock, "@daily"], 1


def check(candidate, reference):
    os.environ["TZ"] = "UTC"
    times = [(["-t", start, "-l", "2006-01-02T15:04:05Z07:00", "-n", "3", spec], status)
             for start, spec, status in cases()]
    prior = [(args, 0) for args in flags() if args[-1] == "0 15 * * Mon,Sat"
             or (args[-1] == "@hourly" and args[1] == "2024-02-28T23:59:59+08:00")]
    failed = False
    for label, rows, count in (("time boundaries", times, 32), ("short hours", list(short_hours()), 16),
                               ("prior CLI", prior, 8)):
        matched = 0
        for args, status in rows:
            want = execute([reference, *args], timeout=10)
            if want[0] != status or bool(want[1]) != (status == 0) or bool(want[2]) != (status == 1):
                raise ValueError(("unexpected reference", args, want))
            got = execute([candidate, *args], timeout=10)
            if got != want:
                print(args, want, got)
            else:
                matched += 1
        print("cronexpr", label, matched, "/", len(rows))
        failed |= matched != len(rows) or len(rows) != count
    return int(failed)


if __name__ == "__main__":
    sys.exit(check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()))
