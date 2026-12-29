"""Check strict table recovery through CURRENT/MANIFEST and upstream dump parity."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from level_checks import comparator, length
from level_directory import edit, put, version
from level_roundtrip import digest, expected, run
from projects import log_record, physical_record


def frame(payload, codec=0):
    # physical_record masks CRC32C over its type byte followed by its payload.
    body = payload + bytes([codec])
    return body + physical_record(body[0], body[1:])[:4]


def change(data, index, value):
    return data[:index] + bytes([value]) + data[index+1:]


def compressed(single):
    # Short Snappy literals let us exercise compression without a host codec.
    def literal(payload):
        return frame(bytes([len(payload), 4*(len(payload)-1)]) + payload, 1)

    data = literal(single[:27])
    meta = literal(single[32:40])
    index = literal(change(single[45:69], 15, len(data)-5))
    handles = bytes([len(data), len(meta)-5, len(data)+len(meta), len(index)-5])
    return data + meta + index + handles + single[78:]


def corruptions(single):
    # Each mutation has a matching declared file size, even after truncation.
    for i, byte in enumerate(single):
        yield f"flip-{i}", change(single, i, byte ^ 1), b"checksum mismatch" if i < 74 else b""
    for i in (0, 1, 10, 47, 48, 49, len(single)-1):
        yield f"truncate-{i}", single[:i], b""

    for i, value, reason in [(0, 1, b"entry"), (1, 5, b"internal key"), (2, 20, b"entry"),
                             (6, 2, b"internal key"), (6, 0, b"deletion"), (19, 1, b"restart"),
                             (23, 2, b"restart"), (23, 0, b"restart")]:
        data = frame(change(single[:27], i, value))
        yield f"data-{i}-{value}", data + single[32:], reason
    for i, value, reason in [(6, 2, b"internal key"), (14, 1, b"extent"), (15, 28, b"extent"),
                             (15, 26, b"checksum mismatch"), (16, 1, b"restart")]:
        index = frame(change(single[45:69], i, value))
        yield f"index-{i}-{value}", single[:45] + index + single[74:], reason
    yield "codec", frame(single[:27], 9) + single[32:], b"bad block type"


def directory(name, table, extra):
    def key(user, seq):
        return length(len(user)+8) + user + b"\x01" + seq.to_bytes(7, "little")

    multi = name == "000007.ldb"
    if multi:
        bounds = key(b"", 21) + key(b"\xff", (1 << 56)-1)
    else:
        bounds = key(b"key", 1) * 2
    # VersionEdit::kNewFile, level, number, declared length, internal key range.
    add = b"\x07\x02" + length(int(name[:6])) + length(len(table)) + bounds
    if multi:
        add += b"\x04" + length((1 << 56)-1)  # Last sequence includes the largest table key.
    manifest = edit(comparator(b"leveldb.BytewiseComparator")) + edit(version(8, 0)) + edit(add)
    return {"CURRENT": b"MANIFEST-000004\n", "MANIFEST-000004": manifest, name: table, **extra}


def check(level_fixture, table_fixture, snapshot, dump, util, report):
    results = {}
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        run(level_fixture, root/"native", "table")
        run(table_fixture, root/"bloom")
        native, = (root/"native").glob("*.ldb")
        bloom = root/"bloom"/"000007.ldb"
        single, multi = native.read_bytes(), bloom.read_bytes()
        if (len(single) != 122 or single[:32] != frame(single[:27]) or
                single[32:45] != frame(single[32:40]) or single[45:74] != frame(single[45:69])):
            raise ValueError("unexpected single-block fixture layout")
        for label, path, raw, count in [("dump-single", native, single, 1), ("dump-bloom", bloom, multi, 107)]:
            reference = run(util, "dump", path)
            actual = run(dump, "dump", path)
            if reference.count(b"\n") != count or path.read_bytes() != raw:
                raise ValueError(("invalid dump reference", label))
            results[label] = dict(match=actual == reference, input=digest(raw),
                                  output=digest(actual), expected=digest(reference))

        def case(label, table, want, *, name="000006.ldb", reason=b"", extra=None, last=None):
            db = root / label
            db.mkdir()
            files = directory(name, table, extra or {})
            if last is not None:
                files["MANIFEST-000004"] += edit(b"\x04" + length(last))
            for filename, data in files.items():
                (db/filename).write_bytes(data)
            p = subprocess.run([snapshot, db], capture_output=True, input=b"", timeout=10)
            if {f.name: f.read_bytes() for f in db.iterdir()} != files:
                raise ValueError(("directory changed", label))
            if want is None:
                ok = (p.returncode == 1 and not p.stdout and p.stderr.startswith(b"Corruption: ")
                      and reason in p.stderr)
            else:
                ok = (p.returncode, p.stdout, p.stderr) == (0, want, b"")
            if not ok:
                print(label, p.returncode, p.stdout[:80], p.stderr[:100])
            results[label] = dict(match=ok, code=p.returncode, output=digest(p.stdout),
                                  error=digest(p.stderr), inputs={k: digest(v) for k, v in files.items()})

        one = expected([[(b"key", b"value")]])
        rows = [(b"", b""), (b"\x00\x80", b"\0\xff"), (b"b", b"after"), (b"\xff", b"last")]
        rows += [(f"c/{100+i}".encode(), str(i).encode()) for i in range(100)]
        many = expected([rows])
        case("single", single, one)
        # A snapshot only observes sequences through the last manifest
        # sequence or the highest recovered log sequence, whichever is later.
        case("future", single, b"", last=0)
        case("future-visible", single, one + b"7a=32\n", last=0, extra={"000008.log": put(2,b"z",b"2")})
        case("empty-batch", single, one, last=0, extra={"000008.log": log_record(2, b"", 0)})
        case("empty-before", single, b"", last=0, extra={"000008.log": log_record(1, b"", 0)})
        case("prior-version", multi, b"61=676f6e65\n", last=10, name=bloom.name)
        if (len(multi) <= 200 or multi[:102] != frame(multi[:97])
                or multi[102:200] != frame(multi[102:195]) or multi[29] != ord('a')
                or multi[42] != 10 or multi[105] != ord('c')):
            raise ValueError("unexpected restart layout in Bloom table")
        # Valid checksums do not imply valid order. Exercise user key order,
        # descending tags for one user key, and the first key of a later block.
        for label, at, value in [('out-of-order', 29, ord('z')), ('tag-order', 42, 31)]:
            bad = frame(change(multi[:97], at, value)) + multi[102:]
            case(label, bad, None, name=bloom.name, reason=b"key order")
        bad = multi[:102] + frame(change(multi[102:195], 3, ord('a'))) + multi[200:]
        case("block-order", bad, None, name=bloom.name, reason=b"key order")
        case("legacy", single, one, name="000006.sst")
        case("prefer-ldb", single, one, extra={"000006.sst": b"stale"})
        case("snappy", compressed(single), one, name="000006.sst")
        case("multi", multi, many, name=bloom.name)
        # The first metaindex entry follows the filter trailer. Damage its CRC
        # after all user blocks have been decoded, checking for premature output.
        crc = multi.index(b"\x00\x22\x04filter.leveldb.BuiltinBloomFilter2") - 1
        case("filter-crc", change(multi, crc, multi[crc] ^ 1), None,
             name=bloom.name, reason=b"checksum mismatch")
        older = put(1, b"a", b"old") + put(2, b"b", b"old")
        case("older-wal", multi, many, name=bloom.name, extra={"000008.log": older})
        duplicate = put(1, b"key", b"value")
        case("duplicate", single, one, extra={"000008.log": duplicate})
        case("delete", single, b"", extra={"000008.log": duplicate, "000009.log": log_record(2, b"\x00\x03key", 1)})
        case("conflict", single, None, reason=b"conflicting versions", extra={"000008.log": older})
        case("hidden-conflict", multi, None, name=bloom.name, reason=b"conflicting versions",
             extra={"000008.log": put(10, b"a", b"changed")})
        for label, damaged, reason in corruptions(single):
            case(label, damaged, None, reason=reason)
    with report.open("x") as f:
        json.dump(results, f, indent=2, sort_keys=True)
    count = sum(row["match"] for row in results.values())
    print("LevelDB table checks", count, "/", len(results))
    return int(count != 164 or len(results) != 164)


if __name__ == "__main__":
    if len(sys.argv) != 7:
        raise SystemExit("usage: level_table_checks.py LEVEL_FIXTURE TABLE_FIXTURE SNAPSHOT DUMP LEVELDBUTIL REPORT")
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
