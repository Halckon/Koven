"""Replay grouped sibling isolation and account visibility against Ledger."""
from hashlib import sha256
import shlex
import json
from pathlib import Path
import subprocess
import sys

from window_cases import QUOTE, SINGLE

SOURCE = b'2023/10/01 One\n    A:Child    $1\n    B:Other\n'
BRANCH = SOURCE.replace(b'B:Other', b'A:Other')
DEEP = SOURCE.replace(b'A:Child', b'A:Middle:Child')
REPEATED = b'2023/10/01 One\n    A:Child    $1\n    B:Other    $2\n    A:Child   $3\n    C:End\n'


def visibility():
    for journal in (SOURCE, DEEP, BRANCH):
        for expr in ("amount>0", "amount", "total>0", "amount<0", "amount>2", "depth==2", "depth==1"):
            yield journal, ["bal", "--group-by", "account", "--group-by-cumulative", "--display", expr]
    for journal in (SOURCE, REPEATED):
        for mode in ("-r", "--related-all"):
            for option in ("--pivot payee", "--pivot account", "--pivot missing", "--pivot-only payee",
                           "--pivot-only account", "--pivot-only missing", "--payee account",
                           "--account payee", "--date date", "--account payee --pivot payee",
                           "--pivot-only missing --account payee"):
                yield journal, ["reg", "--group-by", "account", "--group-by-cumulative", mode, *option.split()]
    for mode in ("-r", "--related-all"):
        for option in ("--pivot payee", "--pivot-only payee", "--pivot account", "--pivot-only account"):
            for cmd in ("reg", "bal"):
                yield SOURCE, [cmd, "--group-by", "account", mode, *option.split(), "Child"]


    # Positional queries under --related-all are transaction-wide. Explicit
    # limits still choose individual source postings before --pivot-only.
    for control in ([], ["--pivot", "payee"], ["--pivot-only", "payee"], ["--pivot-only", "account"]):
        for filters in (["Child"], ["not", "Other"], ["--limit", "amount<0", "Child"], ["--limit", "amount>0"]):
            for cmd in ("reg", "bal"):
                yield SOURCE, [cmd, "--group-by", "account", "--group-by-cumulative", "--related-all", *control, *filters]

    # Account depth applies within a transaction, then sort its resulting
    # subtotals across each payee group, preserving the running balance.
    journal = b"""2024/01/01 One
    Expenses:Books    $1
    Expenses:Food     $5
    Assets:Cash

2024/01/02 Two
    Expenses:Books    $2
    Assets:Cash

2024/01/03 One
    Expenses:Food     $4
    Assets:Cash

2024/01/04 One
    Expenses:Books    1 EUR
    Assets:Cash
"""
    for depth in ("1","2"):
        for opts in ([], ["-S","amount"], ["-S","-amount"], ["--head","1"], ["--tail","1"]):
            for query in ([], ["Expenses"]):
                yield journal, ["reg","--group-by","payee","--group-by-cumulative","--depth",depth,*opts,*query]


def rewrites():
    journal = REPEATED + b"\n2023/10/05 Another\n    A:Child   $8\n    C:End\n"
    for relation in ("-r", "--related-all"):
        for rule in (["--payee-rewrite", "One=Two"], ["--account-rewrite", "Child=Changed"],
                     ["--payee-rewrite", "One=One"], ["--account-rewrite", "None=Changed"]):
            for extra in ([], ["--display","amount>0"], ["--tail","1"], ["--payee","payee"]):
                yield journal, ["reg","--group-by","account","--group-by-cumulative",relation,*rule,*extra]


def related():
    source = """2021/03/09 Market
    Z:Retail      $4.10
    A:Wallet     $-7.25  ; Payee: Card
    Z:Retail      $1.15
    B:Fees

2021/03/12 House
    B:Fees       $13.08
    A:Wallet

2021/03/21 New
    Z:Retail     -3 EUR
    C:Cash

"""


    for opts in ("-r", "--related-all", "-r Z", "-r B", "-r Z B", "-r --no-titles",
                 "-r -S payee", "-r -S -amount", "-r --head 1", "-r --tail 1",
                 "-r -X $", "-r -V", "-r --lots", "-r --invert", "-r --limit 'amount>0'"):
        yield source, "reg --group-by account --group-by-cumulative " + opts
    for opts in ("-r", "--related-all", "-r Z", "-r A", "-r B", "-r --no-titles"):
        yield source, "reg --group-by account " + opts
    for opts in ("-r", "--related-all", "-r Z", "-r A", "-r B"):
        yield source, "reg --group-by payee --group-by-cumulative " + opts
    for opts in ("", "-r", "--related-all", "-r --tail 1"):
        yield source, "reg --group-by account --group-by-cumulative " + opts + r" --format '%P %A %t %T %(payee_changed)\n'"
    for opts in ("-r", "--related-all", "-r Z"):
        yield source, "bal --group-by account --group-by-cumulative " + opts
    yield source, "reg --group-by payee -r"
    yield source, "reg -r A"
    yield source, "reg -S payee"
    # An entirely hidden group changes the cumulative balance but does
    # not print its heading or the separator of the next visible group.
    for opts in ("--display 'amount>0'", "--display 'amount<0'", "--display 'amount>999'",
                 "--display 'amount>0' --tail 1", "--display 'amount<0' --head 1",
                 "--group-title-format 'KEY=%(value)\\n'", "--payee-rewrite Market=Store",
                 "-X $ --no-titles", "--tail 2", "--format '%P %A %T\\n' -S payee"):
        yield source, "reg --group-by account --group-by-cumulative -r " + opts
    aliased = "payee Bank\n    alias Card\n\n" + source
    for opts in ("-r", "--related-all -S payee"):
        yield aliased, "reg --group-by account --group-by-cumulative " + opts
    for flags in ("--flat", "--no-titles"):
        yield source, "bal --group-by account --group-by-cumulative -r " + flags


