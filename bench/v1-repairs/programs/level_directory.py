"""Synthetic VersionEdits isolate file selection and corruption from native DB creation."""
from pathlib import Path
import json
import subprocess
import sys
import tempfile
from level_checks import comparator, length
from level_roundtrip import digest
from projects import log_record, physical_record


def version(log=5, prev=3):
    return b'\x02' + length(log) + b'\x09' + length(prev) + b'\x03\x20\x04\x08'


def edit(raw):
    return physical_record(1, raw)


def put(seq, key=b'a', value=b'1'):
    return log_record(seq, b'\x01' + length(len(key)) + key + length(len(value)) + value, 1)


def cases():
    default = comparator(b'leveldb.BytewiseComparator')
    base = edit(default) + edit(version())
    logs = {'000001.log': b'not live', '000003.log': put(7), '000005.log': put(9, b'b', b'2'),
            '000009.log': put(11, b'a', b'3'), '000006.ldb': b'not referenced',
            'MANIFEST-000020': b'not current', 'LOG.old': b'not a write batch'}
    gold = b'61=33\n62=32\n'
    yield 'selection', base, logs, gold
    yield 'prev', base, {'000003.log': put(7)}, b'61=31\n'
    yield 'old', base + edit(version(10, 0)), logs, b''
    yield 'tombstone', base, {**logs, '000015.log': log_record(12,b'\x00\x01a',1)}, b'62=32\n'
    yield 'repeat', base, {**logs, '000015.log': put(11,b'a',b'3')}, gold
    yield 'conflict', base, {**logs, '000015.log': put(7,b'a',b'5')}, None
    yield 'tail', base + edit(version(20,0))[:-1], logs, gold
    yield 'crash', base, {**logs, '000010.log': put(12)[:-2]}, gold
    yield 'bad-log', base, {**logs, '000015.log': b'\xff'*7}, None
    key = b'\x09k\x01'+bytes(7)
    add = b'\x07\x02\x06\x10'+key*2
    delete = b'\x06\x02\x06'
    yield 'removed', base+edit(add)+edit(delete), logs, gold
    yield 'missing', base+edit(add), {}, None
    yield 'wrong-size', base+edit(add), logs, None
    yield 'wrong-level', base+edit(add)+edit(b'\x06\x01\x06'), {}, None
    yield 'overflow-name', base, {**logs, '18446744073709551616.log': put(12)}, gold
    yield 'max-name', base, {**logs, '18446744073709551615.log': put(12)}, b'61=31\n62=32\n'
    yield 'alias-only', base, {'5.log': put(12)}, None
    yield 'old-alias', base, {'1.log': put(12)}, b''
    yield 'noncanonical-alias', base, {**logs, '0000005.log': put(12)}, gold
    yield 'short-bounds', base+edit(b'\x07\x02\x06\x10\x01z'+key)+edit(delete), logs, None
    yield 'invalid-pointer', base+edit(b'\x05\x01\x01a'), logs, None
    yield 'last-comparator', edit(comparator(b'old')+default)+base, logs, gold
    yield 'bad-range', base+edit(b'\x07\x07\x06\x10'+key*2), logs, None
    yield 'bad-edit', base+edit(b'\x07\x00'), logs, None
    yield 'no-log', edit(b'\x03\x20\x04\x08'), logs, None
    yield 'no-next', edit(b'\x02\x05\x04\x08'), logs, None
    yield 'no-last', edit(b'\x02\x05\x03\x20'), logs, None
    yield 'custom', edit(comparator(b'custom'))+edit(version()), logs, None
    yield 'bad-checksum', base[:-1]+b'\xfa', logs, None
    for name, target in [('empty', b''), ('truncated', b'MANIFEST-000004'), ('other', b'LOG\n'),
                         ('absent', b'MANIFEST-999999\n'), ('extra', b'MANIFEST-000004\n\n'),
                         ('nested', b'../MANIFEST-000004\n')]:
        yield name, base, {**logs, 'CURRENT': target}, None


def check(exe, report):
    results = {}
    for name, manifest, inputs, expected in cases():
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            files = {'MANIFEST-000004': manifest, 'CURRENT': b'MANIFEST-000004\n', **inputs}
            for path, data in files.items():
                (root/path).write_bytes(data)
            p = subprocess.run([exe,root], capture_output=True, input=b'', timeout=10)
            if {f.name:f.read_bytes() for f in root.iterdir()} != files:
                raise ValueError(('directory changed',name))
            ok = ((p.returncode, p.stdout, p.stderr) == (0,expected,b'') if expected is not None
                  else p.returncode == 1 and not p.stdout and p.stderr.startswith(b'Corruption: '))
            if name == 'wrong-size':
                ok = ok and p.stderr == b'Corruption: table length mismatch\n'
            if not ok:
                print(name, p.returncode, p.stdout[:80], p.stderr[:100])
            results[name] = dict(match=ok, code=p.returncode, output=digest(p.stdout), error=digest(p.stderr),
                                 inputs={k:digest(v) for k,v in files.items()})
    # Every selected input is checked before opening. Each link points
    # at valid bytes so a reader following it would incorrectly succeed.
    for name in ('CURRENT', 'MANIFEST-000004', '000005.log'):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            files = {'CURRENT': b'MANIFEST-000004\n', 'MANIFEST-000004': edit(version()),
                     '000005.log': put(12)}
            for path, data in files.items():
                (root/path).write_bytes(data)
            (root/name).rename(root/'target')
            (root/name).symlink_to('target')
            p = subprocess.run([exe,root], capture_output=True, input=b'', timeout=10)
            ok = (p.returncode == 1 and not p.stdout and b'Corruption:' in p.stderr
                  and (root/name).is_symlink() and (root/'target').read_bytes() == files[name])
            results['link-'+name] = dict(match=ok, code=p.returncode, error=digest(p.stderr))
    with report.open('x') as f:
        json.dump(results,f,indent=2,sort_keys=True)
    count = sum(r['match'] for r in results.values())
    print('manifest and logs',count,'/',len(results))
    return int(count != 37 or len(results) != 37)


if __name__ == '__main__':
    sys.exit(check(*(Path(a).resolve() for a in sys.argv[1:])))
