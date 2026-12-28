"""Use Ledger's .test reader and assertions without executing test shell programs."""
import argparse
from collections import Counter
from copy import copy
from contextlib import redirect_stdout
from hashlib import sha256
import io
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile

from baseline import build, sha256_file, sources
from check import write_json_atomic


class OutsideCLI(Exception):
    pass


# Only the exact output-only filters reviewed in Ledger's pinned .test files.
# Run utilities with literal argv, never in a shell. No -f, external script,
# write command or filename can be provided by substituting another filter.
FILTERS = {
    ("cat","-v"): "/bin/cat", ("head","-1"): "/usr/bin/head",
    ("tail","-n","1"): "/usr/bin/tail", ("grep","Element"): "/usr/bin/grep",
    ("awk","1"): "/usr/bin/awk", ("awk","END { print NR }"): "/usr/bin/awk",
}
SED_ARGS = {
    # Each digest binds the flag list and program from a specific fixture.
    "2c4812b0760d1f120c8856194d299e0a3b736d0a009c79f14b287b95c36cd8e3",  # baseline/feat-xml-balance-assert.test#33
    "53db84d77d4474f5e16124350dadbc7f3b627590264c5e7c9d08fedf84c59ffc",  # baseline/feat-xml-lots.test#173
    "57f6dc77d6fce534a4b85a5f5c81fa781e5884079f2d1411c306d247ffbe8d79",  # regress/594.test#36
    "b1e0493720d082ff2d5cb2761d332b01085f7fb7374dad3c7040633e13df5d4e",  # regress/740.test#30
    "6986e3b328e7edc59be2f95bbf6dae5515ed89916e9dffb8e853afb0db4cdb85",  # regress/convert-parse-context_py.test#46
    "7262a60d1f390ea45b3f486cbbbf435dfb4e5ca43833680df18b1c508f0db6a1",  # regress/cov6-report-query-precommand.test#40
    "5b8bf5b8432adbd5d52f5b654b2b549ba0953115e005e11c4d04bbdb2c88a4e8",  # regress/coverage-stats-command.test#27
    "6f40eff827785bc2a013a921656f78eaaefa5e4af87e09b82cd5442164caced4",  # regress/coverage-wave3-draft-more.test#16
    "4efcfa6f76a325549a57e4fe4ba20fc7183a06059c281d1757ded060103aa9fe",  # regress/coverage-wave3-filters-more.test#28
    "96ce785cef706d4bc409b2181c135382d517b29d287b42b15eef5f041b20fbbe",  # regress/coverage-wave3-precommands.test#215
    "0fbde54782ff339f881271d396b52a4808234421a62f24387c45d170614ff35c",  # regress/coverage_times_ago.test#15
    "4d6abeeb43644800014211268025c6098b101096ab75f721c9bc67a898a6b089",  # regress/group-by-cumulative-xml.test#47
    "99e4f09ea4a1f96eb86ef608f084ef7951aee331deaff4085db71e295242d282",  # regress/op-print-dump-all-kinds.test#108
    "b2b6730dcea3b56d6017e95d64d1e29e99a0973c89afb309f49f9253636a7ffc",  # regress/op-print-dump-all-kinds.test#108
    "255db23b9437f0b1ab7d55f9974441323c423efdc59cafe151396531ece03086",  # regress/op-print-dump-all-kinds.test#151
    "add74aa233def3c898a7bcba2b3f31b9e8e5fde7af1dc590efa9feb13f54edcf",  # regress/precmd-sample-private-journal.test#95
}


def filter_program(argv):
    if tuple(argv) in FILTERS:
        return [FILTERS[tuple(argv)],*argv[1:]]
    if argv[:1] == ["sed"] and sha256(b"\0".join(a.encode() for a in argv[1:])).hexdigest() in SED_ARGS:
        return ["/usr/bin/sed",*argv[1:]]
    raise OutsideCLI("unreviewed filter")