def ordinary():
    for valuation in (["-V"], ["-X", "$"]):
        for extra in (["--display","amount>0"], [], ["--tail","1"], ["--display","amount>0","--tail","1"]):
            yield QUOTE, ["reg","--depth","2","Expenses",*valuation,*extra]
    for order in ("-date", "date", "account", "-account", "-amount", "amount"):
        for query in (["Expenses"], []):
            for option in ("--head","--tail"):
                yield SINGLE, ["reg","--depth","2","-S",order,option,"1",*query]


def grouped():
    for valuation in (["-V"], ["-X", "$"]):
        for extra in ([], ["--display","amount>0"], ["--tail","1"]):
            yield QUOTE, ["reg","--group-by","payee","--group-by-cumulative","Expenses",*valuation,*extra]


def depth_windows():
    for journal,args in ordinary():
        yield journal, ["reg","--group-by","payee","--group-by-cumulative",*args[1:]]
    for selector in ("account","payee"):
        for option in (["-V"], ["-X","$"]):
            for group in ([],["--group-by-cumulative"]):
                if selector == "payee" and group:
                    continue
                for display in ([],["--display","amount>0"]):
                    yield QUOTE, ["reg","--group-by",selector,*group,"Expenses",*option,*display]


def depth_subtotals():
    journal = REPEATED + b"\n" + REPEATED.replace(b"10/01", b"10/03")
    for cumulative in ([], ["--group-by-cumulative"]):
        base = ["reg", "--group-by", "payee", *cumulative]
        for depth in ("1", "2"):
            for order in ("account", "-account", "amount", "-amount", "-date", "account,-date"):
                for window in ([], ["--head", "1"], ["--tail", "1"]):
                    yield journal, [*base, "--depth", depth, "-S", order, *window]
        # Transfers create one transaction per posting. A later equal
        # account must not reuse a subtotal from the preceding transfer.
        for transfer in (["--payee", "payee"], ["--account", "payee"], ["--date", "date"]):
            for window in ([], ["--tail", "1"]):
                yield REPEATED, [*base, "--depth", "2", *transfer, *window]
        for price in (["-V"], ["-X", "$"]):
            for flags in ([], ["--display", "amount>0"], ["--tail", "1"]):
                yield QUOTE, [*base, "--depth", "1", "Expenses", *price, *flags]


def cases():
    yield from depth_subtotals()
    yield from ordinary()
    yield from grouped()
    yield from depth_windows()
    yield from visibility()
    yield from rewrites()
    for source, command in related():
        yield source.encode(), shlex.split(command)


def execute(exe, journal, args):
    p = subprocess.run([exe, "--args-only", "--columns=80", "-f", "-", *args], input=journal,
                       capture_output=True, timeout=5)
    return p.returncode, p.stdout, p.stderr


def check(reference, candidate, output):
    rows = []
    for journal, args in cases():
        expected, actual = [execute(exe, journal, args) for exe in (reference, candidate)]
        if expected[0] or expected[2]:
            raise ValueError((journal, args, expected))
        if expected != actual:
            print(journal, args, expected, actual)
        rows.append(dict(source=sha256(journal).hexdigest(), args=args, stdout=sha256(expected[1]).hexdigest(),
                         actual_stdout=sha256(actual[1]).hexdigest(), actual_stderr=sha256(actual[2]).hexdigest(),
                         status=actual[0], match=expected == actual))
    if len(rows) != 393 or len({(r["source"], tuple(r["args"])) for r in rows}) != 393:
        raise ValueError("incomplete or duplicate cases")
    print(sum(row["match"] for row in rows), "/", len(rows))
    output.write_text(json.dumps(rows,indent=2)+"\n")
    return int(not all(r["match"] for r in rows))


if __name__ == "__main__":
    sys.exit(check(sys.argv[1],sys.argv[2],Path(sys.argv[3])))
