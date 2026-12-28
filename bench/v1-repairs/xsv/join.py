"""Replay xsv join in isolated directories, including output creation and truncation."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import vectors


INVENTORY = {"base": 120, "selector": 219, "cli": 102, "delim": 64,
             "seek": 214, "reset": 30, "mixed": 82, "length": 183}


def cases():
    for group, generate in (("base", vectors.keys), ("seek", vectors.seeks)):
        for i, (flags, x, a, y, b, status) in enumerate(generate()):
            data = {k: v for k, v in (("a.csv", a), ("b.csv", b)) if v is not None}
            args = [*flags, x, "a.csv" if a is not None else "-", y, "b.csv" if b is not None else "-"]
            # Conflicting modes open the destination before failing. A syntax
            # or selection error must leave it untouched.
            conflict = len(set(flags) & {"--left", "--right", "--cross", "--full"}) > 1
            for save in (False, True):
                key = f"{group}/{i:03}/" + ("file" if save else "stdout")
                target = "out.csv" if save and (not status or conflict or group == "seek") else None
                yield key, args + (["-o", "out.csv"] if save else []), data, {}, status, target

    for i, (flags, x, a, y, b, status) in enumerate(vectors.selectors()):
        for mode in ("stdout", "new", "existing"):
            initial = {"out.csv": b"preserve\x00\xff"} if mode == "existing" else {}
            dest = [] if mode == "stdout" else ["-o", "out.csv"]
            args = [*flags, *dest, "--", x, "a.csv", y, "b.csv"]
            yield (f"selector/{i:03}/{mode}", args, {"a.csv": a, "b.csv": b}, initial,
                   status, "out.csv" if dest and not status else None)

    for name, args, data, initial in vectors.options():
        target = None
        if name.startswith("format/"):
            path = args[1] if args[0] == "-o" else args[-1].split("=", 1)[1]
            if path != "-":
                target = path
        yield "cli/"+name, args, data, initial, int(name.startswith("invalid/")), target

    for name, args, data, path, status in vectors.delimiters():
        for existing in (False, True):
            key = f"delim/{name}/" + ("existing" if existing else "new")
            initial = {path: b"keep\x00\xff\n"} if existing else {}
            yield key, args, {"a": data, "b": data}, initial, status, None if status else path

    for i, (sel, ext, left, right) in enumerate(vectors.resets()):
        for flags in ([], ["--full"], ["-n"]):
            for path in ("", "out.tsv"):
                key = f"reset/{i}/{','.join(flags)}/{path}"
                args = [*flags, "1", "a.csv", sel, "b."+ext] + (["-o", path] if path else [])
                status = int(i in (0, 4) or (i == 3 and not flags == ["-n"]))
                yield key, args, {"a.csv": left, "b."+ext: right}, {}, status, path or None

    for i, (args, left, right) in enumerate(vectors.mixed()):
        for save in (False, True):
            initial = {"out.tsv": b"keep"} if save else {}
            cmd = args + (["-o", "out.tsv"] if save else [])
            yield (f"mixed/{i}/{save}", cmd, {"a": left, "b": right}, initial,
                   int(i >= 32), "out.tsv" if save and i < 35 else None)


    for i, (flags, x, a, y, b, status) in enumerate(vectors.lengths()):
        for target in ("", "out.csv", "out.tsv"):
            initial = {target: b"previous"} if target == "out.tsv" else {}
            args = [*flags, x, "a.csv", y, "b.csv"] + (["-o", target] if target else [])
            # Selection errors occur before opening the destination.
            opened = target if target and i not in (33, 34, 35) else None
            yield f"length/{i:02}/{target or 'stdout'}", args, {"a.csv": a, "b.csv": b}, initial, status, opened


def run(exe, args, inputs, initial, stdin):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        for name, data in {**inputs, **initial}.items():
            (root/name).write_bytes(data)
        p = subprocess.run([exe, "join", *args], cwd=root, input=stdin, capture_output=True, timeout=10)
        files = {path.name: path.read_bytes() for path in root.iterdir()}
        for name, data in inputs.items():
            if files.pop(name) != data:
                raise ValueError(("changed input", name, args))
        return p.returncode, p.stdout, p.stderr, files


def hashes(files):
    return {name: sha256(data).hexdigest() for name, data in files.items()}


def check(candidate, reference, output):
    rows = {}
    counts = Counter()
    failures = []
    for key, args, inputs, initial, status, target in cases():
        group = key.split("/")[0]
        stdin = b"k\nrow\n" if group in ("base", "seek") else b""
        want = run(reference, args, inputs, initial, stdin)
        code, out, err, files = want
        if target is None:
            valid = files == initial and (status or out)
        else:
            valid = not out and set(files) == {target} and files != initial and (status or files[target])
        if not valid or code != status or bool(err) != bool(status) or key in rows:
            raise ValueError(("invalid reference", key, want))
        got = run(candidate, args, inputs, initial, stdin)
        if want != got:
            failures.append(key)
            print(key, "expected", repr(want)[:220], "got", repr(got)[:220])
        identity = json.dumps([args, hashes(inputs), hashes(initial), stdin.hex()], sort_keys=True)
        rows[key] = dict(input=sha256(identity.encode()).hexdigest(), match=want == got, status=code,
                         stdout=sha256(out).hexdigest(), stderr=sha256(err).hexdigest(), files=hashes(files))
        counts[group] += 1
    output.write_text(json.dumps(rows, sort_keys=True, indent=2)+"\n")
    if counts != INVENTORY or failures:
        raise ValueError(("join differences", counts, failures))
    print("join", sum(counts.values()), dict(counts))


if __name__ == "__main__":
    check(*(Path(arg).resolve() for arg in sys.argv[1:]))
