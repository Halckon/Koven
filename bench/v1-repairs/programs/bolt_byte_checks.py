"""Compare bbolt snapshot byte output in new, isolated databases only."""
import argparse
from hashlib import sha256
from pathlib import Path
import struct
import subprocess
import tempfile


def read(exe, db, args):
    proc = subprocess.run([exe, args[0], db, *args[1:]], capture_output=True, timeout=10)
    return proc.returncode, proc.stdout, proc.stderr


def sample(seed, size):
    # Keep the original Go-created DB intact. Use a second snapshot for
    # a non-UTF-8 root key and a binary value in a regular leaf.
    data = bytearray(seed.read_bytes())
    meta = max((0, size), key=lambda n: struct.unpack_from('<Q', data, n + 64)[0])
    root = struct.unpack_from('<Q', data, meta + 32)[0] * size
    entry = root + 32
    delta, length = struct.unpack_from('<II', data, entry + 4)
    pos = entry + delta
    if data[pos:pos+length] != b'extra':
        raise ValueError('unexpected fixture bucket')
    data[pos:pos+length] = b'\xffxtra'
    row = b'item00000xyz'
    page = data.index(row) // size
    other = seed.with_suffix('.binary.db')
    with other.open('xb') as out:
        out.write(data.replace(row, b'item00000\0\xff\n'))
    return other, str(page)


def verify(exe, reference, create, folder, size):
    seed = folder / f'seed{size}.db'
    if seed.exists():
        raise ValueError('fixture destination exists')
    subprocess.run([create, seed, str(size)], check=True, timeout=10)
    other, page = sample(seed, size)
    hashes = {p: sha256(p.read_bytes()).digest() for p in (seed, other)}
    key = ['get', 'data', 'inner', 'k"v', '00ff', '--parse-format', 'hex']
    binary = [
        (seed, [*key, '--format', 'bytes']),
        (seed, ['keys', 'data', 'inner', 'k"v', '-f', 'bytes']),
        (seed, ['page-item', '4', '0', '--value-only', '--format=bytes']),
        (seed, ['page-item', '4', '0', '--format', 'bytes']),
        (seed, ['page-item', '4', '0', '--key-only', '--format', 'bytes']),
        (seed, ['get', 'data', 'inner', 'k"v', '键', '--format', 'bytes']),
        (seed, ['get', 'extra', 'small', '--format', 'bytes']),
        (seed, ['get', 'data', 'tail', '--format', 'bytes']),
        (other, ['get', 'data', 'item00000', '--format', 'bytes']),
        (other, ['buckets']),
    ]
    controls = [
        (other, ['page', page, '--format-value', 'bytes']),
        (other, ['page', page]),
        (seed, ['check']),
        (other, ['check']),
        (seed, ['get', 'data', 'inner', 'marker']),
        (seed, ['get', 'data', 'item00000']),
        *((seed, [*key, '--format', fmt]) for fmt in ('auto','ascii-encoded','hex','redacted')),
    ]
    results = []
    for i, (db, args) in enumerate(binary + controls):
        expected = read(reference, db, args)
        if expected[0] or expected[2]:
            raise ValueError(('reference', size, args, expected))
        actual = read(exe, db, args)
        results.append(actual == expected)
        if actual != expected:
            print(size, args, expected[1][:35], actual[0], actual[1][:35], actual[2][:100])
        if i < len(binary):
            # Explicit destinations are fresh and must keep stdout empty.
            dest = folder / f'out-{size}-{i}'
            via = read(exe, db, [*args, '--bytes-to', dest])
            results.append(via == (0,b'',b'') and dest.is_file() and dest.read_bytes() == expected[1])
    for bad in (['--bytes-to',''], ['--bytes-to=']):
        code, out, err = read(exe, seed, [*key,'--format','bytes',*bad])
        results.append(code == 1 and not out and b'invalid byte destination' in err)
    # The final name may alias a dangling link even when its bytes differ.
    # Reject link entries in the output directory on every filesystem.
    for label, link_name, requested in (
        ('case', 'OUT', 'out'),
        ('unicode', 'e\u0301', '\u00e9'),
        ('unrelated', 'link', 'new'),
        ('exact', 'link', 'link'),
    ):
        parent = folder / f'links-{size}-{label}'
        parent.mkdir()
        target = folder / f'missing-{size}-{label}'
        link = parent / link_name
        link.symlink_to(target)
        dest = parent / requested
        result = read(exe, seed, [*key, '--format', 'bytes', '--bytes-to', dest])
        intact = link.is_symlink() and link.readlink() == target and not target.exists()
        results.append(result == (1, b'', b'byte output directory contains symbolic link\n')
                       and intact and not dest.exists())
        if not results[-1]:
            print(size, label, result, 'target created', target.exists(), 'dest exists', dest.exists())
    # A link anywhere in the directory takes precedence over name collisions.
    for name, link in (("AAA", "zzz"), ("zzz", "AAA")):
        parent = folder / f"collision-{size}-{name}"
        parent.mkdir()
        dest = parent / name
        dest.write_bytes(b"keep")
        (parent / link).symlink_to("missing")
        result = read(exe, seed, [*key, "--format", "bytes", "--bytes-to", dest])
        results.append(result == (1, b"", b"byte output directory contains symbolic link\n")
                       and dest.read_bytes() == b"keep" and not (parent / "missing").exists())
        if not results[-1]:
            print("collision", name, result)
    with seed.open('rb') as readonly:
        failed = subprocess.run([exe, 'get', seed, *key[1:], '--format', 'bytes'],
                                stdout=readonly, stderr=subprocess.PIPE, timeout=5)
    results.append(failed.returncode == 1 and bool(failed.stderr))
    # A page header or separator must report the same write error as its payload.
    for target in ("0", page):
        with other.open("rb") as readonly:
            failed = subprocess.run([exe, "page", other, target, "--format-value", "bytes"],
                                    stdout=readonly, stderr=subprocess.PIPE, timeout=5)
        results.append(failed.returncode == 1 and bool(failed.stderr))
        if not results[-1]:
            print("page write", target, failed.returncode, failed.stderr[:90])
    for p, digest in hashes.items():
        if sha256(p.read_bytes()).digest() != digest:
            raise ValueError(('database changed', p))
    print(size, sum(results), '/', len(results), 'both snapshots unchanged')
    return all(results)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('candidate', 'reference', 'create'):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        ok = [verify(args.candidate.resolve(), args.reference.resolve(), args.create.resolve(),
                     Path(folder), size) for size in (4096, 16384)]
    raise SystemExit(int(not all(ok)))
