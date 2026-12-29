"""Compare rounded register postings, including report-date and zero-value boundaries."""
from pathlib import Path
import hashlib
import json
import subprocess
import sys


def journals():
    for label, quotes in (
        ("half", [("1.002", "3.003")]),
        ("carry", [("1.003", "3.003"), ("1.006", "3.006")]),
        ("carry", [("0.997", "2.997"), ("0.994", "2.994")]),
        ("hidden", [("1.002", "3.002"), ("1.008", "3.008")]),
        ("hidden", [("0.998", "2.998"), ("0.992", "2.992")]),
        ("hidden-half", [("1.002", "3.003"), ("1.005", "3.006")]),
        ("hidden-half", [("0.998", "2.997"), ("0.995", "2.994")]),
    ):
        data = "P 2024/01/01 AAA $1.00\nP 2024/01/01 BBB $3.00\n"
        for day, (a, b) in zip(("01", "20"), quotes):
            data += f"P 2024/02/{day} AAA ${a}\nP 2024/02/{day} BBB ${b}\n"
        yield label, data + """
2024/01/01 Buy
    Assets:Stock    1 AAA @ $1.00
    Assets:Stock    1 BBB @ $3.00
    Assets:Cash    $-4.00
"""
    for change in ("1.005", "0.995"):
        yield "first-half", f"""P 2024/01/01 AAA $1.00
P 2024/02/01 AAA ${change}
P 2024/02/01 BBB $3.50

2024/01/01 Buy
    Assets:Stock    1 AAA
    Assets:Stock    1 BBB
    Assets:Cash
"""


def cases():
    now = ["--now", "2024/03/01"]
    for label, data in journals():
        for mode in (["-V"], ["-X", "$"], ["-X", "$", "-S", "date"], ["-X", "$", "--unround"],
                     ["-X", "$", "--round"], ["-X", "$", "--no-rounding"], ["-V", "--round"]):
            yield label, data, ["reg", "Stock", *mode, *now], False
    # Two equal half-cent ties distinguish per-posting rounding from rounding the sum.
    # A sale also tests negative ties, with quotes on and after the report date.
    data = """P 2024/01/01 AAA $1.00
P 2024/02/01 AAA $1.155
P 2024/03/01 AAA $2.155
P 2024/03/02 AAA $3.155
P 2099/01/01 AAA $9.155

2024/01/01 Buy
    Assets:Stock    1 AAA @ $1.00
    Assets:Stock    1 AAA @ $1.00
    Assets:Cash    $-2.00

2024/01/02 Sell
    Assets:Stock   -1 AAA @ $1.00
    Assets:Cash     $1.00
"""
    end = ["-e", "2024/03/01"]
    for mode in (["-X", "$"], ["-V"]):
        base = ["reg", "Stock", *mode, "--round"]
        for opts in (now, end, now + end, end + now, ["--now", "2024/01/31"]):
            yield "date", data, base + opts, False
        for flag in (["-S", "date"], ["--no-revalued"], ["--immediate"], ["--no-rounding"], ["--unround"]):
            yield "options", data, base + flag + now, False
        yield "round-first", data, ["reg", "Stock", "--round", *mode, *now], False
        yield "revalued-only", data, base + ["--revalued-only"] + now, True
        # --round also determines whether a tiny posting is visible.
        for flag in ("--unround", "--no-rounding"):
            yield "zero-options", data.replace("2.155", "0.003"), base + [flag] + now, True
        for price in ("0", "0.003", "0.005"):
            for empty in ([], ["--empty"]):
                yield "zero", data.replace("2.155", price), base + empty + now, not empty and price != "0.005"


def check(reference, candidate, output):
    rows = []
    for group, data, args, empty in cases():
        digests = []
        for app in (reference, candidate):
            p = subprocess.run([app, "--args-only", "--columns=80", "-f", "-", *args],
                               input=data.encode(), capture_output=True, timeout=5)
            if p.returncode or p.stderr or (app == reference and (not p.stdout) != empty):
                raise ValueError((app, group, args, p.returncode, p.stderr))
            digests.append(hashlib.sha256(p.stdout).hexdigest())
        rows.append(dict(group=group, args=args, source=hashlib.sha256(data.encode()).hexdigest(),
                         stdout=digests, match=digests[0] == digests[1]))
    if len(rows) != 103 or len({(row["source"], tuple(row["args"])) for row in rows}) != len(rows):
        raise ValueError("incomplete or duplicate rounding inventory")
    output.write_text(json.dumps(rows, indent=2) + "\n")
    print("round", sum(row["match"] for row in rows), "/", len(rows))
    return int(not all(row["match"] for row in rows))


if __name__ == "__main__":
    sys.exit(check(*map(Path, sys.argv[1:])))