def direct(command, root):
    # Protect quoted Boolean operators in e.g. "reg Food '|' Gas".
    for char,marker in (("|","\x01"),("&","\x02")):
        command = command.replace("'"+char+"'",marker)
    lexer = shlex.shlex(command, posix=True, punctuation_chars="|&;<>")
    lexer.whitespace_split = True
    lexer.commenters = ""
    try:
        words = list(lexer)
    except ValueError:
        raise OutsideCLI("quoting")
    if not words or words[0] != "$ledger" or "$(" in command or chr(96) in command:
        raise OutsideCLI("shell command")
    chain = []
    while "|" in words:
        i = len(words)-1-words[::-1].index("|")
        chain.insert(0,filter_program(words[i+1:]))
        words = words[:i]
    stream = None
    if words[-3:] == ["2",">","/dev/null"]:
        stream,words = "stderr",words[:-3]
    elif words[-2:] == [">","/dev/null"]:
        stream,words = "stdout",words[:-2]
    for i, word in enumerate(words[1:],1):
        if word and all(c in "|&;<>" for c in word):
            raise OutsideCLI("shell pipeline")
        filename = word if words[i-1] in ("-f","--file","--price-db","convert") else None
        if word.startswith(("-f=","--file=","--price-db=")):
            filename = word.partition("=")[2]
        if filename and filename not in ("-","/dev/stdin","/dev/null"):
            name = (root/filename).resolve()
            if not name.is_relative_to(root/"test") or not name.is_file():
                raise OutsideCLI("external input")
        if word in ("-o","--output") or word.startswith("--output="):
            target = word.partition("=")[2] if "=" in word else next(iter(words[i+1:]),"")
            if target not in ("-","/dev/null","/dev/stdout","/dev/stderr"):
                raise OutsideCLI("side effects")
        if word.startswith(("--script","--import","--init-file")):
            raise OutsideCLI("side effects")
    return [{"\x01":"|","\x02":"&"}.get(w,w) for w in words[1:]],stream,chain


def tree_digest(src):
    # Include secondary price files, CSV inputs and literal journal includes.
    digest = sha256()
    for path in sorted((src/"test").rglob("*")):
        # Ledger's semantic runs leave timestamped reports next to the fixtures.
        # They are ignored upstream and are never inputs to the .test harness.
        if path.is_relative_to(src/"test/semantic/artifacts"):
            continue
        if "__pycache__" in path.parts or not path.is_file():
            continue
        if not path.resolve().is_relative_to(src/"test"):
            raise ValueError("external ledger fixture")
        digest.update(path.relative_to(src).as_posix().encode()+b"\0")
        digest.update(bytes.fromhex(sha256_file(path)))
    return digest.hexdigest()


def run_one(entry,case,h,record):
    h.evidence = record
    prior = h.succeeded
    diagnostic = io.StringIO()
    try:
        with redirect_stdout(diagnostic):
            entry.run_test(copy(case))
        record["exit"] = h.process.returncode
        if record.get("timeout"):
            outcome = "timeout"
        elif h.process.returncode == 64:
            outcome = "unsupported"
        elif "filter_error" in record:
            outcome = "filter-error"
        elif h.process.returncode is not None and h.process.returncode < 0:
            outcome = "signal"
        elif h.process.returncode != case.exitcode:
            outcome = "exit-mismatch"
        elif h.succeeded == prior+1:
            outcome = "passed"
        else:
            outcome = "different"
    except OutsideCLI as exc:
        outcome = "skipped"
        record["reason"] = str(exc)
    except UnicodeDecodeError:
        outcome = "encoding"
    record["result"] = outcome
    if outcome != "passed":
        record["diff"] = diagnostic.getvalue()[:1800]


