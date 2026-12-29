"""Compare raw Ledger report bytes and require the complete decision matrix."""
from hashlib import sha256
from itertools import chain, product
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys

from commodity_cases import cases as commodities, rejects
from ledger_terminal_cases import cases
from unit_cases import cases as units
from position_cases import cases as positions
from precision_cases import cases as precision_cases


def boundaries():
    data = b"""2024/01/01=2024/01/03 Before
    Assets  $1
    Equity
2024/01/02 Today
    Assets  $2
    Equity
2024/01/03=2024/01/01 Later
    Assets  $4
    Equity
"""
    clocks = ["--current --now 2024/01/02", "--now=2024/01/02 -c",
              "--current --now=2024/01/02 --now 2024/01/03",
              "--now 2024/01/03 --current --now 2024/01/02 -c"]
    filters = ["", "--end 2024/01/02", "--end 2024/01/04", "--effective", "--limit amount>0"]
    for report, (i, clock), (j, flags) in product(["reg", "bal"], enumerate(clocks), enumerate(filters)):
        yield f"current-{report}-{i}-{j}", data, [report, *clock.split(), *flags.split()]


def invoke(exe, data, args):
    result = subprocess.run([exe, "--args-only", "--columns=80", "-f", "-", *args], input=data,
                            capture_output=True, env=dict(os.environ, TZ="UTC", LC_ALL="C"), timeout=5)
    return result.returncode, result.stdout, result.stderr


def check(reference, candidate, out):
    rows = {}
    seen = set()
    failures = []
    fixture_root = Path(reference).parent.parent / "ledger/test"
    values = ((f"value-{i}-{label}", data.encode(), shlex.split(flags))
              for i, (label, data, flags) in enumerate(commodities(fixture_root)))
    for key, data, args in chain(cases(), boundaries(), precision_cases(), values, units(), positions(fixture_root)):
        identity = sha256(data).hexdigest(), tuple(args)
        if key in rows or identity in seen:
            raise ValueError(("duplicate Ledger case", key))
        seen.add(identity)
        expected = invoke(reference, data, args)
        if expected[0] or expected[2]:
            raise ValueError(("Ledger reference failed", key, expected))
        actual = invoke(candidate, data, args)
        if actual != expected:
            failures.append(key)
        rows[key] = dict(source=identity[0], argv=args, expected=sha256(expected[1]).hexdigest(),
                         match=expected == actual)
    # Rejection controls are not successful upstream comparisons.
    rejected = 0
    for name, data, flags in rejects():
        status, stdout, stderr = invoke(candidate, data.encode(), shlex.split(flags))
        if status != 64 or stdout or not stderr.startswith(b"unsupported:"):
            raise ValueError(("expected unsupported commodity value", name, flags))
        rejected += 1
    print("commodity rejection controls", rejected)
    out.write_text(json.dumps(rows, indent=2) + "\n")
    print("terminal balances", len(rows) - len(failures), "/", len(rows), failures)
    return int(len(rows) != 1158 or rejected != 9 or bool(failures))


if __name__ == "__main__":
    sys.exit(check(sys.argv[1], sys.argv[2], Path(sys.argv[3])))
