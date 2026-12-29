"""Check whole-batch recovery, truncated tails and replay of rotated WAL files."""
from itertools import permutations
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from level_roundtrip import cases, digest, expected, install, run, script
from projects import log_record, physical_record


def reject(*args, reason=b""):
    p = subprocess.run(args, capture_output=True, timeout=30)
    if p.returncode != 1 or p.stdout or not p.stderr or reason not in p.stderr:
        raise ValueError(("expected rejection before output", args, p.returncode, p.stdout[:80], p.stderr[:160]))
    return p.stderr.strip()


def prefix_log(writer, root, inputs):
    prefixes = [b""]
    for n in range(1, len(inputs)+1):
        source = root/"input"
        source.write_bytes(script(inputs[:n]))
        dest = root/f"{n:06d}.log"
        run(writer, source, dest)
        raw = dest.read_bytes()
        if len(raw) <= len(prefixes[-1]) or not raw.startswith(prefixes[-1]):
            raise ValueError("appending a batch changed the prior log")
        prefixes.append(raw)
    return prefixes[-1], list(map(len, prefixes))


def cuts(ref, writer, reader, restore, util):
    dataset = dict(cases())
    rows = {}
    for name in ("multi-block", "trailer-6", "trailer-7", "trailer-8"):
        inputs = dataset[name]
        with tempfile.TemporaryDirectory(dir=ref.parent) as tmp:
            root = Path(tmp)
            raw, ends = prefix_log(writer, root, inputs)
            boundaries = ends + list(range(32768, len(raw), 32768))
            offsets = {n+d for n in boundaries for d in (-1, 0, 1, 6, 7, 8) if 0 <= n+d <= len(raw)}
            for n in sorted(offsets):
                prefix = raw[:n]
                count = sum(x <= n for x in ends[1:])
                want = expected(inputs[:count])
                with tempfile.TemporaryDirectory(dir=root) as case:
                    path = Path(case)/"000007.log"
                    path.write_bytes(prefix)
                    dump = run(util, "dump", path)
                    if run(reader, "dump", path) != dump or run(restore, path) != want or path.read_bytes() != prefix:
                        raise ValueError((name, n, "Koven dump or recovery mismatch"))
                    db = Path(case)/"restore"
                    install(ref, db, prefix)
                    if run(ref, "read", db) != want or run(ref, "read", db) != want:
                        raise ValueError((name, n, "native recovery mismatch"))
                rows[f"{name}/{n}"] = dict(batches=count, log=digest(prefix), dump=digest(dump), recovered=digest(want))
            # Preserve the first complete batch. Damage the first non-empty
            # frame in the next batch to check that no partial state escapes.
            pos = ends[1]
            if 32768 - pos % 32768 < 7:
                pos = ((pos // 32768) + 1)*32768
            if raw[pos+4:pos+6] == b"\0\0":
                pos += 7
            broken = raw[:pos] + bytes([raw[pos] ^ 1]) + raw[pos+1:]
            log = root/"000004.log"
            log.write_bytes(broken)
            error = reject(restore, log, reason=b"Corruption: checksum mismatch")
            db = root/"restore"
            install(ref, db, broken)
            reject(ref, "read", db, reason=b"checksum mismatch")
            rows[name+"/crc"] = dict(log=digest(broken), error=error.decode())
    if len(rows) != 103:
        raise ValueError("incomplete truncation and checksum inventory")
    return rows


def rotated(ref, restore, util):
    # Each DB::Open may flush previous logs to tables. Capture each WAL
    # before the next reopen, then replay the archived inputs in every order.
    batches = [[(b"a", b"x"), (b"b", b"kept"), (b"", b"\0")],
               [(b"a", None), (b"c", b"old"), (b"", b"")],
               [(b"a", b"new"), (b"c", None), (b"\xff", b"\xff")]]
    with tempfile.TemporaryDirectory(dir=ref.parent) as folder:
        root = Path(folder)
        db = root/"native"
        logs = []
        for i, batch in enumerate(batches):
            run(ref, "put", db, data=script([batch]))
            latest = max(db.glob("*.log"), key=lambda p: int(p.stem))
            dest = root/latest.name
            if dest.exists():
                raise ValueError("expected a new log number")
            raw = latest.read_bytes()
            dest.write_bytes(raw)
            logs.append(dest)
            seq = 1 + sum(map(len, batches[:i]))
            if not run(util, "dump", dest).startswith(f"--- offset 0; sequence {seq}\n".encode()):
                raise ValueError(("unexpected sequence", seq))
            if run(restore, *logs) != expected(batches[:i+1]):
                raise ValueError(("wrong state after rotation", i))
        want = expected(batches)
        if run(ref, "read", db) != want:
            raise ValueError("native database mismatch")
        for order in permutations(logs):
            if run(restore, *order) != want:
                raise ValueError(("log order changed recovery", order))
        return dict(logs=[digest(p.read_bytes()) for p in logs], recovered=digest(want))


def boundaries(ref, restore):
    # db/log_reader.cc tolerates old writers restarting after an empty FIRST.
    first = log_record(1, b"\x01\x01k\xe0\xff\x01" + b"a"*32736, 1)
    prefix = first + physical_record(2, b"")
    if len(prefix) != 32768:
        raise ValueError("missing empty FIRST at the block boundary")
    delete = log_record(2, b"\x00\x01k", 1)
    tail = physical_record(4, delete[7:])
    cases = {"full": delete, "first": physical_record(2, delete[7:8])+physical_record(4, delete[8:])}
    with tempfile.TemporaryDirectory(dir=ref.parent) as folder:
        root = Path(folder)
        path = root/"000001.log"
        for key, record in cases.items():
            path.write_bytes(prefix+record)
            db = root/key
            install(ref, db, path.read_bytes())
            if run(ref, "read", db) or run(restore, path):
                raise ValueError(("lost deletion after empty FIRST", key))
        path.write_bytes(prefix+physical_record(3, b"")+delete)
        reject(restore, path, reason=b"partial record without end")
        # Impossible lengths are corrupt even in a short final block.
        for before, record in ((log_record(1, b"\x01\x01k\x01v", 1), delete), (prefix, tail)):
            path.write_bytes(before+record[:5]+b"\x80"+record[6:])
            reject(restore, path, reason=b"bad record length")
    return {k: digest(prefix+v) for k, v in cases.items()}


def conflicts(restore):
    # A later overwrite must not hide two different operations at sequence 1.
    with tempfile.TemporaryDirectory() as tmp:
        logs = [Path(tmp)/f"{i:06d}.log" for i in range(3)]
        for path, seq, value in zip(logs, (1, 1, 2), b"ABC"):
            path.write_bytes(log_record(seq, b"\x01\x01k\x01"+bytes([value]), 1))
        for order in permutations(logs):
            reject(restore, *order, reason=b"conflicting versions")
        if run(restore, logs[0], logs[2], logs[0]) != b"6b=43\n":
            raise ValueError("duplicate record was not idempotent")
        return [digest(p.read_bytes()) for p in logs]


def malformed(restore):
    # Keep physical CRCs valid to exercise logical decoding independently.
    valid = log_record(1, b"\x01\x01k\x01v", 1)
    inputs = {
        "short-batch": physical_record(1, b"x"),
        "unknown-op": log_record(2, b"\x03", 1),
        "count": log_record(2, b"\x00\x01k", 2),
        "key": log_record(2, b"\x00\x05x", 1),
        "value": log_record(2, b"\x01\x01k\x04x", 1),
        "missing-first": physical_record(4, b"data"),
    }
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp)/"000001.log"
        reasons = {"short-batch": "short WriteBatch", "unknown-op": "unknown WriteBatch tag",
                   "count": "WriteBatch has wrong count", "key": "bad WriteBatch Delete",
                   "value": "bad WriteBatch Put", "missing-first": "missing start of fragmented record"}
        for name, raw in inputs.items():
            path.write_bytes(valid+raw)
            reject(restore, path, reason=("Corruption: "+reasons[name]).encode())
    return {name: digest(valid+raw) for name, raw in inputs.items()}


def check(ref, writer, reader, restore, util, receipt):
    reports = dict(cuts=cuts(ref, writer, reader, restore, util),
                   rotated=rotated(ref, restore, util), malformed=malformed(restore),
                   boundaries=boundaries(ref, restore), conflicts=conflicts(restore))
    receipt.write_text(json.dumps(reports, sort_keys=True, indent=2)+"\n")
    print("LevelDB: 99 prefixes, 4 CRC failures, 6 log orders, 6 malformed inputs, 2 legacy restarts, 2 impossible lengths, 6 conflict orders")


if __name__ == "__main__":
    check(*(Path(x).resolve() for x in sys.argv[1:]))
