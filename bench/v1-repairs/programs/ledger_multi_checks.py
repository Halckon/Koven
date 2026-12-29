"""Original and derived checks for a missing offset to distinct lots."""
from hashlib import sha256
import json
from pathlib import Path
import shlex
import subprocess
import sys


INVENTORY = "8948d404721c68494d33bf0771f268a1a392bc6f52070f7d9cccad3073d0d187"


ORIGINAL = {
    "coverage-wave10-xact-fixated-neg": 17,
    "coverage-xact-fixated-multi": 17,
    "coverage-xact-fixated-perunit": 15,
    "coverage-wave8-fixated-total": 17,
    "coverage-xact-fixated-recompute": 19,
    "1998": 13,
    "coverage-fixated-price": 13,
    "coverage-annotate-total-cost": 18,
    "cov6-xact-null-multi-comm": 20,
    "cov6-xact-virtual-multi-comm": 23,
    "coverage-wave11-multi-commodity-null": 17,
    "coverage-xact-multi-commodity-null": 19,
}


def cases(repo, reader):
    for name, line in ORIGINAL.items():
        source = repo / "test/regress" / (name + ".test")
        with reader.RegressFile(source) as entry:
            while case := entry.read_test():
                if entry.line_num == line:
                    yield f"regress/{name}.test#{line}", source, shlex.split(case.command), "".join(case.output).encode()
                    break
            else:
                raise ValueError(("missing assertion", name))
        journal = source.read_bytes().split(b"\ntest ", 1)[0]
        for cmd in ("reg --lots", "reg --lots --actual", "bal --lots", "bal --flat --lot-prices"):
            yield name, journal, cmd.split(), None

    for name, amounts in (
        ("unsorted", ("2 ZZZ {=$10}", "-3 AAA {=$9}", "5 CCC {=$8}")),
        ("same-symbol", ("4 ABC {$10}", "-1 ABC {$3}", "5 ABC {$2}")),
        ("date-tag", ("1 ABC {$3} [2024/02/01] (z)", "2 ABC {$3} [2024/01/01] (a)")),
        ("same-lot", ("4 ABC {=$5}", "-1 ABC {=$5.00}")),
        ("other-lot", ("4 ABC {=$5}", "-1 ABC {=$5}", "5 ABC {=$6}")),
        ("fixed", ("4 ABC {=$5}", "-1 ABC {=$5}", "-1 ABC {$5}")),
        ("cancel", ("4 ABC {=$5}", "-4 ABC {=$5}")),
        ("cancel-before", ("4 ABC {=$5}", "-4 ABC {=$5}", "-2 XYZ {=$6}")),
        ("cancel-after", ("4 ABC {=$5}", "-2 XYZ {=$6}", "-4 ABC {=$5}")),
        ("plain-mix", ("-2 XYZ", "1 ABC {=$3}", "-1 ABC {$2}")),
        ("plain-reverse", ("-2 XYZ", "1 ABC")),
        ("plain-cancel", ("-2 XYZ", "1 ABC", "-1 ABC")),
        ("trade", ("1 ABC @ $3", "-2 XYZ @ $5")),
        ("plain", ("1 ABC", "-2 XYZ")),
    ):
        source = ("2024/03/01 Buy\n" + "".join("    Assets:Stock    " + amount + "\n" for amount in amounts)
                  + "    Equity\n").encode()
        for cmd in ("bal", "bal --lots", "reg --lot-prices", "reg --lots", "reg --lots --actual"):
            yield name, source, cmd.split(), None

    for name, lines in (
        ("blank-first", ("Equity", "B    -1 ZZZ {=$5}", "A    2 AAA {=$7}")),
        ("blank-middle", ("B    -1 ZZZ {=$5}", "Equity", "A    2 AAA {=$7}")),
        ("history", ("B    -1 ZZZ {=$5}", "A    2 AAA {=$7}", "Equity",
                     "\n2024/01/02 Confirm\n    Equity    4 AAA = 2 AAA", "Contra")),
        ("comments", ("B    -1 ZZZ {=$5}", "A    2 AAA {=$7}", "Equity  ; offset")),
        ("tags", ("B    3 ABC {=$5} (Z)", "A    2 ABC {=$5} (a)", "Equity")),
        ("different", ("B    3 ABC {=$5} (a)", "A    2 ABC {$5} (z)", "Equity")),
    ):
        source = ("2024/01/01 Trade\n    " + "\n    ".join(lines) + "\n").encode()
        for cmd in ("bal", "bal --lots", "reg --lots", "reg --actual --lots", "print", "reg -B"):
            yield name, source, cmd.split(), None

    # Real, balanced virtual and memo postings have independent effects.
    # The first sorted component consumes the blank even if it nets to zero.
    groups = {
        "tag-only": ["A    2 ABC (x)", "B    -1 ABC (y)", "C    2 XYZ", "D"],
        "date-only": ["A    2 ABC [2023-02-01]", "B    -1 ABC [2023/01/01]", "C    2 XYZ", "D"],
        "date-same": ["A    2 ABC [2023-02-01]", "B    -1 ABC [2023/02/01]", "D"],
        "virtual-tag": ["[A]    2 ABC (x)", "[B]    -1 ABC (y)", "[C]    2 XYZ", "[D]"],
        "virtual-date": ["[A]    2 ABC [2023-02-01]", "[B]    -1 ABC [2023/01/01]", "[C]    2 XYZ", "[D]"],
        "memo": ["B    -1 ZZZ {=$5}", "A    2 AAA {=$7}", "Equity", "(Memo)    9 ZZZ"],
        "singlereal": ["B    -1 ZZZ {=$5}", "Equity", "(Memo)    9 ZZZ"],
        "paired": ["[A]    1 ABC", "[B]    2 XYZ", "[D]    -1 ABC", "[C]"],
        "priced": ["[A]    1 ABC {$3}", "[B]    2 XYZ {$4}", "[C]"],
        "split": ["B    -1 ZZZ {=$5}", "A    2 AAA {=$7}", "Equity", "[A]    1 ABC {$3}", "[B]    2 XYZ {$4}", "[C]"],
        "single": ["[A]    1 ABC {$3}", "[C]"],
        "virtual-cancel": ["[A]    1 ABC", "[D]    -1 ABC", "[B]    2 XYZ", "[C]"],
        "repeat": ["[A]    1 ABC {$3}", "[B]    2 ABC {$3}", "[C]"],
        "fixed": ["[A]    1 ABC {$3}", "[B]    2 ABC {=$3}", "[C]"],
        "mixed": ["[A]    1 ABC {$3}", "[B]    2 ABC {=$3}", "[C]", "B    -1 ZZZ {=$5}", "A    2 AAA {=$7}", "Equity", "(Memo)    9 ZZZ"],
    }
    for name, lines in groups.items():
        source = ("2024/01/01 Trade\n    " + "\n    ".join(lines) + "\n").encode()
        for cmd in ("reg --lots", "reg --lots --actual", "bal --lots", "reg --lots --empty",
                    "reg --lot-prices", "reg --lot-tags", "reg --lot-dates", "reg -B", "print"):
            yield name, source, cmd.split(), None
        if name in ("date-only", "date-same", "tag-only", "virtual-tag", "virtual-date"):
            yield name, source, ["print", "--generated"], None
            yield name, source, ["print", "--date-format", "%d-%m-%Y"], None


