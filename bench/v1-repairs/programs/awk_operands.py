"""Check GoAWK -E stops option parsing and preserves literal ARGV entries at input time."""
from pathlib import Path
from hashlib import sha256
import json, subprocess, sys, tempfile

FILES = {
    'rows': '{ print FILENAME, FNR, NR, x, $1, $2 }',
    'show': 'BEGIN { print ARGC, x; for(i=1;i<ARGC;i++) print i, ARGV[i] }',
    'prefix': 'BEGIN { print "first", x }',
    'mutate': 'BEGIN { ARGV[1]="x=file"; delete ARGV[2] }\n{ print x, FILENAME, $0 }',
    'get': 'BEGIN { if ((getline row)>0) print x, FILENAME, row }',
    'x=file': 'one,1\ntwo,2\n',
    '-v': 'v\n',
    '-F:': 'field\n',
    '--': 'dash\n',
    'data': 'other,3\n',
    '-E': 'literal\n',
}


def cases():
    for execution in (['-E','rows'], ['-Erows']):
        for names in (['x=file'], ['-v','x=file','--','-F:','-E'], ['data','x=file','-'], ['','x=file'], []):
            yield ['-F,','-vx=before',*execution,*names], b'stdin,4\n', 0
        for name in ('missing','x=not found','x=a"b','x=tab\t\\','x=bad\nrow'):
            yield [*execution,name], b'', 1
    for tail in (['-E','--','-v','x=zero'], ['-c','-Ncrlf','-H','--csv'], ['--relay-dir','--bytes-to','--','-']):
        yield ['-vx=pre','-Eshow',*tail], b'', 0
    for flag in ('-E','-f'):
        yield ['-vx=kept',flag,'mutate','unused','missing'], b'fallback\n', 0
        yield ['-vx=kept',flag,'get','x=file'], b'fallback\n', 0
        yield ['-vx=kept',flag,'rows','--','x=file','data'], b'', 0
        yield [flag,'rows','data','missing'], b'', 1
        yield [flag,'absent.awk'], b'', 1
        yield [flag], b'', 1
    yield ['-f','prefix','-vx=ok','-Erows','x=file'], b'', 0
    yield ['-E-','x=file'], FILES['rows'].encode(), 0
    yield ['-E','-','-v','--'], FILES['show'].encode(), 0
    yield ['-Erows','-'], b'abc\n', 0


def run(ref, app, report):
    rows = []
    with tempfile.TemporaryDirectory(dir=report.parent) as folder:
        for name,data in FILES.items():
            (Path(folder)/name).write_text(data)
        for args, data, expected in cases():
            outcomes = []
            for exe in (ref,app):
                p = subprocess.run([exe,*args], input=data, cwd=folder, capture_output=True,timeout=4)
                if p.returncode < 0 or (exe == ref and (p.returncode != expected or bool(p.stderr) != bool(expected))):
                    raise ValueError((args, exe, p.returncode, p.stderr))
                outcomes.append([p.returncode,p.stdout.hex(),p.stderr.hex()])
            rows.append(dict(args=args, stdin=sha256(data).hexdigest(), results=outcomes, match=outcomes[0]==outcomes[1]))
    if len(rows) != 39 or len({tuple(r['args']) for r in rows}) != 39:
        raise ValueError("unexpected operand inventory")
    report.write_text(json.dumps(rows,indent=2)+'\n')
    failed=[r for r in rows if not r['match']]
    print('operand checks',len(rows)-len(failed),'/',len(rows))
    return int(bool(failed))


if __name__ == '__main__':
    sys.exit(run(*(Path(x).resolve() for x in sys.argv[1:])))
