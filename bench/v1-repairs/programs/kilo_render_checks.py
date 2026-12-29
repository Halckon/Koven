"""Compare the active search frame and the subsequent edit with pinned Kilo."""
from hashlib import sha256
import json
from pathlib import Path
import re
import sys
import tempfile

from terminal_cases import DOWN, ESC, HELP, LEFT, RELAY, RIGHT, SAVE, UP, terminal


def inputs():
    for i in range(16):
        yield f"stop-{i}", b"x"*i+b"\tcat\n", b"cat", b"", b"!"
    for name, data, query in (
        ("inside", b"a\tcat1234567\n", b"  cat"),
        ("across", b"x\ty\n", b"x      y"),
        ("suffix", b"w\tx\tcat\n", b"x    "),
        ("two", b"\t\tcat\n", b"         cat"),
        ("overlap", b"aaaab\tab\n", b"aaab"),
        ("spaces", b"\ty\n", b"    "),
        ("no-hit", b"\tcat\n", b"catZ"),
        ("exact", b"abcdef\tcat\n", b"cat"),
        ("bytes", "中\tcat\n".encode(), b"cat"),
        ("utf8", "éclair cat\n".encode(), b"cat"),
        ("wide", b"\t"*11+b"cat\n", b"cat"),
        ("scroll", b"x"*82+b"cat\n", b"cat"),
        ("boundary", b"x"*80+b"cat\n", b"cat"),
        ("last-cell", b"x"*79+b"cat\n", b"cat"),
        ("literal", b"xx cat\n", b"cat"),
    ):
        yield name, data, query, b"", b"!"
    for name, key in (("left", LEFT), ("right", RIGHT), ("newline", b"\r"),
                      ("back", b"\x7f"), ("delete", ESC+b"3~"), ("repeat", b"\x08"*4)):
        yield "edit-"+name, b"\tcat\nabc\n", b"cat", b"", key+b"!"
    for name, key in (("next", DOWN), ("previous", UP), ("wrap", DOWN*3)):
        yield name, b"\tcat\nxx\tcat\nx\t\tcat\n", b"cat", key, b"!"


    yield "resize-highlight", b"x"*66+b"q\n", b"q", b"", b"!"
    yield "margin-back", b"x"*80+b"q\n", b"q", b"", b"!\x7f"
    yield "margin-resize", b"x"*80+b"q\n", b"q", b"", b"!\x7f"
    yield "resize-back", b"\ta\n", b"a", b"", b"\x7f"
    yield "resize-insert", b"\tcat\n", b"cat", b"", b"!"
    yield "pan-back", b"\t"*13+b"q\n", b"q", b"", b"\x7f"*82


def capture(root, argv, name, source, query, cycle, edit):
    doc = root/"edit.txt"
    doc.write_bytes(source)
    keys = b"\x06"+query+cycle+b"\r"+edit+SAVE
    actions = [(HELP, keys)]
    if name.startswith("resize-"):
        actions = [(HELP, b"\x06"+query), (b"Search: "+query+b" ", (18, 65)),
                   (b"@resized", b"\r"+edit+SAVE)]
    if name == "margin-resize":
        # Do not race SIGWINCH against the backspace still in the PTY.
        actions = [(HELP, b"\x06"+query+b"\r"+edit[:1]), (ESC+b"1;82H"+ESC+b"?25h", edit[1:]),
                   (ESC+b"1;81H"+ESC+b"?25h", (18, 65)), (b"@resized", b"!"+SAVE)]
    result, out = terminal([*argv, doc.name], root, actions, deadline=8)
    if result["exit"] or not result["all_steps"] or b"bytes written on disk" not in out:
        raise ValueError((argv, result, out[-160:]))
    frames = [f for f in out.split(ESC+b"?25l") if b"Search: "+query+b" (Use ESC" in f]
    if not frames:
        raise ValueError(("missing search", query))
    frame = frames[-1]
    cursor = re.search(rb"\x1b\[(\d+);(\d+)H\x1b\[\?25h", frame)
    if not cursor or not frame.startswith(ESC+b"H"):
        raise ValueError(frame[-150:])
    first = frame[3:].split(ESC+b"0K", 1)[0]
    cursors = re.findall(rb"\x1b\[(-?\d+);(-?\d+)H\x1b\[\?25h", out)
    if not cursors:
        raise ValueError(("no cursor", name))
    return dict(after=[int(x) for x in cursors[-1]],
                valid=all(int(r) > 0 and int(c) > 0 for r, c in cursors), cursor=[int(x) for x in cursor.groups()], first=first.hex(),
                saved=doc.read_bytes().hex(), restored=result["restored"])


def check(ref, app, output):
    rows = {}
    for name, *case in inputs():
        if name in rows:
            raise ValueError(name)
        with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
            original = capture(Path(tmp), [ref], name, *case)
            actual = capture(Path(tmp), [sys.executable, RELAY, app, "kilo"], name, *case)
        ref_tty = original.pop("restored")
        tty = actual.pop("restored")
        rows[name] = dict(original_tty=ref_tty, restored=tty, inputs=[b.hex() for b in case], reference=original, candidate=actual,
                          match=original == actual and tty and actual["valid"])
    failed = [name for name, row in rows.items() if not row["match"]]
    identity = {key: sha256(path.read_bytes()).hexdigest() for key, path in
                (("driver", Path(__file__)), ("reference", ref), ("candidate", app), ("relay", RELAY))}
    output.write_text(json.dumps(dict(identity=identity, cases=rows), indent=2)+"\n")
    print("Kilo rendered search", len(rows)-len(failed), "/", len(rows), failed)
    return int(bool(failed) or len(rows) != 46)


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
