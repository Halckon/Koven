"""Replay pinned Ledger lot assertions and independent CLI combinations.

python3 -B ledger_lot_checks.py CANDIDATE UPSTREAM_BIN REPO REPORT.json
"""
from hashlib import sha256
import json
from pathlib import Path
import shlex
import subprocess
import sys


# Bind each result to the ordered case names, source bytes and unmodified argv.
INVENTORY = {
    "original": "2b5fcf86d9380979f9cb509aa74a07f5b6f194df670caee9967a024c77bca1d4",
    "derived": "4b348f1fc8247f6b7da2c0cc06deb6d8cf6ab2a630b7977975e19056ad3b6769",
}

# Line of "end test" in the upstream files. Do not count --average-lot-prices.
ORIGINAL = {
    "baseline/opt-lots-actual": (15, 22),
    "baseline/opt-lots-fifo": (17,),
    "baseline/opt-lots-lifo": (17,),
    "regress/1558": (25, 31, 37),
    "regress/164": (21, 28, 35),
    "regress/cov2-lots-display": (15, 21, 27, 33),
    "regress/lot-strip-keeps-fixated": (24, 29, 34, 40),
    "regress/lot-fixated-cost-partial-sale": (25,),
    "regress/lot-fixated-cost-named-later": (33, 44),
    "regress/1454": (29,),
    "regress/coverage-annotate-strip": (11, 15, 19),
    "regress/coverage-annotated-lots": (19,),
    "regress/coverage-lot-prices": (19,),
    "regress/coverage-lot-dates": (19,),
    "regress/coverage-commodity-cmp-difftags": (16,),
    "regress/coverage-commodity-cmp-dates": (16,),
    "regress/coverage-commodity-cmp-full-equal": (15,),
    "regress/coverage-annotate-total-cost": (18,),
    "regress/coverage-pool-exchange-tag": (11,),
    "regress/coverage-fixated-price": (13,),
    "regress/coverage-wave9-lot-note": (10,),
    "regress/coverage-wave9-xact-fixated": (20,),
    "regress/coverage-wave10-xact-fixated-neg": (17,),
}


def originals(repo, reader):
    for name, lines in ORIGINAL.items():
        path = repo / "test" / (name + ".test")
        found = []
        with reader.RegressFile(path) as entry:
            while case := entry.read_test():
                if entry.line_num in lines:
                    found.append(entry.line_num)
                    expected = (case.exitcode, "".join(case.output).encode(), "".join(case.error or []).encode())
                    yield f"{name}.test#{entry.line_num}", path, shlex.split(case.command), expected
        if tuple(found) != lines:
            raise ValueError(("changed upstream inventory", name, found))


def journal(*posts):
    return "".join(f"2024/01/{day:02} Trade\n    Assets:{account}    {amount}\n    Equity\n\n"
                   for day, account, amount in posts).encode()


