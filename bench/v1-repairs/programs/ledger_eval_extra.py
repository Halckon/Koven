"""Direct replay of the 29 exclusions in the pinned Ledger eval inventory."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import subprocess
from types import SimpleNamespace

from ledger_cases import direct
from LedgerHarness import LedgerHarness, sanitized_env
import RegressTests

CAT = ["/bin/cat", "-v"]
TAIL = ["/usr/bin/tail", "-n", "1"]
MERGE = " 2>&1 | tail -n 1"
ACCOUNT = "test/regress/display-account-virtual-scopes.dat"


def invocation(command, src):
    # A single reviewed fixture merges stderr before selecting the last line.
    # Do not accept a general redirection, pipeline or shell expansion.
    if command.endswith(MERGE):
        if command != "-f /dev/null eval '" + "1+" * 19999 + "1'" + MERGE:
            raise ValueError("unexpected depth assertion")
        words, _, _ = direct("$ledger " + command[:-len(MERGE)], src)
        return words, TAIL
    words, stream, chain = direct("$ledger " + command, src)
    if stream or chain not in ([], [CAT]):
        raise ValueError("unexpected filter")
    if (words == ["-f", ACCOUNT, "eval", "--display-account", '"Z"', "display_account"]
            or (words[:3] == ["-f", "/dev/null", "eval"] and len(words) == 4)):
        if chain:
            raise ValueError("filtered file argument")
    elif not (words[:1] == ["eval"] and not words[-1].startswith("-") and (len(words) == 2 or
              (len(words) == 4 and words[1] == "--colors" and chain))):
        raise ValueError("unexpected extra eval invocation")
    return words, CAT if chain else None


class Extra(LedgerHarness):
    def prepare(self, row, entry, folder):
        words, self.filter = invocation(row["command"], self.sourcepath)
        # In this one double-quoted fixture the original shell expands
        # positional parameter $2 to empty. Single quotes preserve $200.
        self.expand_price = row["command"] == 'eval "set_commodity_price(1 AAPL, today, $200)"'

        if words[0] == "eval":
            words = ["-f", str(entry.filename.resolve()), *words]
        self.expected_words = words
        # A fresh cwd, HOME, temporary files and journal copy per executable
        # and assertion. Never give the program the original journal path.
        self.folder = Path(folder) / str(self.succeeded + self.failed)
        self.folder.mkdir()
        self.env = dict(PATH="/usr/bin:/bin", TZ=sanitized_env()["TZ"], LC_ALL="C",
                        HOME=str(self.folder), TMPDIR=str(self.folder), TEMP=str(self.folder), TMP=str(self.folder))

    def run(self, command, verify=None, gmalloc=None, columns=True, now=None):
        # RegressTests injects -f for expressions without an explicit file.
        suffix = MERGE if self.filter == TAIL else ""
        words, stream, chain = direct(command.rstrip().removesuffix(suffix), self.sourcepath)
        if (stream or chain != ([CAT] if self.filter == CAT else []) or words != self.expected_words
                or not command.rstrip().endswith(suffix) or not columns or now != RegressTests.NOW):
            raise ValueError("unexpected harness expansion")
        if words[1] != "/dev/null":
            src = self.sourcepath / words[1]
            local = self.folder / src.relative_to(self.sourcepath)
            local.parent.mkdir(parents=True)
            local.write_bytes(src.read_bytes())
            words[1] = str(local.relative_to(self.folder))
        if self.expand_price:
            words[-1] = words[-1].replace("$2", "")
        self.evidence["argv"] = words
        argv = [self.ledger, "--args-only", "--columns=80", "--now=" + now, *words]
        self.raw = subprocess.Popen(argv, cwd=self.folder, env=self.env, stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
        # The original assertion checks the final pipeline status. Keep it
        # distinct from the executable's exit, including signals and 64.
        self.process = SimpleNamespace(returncode=None)
        return self.process

    def communicate(self, process, input=None):
        if input is not None:
            raise ValueError("unexpected stdin")
        result = super().communicate(self.raw)
        self.evidence["raw_exit"] = self.raw.returncode
        process.returncode = self.raw.returncode
        if result is None:
            self.evidence["timeout"] = True
            return None
        out, err = result
        self.evidence.update(raw_stdout=sha256(out).hexdigest(), raw_stderr=sha256(err).hexdigest())
        if self.filter:
            if self.filter == TAIL:
                if out and err:
                    raise ValueError("cannot recover interleaved stream order")
                out, err = out + err, b""
            proc = subprocess.run(self.filter, input=out, cwd=self.folder, env=self.env,
                                  capture_output=True, timeout=5)
            if proc.returncode or proc.stderr:
                raise ValueError("output filter failed")
            process.returncode = proc.returncode
            self.evidence["filter"] = self.filter
            out = proc.stdout
        self.evidence.update(stdout=sha256(out).hexdigest(), stderr=sha256(err).hexdigest())
        return out, err


def finish(info, signature, rows, output):
    if len(rows) != 29:
        raise ValueError("incomplete extra eval replay")
    counts = Counter(reference_failed=0)
    for row in rows:
        a, b = row["reference"], row["candidate"]
        if a["result"] != "passed" or a["raw_exit"] != (1 if a.get("filter") == TAIL else row["expected"]):
            counts["reference_failed"] += 1
        if a["argv"] != b["argv"]:
            raise ValueError("eval invocation drift")
        row["equal"] = {key: a[key] == b[key] for key in
                        ("raw_exit", "raw_stdout", "raw_stderr", "exit", "stdout", "stderr")}
        row["match"] = a["result"] == b["result"] == "passed" and all(row["equal"].values())
        counts.update(row["equal"])
        counts["raw_unsupported"] += b["raw_exit"] == 64
        counts["raw_streams"] += row["equal"]["raw_stdout"] and row["equal"]["raw_stderr"]
        counts["asserted_streams"] += row["equal"]["stdout"] and row["equal"]["stderr"]
        counts["candidate_assertion"] += b["result"] == "passed"
        counts["matched"] += row["match"]
    signature_rows = [(r["id"], r["reference"]["argv"], r["reference"]["raw_exit"], r["candidate"]["raw_exit"],
                       r["candidate"]["result"], r["equal"]) for r in rows]
    fingerprint = sha256(json.dumps(signature_rows, sort_keys=True).encode()).hexdigest()
    result = dict(identity=info, inventory_sha256=signature, summary=counts,
                  outcomes_sha256=fingerprint, rows=rows)
    output.write_text(json.dumps(result, ensure_ascii=False, indent=2)+"\n")
    print("Ledger extra eval", dict(counts), "outcomes", fingerprint)
    if counts["reference_failed"] or fingerprint != "8cc09ef1b1e510eeb96857689f2abf60c8997cc949fcd2c3bbbf2d398abba76c":
        raise ValueError("Ledger extra eval outcome drift, inspect individual assertions")
