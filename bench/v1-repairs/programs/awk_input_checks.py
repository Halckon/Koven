"""Compare GoAWK CLI status, streams and the entire sandbox for each invocation."""
from pathlib import Path
import json, subprocess, sys, tempfile

GET = 'BEGIN { print (getline a), a }'
WRITE = 'BEGIN { print "note" > ARGV[1] } {print $0}'


def cases():
    for args in (['-f','missing','-E'], ['-fmissing','-E'], ['-f','missing','-f'],
                 ['-f','missing','-Escript'], ['-f','script','-E','missing']):
        yield args, WRITE, {}, b'', 1
    for flags, name in ((['-E','script'],'file=1'), (['-Escript'],'file=1'), (['-f','script'],'file')):
        args = [*flags, name]
        old = {name:b'prior\n'}
        yield args, GET, {}, b'', 0
        yield args, GET, old, b'', 0
        yield args, 'BEGIN { a="old"; print (getline a), a; print (getline a), a, FILENAME, FNR, NR }', {}, b'stdin\n', 0
        yield args, 'BEGIN { $0="old"; print (getline), $0 } {print $0}', {}, b'stdin\n', 0
        yield [*args,'ok'], 'BEGIN { print (getline a), a } {print $0, FILENAME, FNR, NR}', {'ok':b'next\n'}, b'', 0
        yield [*flags,'ok',name], '{ print $0; print (getline a), a, FILENAME, FNR, NR }', {'ok':b'first\n'}, b'no\n', 0
        yield args, '{print "unexpected"} END { print "end" }', {}, b'', 1
        yield args, 'BEGIN { print "other" > "out" } { print $0 }', {}, b'', 1
        yield args, 'BEGIN { print "no read" }', {}, b'', 0
        for files in ({}, old):
            yield args, WRITE, files, b'', 0
            yield args, WRITE.replace(' > ', ' >> '), files, b'', 0
            yield args, 'BEGIN { print "note" > ARGV[1]; print (getline a), a, FILENAME }', files, b'', 0
            yield args, 'BEGIN { print "note" > ARGV[1]; print "second" > ARGV[1] } {print $0}', files, b'', 0
            for flush in ('fflush(ARGV[1])', 'fflush()', 'close(ARGV[1])'):
                yield args, 'BEGIN { print "note" > ARGV[1]; print '+flush+'; print "after" > ARGV[1] } {print $0}', files, b'', 0
    yield ['-Escript','file=1'], 'BEGIN { print "note" > "./file=1" } {print $0}', {}, b'', 0
    yield ['-Escript','unused'], 'BEGIN { ARGV[1]="x=1"; print "note" > ARGV[1] } {print $0}', {'unused':b'keep'}, b'', 0


    yield from streams()
    for args, source, status in directories():
        yield args, source, {'ok': b'first\n', 'tail': b'last\n'}, STDIN, status


READ = 'BEGIN { print (getline t), FILENAME, NR, FNR; print (getline t), t, FILENAME, NR, FNR }'
LOOP = '{ print $0, FILENAME, NR, FNR } END { print "end" }'
STDIN = b'stdin\n'


def directories():
    for flags in (['-Escript'], ['-f','script']):
        for names in (['.'], ['./','ok'], ['ok','.'], ['missing','.'], ['missing'], ['missing','ok']):
            yield [*flags,*names], READ, 0
        for names in (['.'], ['ok','.'], ['.','ok'], ['missing']):
            yield [*flags,*names], LOOP, 1
        yield [*flags,'.','ok'], 'BEGIN { print (getline t), FILENAME; print "note" > "out" } '+LOOP, 1
        yield [*flags,'ok','.','tail'], '{ print $0, FILENAME; if (NR==1) { print (getline t), FILENAME, FNR; nextfile } }', 0
        yield [*flags,'.'], 'BEGIN { $0="old"; print (getline), FILENAME, $0; print (getline), FILENAME, $0 }', 0
        yield [*flags,'missing'], 'BEGIN { print (getline t), FILENAME } '+LOOP, 0


