"""Compare Kilo page movement and quit protection in private 80x25 PTYs.

Usage: python3 -B kilo_navigation_checks.py REF CANDIDATE OUT.json
"""
from hashlib import sha256
import json
from pathlib import Path
import sys
import tempfile

from kilo_checks import session
from terminal_cases import DOWN, ESC, HELP, RELAY, RIGHT, SAVE, UP


def page_inputs():
    row = b"a\n"
    down, up = ESC+b"6~", ESC+b"5~"
    # The last editable screen row has index 22. Only character insertion
    # fills the gap when PageDown has moved beyond the logical EOF.
    last = row+b"\n"*21+b"!\n"
    for name, data, keys, expected in (
        ("empty", b"", down+b"!", b"\n"*22+b"!\n"),
        ("short", row, down+b"!", last),
        ("up", row, down+UP+b"!", row+b"\n"*20+b"!\n"),
        ("down", row, down+DOWN+b"!", last),
        ("right", row, down+RIGHT+b"!", last),
        ("backspace", row, down+b"\x7f!", last),
        ("enter", row, down+b"\r!", last),
        ("enter-only", row, down+b"\r", row),
        ("save-clean", row, down, row),
        ("repeated", row, down*2+b"!", last),
        ("return", row, down+up+b"!", b"!a\n"),
        ("edge-below", row*21, down+b"!", row*21+b"\n!\n"),
        ("edge-exact", row*22, down+b"!", row*22+b"!\n"),
        ("edge-above", row*23, down+b"!", row*23+b"!\n"),
        ("short-last", row*46, down*2+b"!", row*46+b"!\n"),
        ("short-last-return", row*46, down*2+up+b"!", row+b"!a\n"+row*44),
    ):
        yield "page-"+name, data, [(HELP, keys+SAVE)], expected
    # The initial screen-edge jump skips column clamping. Each subsequent
    # arrow step can shorten the column, even if the final row is longer.
    for name, blank, keys, target, edited in (
        ("shrink-down", 23, RIGHT+down, 45, b"!a\n"),
        ("shrink-up", 1, RIGHT+down+up, 0, b"!a\n"),
        ("skip-down", 22, RIGHT+down, 45, b"a!\n"),
        ("skip-up", 23, down+RIGHT+up, 0, b"a!\n"),
    ):
        rows = [row]*46
        rows[blank] = b"\n"
        data = b"".join(rows)
        rows[target] = edited
        yield "page-"+name, data, [(HELP, keys+b"!"+SAVE)], b"".join(rows)


def quit_inputs():
    warning = b"Press Ctrl-Q 1 more"
    attempts = b"\x11"*3
    for name, key in (("esc", b"\x1b"), ("csi", ESC), ("ss3", b"\x1bO"),
                      ("digit", ESC+b"5"), ("arrow", RIGHT), ("redraw", b"\x0c")):
        # Wait for the post-key redraw so the next Ctrl-Q cannot be parsed
        # as an escape continuation. All three warnings must be available again.
        actions = [(HELP, b"!"+attempts), (warning, key), (warning, attempts+SAVE)]
        yield "quit-reset-"+name, b"a\n", actions, b"!a\n"


def check(reference, candidate, output):
    cases = {}
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        root = Path(tmp)
        for name, data, actions, expected in (*page_inputs(), *quit_inputs()):
            ref, original_tty = session(root, [reference], name, data, actions)
            digest = sha256(expected).hexdigest()
            if (not ref["write"] or ref["saved"] != digest or ref["dirty"] != (data != expected)
                    or ref["warning"] != name.startswith("quit-reset-")):
                raise ValueError(("unexpected reference result", name, ref))
            try:
                got, restored = session(root, [sys.executable, RELAY, candidate, "kilo"], name, data, actions)
            except TimeoutError:
                got, restored = {"timeout": True}, False
            cases[name] = dict(input=sha256(data).hexdigest(), keys=sha256(repr(actions).encode()).hexdigest(),
                               expected=digest, reference=ref, candidate=got, original_tty=original_tty,
                               restored=restored, match=ref == got and restored)
    identity = {key: sha256(path.read_bytes()).hexdigest() for key, path in (
        ("terminal", RELAY.with_name("terminal_cases.py")), ("session", RELAY.with_name("kilo_checks.py")),
        ("reference", reference), ("candidate", candidate), ("relay", RELAY), ("driver", Path(__file__)))}
    output.write_text(json.dumps(dict(identity=identity, cases=cases), indent=2)+"\n")
    failed = [name for name, case in cases.items() if not case["match"]]
    print("Kilo navigation PTY", len(cases)-len(failed), "/", len(cases), failed)
    return int(bool(failed) or len(cases) != 26)


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
