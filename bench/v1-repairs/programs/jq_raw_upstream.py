"""Replay bounded jq 1.7.1 shtest blocks with original assertions in private directories."""
import argparse
import hashlib
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile


SHA = {
    "jq-f-test.sh": "6da01606f606abb43cdbde4a70034d98aaae3d481ba44ab911bcd12da7f8d121",
    "shtest": "14ba53a7c56e6bb33697330489d4f01eeaae7bf91814f608887cf5692fd7f446",
    "yes-main-program.jq": "d285778fa35736a0b39236d942af6eade3a0124d32e467554993a48c2114b9d5",
    "no-main-program.jq": "cca36527b63a975b1436651bd226648522e80495daa2def13bd897657e70404f",
    "modules/data.json": "2792ffbd2efa54ed2c0d1fc2d49a15c2c78d66fc327de2c62e5d67517600b512",
    "torture/input0.json": "6cde61ff437ed25e744ee6dbe9074c3fc083ae695362f88f6588db51888190aa",
    "modules/test_bind_order.jq": "27e7416b8f1f50b56b40e062c3dadd143dda941ee3c5da87b2225a9c5bf6f0d1",
    "modules/test_bind_order0.jq": "48bbb068b4be846c573367ff0e6eb877d14bff744888942dd0466ce193b9c495",
    "modules/test_bind_order1.jq": "9080d347b1e59e17080169d424468c4e86311b3218c9fbad9a16b848797f8aa5",
    "modules/test_bind_order2.jq": "6ba3c7b667796643474ac6f4ec2cb2cd4af6221c3152ea03df9497319cc4153f",
    "modules/home1/.jq": "9af4419dd48334fece4fffd6e609fa959050dbcb4d0579e6df9d4b433d2dd435",
    "modules/home2/.jq/g.jq": "290ac9ccd65fbc3207f858afcb698b4c03214b6fa53584613f731257aeaed3cd",
}
# First and last source lines (inclusive), required jq invocations.
DIRECT = (
    (15, 15, 1), (32, 34, 2), (36, 104, 13), (106, 152, 6), (155, 166, 6),
    (169, 174, 1), (176, 183, 1), (185, 189, 2), (191, 196, 2), (198, 211, 2),
    (213, 219, 2), (221, 223, 1), (264, 266, 1), (268, 276, 4),
    (278, 286, 2), (288, 291, 1), (293, 307, 1), (309, 321, 4),
    (323, 334, 2), (372, 382, 2), (384, 423, 8), (425, 431, 1),
    (438, 455, 1), (540, 562, 1), (564, 567, 1), (585, 595, 2),
    (597, 600, 1), (602, 610, 2), (612, 615, 1),
)
HOST = ((353, 360, 1), (362, 365, 1), (367, 370, 1),
        (433, 436, 1), (457, 475, 1), (477, 503, 6), (505, 538, 4), (569, 583, 1))
# The shell may swallow a failed jq in pipelines, command substitutions and || true.
# Check every invocation against the reference independently of sh -e.
PROBE = """#!/bin/sh
if [ "$ADAPT" = yes ]; then
    set -- --host-home "$HOME" --host-colors "${JQ_COLORS-}" "$@"
    if [ -t 1 ] && [ -z "${NO_COLOR-}" ]; then
        set -- --host-tty "$@"
    fi
    if [ -n "${LC_ALL-}" ]; then
        names=$("$PYTHON" -IB -c '
from datetime import date
import json
import locale
locale.setlocale(locale.LC_TIME, "")
days = [date(2023, 1, i).strftime("%a") for i in range(1, 8)]
months = [date(2023, i, 1).strftime("%b") for i in range(1, 13)]
print(json.dumps(days + months))
') || exit 125
        set -- --host-locale "$names" "$@"
    fi
fi
"$APP" "$@"
status=$?
printf '%s\\n' "$status" >> calls || exit 125
exit "$status"
"""


def load(suite):
    files = {}
    for name, digest in SHA.items():
        data = (suite.parent/name).read_bytes()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f'unexpected jq fixture: {name}')
        files[name] = data
    return files


def run(app, files, script, adapt):
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as directory:
        base = Path(directory)
        for name, data in files.items():
            target = base/'tests'/name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
        (base/'block').write_bytes(script)
        (base/'tests/jq-f-test.sh').chmod(0o700)
        probe = base/'jq'
        probe.write_text(PROBE)
        probe.chmod(0o700)
        env = dict(PATH='/bin:/usr/bin', HOME=str(base), d='.', JQ='./jq -b',
                   APP=str(app), PYTHON=sys.executable, ADAPT='yes' if adapt else 'no',
                   msys='false', mingw='false', JQ_NO_B='./jq', JQTESTDIR='./tests', JQBASEDIR='.', mods='./tests/modules',
                   Q='', VALGRIND='', VG_EXIT0='')
        with subprocess.Popen(['/bin/sh', '-eu', 'block'], cwd=base, env=env,
                              stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, start_new_session=True) as proc:
            try:
                stdout, stderr = proc.communicate(timeout=10)
            except subprocess.TimeoutExpired:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.communicate()
                raise
        calls = base/'calls'
        codes = [int(c) for c in calls.read_text().splitlines()] if calls.exists() else []
        return proc.returncode, codes, stdout, stderr


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('suite', type=Path)
    parser.add_argument('reference', type=Path)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('--host', choices=('raw', 'adapted'), help='only HOME, JQ_COLORS, NO_COLOR and LC_ALL blocks')
    args = parser.parse_args()
    if args.suite.name != 'shtest':
        parser.error('expected tests/shtest')
    files = load(args.suite)
    lines = files['shtest'].splitlines(keepends=True)
    ref, app = args.reference.resolve(), args.candidate.resolve()
    print('suite', SHA['shtest'], 'fixtures', len(files)-1, 'mode', args.host or 'direct')
    for label, path in [('reference', ref), ('candidate', app)]:
        print(label, hashlib.sha256(path.read_bytes()).hexdigest())
    version = subprocess.check_output([ref, '--version'], timeout=5, env={'PATH': '/bin:/usr/bin'})
    print('version', version.decode().strip())
    if version.strip() != b'jq-1.7.1':
        raise ValueError(version)
    groups = HOST if args.host else DIRECT
    passed = skipped = 0
    calls = 0
    for first, last, count in groups:
        block = b''.join(lines[first-1:last])
        rc, codes, out, err = run(ref, files, block, False)
        if first == 569 and not rc and not codes and b'WARNING: Not testing localization' in out:
            print(f'{first}-{last}', 'SKIP no non-English UTF-8 locale')
            skipped += 1
            continue
        calls += len(codes)
        if rc or len(codes) != count or any(c >= 125 for c in codes):
            raise ValueError(('reference failed', first, last, rc, codes, out, err))
        rc, actual, out, err = run(app, files, block, args.host == 'adapted')
        # A missing executable, crash, or silently skipped block is never
        # evidence for an expected difference in host integration.
        if not actual or rc < 0 or rc >= 125 or any(c >= 125 for c in actual):
            raise ValueError(('candidate execution failed', first, last, rc, actual, out, err))
        ok = rc == 0 and actual == codes
        print(f'{first}-{last}', 'PASS' if ok else 'FAIL', 'reference', codes, 'candidate', actual)
        if not ok:
            print('shell', rc, 'stdout', out[:350], 'stderr', err[-350:])
        passed += ok
    print(f'passed {passed}/{len(groups)} groups, {skipped} skipped, {calls} reference invocations')
    return int(passed + skipped != len(groups))


if __name__ == '__main__':
    raise SystemExit(main())
