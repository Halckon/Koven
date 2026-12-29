"""Compare native argv[0] handling using the SPEC-1539 jq_atom_checks.json corpus.

Usage: python3 -B jq_program_name.py REF APP ATOMS_JSON REPORT_JSON
Use subprocess executable= to set argv[0] independently of the binary path.
"""
from hashlib import sha256
import json
from pathlib import Path
import platform
import subprocess
import sys
from tempfile import TemporaryDirectory


CORPUS = 'd34cb7cd5f4c55874d549c8f12110b8a7de557e836f077585e9bdf15787e3332'
NAMES = ('jq', '/opt/probe/bin/jq', 'alias-jq')
OPTIONS = ['-nc', '--slurpfile', 'x', 'input', '$x']


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def run(binary, name, work):
    p = subprocess.run([name, *OPTIONS], executable=binary, input=b'', cwd=work,
                       capture_output=True, timeout=5)
    return p.returncode, p.stdout, p.stderr


def check(ref, app, corpus, report):
    if digest(corpus) != CORPUS:
        raise ValueError('expected the original 24-case SPEC-1539 receipt')
    identities = dict(reference=digest(ref), candidate=digest(app))
    if identities['reference'] == identities['candidate']:
        raise ValueError('reference and candidate binaries must differ')
    results = []
    with TemporaryDirectory(dir=report.parent) as work:
        for atom in json.loads(corpus.read_bytes()):
            (Path(work) / 'input').write_bytes(bytes.fromhex(atom['input']))
            rejected = atom['rejected']
            for name in NAMES:
                a = run(ref, name, work)
                b = run(app, name, work)
                if (a[:2] != b[:2] or [a[0], b[0]] != atom['statuses'] or
                        sha256(a[1]).hexdigest() != atom['stdout'][0]):
                    raise ValueError(('exit or stdout', atom['input'], name, a, b))
                prefix = (name + ': ').encode() if rejected else b''
                if not a[2].startswith(prefix):
                    raise ValueError(('reference argv[0] not preserved', name, a))
                body = a[2][len(prefix):]
                named = (b'jq: ' if rejected else b'') + body
                if sha256(named).hexdigest() != atom['named_stderr']:
                    raise ValueError(('reference diagnostic changed', name, a))
                # A repaired binary may echo argv[0]. Only the known literal jq
                # prefix is accepted otherwise, always with the complete body.
                if b[2] not in (a[2], named):
                    raise ValueError(('candidate prefix or body', name, a, b))
                results.append(dict(input=atom['input'], argv0=name, status=a[0],
                                    stdout=sha256(a[1]).hexdigest(),
                                    reference_stderr=a[2].decode(), candidate_stderr=b[2].decode(),
                                    exact=a == b))
    if identities != dict(reference=digest(ref), candidate=digest(app)):
        raise ValueError('executable changed during replay')
    summary = {}
    for name in NAMES:
        group = [row for row in results if row['argv0'] == name]
        summary[name] = dict(total=len(group), rejected=sum(row['status'] == 2 for row in group),
                             exact=sum(row['exact'] for row in group),
                             prefix_only=sum(not row['exact'] for row in group))
    record = dict(system=platform.system(), machine=platform.machine(), binaries=identities,
                  corpus=CORPUS, driver=digest(Path(__file__)), options=OPTIONS,
                  summary=summary, rows=results)
    with report.open('x') as out:
        json.dump(record, out, indent=2, ensure_ascii=False)
        out.write('\n')
    print(summary)


if __name__ == '__main__':
    check(*(Path(arg).resolve() for arg in sys.argv[1:]))