def uuid_checks(ref, app, out, env):
    """Check lot identity beyond the unmodified upstream UUID fixtures."""
    results = {}
    journal = out/"duplicate.dat"
    def run(exe):
        proc = subprocess.run([exe,"--args-only","--columns=80","--now=2024/06/15","-f",journal,"bal"],
                              cwd=out,env=env,capture_output=True,timeout=5)
        return proc.returncode,proc.stdout,proc.stderr
    for key,a,b,status in [
        ("price-style","{$3.00}","{$3}",0),
        ("price-style-cost","{$3.00} @ $3.00","{$3} @ $3.00",0),
        ("total-unit","{$3.00}","{{$3}}",0),
        ("tags","(lot1) @ $3.00","(lot2) @ $3.00",1),
        ("equal-tags","{$3.00} (a)","{$3} (a)",0),
        ("date-style","[2024-01-02]","[2024/01/02]",0),
        ("different-dates","[2024-01-01]","[2024/01/02]",1),
        ("fixated","{=$3.00}","{$3.00}",1),
        ("lot-explicit","{$3.00} @ $3.00","@ $3.00",1),
    ]:
        journal.write_text("".join("2024/01/01 Store\n    ; UUID: aa\n    A    1 AAPL "+item+
                                   "\n    B    $-3.00\n\n" for item in (a,b)))
        expected = run(ref)
        actual = run(app)
        if expected[0]!=status or (status==1 and b"same UUID" not in expected[2]):
            raise ValueError("unexpected UUID reference: "+key)
        results[key] = dict(input=sha256_file(journal),expected=status,exit=actual[0],match=expected==actual,
                            stdout=sha256(actual[1]).hexdigest(),stderr=sha256(actual[2]).hexdigest())
    return results


