"""Only top-level JSON atoms require separators between adjacent values."""
from pathlib import Path
import json
import subprocess
import sys
import tempfile
from hashlib import sha256


def check(ref, app, report):
    rows = []
    with tempfile.TemporaryDirectory() as td:
        for prefix in (b'', b'"\xff" '):
            for suffix in (b'1true', b'1-3', b'true1', b'1.2.3', b'null0', b'1e2false',
                           b'1[]true{}"a"1', b'1"str"true', b'1 true', b'0\r\n3', b'[]{}null', b'["x"]3.4'):
                data = prefix + suffix
                (Path(td) / "input").write_bytes(data)
                results = []
                for binary in (ref, app):
                    p = subprocess.run([binary, '-nc', '--slurpfile', 'x', 'input', '$x'],
                                       input=b'', cwd=td, capture_output=True, timeout=5)
                    results.append((p.returncode, p.stdout, p.stderr))
                a, b = results
                rejected = a[0] == 2 and not a[1] and bool(a[2])
                if not rejected and (a[0] or not a[1] or a[2]):
                    raise ValueError((data, a))
                match = (b[0] == 2 and not b[1] and bool(b[2])) if rejected else a == b
                # Keep the absolute argv[0] comparison above. With equal
                # program names the diagnostics must also match exactly.
                same_name = []
                for exe in (ref, app):
                    proc = subprocess.run(["jq", "-nc", "--slurpfile", "x", "input", "$x"],
                                          executable=exe, input=b"", cwd=td, capture_output=True, timeout=5)
                    same_name.append((proc.returncode, proc.stdout, proc.stderr))
                if same_name[0][:2] != a[:2] or same_name[0] != same_name[1]:
                    raise ValueError((data, same_name))
                rows.append(dict(named_stderr=sha256(same_name[0][2]).hexdigest(), input=data.hex(), statuses=[a[0], b[0]], rejected=rejected,
                                 stdout=[sha256(r[1]).hexdigest() for r in results], match=match, exact=a == b))
    if len(rows) != 24 or sum(r['rejected'] for r in rows) != 12:
        raise ValueError('unexpected boundary inventory')
    report.write_text(json.dumps(rows, indent=2)+'\n')
    print('JSON boundaries', sum(r['match'] for r in rows), '/', len(rows))
    return int(not all(r['match'] for r in rows))


if __name__ == '__main__':
    sys.exit(check(*(Path(f).resolve() for f in sys.argv[1:])))
