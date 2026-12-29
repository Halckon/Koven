"""Compare cronexpr output layouts, count flags and flag termination at fixed instants."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys


def cases():
    starts = ("2023-12-31T23:59:59Z", "2024-02-28T23:59:59.4+05:45",
              "2024-03-01T13:09:07-03:30", "2024-12-30T05:06:07+00:00",
              "2025-04-09T08:00:00-00:30", "2099-12-31T23:59:58+14:00")
    for layout in (
        "Mon Jan _2 15:04:05 2006", "2006-002 __2 _2 02 2 _2006",
        "Mon Month Monkey Monday Mondays Jan Janx January Januarya", "JanéMon日_2🕒002",
        "3:4:5pm 03:04:05 PM 15:04:05.999999999Z07:00",
        "15:04:05,999|.0|.00|,000|.000000000000|.999999999999",
        "05.009 05.990 05.991 05.090 05,9992 .09 05.0001 05.99界",
        "MST -07 -0700 -07:00 -070000 -07:00:00",
        "MST Z07 Z0700 Z07:00 Z070000 Z07:00:00",
        "Mon, 02 Jan 2006 15:04:05 MST", "2006-01-02T15:04:05Z07:00", "",
    ):
        for start in starts:
            yield "layout", ["-t", start, "-l", layout, "-n", "2", "* * * * * * *"], 0
    for width in (4095, 4096, 4097):
        yield "layout", ["-t", "2024", "-l", "05."+"0"*width, "@hourly"], 0
    for value in ("\a", "\v", "\x1b", "\x7f", "\u00a0", "\u200b", "🌲", "\U00100042", 'a"b', "18446744073709551616"):
        yield "usage", ["-n", value, "@hourly"], 2
    for start in starts[:3]:
        for args in (["--t",start,"--n=3","--l=002"], ["--t="+start, "--", "@daily"],
                     ["-t",start,"-n=1","-n","2","--"], ["-t",start,"-l", "-07", "--"],
                     ["-t",start,"--n","0"], ["-t",start,"-n","010"],
                     ["-t",start,"-n","0xC"], ["-t",start,"-n","0b1_0"],
                     ["-t",start,"-n","0o_7"], ["-t",start,"-n","1_0"]):
            yield "options", args if args[-1] == "@daily" else args+["@hourly"], 0
    for args in ([], ["-h"], ["--help"], ["-t", "2024"], ["-t", "2024", ""],
                 ["-t", "2024", "--"], ["-n"], ["--t"], ["-l"], ["-unknown"],
                 ["---t"], ["-=3"], ["-n=08"], ["--n=0x"], ["-n=0__3"],
                 ["-n=+3"], ["-n=-1"], ["-n=0b2"], ["-n", "3_"], ["-n="]):
        yield "usage", args, 0 if not args or args[0] in ("-h", "--help", "-t") else 2


def observe(app, args):
    proc = subprocess.run(["cronexpr", *args], executable=app, input=b"", capture_output=True,
                          timeout=5, env=dict(os.environ, TZ="UTC"))
    return dict(exit=proc.returncode, stdout=sha256(proc.stdout).hexdigest(), stderr=sha256(proc.stderr).hexdigest())


def replay(reference, candidate, output):
    rows = []
    for group, args, status in cases():
        a, b = [observe(app, args) for app in (reference, candidate)]
        empty = sha256(b"").hexdigest()
        if (a["exit"] != status or (a["stdout"] == empty) != (group == "usage")
                or (a["stderr"] != empty) != (group == "usage")):
            raise ValueError((args, a))
        rows.append(dict(group=group, args=args, reference=a, candidate=b, match=a == b))
    if len(rows) != 135 or len({tuple(r["args"]) for r in rows}) != 135:
        raise ValueError(len(rows))
    output.write_text(json.dumps(rows, indent=2)+"\n")
    for group in ("layout", "options", "usage"):
        results = [r["match"] for r in rows if r["group"] == group]
        print(group, sum(results), "/", len(results))
    return int(not all(r["match"] for r in rows))


if __name__ == "__main__":
    sys.exit(replay(*(Path(x).resolve() for x in sys.argv[1:])))