def run(exe, source, args, env, now):
    argv = [exe, "--args-only", "--now=" + now]
    if not any(x.startswith("--columns") for x in args):
        argv.append("--columns=80")
    path = isinstance(source, Path)
    result = subprocess.run([*argv, "-f", source if path else "-", *args], capture_output=True,
                            env=env, timeout=5, input=None if path else source)
    return result.returncode, result.stdout, result.stderr


def check(candidate, upstream, repo, output):
    sys.path.insert(0, str(repo / "test"))
    import RegressTests
    from LedgerHarness import LedgerHarness, sanitized_env
    RegressTests.harness = LedgerHarness(upstream, repo)
    env = sanitized_env()
    rows = {"original": [], "derived": []}
    for name, source, args, golden in cases(repo, RegressTests):
        expected, actual = (run(exe, source, args, env, RegressTests.NOW) for exe in (upstream, candidate))
        empty = name == "cancel" and args[0] == "bal"
        if expected[0] or (not expected[1]) != empty or expected[2] or golden is not None and golden != expected[1]:
            raise ValueError(("invalid reference", name, args, expected))
        data = source.read_bytes() if golden else source
        row = dict(name=name, source=sha256(data).hexdigest(), args=args, match=expected == actual,
                   stdout=sha256(expected[1]).hexdigest(), actual_stdout=sha256(actual[1]).hexdigest(),
                   actual_stderr=sha256(actual[2]).hexdigest(), status=actual[0])
        if not row["match"]:
            print(name, args, expected, actual)
        rows["original" if golden else "derived"].append(row)
    inventory = [(row["name"], row["source"], row["args"]) for group in rows.values() for row in group]
    if sha256(json.dumps(inventory, separators=(",", ":")).encode()).hexdigest() != INVENTORY:
        raise ValueError("changed multi-commodity cases")
    output.write_text(json.dumps(rows, indent=2) + "\n")
    for key, group in rows.items():
        print(key, sum(row["match"] for row in group), "/", len(group))
    return int(any(not row["match"] for group in rows.values() for row in group))


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