def streams():
    """Yield (argv, AWK source, initial files, stdin bytes, reference status)."""
    main = 'BEGIN { RT="old"; RS=":"; print (getline t), "[" RT "]", FILENAME, NR, FNR }'
    redirect = 'BEGIN {print (getline t < ARGV[1]),close(ARGV[1])}'
    repeated = ('BEGIN { t="old"; RT="orig"; RS=":"; print (getline t < ARGV[1]), t, "[" RT "]"; '
                'print (getline t < ARGV[1]), t, FILENAME, NR, FNR, close(ARGV[1]), close(ARGV[1]); '
                'print (getline t < ARGV[1]), close(ARGV[1]) }')
    for flag in ('-Escript','-fscript'):
        for path, files in (('.',{}), ('missing',{}), ('empty',{'empty':b''})):
            yield [flag,path], main, files, b'stdin\n', 0
            yield [flag,path], redirect, files, b'stdin\n', 0
            yield [flag,path], repeated, files, b'stdin\n', 0
        for rs in ('','x+'):
            yield [flag,'.'], main.replace('RS=":"',f'RS="{rs}"'), {}, b'stdin\n', 0
        yield [flag,'.'], 'BEGIN { RS=":"; print (getline t), RT; RS=";"; print (getline t), RT }', {}, b'stdin\n', 0
        yield [flag,'.'], 'BEGIN { print (getline t < ARGV[1]); print "no" > ARGV[1] }', {}, b'', 1
        yield [flag,'.'], 'BEGIN { RT="a"; RS=":"; print (getline t),RT; RT="b"; print (getline t < ARGV[1]),RT,close(ARGV[1]); print (getline t),RT }', {}, b'', 0
        yield [flag,'ordinary'], 'BEGIN { RS=":"; print (getline t), t; RT="old"; print (getline t), RT }', {'ordinary':b'first:'}, b'', 0
        yield [flag,'ordinary'], redirect, {'ordinary':b'first\n'}, b'', 0
        for rs in (':','x+'):
            source = ('BEGIN { RT="old"; RS="'+rs+'"; print (getline t < ARGV[1]), RT, close(ARGV[1]); '
                      'print (getline t < ARGV[2]), t, RT, close(ARGV[2]) }')
            yield [flag,'.','ordinary'], source, {'ordinary':b'first:secondxx'}, b'', 0
        path = 'x=1' if flag=='-Escript' else 'out'
        for mode in ('-ocsv','-otsv'):
            yield ['-Ncrlf',mode,flag,path], r'BEGIN { print "a\rb","c\r\nd","e\nf" > ARGV[1] }', {}, b'', 0
            yield ['-Nraw',mode,flag,path], r'BEGIN { print "a\rb","c\r\nd","e\nf" > ARGV[1] }', {}, b'', 0
        for source in (
            r'BEGIN { print "a\r" > ARGV[1] }',
            r'BEGIN { OFS="\n"; print "a\r","b" > ARGV[1] }',
            r'BEGIN { OFS="\r"; print "a","\nb" > ARGV[1] }',
            r'BEGIN { $0="x\r"; print > ARGV[1] }',
            r'BEGIN { ORS="\r\n"; print "a\r" > ARGV[1] }',
            r'BEGIN { $1="x\n"; print length($0), $0 > ARGV[1] }',
        ):
            yield ['-Ncrlf',flag,path], source, {}, b'', 0
        for mode in ('-Ncrlf','-Nraw','-Nsmart'):
            args = [mode,flag,path]
            yield args, 'BEGIN { print "a" > ARGV[1] }', {}, b'', 0
            yield args, 'BEGIN { printf "a\\nb\\n" >> ARGV[1] }', {}, b'', 0
            yield args, 'BEGIN { print "a" > ARGV[1]; fflush(ARGV[1]) } { print $0 }', {}, b'', 0
            yield args, 'BEGIN { printf "a\\r\\nb\\n" >> ARGV[1]; print "c" >> ARGV[1] }', {path:b'prior\nlast\r\n'}, b'', 0
            yield args, 'BEGIN { print "a" > ARGV[1]; print close(ARGV[1]); printf "\\nb" >> ARGV[1] }', {path:b'old\n'}, b'', 0
            yield args, 'BEGIN { print "a" >> ARGV[1]; print fflush(); print "b" >> ARGV[1] }', {path:b'prior\n'}, b'', 0
            yield args, 'BEGIN { printf "\\nx" >> ARGV[1]; printf "\\n" >> ARGV[1] }', {path:b'prior\r'}, b'', 0
            yield args, 'BEGIN { print "first" > ARGV[1]; print "second" > ARGV[1] } { print $0 }', {path:b'old\n'}, b'', 0


def invoke(exe, args, source, files, data, root):
    with tempfile.TemporaryDirectory(dir=root) as td:
        work = Path(td)
        (work/'script').write_text(source)
        folders = {(work/name).parent for name in files if '/' in name}
        for folder in folders:
            folder.mkdir(exist_ok=True)
        for name,content in files.items():
            (work/name).write_bytes(content)
        p = subprocess.run([exe,*args], cwd=work, input=data, capture_output=True, timeout=4)
        if p.returncode < 0 or (work/'script').read_text() != source:
            raise ValueError((args, source, p))
        state = {str(f.relative_to(work)): f.read_bytes().hex() for f in sorted(work.rglob('*'))
                 if f != work/'script' and f not in folders}
        return dict(exit=p.returncode, stdout=p.stdout.hex(), stderr=p.stderr.hex(), files=state)


def run(ref, app, report):
    rows = []
    for args, source, files, data, status in cases():
        expected, actual = [invoke(exe,args,source,files,data,report.parent) for exe in (ref,app)]
        if expected['exit'] != status or bool(expected['stderr']) != bool(status):
            raise ValueError((args, source, expected))
        rows.append(dict(args=args, source=source, initial={k:v.hex() for k,v in files.items()},
                         stdin=data.hex(), reference=expected, candidate=actual, match=expected==actual))
    if len(rows) != 208 or len({(tuple(r["args"]), r["source"], tuple(r["initial"].items()), r["stdin"]) for r in rows}) != 208:
        raise ValueError(len(rows))
    report.write_text(json.dumps(rows,indent=2)+'\n')
    passed = sum(r['match'] for r in rows)
    print('I/O checks', passed, '/', len(rows))
    return int(passed != len(rows))


if __name__ == '__main__':
    sys.exit(run(*(Path(x).resolve() for x in sys.argv[1:])))
