"""Check historical inline prices against Ledger, with separate rejection controls."""
from hashlib import sha256
import json
from pathlib import Path
import sys

from terminal_checks import invoke


def trade(amount, units, rate, marker="@"):
    return (f"2016/05/20 Ex\n    Bank  {amount} BTC\n"
            f"    Cash  -{units} USD {marker} {rate} BTC\n").encode()


def cases():
    # Large lots expose any rounding of the unit price to billionths before
    # multiplication. The reverse direction also tests the quote denominator.
    examples = [
        ("taxi", "1.59", "1.80", "0.884955752212389381"),
        ("large-low", "100000000.05", "100000000.00", "1.000000000499999999"),
        ("large-high", "100000000.05", "100000000.00", "1.000000000500000001"),
        ("tiny", "0.12", "1000000000.00", "0.000000000123456789"),
        ("twelve", "2.72", "5.00", "0.543210987654"),
    ]
    # A two-place settlement commodity publishes a ten-place historical quote.
    for rate in ("0.123456789150000000", "0.123456789250000000", "0.123456789050000000",
                 "0.123456789050000001", "0.123456789049999999"):
        examples.append(("midpoint-" + rate, "12.35", "100.00", rate))
    for key, amount, units, rate in examples:
        for target in ("BTC", "USD"):
            yield key + "-" + target, trade(amount, units, rate), ["reg", "-X", target, "-H"]


def rejects():
    # Only the per-unit quote may exceed nine places. Ordinary quantities
    # and total costs still have to fit the fixed-point balance.
    rate = "0.884955752212389381"
    usd = ["reg", "-X", "USD", "-H"]
    btc = ["reg", "-X", "BTC", "-H"]
    yield "quantity", trade("1.590000000001", "1.80", rate), usd
    yield "total", trade("1.59", "1.80", "1.590000000001", "@@"), usd
    yield "scale", trade("1.59", "1.80", "0.0000000000000000001"), usd
    yield "overflow", trade("1.59", "1.80", "98.123456789123456789"), usd
    yield "unknown-scale", f"2016/05/20 Ex\n    Cash  -1.80 USD @ {rate} BTC\n    Bank\n".encode(), usd
    yield "double-rounding", trade("1.00", "1.00", "1.004999999999999"), btc
    yield "underflow", trade("0.00", "1.00", "0.000000000000000001"), btc
    yield "negative", trade("1.59", "1.80", "-" + rate), usd
    yield "ordinary", trade("1.59", "1.80", rate), ["reg"]
    yield "zero", trade("1.59", "1.80", "0.000000000000000000"), usd


def check(reference, candidate, output):
    matches = {}
    controls = {}
    seen = set()
    for group, rows in ((cases, matches), (rejects, controls)):
        for key, data, args in group():
            digest = sha256(data).hexdigest()
            identity = digest, tuple(args)
            if key in rows or identity in seen:
                raise ValueError(("duplicate price case", key))
            seen.add(identity)
            status, stdout, stderr = invoke(candidate, data, args)
            if group is cases:
                expected = invoke(reference, data, args)
                if expected[0] or expected[2] or not expected[1]:
                    raise ValueError(("invalid reference output", key, expected))
                passed = (status, stdout, stderr) == expected
            else:
                passed = status == 64 and not stdout and stderr.startswith(b"unsupported:")
            rows[key] = dict(source=digest, argv=args, exit=status, stdout=sha256(stdout).hexdigest(),
                             stderr=sha256(stderr).hexdigest(), match=passed)
    output.write_text(json.dumps(dict(comparisons=matches, rejections=controls), indent=2) + "\n")
    failures = [k for rows in (matches, controls) for k, row in rows.items() if not row["match"]]
    print("historical prices", len(matches), "rejection controls", len(controls), "failed", failures)
    return int(len(matches) != 20 or len(controls) != 10 or bool(failures))


if __name__ == "__main__":
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
