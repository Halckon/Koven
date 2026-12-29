"""File read limits must abort before an AWK fallback can destroy the input."""
from pathlib import Path
from awk_input_checks import invoke
from hashlib import sha256
import json, subprocess, sys, tempfile

SIZE = 67108865
FIRST = b'one\ntwo\n'
FALLBACK = 'BEGIN { if ((getline t)<0) print "fallback" > ARGV[1] }'
RETRY = 'BEGIN { print (getline t); print (getline t), t }'


def snapshot(path):
    size = path.stat().st_size
    with path.open('rb') as f:
        digest = sha256()
        while block := f.read(1 << 20):
            digest.update(block)
    return dict(size=size, sha256=digest.hexdigest())


def trial(exe, args, source, root):
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        work = Path(tmp)
        (work/'script').write_text(source)
        (work/'tail').write_text('next\n')
        if args[1]=='large':
            path = work/'large'
            with path.open('wb') as f:
                f.write(FIRST)
                f.truncate(SIZE)
            before = snapshot(path)
        else:
            (work/'loop').symlink_to('loop')
            before = None
        p = subprocess.run([exe,*args],input=b'stdin\n',capture_output=True,cwd=work,timeout=8)
        after = snapshot(path) if before else None
        if p.returncode < 0:
            raise ValueError((exe,args,p))
        return dict(exit=p.returncode,stdout=p.stdout.hex(),stderr=p.stderr.hex(),before=before,after=after)


def run(ref, app, report):
    rows = []
    redirected = FALLBACK.replace('getline t', 'getline t < ARGV[1]')
    for flag in ('-fscript', '-Escript'):
        for source, name, extra in ((FALLBACK, 'large', []), (redirected, 'large', []),
                                    (RETRY, 'large', []), (RETRY, 'loop', []), (RETRY, 'loop', ['tail'])):
            args = [flag, name, *extra]
            reference = trial(ref, args, source, report.parent) if source != RETRY else None
            if reference and (reference['exit'] or reference['stdout'] or reference['stderr']
                              or reference['before'] != reference['after']):
                raise ValueError(reference)
            actual = trial(app, args, source, report.parent)
            message = b'file is larger than maxBytes\n' if name == 'large' else b'file operation failed\n'
            protected = (actual['exit'] == 1 and not actual['stdout'] and actual['stderr'] == message.hex()
                         and actual['before'] == actual['after'])
            rows.append(dict(args=args, source=source, reference=reference, candidate=actual, protected=protected))

    # Existing immediate aborts must not introduce any additional truncation.
    # GoAWK flushes these streams on error, so this is a local guard only.
    for path in ('file=1', 'ordinary'):
        for initial in ({}, {path:b'prior\n'}):
            for abort, code in (('print 1/0',1), ('print (getline x < ARGV[1])',1)):
                source = 'BEGIN { print "pending" > ARGV[1]; '+abort+' }'
                outcome = invoke(app,['-Escript', path],source,initial,b'',report.parent)
                expected = {k:v.hex() for k,v in initial.items()}
                rows.append(dict(source=source,path=path,initial=expected,actual=outcome,
                                    protected=outcome['exit']==code and outcome['files']==expected))
    if len(rows) != 18:
        raise ValueError("missing local file protection cases")
    report.write_text(json.dumps(rows, indent=2)+'\n')
    print('local protections', sum(row['protected'] for row in rows), '/', len(rows))
    return int(not all(row['protected'] for row in rows))


if __name__ == '__main__':
    sys.exit(run(*(Path(x).resolve() for x in sys.argv[1:])))
