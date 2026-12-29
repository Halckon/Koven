"""Replay the pinned independent Ledger eval assertions without invoking a shell.

Usage: ledger_eval_checks.py [--extra] LEDGER_SOURCE ORIGINAL REWRITE OUTPUT.json
A zero exit checks the exact matched set, not full parity. Unmatched assertions
and excluded commands remain individually visible in the receipt.
"""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
EXTRA = sys.argv[1:2] == ["--extra"]
if len(sys.argv) != (6 if EXTRA else 5):
    raise SystemExit(__doc__)
SRC, REF, APP, OUTPUT = (Path(arg).resolve() for arg in sys.argv[-4:])
BENCH = HERE
TEST = SRC / "test"
sys.path[:0] = [str(BENCH), str(TEST)]

def digest(path):
    return sha256(path.read_bytes()).hexdigest()

PIN = {
    BENCH / "ledger_cases.py": "9be7b48e66771bb469b979e38a81418155d0b3708632065909653f5bbee97603",
    TEST / "RegressTests.py": "d588805fdf1893f40e3839da2e7200065be3e21db7e2dccfb3576f308595687c",
    TEST / "LedgerHarness.py": "59ec8208fb185a6de09932827475549a93e260e523d6bb2db006fc891e15996a",
}
REV = "81c26c7b97cb511a5d274dd4017a289ef820877b"
TREE = "1d86f099bcc2cf7c0a0513ace95797e96937cf4c3f996c14bb04052b33fc3243"

for path, expected in PIN.items():
    if digest(path) != expected:
        raise ValueError(("input changed", path))

from ledger_cases import OutsideCLI, direct, run_one, tree_digest
from LedgerHarness import LedgerHarness, sanitized_env
import RegressTests
if EXTRA:
    import ledger_eval_extra


def identity(app):
    rev = subprocess.check_output(["git", "-C", SRC, "rev-parse", "HEAD"], text=True).strip()
    if rev != REV or tree_digest(SRC) != TREE:
        raise ValueError("Ledger checkout or fixture tree changed")
    inputs = list(PIN)
    if EXTRA:
        inputs.extend((Path(ledger_eval_extra.__file__), Path("/bin/cat"), Path("/usr/bin/tail")))
    return dict(revision=rev, fixture_tree=TREE, original=digest(REF), candidate=digest(app), driver=digest(Path(__file__)),
                pinned={p.name:digest(p) for p in inputs}, now=RegressTests.NOW,
                tz=sanitized_env()["TZ"], python=sys.version.split()[0])

def select(command):
    """Accept reviewed argument forms only within the pinned fixture tree."""
    words, stream, chain = direct("$ledger " + command, SRC)
    if chain or stream:
        raise OutsideCLI("pipeline or redirection")
    if "-f" in words or "--file" in words:
        raise OutsideCLI("explicit file argument")
    if re.search(r"\b(set_commodity_price|print)\s*\(", command):
        raise OutsideCLI("price mutation or print")
    if "eval" not in words or words[:words.index("eval")] not in (
            [], ["--now", "2024/06/01"], ["--now", "2024/06/15"], ["--ignore-diacritics"]):
        raise OutsideCLI("not a reviewed eval invocation")
    for word in words:
        if word == "--":
            break
        if word.startswith("-") and word not in (
                "--now", "--args-only", "--columns=80", "--input-date-format",
                "--ignore-diacritics", "--value-expr") and not re.fullmatch(r"--now=\d{4}/\d\d/\d\d", word):
            raise OutsideCLI("unreviewed option")
    return words

