"""Compare two pinned upstream Ledger inventories. Never accept a truncated run as a known gap."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

UPSTREAM = "81c26c7b97cb511a5d274dd4017a289ef820877b"
FIXTURES = "1d86f099bcc2cf7c0a0513ace95797e96937cf4c3f996c14bb04052b33fc3243"
INVENTORY = "2e2cda74b96b3ec92ca32d7df4bb2bbe02ad3bc993ac2d43edcc426a1aabfe4e"
# Same driver as the complete suite, but check report changes against
# an independently pinned selection from the #997 inventory.
REPORTS = r"--dc\b|unrealized-|1738\.test|\b(?:reg|register)\b.*(?:-X\b|--exchange\b)|--no-rounding|--revalued"
REPORT_INVENTORY = "26d5f149ee8aa6566f6e31529707d26119ccb8284765aac65d4440c7fae979aa"
# Original passed records are identical on the two #997 hosts, including
# stdout, stderr, and exit status. Reject a shared regression in both runs.
REPORT_PASSES = "c79846d85173e3c8b118df7ec9548f81e2eedf263b8ef9732c60e36bbe25e037"
REPORT_REQUIRED = {"baseline/opt-dc-inferred.test#23"} | {
    f"regress/{name}.test#{line}"
    for name, lines in (("1845", (20,)), ("3231", (87,)), ("3232", (53, 61, 70, 76)),
                        ("3279", (110,)), ("3314_lot_gains", (33,)),
                        ("697", (21, 35)), ("868", (45,)), ("870", (31,)),
                        ("999-b", (21,)), ("unrealized-footing-debit-credit", (23, 32)),
                        ("unrealized-footing-two-lots", (54,)), ("unrealized-grouped-lot-sale", (58,)),
                        ("unrealized-lot-price-fallback", (61,)), ("unrealized-null-commodity", (52,)),
                        ("unrealized-unconvertible-cost", (58,)), ("unrealized-unpriced-holding", (47,)))
    for line in lines
}
REPORT_REQUIRED.update({
    "baseline/opt-revalued-only.test#57", "regress/1794.test#119",
    "regress/cov2-revalued-opts.test#19", "regress/cov9-revalued-only.test#13",
    "regress/cov9b-revalued-only.test#13", "regress/coverage-wave9-report-opts-b.test#79",
    "regress/plot-period-revaluation-points.test#25",
    "regress/plot-period-revaluation-points.test#32",
    "regress/plot-period-revaluation-points.test#41",
    "regress/unrealized-footing-posting-date.test#47",
    "regress/unrealized-footing-posting-date.test#54",
    "regress/unrealized-footing-posting-date.test#65",
    "regress/unrealized-footing-posting-date.test#74",
    "regress/unrealized-footing-posting-date.test#83",
    "regress/unrealized-excluded-reports.test#151",
    "regress/unrealized-excluded-reports.test#163",
    "regress/unrealized-excluded-reports.test#194",
})
REQUIRED = REPORT_REQUIRED | {
    f"regress/{name}.test#{line}"
    for name, lines in (("unrealized-basis-exchange", (56, 65, 74)),
                        ("unrealized-unconvertible-proceeds", (42, 52)),
                        ("report-temp-accounts", (35, 45, 68)),
                        ("1738", (23, 27)), ("1660", (12,)), ("include-listing-cache-case", (12,)),
                        ("3327_9", (31,)), ("3314_exchange", (47,)), ("3314_parens", (17,)),
                        ("xact-price-inference-hours", (58,)))
    for line in lines
}


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def save(path, obj):
    path.write_text(json.dumps(obj, indent=2, sort_keys=True) + "\n")


def inspect_suite(directory, compiler, programs, reference, reports=False):
    summary = json.loads((directory/"comparison.json").read_text())
    cases = directory/"cases.jsonl"
    rows = [json.loads(line) for line in cases.read_text().splitlines()]
    indexed = {r["id"]: r for r in rows}
    # RegressFile expands $FILE and $sourcepath before handing us the command.
    # Undo just the checkout prefix for the cross-host inventory signature.
    root = str((reference.parent.parent/"ledger").resolve())
    inventory = [[r["id"], r["command"].replace(root, "$sourcepath"), r["expected"]] for r in rows]
    signature = sha256(json.dumps(inventory, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()
    counts = Counter(r["result"] for r in rows)
    size, expected = (211, REPORT_INVENTORY) if reports else (9936, INVENTORY)
    if (len(indexed) != size or signature != expected or summary["fixture_tree"] != FIXTURES
            or summary["cases"] != digest(cases) or summary["select"] != (REPORTS if reports else "")
            or counts != summary["results"]
            or summary["driver"] != digest(programs/"ledger_cases.py")
            or summary["compiler"] != digest(compiler) or summary["reference"] != digest(reference)
            or summary["binary"] != digest(directory/"ledger")):
        raise ValueError("Ledger corpus, executable, driver or receipt mismatch")
    if set(counts) - {"passed", "different", "unsupported", "skipped", "exit-mismatch"}:
        raise ValueError(("unexpected harness outcome", counts))
    retries = Counter(r["absolute_csv"]["result"] for r in rows if "absolute_csv" in r)
    if retries != summary["absolute_csv"] or retries != ({} if reports else {"passed": 7}):
        raise ValueError(("unexpected absolute CSV retries", retries))
    for key, size in (("colors", 31), ("lots", 210), ("uuid_checks", 9)):
        if len(summary[key]) != size or not all(r["match"] for r in summary[key].values()):
            raise ValueError(("supplement failed", key))
    return indexed, summary


def index_entry(row):
    # Omit diagnostic excerpts with host paths, including on CSV retries.
    fields = ("id", "expected", "exit", "result", "stdout", "stderr", "reason")
    entry = {k: row[k] for k in fields if k in row}
    if "absolute_csv" in row:
        entry["absolute_csv"] = index_entry(row["absolute_csv"])
    return entry


def replay(name, work, compiler, programs, output, reports=False):
    run = subprocess.run([sys.executable, "-B", programs/"ledger_cases.py", work, compiler,
                          "--select=" + (REPORTS if reports else "")],
                         cwd=work, text=True, stdout=subprocess.PIPE, timeout=1500)
    print(name, run.stdout, flush=True)
    if not run.stdout.strip():
        raise ValueError(("missing Ledger result path", run.returncode))
    directory = Path(run.stdout.splitlines()[0]).resolve()
    if directory.parent != work or not directory.name.startswith("ledger-suite-"):
        raise ValueError("unknown Ledger result directory")
    rows, summary = inspect_suite(directory, compiler, programs, work/"upstream/bin/ledger", reports)
    if run.returncode != int(set(summary["results"]) != {"passed"}):
        raise ValueError(("unexpected Ledger driver exit", run.returncode))
    save(output/(name+"-index.json"), [index_entry(r) for r in rows.values()])
    save(output/(name+".json"), summary)
    return directory, rows, summary


def check_report_base(old):
    passed = [index_entry(row) for row in old.values() if row["result"] == "passed"]
    signature = sha256(json.dumps(passed, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    if len(passed) != 116 or signature != REPORT_PASSES:
        raise ValueError("expected the 116 passing report records from #997")


def compare(old, new, required=REQUIRED):
    if old.keys() != new.keys():
        raise ValueError("Ledger inventory changed")
    gains, regressions, changed = [], [], []
    for key, row in new.items():
        prior = old[key]
        if prior == row:
            continue
        if prior["result"] == "passed" or (row["result"] == "skipped" and prior["result"] != "skipped"):
            regressions.append(key)
        elif row["result"] == "passed":
            gains.append(key)
        else:
            changed.append(key)
    missing = sorted(key for key in required if new[key]["result"] != "passed")
    return dict(gains=gains, regressions=regressions, missing=missing, changed_nonpassing=changed)


def main(work, compiler, before, after, output, reports=False):
    revision = subprocess.check_output(["git", "-C", work/"upstream/ledger", "rev-parse", "HEAD"],
                                       text=True).strip()
    if revision != UPSTREAM:
        raise ValueError("unexpected Ledger checkout")
    output.mkdir()
    _, old, base = replay("before", work, compiler, before, output, reports)
    if reports:
        check_report_base(old)
    folder, new, candidate = replay("after", work, compiler, after, output, reports)
    for field in ("driver", "inputs", "harness", "compiler", "reference", "fixture_tree"):
        if base[field] != candidate[field]:
            raise ValueError("Ledger inputs changed: " + field)
    if base["source"] == candidate["source"]:
        raise ValueError("the two Ledger source sets must differ")
    delta = compare(old, new, REPORT_REQUIRED if reports else REQUIRED)
    save(output/"delta.json", dict(delta, inventory=REPORT_INVENTORY if reports else INVENTORY, upstream=revision,
                                   before=base["results"], after=candidate["results"]))
    print("Ledger gains", len(delta["gains"]), "regressions", delta["regressions"],
          "required cases still failing", delta["missing"])
    if delta["regressions"] or delta["missing"]:
        raise ValueError("Ledger assertions regressed or targeted fixes missing")
    if not reports:
        subprocess.run([sys.executable, "-B", after/"include_checks.py", folder/"ledger", work/"upstream"],
                       cwd=work, check=True, timeout=120)
    suites = (("fx", 849), ("settlement", 69),)
    if not reports:
        suites += (("rewrite", 70), ("valuation", 90))
    for name, count in suites:
        subprocess.run([sys.executable, "-B", after/(name+"_checks.py"), folder/"ledger",
                        output/(name+".json")], cwd=work, check=True, timeout=180)
        rows = json.loads((output/(name+".json")).read_text())
        if len(rows) != count or not all(r["match"] for r in rows):
            raise ValueError(("incomplete supplement", name))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reports", action="store_true", help="only replay the 211 pinned report commands")
    for name in ("work", "compiler", "before", "after", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    main(*(p.resolve() for p in (args.work, args.compiler, args.before, args.after, args.output)), reports=args.reports)
