"""Differential checks for omitted amounts, balance assignments and diagnostics."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

reference = Path("upstream/bin/ledger").resolve()
regress = Path("upstream/ledger/test/regress").resolve()
rows = []


def check(name, source, cmd=("bal",), code=0, *, exact=True, warning=False):
    def invoke(exe):
        file = str(source) if isinstance(source, Path) else "-"
        data = None if isinstance(source, Path) else source.encode()
        proc = subprocess.run([exe, "--args-only", "--columns=80", "-f", file, *cmd],
                              input=data, capture_output=True, timeout=5)
        return proc.returncode, proc.stdout, proc.stderr

    ref, result = invoke(reference), invoke(sys.argv[1])
    if ref[0] != code or bool(ref[2]) != (code != 0 or warning):
        raise ValueError((name, cmd, ref))
    match = ref == result
    if not exact:
        # The source excerpt and lot annotations on these errors still differ.
        match = ref[:2] == result[:2] and all(
            b"Transaction does not balance" in err and b"\x00" not in err
            for err in (ref[2], result[2]))
    if not match:
        raise ValueError((name, cmd, ref, result))
    rows.append(dict(name=name, command=cmd, status=code, match=match, exact=ref == result))


def tx(*legs):
    return "2025/01/01 Test\n" + "".join("    " + leg + "\n" for leg in legs)


def replay(folder):
    # Use a file so both versions include identical locations and excerpts,
    # and require exact diagnostics including the remainder and group.
    for account in ('A', '[A]'):
        source = folder / ('memo-' + account + '.dat')
        source.write_text(tx(account + '  $1', '(M)'))
        check('balance-first-' + account, source, code=1)
    for account in ('A', '(A)', '[A]'):
        check('unknown-pedantic-' + account, tx(account), ('bal', '--pedantic'), code=1)
        check('unknown-strict-' + account, tx(account), ('bal', '--strict'), warning=True)
        check('known-pedantic-' + account, 'account A\n\n' + tx(account), ('bal', '--pedantic'))
    title = folder / 'empty-payee.dat'
    title.write_text(tx())
    check('title-payee-pedantic', title, ('bal', '--pedantic', '--check-payees'), code=1)
    check('title-payee-strict', title, ('bal', '--strict', '--check-payees'), warning=True)
    check('title-payee-defined', 'payee Test\n\n' + tx(), ('bal', '--pedantic', '--check-payees'))
    check('account-before-memo', tx('A  $1', 'B', '(X)'), ('bal', '--pedantic'), code=1)
    empty = ('reg', '--empty')
    check('elided-3314', regress / '3314_elided.test', code=2)
    for i, legs in enumerate([('(Memo)  $1', 'A'), ('(Memo)  $0', '[A]'), ('A', 'B'), ('[A]', '[B]'), ('A  $1', 'B', '(Memo)')]):
        check('reject-' + str(i), tx(*legs), code=1)
    for i, legs in enumerate([('A  $1', 'B'), ('A', 'B  $1'), ('A', '[B]'), ('A',), ('[A]',), ('(Memo)',),
                             ('A  $0', 'B'), ('[A]  $0', '[B]'), ('A  $0', '[B]'), ('[A]  $0', 'B'), ('A  $1', 'B', '[C]'),
                             ('A  $1', 'B', '[C]  $-1', '[D]'), ('A  $1', 'B', '(Memo)  $2'), ('A  $1', 'B  $-1', '[C]'),
                             ('[A]  $1', '[B]  $-1', 'C'), ('(Memo)  $1',)]):
        check('valid-' + str(i), tx(*legs), empty)
    check('history-reverted', tx('A  $1', 'B', '[C]', '[D]') + '\n2025/01/02 Correct\n    A  $2 = $2\n    B\n', code=1)
    for cmd in (('reg', '--empty'), ('bal', '--real'), ('print',)):
        check('zero-3314', regress / '3314_zero.test', cmd)
    check('gains-3314', regress / '3314_lot_gains.test', ('reg', '--no-rounding', '--format', r'%(account)  %(quantity(amount))\n', 'Offset'))
    check('unbalanced', tx('A  $1', '[X]'), code=1, exact=False)
    check('manual-invalid', tx('[Stock]  3 FOO @ 4 EUR {$2}', '[Offset]  -12 EUR'), code=1, exact=False)
    for extra in [(), ('--generated',)]:
        check('print-assignment', tx('A  $1', 'B  = $2'), ('print', '--permissive', *extra))
        check('print-balanced-assignment', tx('A  $1', 'B  = $-1'), ('print', *extra))
    check('print-ordinary-elision', tx('A  $1', 'B  $-1'), ('print',))
    for name in ('3314_permissive', '2005'):
        check(name, regress / (name + '.test'), ('bal', '--permissive'))
        check(name + '-strict', regress / (name + '.test'), code=1)
    check('assignment-and-elision', regress / '2944.test', ('bal', '--permissive'))
    opts = ('reg', '--permissive', '--empty', '--format', r'%(account):%(quantity(amount))\n')
    for i, legs in enumerate([('[A]  $1', '[B]  =$2'), ('[A]  $1', '[B]  =$-1'), ('[A]  $1', '[B]  =$2', '[C]'),
                             ('[A]  $1', '[B]  =$2', '[C]  =$3'), ('A  $1', 'B  =$2', '[C]  $4', '[D]  =$5'),
                             ('A  $1', 'B  =$2', '[C]  $4', '[D]'), ('A  $1', 'B', '[C]  $4', '[D]  =$5'),
                             ('A  $1', 'B  =$0'), ('B  =$1',), ('A  $1', 'B  = $3', 'C  $-2'),
                             ('A  $1', 'B  =$2', '(Memo)  $3')]):
        check('relax-' + str(i), tx(*legs), opts)
    check('relax-history', tx('A  $1', 'B  =$2') + '\n2025/01/02 More\n    B  =$4\n    C\n', opts)
    check('relax-virtual-history', tx('[A]  $1', '[B]  =$2') + '\n2025/01/02 More\n    [B]  =$4\n    [C]\n', opts)
    check('explicit-invalid', tx('[A]  $1', '[B]  $2'), opts, code=1, exact=False)
    check('explicit-invalid-real', tx('A  $1', 'B  $2'), opts, code=1, exact=False)


with tempfile.TemporaryDirectory() as work:
    replay(Path(work))
Path(sys.argv[2]).write_text(json.dumps(rows, indent=2))
print("settlement", len(rows), "exact", sum(row["exact"] for row in rows))