class Commands(LedgerHarness):
    def run(self, command, verify=None, gmalloc=None, columns=True, now=None):
        words, stream, chain = direct(command, self.sourcepath)
        # Keep only the exact .test path injected by RegressTests.run_test.
        if stream or chain or words != self.expected_words:
            raise ValueError(("unexpected harness expansion", command))
        argv = [self.ledger, "--args-only"]
        if columns:
            argv.append("--columns=80")
        if now:
            argv.append("--now=" + now)
        self.process = subprocess.Popen([*argv, *words], cwd=self.folder, env=sanitized_env(),
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
        return self.process

    def communicate(self, process, input=None):
        if input is not None:
            raise ValueError("unexpected stdin")
        result = super().communicate(process, input)
        if result is None:
            self.evidence["timeout"] = True
        else:
            for key, data in zip(("stdout", "stderr"), result):
                self.evidence[key] = sha256(data).hexdigest()
        return result

def inventory():
    reader = Commands(REF, SRC)
    RegressTests.harness = reader
    selected = []
    for section in ("baseline", "regress", "manual"):
        for path in sorted((TEST / section).glob("*.test")):
            lines = path.read_text(encoding="utf-8").split("\n")
            starts = [i for i,s in enumerate(lines, 1) if s.startswith("test ")]
            targets = {i for i in starts if re.search(r"\beval\b", lines[i-1])}
            if not targets:
                continue
            with RegressTests.RegressFile(path) as entry:
                for start in starts:
                    case = entry.read_test()
                    if not case or entry.line_num <= start:
                        raise ValueError(("bad fixture", path, start))
                    if start not in targets:
                        continue
                    name = path.relative_to(TEST).as_posix()
                    item = dict(id=f"{name}#{entry.line_num}", source=name, line=start,
                                end_line=entry.line_num, command=case.command.strip(), expected=case.exitcode)
                    try:
                        if path.name.endswith("_py.test"):
                            raise OutsideCLI("python-only test")
                        item["words"] = select(item["command"])
                    except OutsideCLI as error:
                        item["reason"] = str(error)
                    selected.append(item)
    if reader.failed or len(selected) != 1069 or len({x["id"] for x in selected}) != len(selected):
        raise ValueError("incomplete or duplicate eval inventory")
    return selected

def replay(rows, side, app):
    by_source = {}
    for row in rows:
        if ("reason" in row) == EXTRA:
            by_source.setdefault(row["source"], {})[row["end_line"]] = row
    with tempfile.TemporaryDirectory(dir=OUTPUT.parent) as folder:
        h = ledger_eval_extra.Extra(app, SRC) if EXTRA else Commands(app, SRC, timeout=5)
        h.folder = folder
        RegressTests.harness = h
        for name, targets in by_source.items():
            with RegressTests.RegressFile(TEST / name) as entry:
                while case := entry.read_test():
                    if entry.line_num in targets:
                        row = targets.pop(entry.line_num)
                        if case.command.strip() != row["command"] or case.exitcode != row["expected"]:
                            raise ValueError(("changed command", row["id"]))
                        if EXTRA:
                            h.prepare(row, entry, folder)
                        else:
                            h.expected_words = ["-f", str(entry.filename.resolve()), *row["words"]]
                        row[side] = {}
                        run_one(entry, case, h, row[side])
                        row[side].pop("diff", None)
                        if row[side]["result"] not in ("passed", "unsupported", "different", "exit-mismatch"):
                            raise ValueError(("unexpected execution failure", row["id"], row[side]))
            if targets:
                raise ValueError(("missing records", name))
    print(side, dict(Counter(r[side]["result"] for r in rows if side in r)), flush=True)

def main(app):
    info = identity(app)
    rows = inventory()
    signature = sha256(json.dumps(rows, sort_keys=True).encode()).hexdigest()
    if signature != "861034db47dfce13907c7d4fcdcc0f1b4132952081227574b806e37f55c513ce":
        raise ValueError("eval inventory drift")
    print("eval",len(rows),"skipped",dict(Counter(r["reason"] for r in rows if "reason" in r)), flush=True)
    replay(rows, "reference", REF)
    replay(rows, "candidate", app)
    if info != identity(app):
        raise ValueError("replay inputs changed")
    if EXTRA:
        return ledger_eval_extra.finish(info, signature, [r for r in rows if "reason" in r], OUTPUT)
    summary = Counter()
    for row in rows:
        if "reason" in row:
            summary["skipped"] += 1
            continue
        a,b = row["reference"],row["candidate"]
        row["match"] = a["result"] == b["result"] == "passed" and all(
            a[k] == b[k] for k in ("exit", "stdout", "stderr"))
        summary["matched" if row["match"] else "reference_failed" if a["result"] != "passed" else "different"] += 1
    # Lock the exact assertion IDs by outcome. A new success cannot mask a loss.
    outcomes = [(r["id"], "matched" if r["match"] else r["candidate"]["result"])
                for r in rows if "reason" not in r]
    fingerprint = sha256(json.dumps(outcomes).encode()).hexdigest()
    result = dict(identity=info, inventory_sha256=signature, summary=summary,
                  outcomes_sha256=fingerprint, rows=rows)
    OUTPUT.write_text(json.dumps(result, ensure_ascii=False, indent=2)+"\n")
    print("Ledger eval", dict(summary), "outcomes", fingerprint)
    if summary["reference_failed"] or fingerprint != "bb97e8ea9a3047df20ae191895d94d4b69e1a53ee3a70a5197e546dc544bdcd5":
        raise ValueError("Ledger eval outcome drift, inspect individual assertions")


if __name__ == "__main__":
    main(APP)