def lot_checks(ref, app, out, env):
    """Compare the CLI's treatment of lot identity, rendering and valuation."""
    samples = {
        "unit":"10 ABC {$150.00}", "fixed":"10 ABC {{=$150.00}}",
        "date":"10 ABC [2024/01/01]", "price":"10 ABC @ $150.00", "total":"10 ABC @@ $150.00",
        "annotated":"10 ABC {$150.00} [2024-01-01] (alpha)", "tag":"10 ABC (alpha)",
        "partial":"10 ABC {$150.00} @ $150.00", "negative":"-10 ABC {{=$150.00}}",
        "two":"2 ABC {$32.00} (C)\n    B\n\n2024/01/01 Buy\n    A    8 ABC {$5.50} (D)",
        "explicit":"10 ABC {$5.00} (abc)\n    B    $-50.00",
        # Distinct basis and execution prices detect accidentally swapped fields.
        "premium":"2 ABC {$4} @ $8", "discount":"2 ABC {$9} @@ $7",
        "sold":"-2 ABC {$4} @ $8", "sold-total":"-2 ABC {$4} @@ $20",
        "foreign":"2 ABC {$4} @ EUR6", "foreign-total":"2 ABC {$4} @@ EUR6",
        "foreign-sale":"-2 ABC {$4} @ EUR6",
        "quoted":"10 ABC @ $5.50", "subcent":"0.001 ABC @ $0.600",
        "fraction":"1 ABC @ $1.00\n    B\n\n2025/03/01 Buy\n    A    0.5 ABC @ $1",
    }
    commands = {
        "balance":["bal","--lots"], "tags":["bal","--lot-tags"],
        "register":["reg","--lots","-F",r"%(account)|%(amount)|%(lot_date)|%(lot_price)|%(lot_tag)|%(price)|%(cost)|%(has_cost)\n"],
        "function":["reg","-F",r"%(lot_price(amount)) %(lot_date(display_amount)) %(lot_tag) %(lot_tag(10 ABC))\n"],
        "value":["reg","-F",r"%(cost)|%(price)|%(lot_price)\n"],
    }
    rows = {}
    for key,amount in samples.items():
        prefix = "P 2024/01/01 ABC $1.00\n" if key=="quoted" else ""
        data = (prefix+"2025/03/01 Buy\n    A    "+amount+"\n"+("" if key=="explicit" else "    B\n")).encode()
        for label,args in commands.items():
            pair = []
            for exe in (ref,app):
                result = subprocess.run([exe,"--args-only","-f","-",*args],input=data,env=env,
                                        cwd=out,capture_output=True,timeout=5)
                pair.append((result.returncode,result.stdout,result.stderr))
            if pair[0][0] or not pair[0][1] or pair[0][2]:
                raise ValueError(("invalid lot reference",key,label))
            rows[key+"/"+label] = dict(match=pair[0]==pair[1],input=sha256(data).hexdigest(),
                    outputs=[sha256(v[1]).hexdigest() for v in pair],exit=pair[1][0])
    # Keep exact subcent values through aggregation and explicit --unround.
    # Two small settlements must become visible together at the display scale.
    init = "2025/02/28 Init\n    C    $1.00\n    D\n\n"
    buy = "2025/03/0{} Buy\n    A    {} ABC @ $0.600\n    B\n\n"
    inputs = {
        "tiny": buy.format(1, "0.001"),
        "credit": buy.format(1, "-0.001"),
        "representable": buy.format(1, "0.1"),
        "implicit-scale": buy.format(1, "0.624") + buy.format(2, "0.624"),
        "accumulate": init + buy.format(1, "0.007") + buy.format(2, "0.007"),
    }
    for key, journal in inputs.items():
        for command in ("bal", "bal --lots", "bal --lot-tags", "reg --lots",
                        "reg --unround", "bal --unround", "print"):
            data = journal.encode()
            args = ["--args-only", "-f", "-", *command.split()]
            pair = [subprocess.run([exe, *args], input=data, env=env, cwd=out,
                                   capture_output=True, timeout=5) for exe in (ref, app)]
            if any(p.returncode or not p.stdout or p.stderr for p in pair):
                raise ValueError(("settlement execution", key, command))
            rows[key+"/"+command] = dict(match=pair[0].stdout == pair[1].stdout,
                input=sha256(data).hexdigest(), outputs=[sha256(p.stdout).hexdigest() for p in pair],
                exit=pair[1].returncode)
    # A hidden counterposting is still part of the running balance. The
    # adjustment belongs before the next visible row, never at end of input.
    sequences = {
        "same-day": ("", ("0.624", "0.624", "0.1")),
        "consecutive": ("", ("0.624", "0.624", "0.1")),
        "no-crossing": ("", ("0.624", "0.1")),
        "opposite": ("", ("-0.624", "-0.624", "-0.1")),
        "mixed": ("", ("0.621", "0.423", "0.2")),
        "visible-crossing": ("", ("0.624", "0.3")),
        "cents": (init, ("0.007", "0.007", "0.1")),
    }
    for key, (prefix, quantities) in sequences.items():
        data = (prefix + "".join(buy.format(1 if key == "same-day" else i, n)
                                 for i, n in enumerate(quantities, 1))).encode()
        for command in ("reg", "bal", "reg --lots", "bal --lots", "reg B",
                        "reg --no-rounding", "reg --unround", "bal --unround"):
            args = ["--args-only", "--columns=80", "-f", "-", *command.split()]
            pair = [subprocess.run([exe, *args], input=data, env=env, cwd=out,
                                   capture_output=True, timeout=5) for exe in (ref, app)]
            if pair[0].returncode or not pair[0].stdout or pair[0].stderr:
                raise ValueError(("invalid settlement reference", key, command))
            rows[key+"/"+command] = dict(
                match=pair[0].stdout == pair[1].stdout and not pair[1].returncode and not pair[1].stderr,
                input=sha256(data).hexdigest(), outputs=[sha256(p.stdout).hexdigest() for p in pair],
                exit=pair[1].returncode)
    # Hidden counterpostings participate in totals, not in account pagination.
    # The amount predicate must see the unrounded adjustment, not its printed value.
    data = "".join(buy.format(i, n) for i, n in enumerate(sequences["consecutive"][1], 1)).encode()
    filters = {
        "head-account": ["B", "--head", "1"],
        "positive": ["--display", "amount > 0"],
        "inverted": ["--invert"],
        "tail": ["--tail", "1"],
        "negative": ["--display", "amount < 0"],
        "negative-head": ["--head", "1", "--display", "amount < 0"],
        "negative-skip": ["--head", "-1", "--display", "amount < -0.6"],
        "negative-tail": ["--tail", "1", "--display", "amount < 0"],
        "raw-less": ["--display", "amount < -0.6"],
        "raw-greater": ["--display", "amount < -0.8"],
    }
    for key, options in filters.items():
        args = ["--args-only", "--columns=80", "-f", "-", "reg", *options, "-F", "%(account)"]
        pair = [subprocess.run([exe, *args], input=data, env=env, cwd=out,
                               capture_output=True, timeout=5) for exe in (ref, app)]
        if pair[0].returncode or pair[0].stderr or (not pair[0].stdout) != (key in ("negative-skip", "raw-greater")):
            raise ValueError(("invalid adjustment reference", key))
        rows["adjustment/"+key] = dict(
            match=pair[0].stdout == pair[1].stdout and not pair[1].returncode and not pair[1].stderr,
            input=sha256(data).hexdigest(), outputs=[sha256(p.stdout).hexdigest() for p in pair],
            exit=pair[1].returncode)
    # A commodity-free price has no display scale to round to.
    plain = buy.replace("$", "")
    for count in (1, 2):
        data = "".join(plain.format(i, "0.624") for i in range(1, count+1)).encode()
        for command in ("bal", "reg"):
            args = ["--args-only", "-f", "-", command]
            pair = [subprocess.run([exe, *args], input=data, env=env, cwd=out,
                                   capture_output=True, timeout=5) for exe in (ref, app)]
            if any(p.returncode or not p.stdout or p.stderr for p in pair):
                raise ValueError(("unpriced execution", count, command))
            rows[f"no-symbol-{count}/{command}"] = dict(match=pair[0].stdout == pair[1].stdout,
                input=sha256(data).hexdigest(), outputs=[sha256(p.stdout).hexdigest() for p in pair],
                exit=pair[1].returncode)
    return rows


