"""Separate missing-parent failures from intentional local no-truncate guards."""
import argparse
import json
import sys
from pathlib import Path

from awk_input_checks import invoke


def parents():
    for flag, path in (('-Escript','missing/f=1'), ('-fscript','./absent/sub/file')):
        for op in ('>', '>>'):
            for prior in ('', 'print "keep" > "out"; '):
                source = ('BEGIN { print "before"; '+prior+'print "new" '+op+
                          ' ARGV[1]; print "after" } END { print "end" }')
                yield [flag,path], source, {}, 1, b'before\n', (
                    'output redirection error: open '+path+': no such file or directory\n'
                ).encode(), ({'out':b'keep\n'} if prior else {})
            # A nonempty existing parent must not be mistaken for a missing directory.
            source = 'BEGIN { print "new" '+op+' ARGV[1]; print "after" }'
            yield [flag,'./out'], source, {'out':b'old\n'}, 0, b'after\n', b'', {
                'out': (b'old\n' if op == '>>' else b'')+b'new\n'
            }


def aborts():
    for failure, message in (
            ('getline t < ARGV[1]', "can't read from writer stream"),
            ('print 1/0', 'division by zero'), ('print 1%0', 'division by zero in mod'),
            ('x /= 0', 'division by zero'), ('x %= 0', 'division by zero in mod')):
        for op, files in (('>',{}), ('>',{'out':b'old\n'}), ('>>',{'out':b'old\n'})):
            source = ('BEGIN { print "before"; print "new" '+op+' ARGV[1]; '+failure+
                      '; print "after" } END { print "end" }')
            yield ['-Escript','out'], source, files, 1, b'before\n', (message+'\n').encode(), {
                'out': (b'old\n' if op == '>>' else b'')+b'new\n'
            }


# NotFound also covers a file in a parent position. The local abort
# must preserve the file if absence cannot be confirmed.
def occupied():
    for path in ('regular/file', 'regular/sub/file', 'pending/file', './pending/sub/file'):
        for op in ('>', '>>'):
            prior = 'print "p" > "pending"; ' if 'pending' in path else ''
            source = 'BEGIN { print "new" > "out"; '+prior+'print "x" '+op+' ARGV[1]; print 1/0 }'
            files = {'out': b'old', 'regular': b'file'}
            result = dict(files, out=b'new\n')
            if prior:
                result['pending'] = b'p\n'
            yield ['-Escript', path], source, files, 1, b'', (
                'output redirection error: open '+path+': not a directory\n'
            ).encode(), result


    for alias in ('dir/./pending', 'dir//pending'):
        for output, parent in ((alias, 'dir/pending'), ('dir/pending', alias)):
            for op in ('>', '>>'):
                path = parent+'/file'
                source = ('BEGIN { print "new" > "out"; print "p" > "'+output+
                          '"; print "x" '+op+' ARGV[1]; print 1/0 }')
                files = {'out': b'old', 'dir/seed': b''}
                result = {**files, 'out': b'new\n', 'dir/pending': b'p\n'}
                yield ['-Escript', path], source, files, 1, b'', (
                    'output redirection error: open '+path+': not a directory\n'
                ).encode(), result


def run(ref, app, report, group):
    rows = []
    for name, cases in (('parent', parents), ('abort', aborts), ('occupied', occupied)):
        if group not in (name,'all'):
            continue
        for args, source, files, code, out, err, result in cases():
            reference, candidate = [invoke(exe,args,source,files,b'',report.parent) for exe in (ref,app)]
            expected = dict(exit=code, stdout=out.hex(), stderr=err.hex(),
                            files={k:v.hex() for k,v in result.items()})
            if reference != expected:
                raise ValueError((source, args, reference, expected))
            initial = {k:v.hex() for k,v in files.items()}
            target = reference if name == 'parent' else dict(reference, files=initial)
            if name == 'occupied':
                target['stderr'] = b'division by zero\n'.hex()
            rows.append(dict(group=name, args=args, source=source, initial=initial,
                             reference=reference, candidate=candidate,
                             match=reference==candidate, contract=target==candidate))
        subset = [r for r in rows if r['group']==name]
        if len(subset) != {'parent':12, 'abort':15, 'occupied':16}[name]:
            raise ValueError(name)
        print(name, len(subset), 'upstream matches', sum(r['match'] for r in subset),
              'local contract', sum(r['contract'] for r in subset))
    report.write_text(json.dumps(rows, indent=2)+'\n')
    return int(any(not r['contract'] for r in rows))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ('ref','app','report'):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument('--group', choices=('all','parent','abort','occupied'), default='all')
    sys.exit(run(**vars(parser.parse_args())))
