"""Check LevelDB MANIFEST, log and table output against leveldbutil."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile

from projects import log_record, physical_record


def length(n):
    result = bytearray()
    while n >= 128:
        result.append((n & 127) | 128)
        n >>= 7
    return bytes(result) + bytes([n])


def comparator(name):
    return b'\x01' + length(len(name)) + name


def records():
    def full(data):
        return physical_record(1, data)

    name = '记录.比较器.v1'.encode()
    yield 'ascii', full(comparator(b'leveldb.BytewiseComparator'))
    yield 'empty', full(comparator(b''))
    yield 'utf8', full(comparator(name))
    yield 'byte-name', full(comparator(b'a\x00\t\xff\x80'))
    yield 'last-name', full(comparator(b'ignored') + b'\x02\x07' + comparator(name) + b'\x04\x03')
    yield 'later-damage', full(comparator(name) + b'\x03\x80') + full(comparator(b'next'))
    yield 'truncated-name', full(b'\x01\x07short') + full(comparator(name))
    # Keep just the first byte of the first UTF-8 scalar in the first block.
    capacity = 32768 - 7
    payload = comparator(b'x' * (capacity - 5) + name + b'z' * 32768)
    pieces = [physical_record(tag, payload[i * capacity:(i + 1) * capacity])
              for i, tag in enumerate((2, 3, 4))]
    yield 'three-blocks', b''.join(pieces) + full(b'\x02\x07')
    damaged = bytearray(pieces[1])
    damaged[0] ^= 1
    yield 'middle-crc', pieces[0] + damaged + pieces[2] + full(comparator(name))
    # Internal keys and write batches still use LevelDB's escaped representation.
    key = b'\xff\x01' + b'\0' * 7
    yield 'pointer', full(comparator(name) + b'\x05\x00' + length(len(key)) + key)
    log = log_record(7, b'\x01\x01a\x03one\x00\x01b', 2) + log_record(9, b'\x00\x01a', 1)
    yield 'put-delete.log', log
    yield 'bad-crc.log', b'\0' * 4 + log[4:]
    yield 'bytes.log', log_record(12, b'\x01\x01\xff\x03\x01\x80\xff', 1)
    # LevelDB accepts five-byte varint32 lengths, truncating to uint32,
    # but must report a sixth byte and still read the next logical record.
    for key, prefix in (('five', b'\x81\x80\x80\x80\x00'),
                        ('six', b'\x81\x80\x80\x80\x80\x00'),
                        ('upper', b'\x81\x80\x80\x80\x10')):
        yield key, full(b'\x01' + prefix + b'x') + full(b'\x02\x02')
        yield key + '.log', log_record(3, b'\x00' + prefix + b'x', 1) + log_record(4, b'\x00\x01z', 1)
    yield 'bad-value.log', log_record(4, b'\x01\x01k' + b'\x80' * 5 + b'\x00', 1) + log


def write_errors(args, root, paths):
    # leveldbutil ignores fwrite failures. The Koven CLI must report one
    # consistently, even when its first line describes a damaged record.
    cases = dict(paths)
    short = root / '000400.log'
    short.write_bytes(physical_record(1, b'short'))
    cases['short.log'] = short
    labels = ('ascii', 'later-damage', 'middle-crc', 'put-delete.log', 'bad-crc.log', 'short.log')
    labels += ('table.ldb', 'bad-entry.sst')
    results = {}
    passed = 0
    for label in labels:
        path = cases[label]
        data = path.read_bytes()
        row = {}
        for side, exe in (('reference', args.reference), ('candidate', args.candidate)):
            with path.open('rb') as readonly:
                p = subprocess.run([exe, 'dump', path], stdout=readonly,
                                   stderr=subprocess.PIPE, timeout=10)
            if path.read_bytes() != data:
                raise ValueError(('input changed', label, side))
            row[side] = (p.returncode, p.stderr.decode())
        results[label] = row
        if row['reference'] != (0, ''):
            raise ValueError(('unexpected reference write failure', label, row))
        if row['candidate'] == (1, 'could not write standard output\n'):
            passed += 1
        else:
            print('read-only stdout', label, row)
    if args.evidence:
        (args.evidence / 'stdout-errors.json').write_text(json.dumps(results, indent=2))
    print('LevelDB read-only stdout', passed, '/', len(labels))
    return passed == len(labels)


def check(args, root):
    paths = []
    for i, (label, data) in enumerate(records()):
        filename = f'{i:06}.log' if label.endswith('.log') else f'MANIFEST-{i:06}'
        path = root / filename
        path.write_bytes(data)
        paths.append((label, path))
    for mode in ('unicode', 'binary', 'large'):
        db = root / mode
        subprocess.run([args.create, db, mode], check=True, timeout=10)
        path = db / (db / 'CURRENT').read_text().strip()
        paths.append(('native-' + mode, path))
    db = root / 'table'
    subprocess.run([args.create, db, 'table'], check=True, timeout=10)
    table, = db.glob('*.ldb')
    paths.append(('table.ldb', table))
    # The first key cannot share a prefix with a previous entry.
    # Force the iterator error to be the very first stdout write.
    damaged = root / '000401.sst'
    damaged.write_bytes(b'\x01' + table.read_bytes()[1:])
    paths.append(('bad-entry.sst', damaged))
    if args.evidence:
        args.evidence.mkdir()
    passed = 0
    for label, path in paths:
        data = path.read_bytes()
        streams = []
        for side, exe in (('reference', args.reference), ('candidate', args.candidate)):
            p = subprocess.run([exe, 'dump', path], capture_output=True, timeout=10)
            if path.read_bytes() != data:
                raise ValueError(('input changed', label, side))
            streams.append((p.returncode, p.stdout, p.stderr))
            if args.evidence:
                (args.evidence / (label + '.' + side)).write_bytes(p.stdout)
        want, got = streams
        if want[0] or want[2] or not want[1]:
            raise ValueError(('invalid oracle', label, want))
        if label == 'bad-entry.sst' and not want[1].startswith(b'iterator error: Corruption: bad entry in block'):
            raise ValueError(('expected iterator error before any rows', want))
        if args.evidence:
            (args.evidence / (label + '.input')).write_bytes(data)
        if want == got:
            passed += 1
        else:
            print(label, 'exit', got[0], 'expected', sha256(want[1]).hexdigest(),
                  'actual', sha256(got[1]).hexdigest(), got[2][:100])
    print('LevelDB dump', passed, '/', len(paths), 'native manifests', 3)
    writes = write_errors(args, root, paths)
    return int(len(paths) != 25 or passed != len(paths) or not writes)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('reference', type=Path)
    parser.add_argument('--create', type=Path, required=True, help='native LevelDB fixture writer')
    parser.add_argument('--evidence', type=Path, help='new directory for raw inputs and both stdout streams')
    args = parser.parse_args()
    for name in ('candidate', 'reference', 'create'):
        setattr(args, name, getattr(args, name).resolve())
    with tempfile.TemporaryDirectory() as tmp:
        raise SystemExit(check(args, Path(tmp)))
