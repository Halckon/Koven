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
def interrupted():
    # Looking past a redundant path component must not expand the set of
    # errors on which pending truncations are committed.
    for path in ('missing//file', 'missing/./file', 'missing/../file'):
        for op in ('>', '>>'):
            for files in ({}, {'out': b'old'}):
                source = ('BEGIN { print "new" > "out"; print "x" '+op+' ARGV[1]; '
                          'print "after"; close("out"); print 1/0 }')
                yield ['-Escript', path], source, files, 1, b'', (
                    'output redirection error: open '+path+': no such file or directory\n'
                ).encode(), {'out': b'new\n'}


def occupied():
    # Directory traversal must stop at a regular file before a later
    # separator, dot or dot-dot. A late close must remain unreachable.
    for path in ('regular/', 'regular//', 'dir/regular/', 'dir//regular//', 'missing/', 'missing/sub/'):
        for op in ('>', '>>'):
            source = ('BEGIN { print "x" '+op+' ARGV[1]; print "after"; '
                      'print "new" > "out"; close("out"); print 1/0 }')
            files = {'regular': b'file', 'dir/regular': b'file', 'out': b'old'}
            reason = 'not a directory' if 'regular' in path else 'no such file or directory'
            if sys.platform.startswith('linux') and path != 'missing/sub/':
                reason = 'is a directory'
            yield ['-Escript', path], source, files, 1, b'', (
                'output redirection error: open '+path+': '+reason+'\n'
            ).encode(), files

    for path in ('regular//file', 'regular/./file', 'regular/../file',
                 './regular/.//x', 'regular//sub//x', 'regular/sub/./x', 'regular/sub/../file'):
        for op in ('>', '>>'):
            source = ('BEGIN { print "x" '+op+' ARGV[1]; print "after"; '
                      'print "new" > "out"; close("out"); print 1/0 }')
            files = {'regular': b'file', 'out': b'old'}
            yield ['-Escript', path], source, files, 1, b'', (
                'output redirection error: open '+path+': not a directory\n'
            ).encode(), files

    for path in ('regular/file', 'regular/sub/file'):
        for op in ('>', '>>'):
            source = ('BEGIN { print "before"; print "x" '+op+
                      ' ARGV[1]; print "after" } END { print "end" }')
            files = {'regular': b'file'}
            yield ['-Escript', path], source, files, 1, b'before\n', (
                'output redirection error: open '+path+': not a directory\n'
            ).encode(), files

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

    # A pending namesake must not hide a confirmed file, even if it
    # appeared first. A late close would commit an unreachable overwrite.
    for pending in (False, True):
        for op in ('>', '>>'):
            files = {'out': b'old', 'dir/seed': b''}
            prior = 'print "p" > "dir/regular"; '
            if pending:
                prior += 'print "q" > "regular"; '
            else:
                files['regular'] = b'file'
            source = ('BEGIN { '+prior+'print "x" '+op+
                      ' ARGV[1]; print "after"; print "new" > "out"; close("out"); print 1/0 }')
            result = {**files, 'dir/regular': b'p\n'}
            if pending:
                result['regular'] = b'q\n'
            yield ['-Escript', 'regular/file'], source, files, 1, b'', (
                b'output redirection error: open regular/file: not a directory\n'
            ), result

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
    for name, cases in (('parent', parents), ('abort', aborts), ('occupied', occupied), ('interrupted', interrupted)):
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
            rows.append(dict(group=name, args=args, source=source, initial=initial,
                             reference=reference, candidate=candidate,
                             match=reference==candidate, contract=target==candidate))
        subset = [r for r in rows if r['group']==name]
        if len(subset) != {'parent':12, 'abort':15, 'occupied':50, 'interrupted':12}[name]:
            raise ValueError(name)
        print(name, len(subset), 'upstream matches', sum(r['match'] for r in subset),
              'local contract', sum(r['contract'] for r in subset))
    report.write_text(json.dumps(rows, indent=2)+'\n')
    return int(any(not r['contract'] for r in rows))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ('ref','app','report'):
        parser.add_argument(arg, type=lambda p: Path(p).resolve())
    parser.add_argument('--group', choices=('all','parent','abort','occupied','interrupted'), default='all')
    sys.exit(run(**vars(parser.parse_args())))
