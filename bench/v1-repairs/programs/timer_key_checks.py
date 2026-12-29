"""Compare Bubble Tea timer events, PTY keys and fragmented input."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import select
import subprocess
import tempfile
import time

import terminal_cases as t


def interactions():
    yield from additional_interactions()
    for name, steps in t.timer_inputs():
        yield name, steps, None
    # An ignored key must leave the timer running. Only the trailing s pauses it.
    for name, seq in (
        ("alt-q", b"\x1bq"), ("alt-s", b"\x1bs"), ("ss3-q", b"\x1bOq"),
        ("csi-q", b"\x1b[1;5q"), ("modified-q", b"\x1b[113;3u"), ("release-q", b"\x1b[113;1:3u"),
        ("paste-q", b"\x1b[200~q\x1b[201~"), ("paste-ctrl-c", b"\x1b[200~\x03\x1b[201~"),
        ("paste-s", b"\x1b[200~s\x1b[201~"), ("text-x", b"\x1b[113;1;120u"),
        ("paste-csi", b"\x1b[200~\x1b[113u\x1b[\x03\x1b[201~"),
    ):
        yield name, [(t.TIMER, seq+b"s"), (b"start", b"q")], None
    for name, seq in (("alt-r", b"\x1br"), ("paste-r", b"\x1b[200~r\x1b[201~"), ("csi-r", b"\x1b[114u")):
        yield name, [(b"@elapsed", b"s"), (b"@paused", seq+b"q")], b"5s" if name == "csi-r" else rb"4\.\d+s"
    for name, seq in (
        ("csi-q-key", b"\x1b[113u"), ("csi-ctrl-c", b"\x1b[99;5u"), ("xterm-q", b"\x1b[27;1;113~"),
        ("alternate", b"\x1b[99:67;5u"), ("cancel-csi", b"\x1b[\x03"), ("cancel-ss3", b"\x1bO\x03"),
    ):
        yield name, [(t.TIMER, seq)], None
    yield "csi-s", [(t.TIMER, b"\x1b[115u"), (b"start", b"q")], None


def additional_interactions():
    for name, seq in (
        ("csi-text-Q", b'\x1b[113;1;81u'),
        ("csi-text-many", b'\x1b[113;1;113:120u'),
        ("csi-release-text-q", b'\x1b[113;1:3;113u'),
        ("csi-ctrl-c-text", b'\x1b[99;5;3u'),
        ("csi-ctrl-c-release", b'\x1b[99:67;5:3u'),
        ("csi-shift-Q", b'\x1b[113:81;2u'),
        ("csi-caps-Q", b'\x1b[113;65u'),
        ("uppercase", b'QSR'),
        ("paste-special-keys", b'\x1b[200~\x1b[99:67;5u\x1b[120;1;113u\x1b[\x03\x1bO\x03\x1b[120;1;115u\x1b[201~'),
    ):
        yield name, [(t.TIMER, seq+b"s"), (b"start", b"q")], None
    for name, seq in (
        ("csi-text-q", b'\x1b[120;1;113u'),
        ("csi-shift-text-q", b'\x1b[113;2;113u'),
        ("csi-ctrl-c-repeat", b'\x1b[99:67;5:2u'),
        ("csi-num-q", b'\x1b[113;129u'),
        ("csi-empty-mod", b'\x1b[113;:1u'),
        ("csi-param-ctrl-c", b'\x1b[12;\x03'),
    ):
        yield name, [(t.TIMER, seq)], None
    yield "csi-text-s", [(t.TIMER, b'\x1b[120;1;115u'), (b"start", b"q")], None
    yield "csi-text-r", [(b"@elapsed", b"s"), (b"@paused", b'\x1b[120;1;114uq')], b"5s"
    yield "paste-special-reset", [(b"@elapsed", b"s"), (b"@paused", b'\x1b[200~\x1b[120;1;114u\x1b[201~q')], rb"4\.\d+s"


def observe(argv, work, name, steps, final):
    # An unrecognized quit key must fail before natural five-second expiry.
    try:
        info, buf = t.terminal(argv, work, steps, deadline=30 if name == "timeout" else 4)
    except TimeoutError:
        return dict(timeout=True, ok=False)
    view = t.visible(buf).strip()
    if name == "timeout":
        valid = view == b"All done!"
    else:
        valid = bool(re.fullmatch(final or rb"[1-5](?:\.\d+)?s", view))
    enable, disable = t.ESC+b"?2004h", t.ESC+b"?2004l"
    paste = (buf.count(enable) == buf.count(disable) == 1 and
             buf.index(enable) < buf.find(t.TIMER) < buf.index(disable) and
             t.visible(buf[:buf.index(disable)]).strip() == view)
    return dict(exit=info["exit"], steps=info["steps"], restored=info["restored"], paste=paste,
                ok=info["exit"] == 0 and info["all_steps"] and valid and paste)


def fragmented(exe):
    # Drive the transport directly to control where the key packets split.
    cases = {
        "paste": [b"\x1b[2", b"00~", None, b"qr\x03s\x1b[", None, b"201~s", b"q"],
        "bare-esc": [b"\x1b", None, b"s", b"q"],
        "csi": [b"\x1b[1", b"15u", b"\x1b[113u"],
        "oversize": [b"\x1b["+b"1"*128+b"qs", b"q"],
    }
    for name, parts in cases.items():
        with subprocess.Popen([exe, "timer-live"], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as app:
            try:
                # Wait for the first drawing before measuring the ESC gap.
                if not select.select([app.stdout], [], [], 4)[0] or not app.stdout.readline().startswith(
                        t.ESC+b"H"+t.ESC+b"JExiting in "):
                    raise ValueError((name, "missing first frame"))
                for part in parts:
                    if part is None:
                        time.sleep(.15)
                        app.stdin.write(b"T\n")
                    else:
                        app.stdin.write(b"K "+part.hex().encode()+b"\n")
                    app.stdin.flush()
                out, err = app.communicate(timeout=4)
            finally:
                if app.poll() is None:
                    app.kill()
            if app.returncode or err or b"s start" not in out or not out.endswith(b"s\r\n"):
                raise ValueError((name, app.returncode, out[-120:], err[:120]))
    return sorted(cases)


def digest(data):
    return sha256(data).hexdigest()


def trace_checks(exe, oracle):
    rows = []
    for words in t.traces():
        data = (words+"\n").encode()
        ref = t.execute([oracle], data)
        got = t.execute([exe, "timer-trace"], data)
        if ref != got or ref[0] or not ref[1] or ref[2]:
            raise ValueError(("timer trace", len(rows), words[:70]))
        rows.append([digest(data), digest(ref[1])])
    if len(rows) != 66 or digest(json.dumps(rows).encode()) != "71107f326e5e275e563068d81f76db8bb4ed89ac3931ae1cff50de15ef08eb30":
        raise ValueError("pinned reference traces changed")
    return rows


def check(up, exe, output, trace):
    cases = {}
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        work = Path(tmp)
        if trace is None:
            t.trace_oracle(up, work)
            trace = work/"trace"
        identity = {key: digest(path.read_bytes()) for key, path in (
            ("driver", Path(__file__)), ("candidate", exe), ("relay", t.RELAY),
            ("trace", trace), ("reference", up/"bin/timer"), ("fixture", t.GO),
            ("model", up/"bubbletea/examples/timer/main.go"))}
        traces = trace_checks(exe, trace)
        for name, steps, final in interactions():
            if name in cases:
                raise ValueError(name)
            ref, got = [observe(t.command(up, exe, "timer", side), work, name, steps, final)
                        for side in ("reference", "candidate")]
            cases[name] = dict(input=digest(repr(steps).encode()), reference=ref, candidate=got,
                               match=ref["ok"] and got["ok"] and got["restored"])
    failed = [key for key, row in cases.items() if not row["match"]]
    report = dict(identity=identity, traces=traces, cases=cases, chunks=fragmented(exe))
    output.write_text(json.dumps(report, indent=2)+"\n")
    print("Timer PTY", len(cases)-len(failed), "/", len(cases), failed,
          "traces", len(traces), "fragmented", len(report["chunks"]))
    return int(bool(failed) or len(cases) != 45)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--trace", type=Path, help="reuse the pinned Go trace executable")
    args = parser.parse_args()
    raise SystemExit(check(args.upstream.resolve(), args.candidate.resolve(), args.output.resolve(), args.trace))