def color_checks(ref, app, out, env):
    """Compare raw escapes, whitespace and option errors with upstream."""
    journal = b"2024/01/01 Sale\n    A:Cash    $-7.00\n    B:Food\n"
    checks = {
        "eval-color-off": ["eval", "--color", "--no-color", "color"],
        "eval-color-on": ["eval", "--no-color", "--color", "color"],
        "eval-force-only": ["eval", "--force-color", "color"],
        "report-force": ["reg", "--force-color", "--no-color", "-F", r"%(color)\n"],
        # The second posting is positive but its running total is zero.
        "bold-total": ["reg", "--bold-if", "total < 0"],
        "bold-total-positive": ["reg", "--bold-if", "total > 0"],
        "negative-total": ["bal", "--force-color", "--total", "total"],
        "negative-total-plain": ["bal", "--no-color", "--total", "total"],
        "inverted-total": ["bal", "--force-color", "--colors", "red=green", "--total", "-total"],
        "absolute-total": ["bal", "--force-color", "--total", "abs(total)"],
        "standard": ["eval", 'red + "/" + blue()'],
        "index-zero": ["eval", 'ansify_if("ok", 0)'],
        "boolean": ["eval", 'ansify_if(2, true) + 1'],
        "mixed": ["eval", 'ansify_if("ok", "bold 010 #abCD00")'],
        "palette": ["eval", "--colors", "red=,blue=red", 'ansify_if("ok", "red blue")'],
        "repeated": ["bal", "--force-color", "--colors", "blue=green", "--colors", "blue=253"],
        "negative-average": ["bal", "--force-color", "--average"],
        "negative-dc": ["bal", "--force-color", "--dc"],
        "negative-average-plain": ["bal", "--no-color", "--average"],
        "negative-dc-palette": ["bal", "--force-color", "--dc", "--colors", "red=green"],
        "plain": ["bal", "--no-color", "--colors", "blue=red"],
        "append": ["reg", "--force-color", "--append-format", "|%(total)", "A:Cash"],
        "bold-call": ["reg", "--bold-if", "amount < 0", "-F", r"%(should_bold())\n"],
        "nested": ["reg", "--force-color", "--bold-if", "amount < 0"],
        "plot-precision": ["reg", "-J", "--force-color", "--average", "A:Cash"],
        "alternative": ["reg", "-F", r'%(ansify_if(account, red if amount < 0 else green))\n'],
        "literal": ["eval", 'ansify_if("x if y", "bold" if false else "blue")'],
        "condition": ["reg", "-F", r'%(ansify_if(account, blue if amount < 0))\n'],
        "alignment": ["reg", "-F", r'[%(justify(ansify_if(account, bold), 12))]\n'],
        "invalid-rgb": ["bal", "--colors", "red=#aabbgg"],
        "invalid-index": ["bal", "--colors", "blue=0001"],
    }
    rows = {}
    for label, argv in checks.items():
        args = ["--args-only", "--columns=80", "-f", "-", *argv]
        # Plot data retain the unrounded average, even with forced colors.
        data = journal
        if label == "plot-precision":
            data += b"\n2024/01/02 Buy\n    A:Cash    $2.01\n    B:Food\n"
        pair = [subprocess.run([exe, *args], input=data, env=env, cwd=out,
                               capture_output=True, timeout=5) for exe in (ref, app)]
        expected = 1 if label.startswith("invalid-") else 0
        if pair[0].returncode != expected or bool(pair[0].stderr) != bool(expected) or (
                not expected and not pair[0].stdout):
            raise ValueError(("invalid color reference", label))
        outputs = [(p.returncode, p.stdout, p.stderr) for p in pair]
        rows[label] = dict(match=outputs[0] == outputs[1], input=sha256(data).hexdigest(),
                           args=args, exit=pair[1].returncode,
                           stdout=[sha256(p.stdout).hexdigest() for p in pair],
                           stderr=[sha256(p.stderr).hexdigest() for p in pair])
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work",type=Path)
    parser.add_argument("compiler",type=Path)
    parser.add_argument("--select",default="")
    opts = parser.parse_args()
    work = opts.work.resolve()
    src = (work/"upstream/ledger").resolve()
    out = Path(tempfile.mkdtemp(dir=work,prefix="ledger-suite-"))
    print(out,flush=True)
    sys.path.insert(0,str(src/"test"))
    import RegressTests as upstream
    from LedgerHarness import LedgerHarness, sanitized_env

    class Local(LedgerHarness):
        def run(self, command, verify=None, gmalloc=None, columns=True, now=None):
            args = [self.ledger,"--args-only"]
            if columns:
                args.append("--columns=80")
            if now:
                args.append("--now="+now)
            words,self.stream,self.chain = direct(command,self.sourcepath)
            self.relative_csv = False
            if "convert" in words:
                i = words.index("convert")+1
                if i < len(words) and words[i].startswith("test/"):
                    self.relative_csv = True
                    if self.resolve_csv:
                        words[i] = str((src/words[i]).resolve())
            args.extend(words)
            self.process = subprocess.Popen(args,cwd=src,env=sanitized_env(),stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True)
            return self.process

        def communicate(self, process, input=None):
            result = super().communicate(process,input)
            if result is None:
                self.evidence["timeout"] = True
                return None
            stdout,stderr = result
            self.evidence.update(stdout=sha256(stdout).hexdigest(),stderr=sha256(stderr).hexdigest(),
                                 diagnostic=stderr[:240].decode(errors="replace"))
            if self.stream:
                self.evidence["discard"] = self.stream
                if self.stream == "stderr":
                    stderr = b""
                else:
                    stdout = b""
            if self.chain:
                self.evidence["pipe"] = [Path(cmd[0]).name for cmd in self.chain]
                for cmd in self.chain:
                    proc = subprocess.run(cmd,env={"LC_ALL":"C"},input=stdout,capture_output=True,timeout=4)
                    if proc.returncode or proc.stderr:
                        self.evidence["filter_error"] = proc.returncode
                        break
                    stdout = proc.stdout
            return stdout,stderr

    compiler = opts.compiler.resolve()
    exe = out/"ledger"
    report = dict(compiler=sha256_file(compiler),source=build(compiler,"ledger",exe),
                  binary=sha256_file(exe),reference=sha256_file(work/"upstream/bin/ledger"),
                  driver=sha256_file(Path(__file__)),select=opts.select,inputs={},
                  harness={p.name:sha256_file(p) for p in (src/"test/RegressTests.py",src/"test/LedgerHarness.py")})
    report["fixture_tree"] = tree_digest(src)
    h = Local(exe,src,timeout=5)
    seen = set()
    upstream.harness = h
    results = Counter()
    paths = Counter()
    by_first_token = {}
    with (out/"cases.jsonl").open("w") as log:
        for section in ("baseline","regress","manual"):
            for file in sorted((src/"test"/section).glob("*.test")):
                name = file.relative_to(src/"test").as_posix()
                report["inputs"][name] = sha256_file(file)
                with upstream.RegressFile(file) as entry:
                    while True:
                        case = entry.read_test()
                        if not case:
                            break
                        command = case.command.strip()
                        if opts.select and not re.search(opts.select,name+" "+command):
                            continue
                        key = name+"#"+str(entry.line_num)
                        action = command.split()[0] if command else "(none)"
                        record = dict(id=key,command=command,expected=case.exitcode)
                        if key in seen:
                            raise ValueError("duplicate case: "+key)
                        seen.add(key)
                        h.resolve_csv = False
                        run_one(entry,case,h,record)
                        outcome = record["result"]
                        if outcome in ("different","exit-mismatch") and h.relative_csv:
                            # V1 has no cwd. Retry separately with only the CSV
                            # operand made absolute and the same test assertions.
                            h.resolve_csv = True
                            record["absolute_csv"] = {}
                            run_one(entry,case,h,record["absolute_csv"])
                            paths[record["absolute_csv"]["result"]] += 1
                        results[outcome] += 1
                        by_first_token.setdefault(action,Counter())[outcome] += 1
                        print(json.dumps(record,ensure_ascii=False),file=log)
            print(section,dict(results),flush=True)
    if not results or (not opts.select and len(seen)!=9936):
        raise ValueError(f"selected {len(seen)} test cases, check inventory")
    if (tree_digest(src)!=report["fixture_tree"] or sha256_file(exe)!=report["binary"]
            or sources("ledger")!=report["source"]
            or sha256_file(compiler)!=report["compiler"]):
        raise ValueError("ledger inputs changed")
    print("absolute CSV operand",dict(paths))
    checks = uuid_checks(work/"upstream/bin/ledger",exe,out,sanitized_env())
    report["uuid_checks"] = checks
    lots = lot_checks(work/"upstream/bin/ledger",exe,out,sanitized_env())
    report["lots"] = lots
    colors = color_checks(work/"upstream/bin/ledger",exe,out,sanitized_env())
    report["colors"] = colors
    print("Color supplemental",len(colors),[k for k,v in colors.items() if not v["match"]])
    print("Lot supplemental",len(lots),[k for k,v in lots.items() if not v["match"]])
    print("UUID supplemental",len(checks),[k for k,v in checks.items() if not v["match"]])
    report.update(absolute_csv=dict(paths),results=dict(results),by_first_token=by_first_token,cases=sha256_file(out/"cases.jsonl"))
    write_json_atomic(out/"comparison.json",report)
    return int(set(results) != {"passed"} or not all(v["match"] for v in [*checks.values(),*lots.values(),*colors.values()]))


if __name__ == "__main__":
    sys.exit(main())
