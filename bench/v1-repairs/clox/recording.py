"""Replay recorded clox sessions. Keep interactive results and the VM control separate."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def additions():
    # Include a real private-use scalar from the wire marker range.
    marker = chr(1113600 + 255).encode()
    yield "high-bytes", b'print "\x80\xfe\xff";\nprint 4;\n'
    yield "marker", b'var x="' + marker + b'";\nprint x=="\xff";\nprint x;\n'
    yield "join", b'var x="\xe4";\nvar y="\xb8\xad";\nprint x+y=="\xe4\xb8\xad";\nprint x+y;\n'
    yield "diagnostic", b'var "\xff";\nprint 5;\n'
    yield "bad-token", b'\x80\xfe\xff\r\nprint 5;\n'
    yield "nul-and-high", b'var n=8;\x00\xffprint n;\r\nprint n;'
    yield "crlf-state", b'var n=4;\r\nn=n+3;\r\nprint n;\r\n'
    yield "recover", b'var n=3;\r\nn=6; print bad;\nprint n;'
    yield "closure", b'var x="\xff";\r\nfun f(){print x;}\nx=x+"!";\nf();'
    yield "empty-lines", b'\r\n\n\r\n'
    yield "last-cr", b'print 7\r'
    yield "no-eol", b'var x=9;\nprint x'
    yield "high-comment", b'//\xfe'.ljust(1023) + b'print 42;\r\n'
    yield "double", b'var n=2;'.ljust(1023) + b'n=n*3;'.ljust(1023) + b'print n;'
    for size in (1021, 1022, 1023, 1024):
        for label, tail in (("eof", b""), ("lf", b"\n"), ("crlf", b"\r\n")):
            yield f"{size}-{label}", b"print 6;".ljust(size) + tail


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("programs", "upstream", "reference", "live", "replay", "output"):
        parser.add_argument(name, type=lambda arg: Path(arg).resolve())
    args = parser.parse_args()
    sys.path.insert(0, str(args.programs))
    from lox_checks import LIMITS, OPEN_CAPTURE, REPL, REPL_FILES, run, signature

    git = ["git", "--no-optional-locks", "-C", args.upstream]
    rev = subprocess.check_output([*git, "rev-parse", "HEAD"]).decode().strip()
    if rev != "71981404a0e283ef6a9981fbc9c71c1e57c8f23b" or subprocess.check_output([*git, "status", "--porcelain"]):
        raise ValueError("expected clean, pinned clox reference source")
    gaps = {**LIMITS, "comment": b'//\xfe\nprint 2;\n', "literal": b'print "\xff";\nprint 3;\n'}
    fixtures = {name: (args.upstream / "test" / (name+".lox")).read_bytes() for name in REPL_FILES}
    cases = {"input": gaps, "repl": REPL, "upstream": fixtures, "extra": dict(additions()),
             "vm": {"capture/open": OPEN_CAPTURE}}
    if [len(table) for table in cases.values()] != [6, 64, 6, 26, 1]:
        raise ValueError("unexpected recording inventory")
    apps = {"reference": args.reference, "live": args.live, "replay": args.replay}
    binaries = {name: digest(path) for name, path in apps.items()}
    rows, failures, counts = {}, [], {}
    with tempfile.TemporaryDirectory(dir=args.output.parent) as tmp:
        recording = Path(tmp) / "recorded input"
        for group, table in cases.items():
            matched = {"live": 0, "replay": 0}
            for name, data in table.items():
                key = group + "/" + name
                recording.write_bytes(data)
                results = {side: run(app, [recording], b"") if side == "replay" else run(app, [], data)
                           for side, app in apps.items()}
                if recording.read_bytes() != data:
                    raise ValueError(("modified input", key))
                ref = results["reference"]
                if ref[0] or any(result[0] < 0 for result in results.values()):
                    raise ValueError(("unexpected exit", key, results))
                live, replay = results["live"], results["replay"]
                row = rows[key] = dict(input=sha256(data).hexdigest(),
                                       results={k: signature(v) for k,v in results.items()},
                                       live_match=live == ref, replay_match=replay == ref)
                for side in matched:
                    matched[side] += int(results[side] == ref)
                if group == "vm":
                    # Moving the input to a recording must not disguise the open capture mismatch.
                    if replay != live or live[0] or live[1] != b"> > > 42\n> \n" or live[2] != ref[2] or ref[1] != b"> > > <fn g>\n> \n":
                        failures.append(("unexpected VM control", key))
                elif replay != ref or (group in ("repl", "upstream") and live != ref):
                    failures.append(("differential", key))
                if live != ref or replay != ref:
                    row["streams_hex"] = {k: [s.hex() for s in v[1:]] for k, v in results.items()}
                if replay != ref:
                    print(key, repr(ref), repr(replay))
            counts[group] = dict(total=len(table), **matched)
            print(group, counts[group])
    # Preserve every live input, status and stream, including the existing
    # mismatches. A working replay cannot excuse a regression in lox.run.
    baseline = {k: [v["input"], v["results"]["live"]] for k, v in rows.items()}
    if sha256(json.dumps(baseline, sort_keys=True).encode()).hexdigest() != "ec393b07e823c85e15eedc3af28fd5df21ead33c5778d1fe3f567820ba40025f":
        failures.append("live input or output changed")
    for argv in ([], ["one", "two"]):
        if run(args.replay, argv, b"") != (64, b"", b"Usage: clox-replay <recording>\n"):
            failures.append(("expected arity rejection", argv))
    if binaries != {name: digest(path) for name, path in apps.items()}:
        raise ValueError("executables changed")
    report = dict(upstream=rev, binaries=binaries, driver=digest(Path(__file__)),
                  fixtures=digest(args.programs / "lox_checks.py"), counts=counts, cases=rows,
                  failures=failures)
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True)+"\n")
    if failures:
        raise ValueError(failures)


if __name__ == "__main__":
    main()
