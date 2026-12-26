"""S3 application scenarios and multi-package storage readers."""
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

from baseline import build, HERE, REV, frozen
from check import execute, sha256_file, write_json_atomic


def log_record(seq, batch, count):
    payload = struct.pack("<QI", seq, count) + batch
    return physical_record(1,payload)


def physical_record(record_type, payload):
    crc = 0xffffffff
    for b in bytes([record_type])+payload:
        crc ^= b
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82f63b78 if crc & 1 else 0)
    crc ^= 0xffffffff
    masked = ((crc >> 15 | crc << 17) + 0xa282ead8) & 0xffffffff
    return struct.pack("<IHB", masked, len(payload), record_type) + payload


def main():
    work = Path(sys.argv[1]).resolve()
    up = work / "upstream"
    out = Path(tempfile.mkdtemp(dir=work, prefix="projects-"))
    compiler = frozen(work)
    refs = dict(jq=up/"bin/jq", goawk=up/"bin/goawk", lox=up/"bin/clox",
                rg=up/"bin/rg", bbolt=up/"bin/bbolt", leveldb=up/"level-build/leveldbutil")
    report = dict(revision=REV, compiler=sha256_file(compiler), driver=sha256_file(Path(__file__)),
                  programs={}, cases={})
    for name, ref in refs.items():
        source = build(compiler, name, out / name)
        report["programs"][name] = dict(reference=sha256_file(ref), binary=sha256_file(out/name),
                                        source=source)

    def both(name, key, flags, data=b"", status=0):
        expected = execute([refs[name], *flags], data)
        if expected[0] != status or expected[2]:
            raise ValueError((key, expected))
        actual = execute([out/name, *flags], data)
        report["cases"][name+"/"+key] = dict(match=actual==expected, reference=repr(expected),
            candidate=repr(actual), files={p.name:sha256_file(p) for p in flags if isinstance(p, Path)})
        if actual != expected:
            print(name, key, expected, actual)

    both("jq", "absent-null", ["-c",".user.id"], b'{"user":{}}\n{"user":{"id":null}}\n')
    both("jq", "nested", ["-c",".user.id"], b'{"a":[0,1],"user":{"id":"a,b"}}\n')
    both("jq", "escaped-key", ["-c",".id"], br'{"\u0069d":12}')
    for i in range(4):
        both("goawk", str(i), ["{print $%d}" % i], b"one  two\tthree\nmissing\n")
    for op in ("add","negate"):
        both("lox", op, [up/f"craftinginterpreters/test/operator/{op}.lox"])
    both("lox", "closures", [up/"craftinginterpreters/test/closure/assign_to_closure.lox"])
    path = out / "sample.txt"
    path.write_text("alpha\nbeta\nalpha.beta\n")
    for needle in ("alpha",".","absent"):
        both("rg", needle, ["-F","-n",needle,path], status=int(needle=="absent"))
    for size in (4096,8192):
        db = out / f"tiny-{size}.db"
        subprocess.run([refs["bbolt"],"bench","--count","8","--work","--page-size",str(size),
                        "--path",db],capture_output=True,check=True,timeout=20)
        both("bbolt", str(size), ["info",db])
    log = out / "000001.log"
    log.write_bytes(log_record(7,b"\x01\x01a\x03one\x00\x01b",2) + log_record(9,b"\x00\x01a",1))
    both("leveldb", "put-delete", ["dump",log])
    bad = out / "000002.log"
    bad.write_bytes(b"\0"*4 + log.read_bytes()[4:])
    both("leveldb", "bad-crc", ["dump",bad])
    write_json_atomic(out / "comparison.json", report)
    failures = sum(not x["match"] for x in report["cases"].values())
    print(out, len(report["cases"]), "cases,", failures, "differences")
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(main())
