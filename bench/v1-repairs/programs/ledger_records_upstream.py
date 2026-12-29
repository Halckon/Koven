"""Run 132 additional original assertions outside the 211-report selection."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from ledger_cases import direct, run_one


# The parent verifies the checkout, fixture tree and original report inventory.
# Each key is an upstream file and the line of its test terminator.
EXTRA = {
    "3207": (32, 43, 54, 72, 84),
    "coverage-post-payee-tag": (11,),
    "coverage-post-payee-from-tag": (11,),
    "group-by-cumulative-related": (60, 78, 96, 132, 150, 168, 195, 222),
    "group-by-cumulative-reports": (50, 95, 149),
    "group-by-cumulative-register": (41, 56, 68, 81, 96),
    "group-by-cumulative-head": (30, 40, 48),
    "group-by-cumulative-monthly": (33, 45, 57, 67),
    "baseline/opt-wide": (9,),
    "792": (34,),
    "subtotal-virtual-kinds-apart": (46,),
    "subtotal-virtual-key-collision": (15, 21),
    "baseline/opt-current": (15,),
    "coverage-times-period-current": (38,),
    "731": (23, 30, 38),
    "3196": (62, 70),
    "3327_3": (42, 48, 58),
    "1054": (28, 37),
    "1197": (22, 28, 42),
    "2205_a": (15,),
    "coverage-display-amount-total": (10,),
    "coverage-report-t-T": (7,),
    "display-total-lot-annotations": (20, 28, 34, 48, 52, 59, 65, 71, 76),
    "display-total-readers": (21, 26, 30, 35, 40, 47),
    "flat-unrealized": (84,),
    "lookup-function-names": (163,),
    "register-base-rounding": (24, 31, 43, 49),
    "register-rounding-hidden-postings": (35, 46, 56, 74, 82),
    "1612": (37, 47),
    "1876": (25, 31),
    "96A8E4A1": (10,),
    "baseline/opt-historical": (42, 50, 58, 66, 82, 98, 106, 114, 162, 170, 178, 186, 194, 202, 210, 218),
    "baseline/opt-inject": (9,),
    "baseline/opt-plopen": (14, 18),
    "cov2-more-opts3": (21,),
    "cov4-inject-tag": (12,),
    "cov9-historical-prices": (14, 18),
    "coverage-filter-inject": (21,),
    "coverage-report-historical-opt": (12,),
    "coverage-report-nail-down-amount": (12,),
    "coverage-report-nail-down-balance": (15,),
    "coverage-wave10-inject": (24,),
    "coverage-wave11-report-price-hist": (18, 23),
    "gain-plopen-display-exprs": (22, 26, 30, 35, 39),
    "given-cost-copy": (56, 112, 118, 130),
    "historical-gain-sequence": (29, 37, 44, 49),
    "inject-posting-tag-per-posting": (45,),
    "listing-commands-filters": (71,),
    "print-inject-lot-total": (33,),
    "sort-exchange-report-date": (41, 49),
}


def check(source, reference, candidate, output):
    sys.path.insert(0, str(source / "test"))
    import RegressTests
    from LedgerHarness import LedgerHarness, sanitized_env

    class Commands(LedgerHarness):
        def run(self, command, verify=None, gmalloc=None, columns=True, now=None):
            argv = [self.ledger, "--args-only"]
            if columns:
                argv.append("--columns=80")
            if now:
                argv.append("--now=" + now)
            words, stream, chain = direct(command, self.sourcepath)
            # Only the two original collision assertions pipe raw control
            # bytes through cat -v. Hash the unfiltered bytes on both sides.
            self.cat = chain == [["/bin/cat", "-v"]]
            if stream or (chain and not self.cat):
                raise ValueError(("expected direct command", command))
            self.process = subprocess.Popen([*argv, *words], cwd=folder, env=sanitized_env(),
                                            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                            stderr=subprocess.PIPE, start_new_session=True)
            return self.process

        def communicate(self, process, input=None):
            result = super().communicate(process, input)
            if result is None:
                raise TimeoutError("upstream Ledger assertion timed out")
            self.evidence.update(stdout=sha256(result[0]).hexdigest(), stderr=sha256(result[1]).hexdigest())
            if self.cat:
                display = subprocess.run(["/bin/cat", "-v"], env={"LC_ALL": "C"}, input=result[0],
                                         capture_output=True, check=True, timeout=5)
                if display.stderr:
                    raise ValueError(display.stderr)
                return display.stdout, result[1]
            return result

    rows = {}
    for side, app in (("reference", reference), ("candidate", candidate)):
        with tempfile.TemporaryDirectory() as folder:
            fixture = Path("test/regress/subtotal-virtual-key-collision.dat")
            (Path(folder) / fixture).parent.mkdir(parents=True)
            (Path(folder) / fixture).write_bytes((source / fixture).read_bytes())
            harness = Commands(app, source, timeout=5)
            RegressTests.harness = harness
            for name, numbers in EXTRA.items():
                relative = (name if "/" in name else "regress/" + name) + ".test"
                with RegressTests.RegressFile(source / "test" / relative) as entry:
                    while case := entry.read_test():
                        if entry.line_num not in numbers:
                            continue
                        key = f"{relative}#{entry.line_num}"
                        row = rows.setdefault(key, {})
                        if side in row:
                            raise ValueError(("duplicate Ledger case", key))
                        row[side] = {}
                        run_one(entry, case, harness, row[side])
    if len(rows) != 132 or any(r["reference"]["result"] != "passed" for r in rows.values()):
        raise ValueError("incomplete or failing Ledger reference")
    failures = [key for key, r in rows.items() if r["reference"] != r["candidate"]]
    output.write_text(json.dumps(rows, indent=2) + "\n")
    print("original Ledger assertions", len(rows) - len(failures), "/", len(rows), failures)
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
