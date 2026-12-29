"""Run 26 unchanged CLI assertions from GoAWK 3ac14d1 (macOS and Linux).

Usage: python3 awk_cli_upstream.py UPSTREAM/goawk UPSTREAM/bin/goawk CANDIDATE REPORT.json
"""
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from unicode_checks import run


TEST = "fa9a0cf05fb00b492963950b5ffe21268f3f5f91151c0990850c7d16fd7e5f99"
# Only the GoAWK leaf of each escape/parse case. No gawk or pipe fixtures.
SELECT = (r"^TestCommandLine$/^(-v_X=|END_\{_printf_X|BEGIN_\{__x\*)/^goawk$"
          r"|^TestGoAWKSpecificOptions$/(4660|print_length)|^TestNewlineOutputMode$"
          r"|^TestCommandLine$/^-E_?testdata$/^awc\.awk_-w(_--)?_testdata$/^awc\.awk$/^goawk$"
          r"|^TestCommandLine$/^-E_testdata$/^awc\.awk_(--_-l|foo=bar)$/^goawk$"
          r"|^TestGoAWKSpecificOptions$/^-E$")
LEAF = r"^ +--- (PASS|FAIL): (TestCommandLine/\S+/goawk|Test(?:GoAWKSpecificOptions|NewlineOutputMode)/[^/]+) \("


def replay(work, binary):
    # TestMain always invokes go build. Disable just that build via its
    # -goexe option so the -goawk executable remains the supplied binary.
    cmd = [work/"cli.test", "-goexe=/usr/bin/true", "-goawk="+str(binary),
           "-test.v", "-test.timeout=20s", "-test.run="+SELECT]
    proc = subprocess.run(cmd, cwd=work, capture_output=True, text=True, timeout=30)
    entries = re.findall(LEAF, proc.stdout, re.M)
    rows = {name: result for result, name in entries}
    failed = [key for key in rows if rows[key] == "FAIL"]
    if (sum(k.startswith(("TestCommandLine/-E", "TestGoAWKSpecificOptions/-E")) for k in rows) != 6
            or len(rows) != 26 or len(entries) != 26 or proc.returncode != int(bool(failed))):
        raise RuntimeError((proc.stdout, proc.stderr))
    if failed:
        print(proc.stdout, file=sys.stderr)
    print(binary, len(rows)-len(failed), "/", len(rows), failed)
    return rows


def diagnostics():
    for newline in ("\n", "\r\n", "\r\r\n"):
        for bad in ("\tx*", "x*", "x*;", "x =", "x=(1+", 'print "é"; x*'):
            yield ["BEGIN {" + newline + bad + newline + "}"], 1
    for end in ("\n", "\r\n", ";", "}", "]", ")", ">", "|", ">>"):
        yield ["BEGIN {\r\nx = (" + end + "\n}"], 1
    for mode in ("smart", "raw", "crlf"):
        for stmt in ('print "xx"', r'printf "x\ny\r\n"'):
            yield ["-N" + mode, 'BEGIN { ' + stmt + ' > "/dev/stderr" }'], 0
    for flags in ("-N INVALID", "-NINVALID", "-N=raw"):
        yield [*flags.split(), "BEGIN { print 1 }"], 1
    for flags in ("-Ncrlf -Nraw", "-Ncrlf -Nsmart", "-Nraw -Ncrlf"):
        yield [*flags.split(), "BEGIN { print 1 }"], 0


def check(source, reference, candidate, output):
    rev = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=source, text=True).strip()
    if rev != "3ac14d1fcb42a3a28b7b6d7c855edc33ae757c0c":
        raise ValueError("unexpected GoAWK revision")
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)/"module"
        (work/"testdata").mkdir(parents=True)
        fixture = source/"testdata/awc.awk"
        if sha256(fixture.read_bytes()).hexdigest() != "cde8531311fa5dbf05f4d7e4d5a90027dc95e0346b3c319691e65f96ebf182bc":
            raise ValueError("unexpected GoAWK script")
        shutil.copyfile(fixture, work/"testdata/awc.awk")
        for name in ("go.mod", "goawk.go", "goawk_test.go"):
            shutil.copyfile(source/name, work/name)
        for name in ("internal", "interp", "lexer", "parser"):
            shutil.copytree(source/name, work/name)
        if sha256((work/"goawk_test.go").read_bytes()).hexdigest() != TEST:
            raise ValueError("unexpected GoAWK CLI tests")
        env = dict(os.environ, GOPROXY="off", GOWORK="off", GOTOOLCHAIN="local",
                   GOFLAGS="", GOCACHE=str(work/"cache"))
        subprocess.run(["go", "test", "-c", "-o", "cli.test", "."],
                       cwd=work, env=env, check=True, timeout=120)
        expected = replay(work, reference)
        actual = replay(work, candidate)
        if "FAIL" in expected.values() or expected.keys() != actual.keys():
            raise ValueError("failed reference or changed test inventory")
        checks = []
        for args, code in diagnostics():
            ref = run(reference, args, b"", work)
            if ref[0] != code or ref != run(candidate, args, b"", work):
                raise ValueError(("newline mismatch", args, ref))
            checks.append(dict(argv=args, exit=code, stdout=sha256(ref[1]).hexdigest(),
                               stderr=sha256(ref[2]).hexdigest()))
        if len(checks) != 39:
            raise ValueError("incomplete GoAWK diagnostics")
        print("newline comparisons", len(checks))
        report = dict(test=TEST, reference=expected, candidate=actual, diagnostics=checks)
        output.write_text(json.dumps(report, indent=2) + "\n")
        return int(actual != expected)


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
