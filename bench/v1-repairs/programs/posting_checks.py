"""Compare valuation of virtual costs with the pinned ledger executable."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys


def journal(first="10 ABC (@) $150", second="4 ABC @ $160", final="170"):
    later = "" if not second else f"2024/02/01 More\n    Brokerage    {second}\n    Checking\n\n"
    quote = "" if not final else f"P 2024/03/01 ABC ${final}\n"
    return f"2024/01/01 First\n    Brokerage    {first}\n    Checking\n\n{later}{quote}"


def invoke(exe, source, flags):
    proc = subprocess.run([exe, "--args-only", "--columns=80", "-f", "-", "bal",
                           *flags.split(), "--now", "2024/04/01"],
                          input=source.encode(), capture_output=True, timeout=4)
    return proc.returncode, proc.stdout, proc.stderr


def virtual_cases():
    for timing in ("-H", "--immediate"):
        for name, source in (
                ("virtual", journal()), ("total", journal("10 ABC (@@) $1500")),
                ("fixed-virtual", journal("10 ABC {=$150} (@) $150")),
                ("fixed", journal("10 ABC {=$150} @ $150")),
                ("ordinary", journal("10 ABC")),
                ("backdated", journal() + "\n2024/01/25 Other\n    Brokerage    $9\n    Checking\n"),
                ("real", journal("10 ABC @ $150")), ("loss", journal(final="130")),
                ("short", journal("-10 ABC (@) $150")), ("no-final", journal(final="")),
                ("no-quote", journal(second="", final="")), ("one", journal(second="")),
                ("two-virtual", journal(second="4 ABC (@) $160")),
                ("other", journal(second="4 XYZ @ $8")),
                ("quoted", "P 2024/01/01 ABC $140\n" + journal()),
                ("intervening", "P 2024/01/15 ABC $130\n" + journal(second="4 XYZ @ $8")),
                ("third", journal() + "\n2024/02/15 More\n    Brokerage    1 ABC @ $110\n    Checking\n"),
                ("sale", journal(second="").replace("P 2024", "2024/02/01 Sale\n    Brokerage    -4 ABC {$150} @ $160\n    Checking    $640\n    Income:Gain\n\nP 2024"))):
            yield name, source, f"-V --unrealized {timing}"
        for mode in ("-V", "-V --no-revalued --unrealized", "-V --unrealized --invert",
                     "-X $ --unrealized", "-B -V --unrealized", "-V --unrealized Brokerage"):
            yield "option", journal(), f"{mode} {timing}"


def posting_cases():
    for first in ("10 ABC (@) $150", "10 ABC @ $150", "10 ABC {=$150} (@) $160",
                  "10 ABC {=$150} @ $160", "10 ABC", "10 ABC {$175} @ $160"):
        for flags in ("-I", "--price", "--immediate", "-V --unrealized -I", "-V --unrealized --price",
                      "-V --unrealized --immediate", "-V --unrealized -H"):
            yield "price", journal(first), flags
    # --end bounds selection. An explicit --now is still the display date.
    for final in ("170", "150"):
        for timing in ("-H", "--immediate"):
            for flags in (timing+" -O", "-O "+timing, timing+" --end 2024/02/01",
                          timing+" --end 2024/02/02", timing+" --end 2024/03/02"):
                yield "terminus", journal(final=final), "-V --unrealized "+flags
    for flags in ("-H --immediate", "--immediate -H", "-H --immediate -V", "-V --immediate -H"):
        yield "combined", journal(), flags+" --unrealized"
    for sold, price in ((4, 160), (2, 140), (10, 160)):
        source = f"""2024/01/01 Buy
    Assets:Broker    10 ABC @ $150
    Assets:Cash

2024/02/01 Sell
    Assets:Broker    -{sold} ABC {{$150}} @ ${price}
    Assets:Cash      ${sold*price}
    Income:Gain

P 2024/03/01 ABC $170
"""
        for mode in ("-V", "-X $"):
            for timing in ("--immediate", "-H", "--no-revalued", ""):
                yield "realized", source, f"{mode} --unrealized {timing}"
    same_day = """2024/01/01 Buy
    Broker    3 ABC @ $4
    Cash

P 2024/01/01 ABC $5
"""
    for mode in ("-H -V", "--historical", "-V", "--no-revalued -V", "-V --immediate", "-V -I"):
        yield "same-day", same_day, mode+" --unrealized"


def check(reference, candidate, out):
    rows = []
    seen = set()
    for label, source, flags in (*virtual_cases(), *posting_cases()):
        key = source, tuple(flags.split())
        if key in seen:
            continue
        seen.add(key)
        ref, actual = [invoke(exe, source, flags) for exe in (reference, candidate)]
        if ref[0] or ref[2] or not ref[1]:
            raise ValueError((label, flags, ref))
        if ref != actual:
            print(label, flags, ref, actual)
        rows.append(dict(group=label, flags=flags, source=sha256(source.encode()).hexdigest(),
                         expected=sha256(ref[1]).hexdigest(), match=ref == actual))
    out.write_text(json.dumps(rows, indent=2) + "\n")
    print('posting balances', sum(r['match'] for r in rows), '/', len(rows))
    return int(len(rows) != 138 or not all(r['match'] for r in rows))


if __name__ == "__main__":
    sys.exit(check(sys.argv[1], sys.argv[2], Path(sys.argv[3])))