def derived(repo):
    # Price and acquisition order disagree. Exercise same-date ties, missing
    # dates, unannotated units, mixed commodities and same-lot partial sales.
    holdings = journal((1, "One", "4 ABC {$9} [2024/01/01] (z)"),
                       (1, "One", "5 ABC {$9} [2024/01/01] (a)"),
                       (1, "Two", "1 ABC {=$9} [2024/01/01] (a)"),
                       (1, "One", "2 ABC {$8} [2024/01/01]"),
                       (2, "Two", "3 ABC {$4} [2024/01/02] (b)"),
                       (3, "One", "2 ABC {$7}"),
                       (4, "Two", "2 ABC"),
                       (5, "One", "1 DEF {$3} [2020/06/01]"),
                       (6, "One", "-3 ABC {$9} [2024/01/01] (a)"))
    # Mix explicit and computed details to test what --lots-actual keeps.
    costs = journal((1, "One", "1 ABC @ $8"), (2, "One", "2 ABC @@ $6"),
                    (3, "One", "3 ABC {$4} @ $4"), (4, "Two", "1 ABC [2024/01/02] @ $6"),
                    (5, "Two", "2 ABC (tag) @ $7"), (6, "One", "-1 ABC @ $9"))
    options = ("--lots", "--lots-actual", "--lot-prices", "--lot-tags", "--lot-dates",
               "--lot-prices --lot-dates --lot-notes", "--lots-fifo", "--lots-lifo",
               "--lots-fifo --lot-tags", "--lots-lifo --lots", "--lots-fifo --lots-lifo",
               "--lots-lifo --lots-fifo", "--lots-actual --lots", "--lots-actual --lots-lifo")
    for name, source in (("holdings", holdings), ("costs", costs)):
        for command in ("bal Assets", "bal --flat Assets", "reg Assets"):
            for flags in options:
                yield name, source, (command + " " + flags).split(), None

    # Same lot first referenced by annotation or exchange, even across accounts.
    for implicit, explicit in (("@ $5", "{$5} [2024/01/01]"), ("@ =$5", "{=$5} [2024/01/01]")):
        for first, second in ((implicit, explicit), (explicit, implicit)):
            source = journal((1, "One", "1 ABC " + first), (1, "Two", "2 ABC " + second))
            for command in ("bal Assets", "bal Two", "reg Assets"):
                for flags in ("--lots", "--lots-actual"):
                    yield "first-seen", source, (command + " " + flags).split(), None

    for name in ("lot-strip-keeps-fixated", "lot-fixated-cost-partial-sale", "1558"):
        source = (repo / "test/regress" / (name + ".test")).read_bytes().split(b"\ntest ", 1)[0]
        for command in ("bal Broker", "reg Broker"):
            for flags in ("--lots-actual", "--lot-prices", "--lot-dates", "--lots-fifo", "--lots-lifo"):
                yield name, source, (command + " " + flags).split(), None


def digest(data):
    return sha256(data).hexdigest()


def evidence(result):
    return dict(status=result[0], stdout=digest(result[1]), stderr=digest(result[2]))


def run(exe, argv, data, env):
    proc = subprocess.run([exe, *argv], env=env, capture_output=True, input=data, timeout=5)
    return proc.returncode, proc.stdout, proc.stderr


def check(candidate, upstream, repo, output):
    sys.path.insert(0, str(repo / "test"))
    import RegressTests
    from LedgerHarness import LedgerHarness, sanitized_env
    RegressTests.harness = LedgerHarness(upstream, repo)
    env = sanitized_env()
    rows = {}
    failures = 0
    for group, cases in (("original", originals(repo, RegressTests)), ("derived", derived(repo))):
        results = rows[group] = {}
        for index, (name, source, args, golden) in enumerate(cases):
            key = name if golden else f"{name}-{index}"
            if key in results:
                raise ValueError(("duplicate", key))
            data = source.read_bytes() if golden else source
            argv = ["--args-only"]
            if not any(arg.startswith("--columns") for arg in args):
                argv.append("--columns=80")
            argv += ["--now=" + RegressTests.NOW, "-f", source if golden else "-", *args]

            stdin = None if golden else data
            reference = run(upstream, argv, stdin, env)
            if reference[0] or reference[2] or not reference[1] or (golden and reference != golden):
                raise ValueError(("invalid reference", key, args, reference, golden))
            actual = run(candidate, argv, stdin, env)
            row = results[key] = dict(source=digest(data), args=args, reference=evidence(reference),
                                      candidate=evidence(actual), match=reference == actual)
            if not row["match"]:
                row["diff"] = [[left.decode(errors="replace")[:2000], right.decode(errors="replace")[:2000]]
                               for left, right in zip(reference[1:], actual[1:]) if left != right]
        inventory = [(key, row["source"], row["args"]) for key, row in results.items()]
        if digest(json.dumps(inventory, separators=(",", ":")).encode()) != INVENTORY[group]:
            raise ValueError(("changed lot cases", group))
        passed = sum(row["match"] for row in results.values())
        failures += len(results) - passed
        print(group, passed, "/", len(results))
    output.write_text(json.dumps(rows, indent=2) + "\n")
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
