"""Compare --slurpfile JSON string boundaries after escape expansion with jq 1.7.1."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def quoted(body):
    return b'"' + body + b'"'


def cases():
    for head in (b'\xe2', b'\xf0', b'\xf0\x90', b'\xc2', b'\xe2\x82', b'\xf0\x90\x80'):
        for esc in (br'\n', br'\r', br'\t', br'\b', br'\f', br'\"', br'\\', br'\/',
                    br'\u0000', br'\u0041', br'\u00e9', br'\u96ea', br'\ud83c\udf32'):
            yield 'escape', quoted(head + esc), False
        for suffix in (br'\nA', br'\n\t', br'A\n', br'\\n', br'\"x', b'\\n\x80'):
            yield 'tail', quoted(head + suffix), False
    yield 'keys', b'{"\xe2\\n":1,"\xef\xbf\xbd":2,"x":["\xf0\\u0041\\t"]}true', False
    yield 'roots', b'\xef\xbb\xbf"\xe2\\n""\xf0\x90\\r" [42]', False
    for n in (4093, 4094, 4095, 4096):
        yield 'block', quoted(b'a'*n + b'\xe2\\n'), False
    for s in ('\U0010fe80', '\U0010feff', '\U0010ffff', '雪🌲', '\ufffd'):
        raw = s.encode()
        escaped = json.dumps(s)[1:-1].encode()
        yield 'unicode', quoted(raw + br'\n' + escaped), False
        yield 'mixed', quoted(raw + b'\xff' + escaped + b'\xe2\\n'), False
    for c in range(32):
        yield 'control', quoted(b'\xf0\x90' + bytes([c])), True
    for bad in (br'\x', br'\u0', br'\u00G0', br'\uD800', br'\uD800\u1234', b'\\', b'\\\n'):
        yield 'invalid', quoted(b'\xe2' + bad), True


def run(ref, app, report):
    rows = []
    with tempfile.TemporaryDirectory(dir=report.parent) as folder:
        for group, data, reject in cases():
            (Path(folder) / 'input').write_bytes(data)
            results = []
            for exe in (ref, app):
                p = subprocess.run(['jq', '-nc', '--slurpfile', 'x', 'input', '$x'],
                                   executable=exe, cwd=folder, input=b'', capture_output=True, timeout=5)
                results.append((p.returncode, p.stdout, p.stderr))
            a, b = results
            def rejected(r):
                return r[0] == 2 and not r[1] and bool(r[2])
            if not (rejected(a) if reject else a[0] == 0 and a[1] and not a[2]):
                raise ValueError((data, a))
            def compact(raw):
                return raw.hex() if len(raw) < 100 else 'sha256:' + sha256(raw).hexdigest()
            rows.append(dict(group=group, data=compact(data), codes=[a[0], b[0]], reject=reject,
                             stdout=[compact(r[1]) for r in results], exact=a == b,
                             match=rejected(b) if reject else a == b))
    if len(rows) != 169 or len({r["data"] for r in rows}) != 169:
        raise ValueError("unexpected jq escape inventory")
    report.write_text(json.dumps(rows, indent=2) + '\n')
    failures = [r for r in rows if not r["match"] or not r["exact"]]
    print('escape order', len(rows)-len(failures), '/', len(rows), 'rejections', sum(r['reject'] for r in rows))
    if failures:
        print('mismatch', Counter(r['group'] for r in failures), failures[0])
    return int(bool(failures))


if __name__ == '__main__':
    sys.exit(run(*(Path(f).resolve() for f in sys.argv[1:])))
