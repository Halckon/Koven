"""Compare WriteBatch log bytes, dump formats and native database recovery."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def digest(data):
    return sha256(data).hexdigest()


def cases():
    yield "empty-fields", [[(b"", b""), (b"\0", b"\0\xff")], [(b"\xff", b"")]]
    yield "binary", [[(bytes([n, 255-n]), bytes([n])*3) for n in range(256)]]
    yield "updates", [[(b"key", b"old"), (b"other", b"value"), (b"key", b"middle")],
                      [(b"missing", None), (b"other", None), (b"key", b"new")]]
    yield "tombstones", [[(b"a", b"1"), (b"b", b"2"), (b"sentinel", b"kept")], [(b"a", None), (b"b", None)]]
    yield "resurrect", [[(b"x", b"a"), (b"x", None), (b"x", b"b")], [(b"x", None)], [(b"x", b"c")]]
    for n in (127, 128, 255, 256, 16383, 16384, 65536, 98304):
        yield f"varint-{n}", [[(b"x"*n, b"z"*n)], [(b"\x00\xff", b"valid")]]
    # 7 physical + 12 batch header + 1 put + 1 key length + 1 key + 3 value length.
    # Seven spare bytes must emit a FIRST fragment with no payload.
    for left in range(10):
        batch = [(b"k", b"A"*(32768-25-left))]
        yield f"trailer-{left}", [batch, [(b"next", b"b"), (b"remove", None)]]
    yield "many", [[(bytes([i]), b"v")] for i in range(240)]
    yield "multi-block", [[(b"keep", b"1")], [(b"large", b"z"*180000), (b"keep", None)],
                          [(b"large", b"last"), (b"trailer", b"2")]]


def script(batches):
    return b"\n\n".join(b"\n".join((("D"+k.hex()) if v is None else
                                     ("P"+k.hex()+"="+v.hex())).encode() for k, v in batch)
                         for batch in batches)+b"\n"


def expected(batches):
    state = {}
    for batch in batches:
        for key, value in batch:
            if value is None:
                state.pop(key, None)
            else:
                state[key] = value
    return b"".join((k.hex()+"="+v.hex()+"\n").encode() for k, v in sorted(state.items()))


def run(*args, data=b""):
    p = subprocess.run(args, input=data, capture_output=True, timeout=30)
    if p.returncode or p.stderr:
        raise ValueError((args, p.returncode, p.stderr[:300]))
    return p.stdout


def install(ref, candidate, raw):
    target = run(ref, "init", candidate).decode().strip()
    dest = candidate/target
    if dest.parent != candidate or dest.suffix != ".log" or dest.is_symlink() or dest.read_bytes():
        raise ValueError("expected an empty WAL in a fresh test database")
    # Only replace the empty log created above, after DB::Open has closed it.
    if dest.write_bytes(raw) != len(raw) or dest.read_bytes() != raw:
        raise ValueError("incomplete WAL fixture")


def verify(ref, writer, reader, restore, util, root, name, batches):
    original, candidate = root/"native", root/"candidate"
    inputs = script(batches)
    src = root/"batch.txt"
    src.write_bytes(inputs)
    run(ref, "put", original, data=inputs)
    log, = original.glob("*.log")
    output = root/"000001.log"
    generated = run(writer, src, output)
    if generated or src.read_bytes() != inputs or log.read_bytes() != output.read_bytes():
        raise ValueError((name, "different LevelDB log"))
    raw = output.read_bytes()
    oracle = run(util, "dump", log)
    if (not oracle or b"corruption:" in oracle or run(reader, "dump", log) != oracle
            or run(util, "dump", output) != oracle):
        raise ValueError((name, "dump mismatch"))
    if name.startswith("trailer-"):
        remaining = 32768 - 7 - int.from_bytes(raw[4:6], "little")
        if remaining != int(name.split("-")[1]):
            raise ValueError((name, "unexpected block tail", remaining))
    if not raw:
        raise ValueError((name, "empty WAL"))
    install(ref, candidate, raw)
    want = expected(batches)
    for path in (log, output):
        if run(restore, path) != want or path.read_bytes() != raw:
            raise ValueError((name, "Koven recovery mismatch or input changed"))
    for db in (original, candidate):
        if run(ref, "read", db) != want or run(ref, "read", db) != want:
            raise ValueError((name, "native recovery mismatch"))
    return dict(input=digest(inputs), size=len(raw), log=digest(raw), dump=digest(oracle), recovered=digest(want))


def check(ref, writer, reader, restore, util, receipt):
    results = {}
    for name, batches in cases():
        with tempfile.TemporaryDirectory(dir=ref.parent) as folder:
            results[name] = verify(ref, writer, reader, restore, util, Path(folder), name, batches)
            print(name, results[name]["size"], flush=True)
    if len(results) != 25 or any(len({row[k] for row in results.values()}) != 25 for k in ("input", "log")):
        raise ValueError("missing or duplicate case")
    receipt.write_text(json.dumps(results, sort_keys=True, indent=2)+"\n")


if __name__ == "__main__":
    check(*(Path(a).resolve() for a in sys.argv[1:]))
