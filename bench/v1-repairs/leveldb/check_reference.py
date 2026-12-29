"""Exercise native two-log recovery, append, reopen and scratch-directory checks."""
from hashlib import sha256
from pathlib import Path
from struct import unpack_from
import subprocess
import sys
import tempfile

ref = Path(sys.argv[1]).resolve(strict=True)


def invoke(mode, db, data=b"", reject=False):
    result = subprocess.run([ref, mode, db], input=data, capture_output=True, timeout=10)
    if reject:
        if result.returncode != 1 or result.stdout or not result.stderr:
            raise ValueError((mode, db, result))
    elif result.returncode or result.stderr:
        raise ValueError(result)
    return result.stdout


def record(raw, seq, count):
    size, kind, start, n = unpack_from("<HBQI", raw, 4)
    if (kind, start, n) != (1, seq, count) or len(raw) < 7 + size:
        raise ValueError((size, kind, start, n))
    return 7 + size


def append(root):
    source = root / "source"
    invoke("put", source, b"P61=31\nP62=32\nP00=ff\n\nD61\nP62=2A\nP7A=FF\n")
    wal, = source.glob("*.log")
    raw = wal.read_bytes()
    split = record(raw, 1, 3)
    if split + record(raw[split:], 4, 3) != len(raw):
        raise ValueError("expected two full records")
    for after_read in (False, True):
        db = root / ("after-read" if after_read else "direct")
        first = db / invoke("init", db).decode().strip()
        if first.parent != db or first.suffix != ".log" or first.read_bytes():
            raise ValueError("expected empty initial WAL")
        second = db / f"{int(first.stem) + 1:06d}.log"
        first.write_bytes(raw[:split])
        with second.open("xb") as handle:
            handle.write(raw[split:])
        if after_read and invoke("read", db) != b"00=ff\n62=2a\n7a=ff\n":
            raise ValueError("incorrect initial recovery")
        invoke("put", db, b"P61=78\nD62\nPff=00ff\n")
        latest, = db.glob("*.log")
        extra = latest.read_bytes()
        if record(extra, 7, 3) != len(extra):
            raise ValueError("expected one appended batch")
        for _ in range(2):
            keys = invoke("read", db)
            if keys != b"00=ff\n61=78\n7a=ff\nff=00ff\n":
                raise ValueError(keys)
        print(db.name, first.name, second.name, latest.name, "seq=7 count=3",
              "append_sha256=" + sha256(extra).hexdigest(), "read_x2=" + keys.decode().splitlines().__repr__())


def controls(root):
    unowned = root / "unowned"
    unowned.mkdir()
    sentinel = unowned / "LOG"
    sentinel.write_bytes(b"keep")
    symlink = root / "alias"
    symlink.symlink_to(unowned)
    outside = root / "escape"
    outside.symlink_to(ref.parent.parent)
    for path in (unowned, symlink, outside / root.name):
        for mode in ("init", "put", "read"):
            invoke(mode, path, reject=True)
    if sentinel.read_bytes() != b"keep" or list(unowned.iterdir()) != [sentinel]:
        raise ValueError("unowned directory changed")
    db = root / "marked"
    invoke("init", db)
    invoke("init", db, reject=True)
    for link in ("symlink", "hardlink"):
        entry = db / "000018.log"
        if link == "symlink":
            entry.symlink_to(sentinel)
        else:
            entry.hardlink_to(sentinel)
        for mode in ("read", "put"):
            invoke(mode, db, reject=True)
        entry.unlink()
    marker = db / ".level-ref"
    saved = marker.read_bytes()
    marker.unlink()
    before = {p.name: p.read_bytes() for p in db.iterdir()}
    for mode in ("read", "put"):
        invoke(mode, db, reject=True)
    if before != {p.name: p.read_bytes() for p in db.iterdir()}:
        raise ValueError("unmarked DB changed")
    marker.write_bytes(saved + b"\nforged")
    for mode in ("read", "put"):
        invoke(mode, db, reject=True)
    print("scratch rejects=18")


with tempfile.TemporaryDirectory(dir=ref.parent) as folder:
    append(Path(folder))
    controls(Path(folder))
