"""Pin jq's named-file diagnostics, including UTF-8 byte columns."""
from pathlib import Path
from hashlib import sha256
import json
import subprocess
import sys
import tempfile

from jq_file_errors import cases as rejected


def cases():
    for opts, data in rejected():
        yield "original", opts, "broken", data
    for option in ("--rawfile", "--slurpfile", "--arg", "--argjson"):
        yield "missing", [option], "bad", b""
    for value in (b'1true', b'1-3', b'true1', b'1.2.3', b'null0', b'1e2false', b'invalid'):
        for start,end in ((b'',b''),(b'"\xff" ',b''),(b'1\n',b' '),('"雪" '.encode(),b'\n')):
            yield "atom", ["--slurpfile", "arg", "test file"], "test file", start+value+end
    for item in (b'"\\x"',b'"\\u1"',b'"\\u00xz"',b'"\\uD800"',b'"\\uD800\\u12ab"',b'"unterminated',b'[1',b'{"k":'):
        for prefix in (b'\xef\xbb\xbf',b'1\n', '"雪🌲" '.encode()):
            yield "location", ["--slurpfile","json","bad"], "bad", prefix+item


def check(ref, app, out):
    rows = []
    with tempfile.TemporaryDirectory() as t:
        for group, opts, path, data in cases():
            (Path(t)/path).write_bytes(data)
            results = []
            for exe in (ref, app):
                proc = subprocess.run(['jq', '-nc', '42', *opts], executable=exe, cwd=t,
                                      input=b'', capture_output=True, timeout=5)
                results.append((proc.returncode, proc.stdout, proc.stderr))
            expected, actual = results
            if expected[0] != 2 or expected[1] or not expected[2]:
                raise ValueError((opts, data, expected))
            if expected != actual:
                print(opts, data, expected, actual)
            rows.append(dict(group=group, args=opts, source=data.hex(), codes=[r[0] for r in results],
                             errors=[sha256(r[2]).hexdigest() for r in results], match=expected == actual))
    if len(rows) != 71 or len({(tuple(r['args']), r['source']) for r in rows}) != 71:
        raise ValueError("incomplete diagnostic cases")
    out.write_text(json.dumps(rows,indent=2)+'\n')
    print('diagnostic',sum(r['match'] for r in rows),'/',len(rows))
    return int(not all(r['match'] for r in rows))


if __name__ == '__main__':
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
