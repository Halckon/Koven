"""Serial PTY and minigzip measurements with the SPEC-1496 export."""
import gzip
import os
from pathlib import Path
import platform
import random
import subprocess
import sys
import zlib

from record_costs import (batch, digest, identities, linux_launcher, noise_rules, prepare,
                          run_metrics, save, sha256_file, statistics, three_way)


def compressed(replay, reference):
    # Keep the exact compressed stream identical for all three decoders.
    chunk = b"".join(p.read_bytes() for p in sorted((replay/"codec/src").glob("*/*.ko")))
    random_bytes = random.Random(42).randbytes(1048576)
    for name, data in (("source", (chunk*24)[:1048576]),
                       ("digits", random_bytes.translate(bytes(48+i%10 for i in range(256)))),
                       ("runs", b"abcdef01"*131072), ("random", random_bytes)):
        result = subprocess.run([reference, "-c"], input=data, capture_output=True, timeout=10, check=True)
        if result.stderr or gzip.decompress(result.stdout) != data:
            raise ValueError(("bad compressor", name))
        yield name, result.stdout
    yield "32k", gzip.compress(bytes(range(256))*128, mtime=0)
    yield "members", gzip.compress(b"x", mtime=0)*1000
    encoder = zlib.compressobj(wbits=31)
    yield "blocks", b"".join(encoder.compress(b"x")+encoder.flush(zlib.Z_SYNC_FLUSH)
                             for _ in range(1000)) + encoder.flush()


def inflate(replay, upstream, previous, current, root):
    bins = {side: {"minigzip": folder/"minigzip"} for side, folder in
            (("reference", upstream/"bin"), ("previous", previous), ("current", current))}
    hashes = identities(bins)
    archives = dict(compressed(replay, bins["reference"]["minigzip"]))
    workloads = [(name, "minigzip", ["-d", "-c", name+".gz"], arc) for name, arc in archives.items()]
    commands, expected, checks = prepare(root, bins, workloads)
    for name, case in checks.items():
        if case["valid"] != list(bins) or expected[name][1] != gzip.decompress(archives[name]):
            raise ValueError(("decoded bytes", name))
    launcher = linux_launcher(root) if sys.platform == "linux" else None
    save(root/"inflate-checks.json", dict(hashes=hashes, checks=checks))
    for label in ("a", "b"):
        report = batch(root, commands, expected, checks, launcher, posix=True)
        if hashes != identities(bins):
            raise ValueError("decoder changed")
        save(root/f"inflate-{label}.json", report)


def editor(replay, upstream, current, root):
    # A prepared PTY measures the same Koven process without the Python relay.
    sys.path.insert(0, str(replay))
    from terminal_cases import HELP, LEFT, SAVE, RELAY, terminal

    keys = b"one line\rmulti byte buffer" + LEFT*6 + b"text " + SAVE
    expected = b"one line\nmulti byte text buffer\n"
    doc = root/"note.txt"
    exe = current/"events"
    original = upstream/"bin/kilo"
    cmds = {"reference": [original], "prepared": [exe, "kilo"],
            "relay": [sys.executable, RELAY, exe, "kilo"]}
    files = [original, exe, RELAY, replay/"terminal_cases.py", Path(sys.executable)]
    hashes = {p.name: sha256_file(p) for p in files}
    save(root/"editor-checks.json", dict(hashes=hashes, keys=digest(keys), saved=digest(expected)))
    for label in ("a", "b"):
        samples, stats = [], {}
        for turn, _, side in three_way(["save"], list(cmds)):
            doc.write_bytes(b"")
            row, buf = terminal([*cmds[side], doc.name], root, [(HELP, keys)], prepared=side=="prepared")
            if (row["exit"] or not row["all_steps"] or not row["restored"] or row["first_ms"] is None
                    or doc.read_bytes() != expected or b"bytes written on disk" not in buf):
                raise ValueError(("save", side, row))
            samples.append(dict(turn=turn, side=side, **row))
        for side in cmds:
            rows = [r for r in samples if r["side"] == side]
            stats[side] = run_metrics(rows)
            first = statistics([r["first_ms"] for r in rows if r["turn"]])
            stats[side]["first_ms"] = dict(**first, noise=noise_rules("run_first_ms", first))
        if hashes != {p.name: sha256_file(p) for p in files}:
            raise ValueError("editor inputs changed")
        save(root/f"editor-{label}.json", dict(stats=stats, samples=samples))


if __name__ == "__main__":
    replay, upstream, previous, current, root = (Path(arg).resolve() for arg in sys.argv[1:])
    root.mkdir()
    os.environ.update(LC_ALL="C", TZ="UTC", TMPDIR=str(root))
    for name in ("GZIP", "PIGZ"):
        os.environ.pop(name, None)
    save(root/"host.json", dict(os=platform.system(), arch=platform.machine(),
                               release=platform.release(), python=platform.python_version()))
    editor(replay, upstream, current, root)
    inflate(replay, upstream, previous, current, root)
