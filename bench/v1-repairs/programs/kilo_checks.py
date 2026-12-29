"""Compare Kilo and the events.run editor using a private PTY for each session.

Usage: python3 kilo_checks.py UPSTREAM/bin/kilo CANDIDATE REPORT.json
"""
from hashlib import sha256
import json
from pathlib import Path
import sys
import tempfile

from terminal_cases import (DOWN, ESC, HELP, LEFT, RELAY, RIGHT, SAVE, UP,
                            editor_inputs, terminal)

DELETE = ESC + b"3~"


def search_inputs():
    # Only arrows should move an existing match. Delete edits the search query.
    for name, key in (("delete", DELETE), ("page-down", ESC+b"6~"), ("page-up", ESC+b"5~"),
                      ("home", ESC+b"H"), ("end", ESC+b"F"), ("ss3-home", b"\x1bOH"),
                      ("ss3-end", b"\x1bOF"), ("redraw", b"\x0c"), ("tab", b"\t"), ("ctrl-s", b"\x13")):
        yield "find-" + name, b"abc\nxx abcd\nxx abcde\n", [(HELP, b"\x06abc"+DOWN+key+b"\r!"+SAVE)]
    # Before any match, the first search starts at the beginning even with Up.
    for name, key in (("up", UP), ("left", LEFT), ("down", DOWN), ("right", RIGHT),
                      ("redraw", b"\x0c"), ("page-up", ESC+b"5~"), ("page-down", ESC+b"6~"),
                      ("home", ESC+b"H"), ("delete", DELETE)):
        yield "find-empty-" + name, b"abc\nxyz\n", [(HELP, DOWN+RIGHT+b"\x06"+key+b"\r!"+SAVE)]
    yield "find-refine", b"xx abe\nxx abc\n", [(HELP, b"\x06abc"+DELETE+b"e\r!"+SAVE)]
    # Repeated quit lets a broken editor exit while retaining its unsaved warning.
    yield "find-clean", b"xx abc\n", [(HELP, b"\x06abc"+DELETE+b"\r"+b"\x11"*4)]
    for name, key in (("ctrl-h", b"\x08"), ("backspace", b"\x7f")):
        yield "find-refine-" + name, b"xx abe\nxx abc\n", [(HELP, b"\x06abc"+key+b"e\r!"+SAVE)]
    # Kilo waits up to a decisecond for each escape continuation. Only
    # send the next edit once the status row clears and the cursor returns.
    prefixes = [("esc", b"\x1b"), ("csi", ESC), ("ss3", b"\x1bO")]
    prefixes.extend(("csi-" + str(n), ESC + str(n).encode()) for n in range(10))
    for name, key in prefixes:
        yield "find-cancel-" + name, b"first\nother\n", [
            (HELP, RIGHT+b"\x06other"), (b"Search: other ", key),
            (ESC+b"0K"+ESC+b"1;2H"+ESC+b"?25h", b"!"+SAVE)]
    yield "find-after-miss", b"one\ntwo\n", [(HELP, b"\x06twoZ"+UP+DELETE+b"\r!"+SAVE)]
    yield "find-reenter", b"name\nxx name\n", [(HELP, b"\x06name"+DOWN+b"\r\x06name\r!"+SAVE)]


def session(root, argv, name, source, actions):
    doc = root / ("edit.c" if name == "c-source" else "edit.txt")
    doc.write_bytes(source)
    result, capture = terminal([*argv, doc.name], root, actions, deadline=4)
    saved = doc.read_bytes()
    if result["exit"] or not result["all_steps"] or ESC+b"?25l" not in capture or ESC+b"?25h" not in capture:
        raise ValueError((name, result, capture[-130:]))
    if name.startswith("find") and b"Search:" not in capture:
        raise ValueError(("search not displayed", name))
    if name == "c-source" and not (b"\x1b[32m" in capture and b"\x1b[31m" in capture):
        raise ValueError("missing syntax colors")
    return dict(saved=sha256(saved).hexdigest(), dirty=b"(modified)" in capture,
                warning=b"WARNING!!!" in capture, write=b"bytes written on disk" in capture), result["restored"]


def check_short_writes():
    from host_tty import write_all

    class ShortPipe:
        def __init__(self):
            self.data = bytearray()

        def write(self, buf):
            self.data.extend(buf[:3])
            return min(3, len(buf))

    pipe = ShortPipe()
    frames = (b"K 41424344\n", b"W 25 80\n", b"T\n")
    for frame in frames:
        write_all(pipe, frame)
    if pipe.data != b"".join(frames):
        raise ValueError("truncated relay frames")


def check(reference, candidate, output):
    check_short_writes()
    cases = {}
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        for name, data, actions in (*editor_inputs(), *search_inputs()):
            ref, original_tty = session(Path(tmp), [reference], name, data, actions)
            try:
                got, restored = session(Path(tmp), [sys.executable, RELAY, candidate, "kilo"], name, data, actions)
            except TimeoutError:
                got, restored = {"timeout": True}, False
            save = name not in ("quit-without-save", "find-clean")
            source = sha256(data).hexdigest()
            if (ref["write"] != save or ref["warning"] != (name == "quit-without-save")
                    or (not save and ref["saved"] != source) or (name == "find-clean" and ref["dirty"])):
                raise ValueError(("unexpected reference result", name, ref))
            cases[name] = dict(input=source, keys=sha256(repr(actions).encode()).hexdigest(),
                               reference=ref, candidate=got, original_tty=original_tty,
                               restored=restored, match=ref == got and restored)
    identity = {key: sha256(path.read_bytes()).hexdigest() for key, path in
                (("terminal", RELAY.with_name("terminal_cases.py")), ("reference", reference),
                 ("candidate", candidate), ("relay", RELAY), ("driver", Path(__file__)))}
    output.write_text(json.dumps(dict(identity=identity, cases=cases), indent=2) + "\n")
    failed = [key for key in cases if not cases[key]["match"]]
    print("Kilo PTY", len(cases)-len(failed), "/", len(cases), failed)
    return int(bool(failed) or len(cases) != 61)


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
