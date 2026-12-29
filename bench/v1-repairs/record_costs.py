"""Run two serial CLI batches in a fresh child folder, checking every invocation."""
from contextlib import nullcontext
from pathlib import Path
from hashlib import sha256
import json
import os
import platform
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / 'scripts'))
from bench_run import invoke, linux_launcher, schedule, sha256_file
from bench_compare import statistics, noise_rules, MIN_ROUNDS


# Each block of six rounds runs every permutation, including a rotating middle slot.
THREE_ROUNDS = ((MIN_ROUNDS + 5) // 6) * 6


def three_way(cases, sides):
    if len(sides) != 3:
        raise ValueError("three variants required")
    for turn, key, index in schedule(list(cases), list(range(3)), THREE_ROUNDS):
        yield turn, key, sides[(index + max(0, (turn-1)//2)) % 3]


def run_metrics(rows):
    """Keep CPU, wall and resident memory distinct. Reject missing or repeated rounds."""
    measured = [r for r in rows if r["turn"]]
    if [r["turn"] for r in measured] != list(range(1, THREE_ROUNDS+1)):
        raise ValueError("round inventory")
    metrics = {}
    for metric in ("wall_ms", "cpu_ms", "peak_rss_kib"):
        result = statistics([r[metric] for r in measured])
        metrics[metric] = dict(**result, noise=noise_rules("run_"+metric, result))
    return metrics


def stream_cases():
    from tsort_graph_checks import graphs

    inputs = dict(graphs())
    for name in ("dag", "repeat"):
        yield "tsort-"+name, "tsort", [], inputs[name]
    yield "tsort-self", "tsort", [], b"node node\n"*49152
    # Use four distinct counts so Go's unspecified tie order cannot affect timing.
    for name, words in (("ascii", [b"Graph", b"ITEM", b"slow", b"green"]),
                        ("mixed", ["小山".encode(), "ÉTÉ".encode(), b"\xff", b"fox"])):
        block = b" ".join(w for n, w in enumerate(words, 1) for _ in range(n)) + b"\n"
        yield "count-"+name, "countwords", [], block*4096


def posix_cases():
    yield 'cat-text', 'cat', ['text'], b'hello\r\n\0' * 524288
    yield 'cat-utf8', 'cat', ['utf8'], '汉字!\n'.encode() * 524288
    rows = b''.join(b'sku-%04d Item-%04d\n' % ((i * 4051) % 8192, i) for i in range(8192))
    yield 'sort-text', 'sort', ['rows.txt'], rows
    numeric = b''.join(b'%d item-%04d\n' % ((i * 4051) % 8192 - 4096, i) for i in range(8192))
    yield 'sort-number', 'sort', ['-n', 'numbers.txt'], numeric
    yield 'wc-text', 'wc', ['-lwc', 'words.txt'], b'one two\t3 foo\r\n!' * 65536
    yield 'wc-lines', 'wc', ['-l', 'lines.txt'], b'a' * (1024*1024 - 1) + b'\n'


def cases():
    from level_checks import comparator, physical_record
    rows = b''.join(b'{"id":"sku-%04d","count":%d}\n' % (i, i % 9) for i in range(512))
    yield 'jq-json', 'jq', ['-c', '.id', 'items.jsonl'], rows
    yield 'jq-raw', 'jq', ['--raw-output0', '-n', 'inputs | .id', 'items.jsonl'], rows
    # Both inputs contain 256 complete, CRC-protected edits, under one 32 KiB block.
    name = b'leveldb.BytewiseComparator'
    special = b'leveldb.' + '比较器'.encode() + b'\x00\xff\x80' + b'.v0001'
    if len(name) != len(special):
        raise ValueError((name, special))
    for i, (tag, key) in enumerate([('ascii', name),('special', special)], 1):
        payload = physical_record(1, comparator(key)) * 256
        yield 'level-'+tag, 'leveldb', ['dump', f'MANIFEST-{i:06d}'], payload
    # Find one complete UTF-8 character or just its continuation byte at each hit.
    text = (b'item ' + b'q'*56 + 'é'.encode() + b'\n') * 128
    yield 'rg-utf8', 'rg', ['-ob', 'é', 'rows.txt'], text
    yield 'rg-bytes', 'rg', ['--no-unicode', '-ob', r'\xa9', 'rows.txt'], text


def report_cases():
    for key, prefix in (("utf8", "é".encode()), ("binary", b"\xff")):
        rows = b"id,name\n" + b"".join(
            str(i).encode() + b"," + prefix + str((i * 73) % 1024).encode() + b"X\n"
            for i in range(1024))
        name = key + ".csv"
        yield "sort-" + key, "xsv", ["sort", "-s", "name", name], rows
        yield "search-" + key, "xsv", ["search", "-s", "name", "7X$", name], rows
    args = ["--args-only", "--columns=80", "--now=2024/12/01", "reg", "Cash"]
    from ledger_record_checks import sorted_journal
    journal = sorted_journal()
    yield "register", "ledger", [*args, "-f", "lots.dat"], journal.encode()
    yield "exchange-sort", "ledger", [*args, "-X", "$", "-S", "amount", "-f", "lots.dat"], journal.encode()
    fractional = "D $1,000.00\n\n" + "".join(
        f"2024/01/01 {i}\n    Cash    $9.184\n    Equity\n\n" for i in range(96))
    yield "declared-scale", "ledger", [*args, "--no-rounding", "-f", "scale.dat"], fractional.encode()


def terminal_workloads():
    from ledger_terminal_cases import BUY, SCHEDULE

    # Keep two ordinary register controls, including the sorted cross-currency report.
    for case in report_cases():
        if case[0] in ("register", "exchange-sort"):
            yield case
    holdings = (SCHEDULE + BUY * 64 + "\nP 2024/02/01 ABC $12.00\n").encode()
    args = ["--args-only", "--columns=80", "--now=2024/04/01", "bal", "-V", "--unrealized"]
    for name, flags in (("average", "-A"), ("deviation", "--deviation"),
                        ("forecast", "--forecast d<[2024/07/01]"), ("market", "")):
        yield name, "ledger", [*args, *flags.split(), "-f", "holdings.dat"], holdings
    dates = (BUY * 64 + BUY.replace("01/01", "05/01") * 64).encode()
    yield "current", "ledger", [*args[:3], "reg", "Broker", "--current", "-f", "dates.dat"], dates


def period_workloads():
    # Compare one pass over the same 96 transactions for the ordinary and
    # collapsed reports. The mixed journal also has one balanced virtual pair.
    from ledger_record_checks import sorted_journal

    journal = sorted_journal().encode()
    args = ["--args-only", "--columns=80", "--now=2024/12/01", "reg", "Cash"]
    for name, flags in (("register", []), ("monthly", ["-Mn"]), ("basis", ["-B", "-X", "$", "-Mn"])):
        yield name, "ledger", [*args, *flags, "-f", "month.dat"], journal
    journal += b"\n2024/02/15 Plan\n    [Cash]    1 EUR\n    [Equity]    -1 EUR\n"
    yield "virtual", "ledger", [*args, "-M", "-f", "mixed.dat"], journal
    # Dynamic patterns are decoded and compiled by the target executable.
    for name, pattern in (("range", b"[a-z]{2,4}"), ("class", b"[[:alpha:]]+")):
        data = (b"123abc " + pattern + b"\n") * 256
        yield "awk-" + name, "goawk", ['{ print match($1,$2), RLENGTH }', name + ".txt"], data


def input_cases():
    yield "cat-text", "cat", ["text"], b"hello\r\n\0" * 32768
    yield "cat-binary", "cat", ["binary"], bytes(range(256)) * 1024
    data = b"".join(b"%d\n" % i for i in range(512))
    for key, target in (("first", 0), ("last", 511), ("miss", 512)):
        yield "jq-"+key, "jq", ["-nc", f"IN({target};inputs)", "items"], data
    # The remaining input is observable even when the boolean result agrees.
    yield "jq-tail", "jq", ["-nc", "IN(0;inputs), ([inputs] | length)", "items"], data
    for price in (0, 2):
        journal = f"P 2024/02/01 ABC ${price}\n\n" + "".join(
            f"2024/01/01 {i}\n    Stock    1 ABC\n    Equity\n\n" for i in range(48))
        args = ["--args-only", "--columns=80", "--now=2024/03/01", "reg", "Stock", "-V"]
        yield f"quote-{price}", "ledger", [*args, "-f", f"price-{price}.dat"], journal.encode()


def digest(data):
    return sha256(data).hexdigest()


def observed(result):
    return dict(status=result[0], stdout=digest(result[1]), stderr=digest(result[2]),
                stdout_len=len(result[1]), stderr_len=len(result[2]))


def identities(bins):
    return {side: {tool: sha256_file(path) for tool, path in paths.items()}
            for side, paths in bins.items()}


def save(path, report):
    path.write_text(json.dumps(report, indent=2, sort_keys=True) + '\n')


def prepare(root, bins, workloads):
    commands, expected, checks = {}, {}, {}
    for key, tool, args, data in workloads:
        # An empty argument list means file redirection, never a filename argument.
        path = root/(args[-1] if args else key)
        if path.exists():
            if path.read_bytes() != data:
                raise ValueError(('reused file mismatch', key))
        else:
            path.write_bytes(data)
        commands[key] = {side: [str(programs[tool]), *args] for side, programs in bins.items()}
        case = checks[key] = dict(tool=tool, argv=args, input=digest(data), size=len(data),
                                  observed={}, valid=[])
        if not args:
            case["stdin"] = key
        for side, cmd in commands[key].items():
            with (nullcontext(subprocess.DEVNULL) if args else path.open("rb")) as source:
                proc = subprocess.run(cmd, cwd=root, stdin=source, capture_output=True, timeout=10)
            result = proc.returncode, proc.stdout, proc.stderr
            case['observed'][side] = observed(result)
            if side == 'reference':
                if proc.returncode or not proc.stdout or proc.stderr:
                    raise ValueError(('bad reference', key, case))
                if tool == 'leveldb' and (b'Corruption' in proc.stdout or proc.stdout.count(b'Comparator:') != 256):
                    raise ValueError(('unexpected MANIFEST', key, proc.stdout[:140]))
                expected[key] = result
            if result == expected[key]:
                case['valid'].append(side)
            if path.read_bytes() != data:
                raise ValueError((side, key, 'mutated input'))
        print(key, len(data), 'bytes, equivalent:', *case['valid'], flush=True)
        if 'current' not in case['valid']:
            raise ValueError(('candidate mismatch', key, case))
    return commands, expected, checks


def batch(root, commands, expected, checks, launcher, *, posix=False):
    samples, stats = [], {}
    sides = list(next(iter(commands.values())))
    order = three_way(commands, sides) if posix else schedule(list(commands), sides, MIN_ROUNDS)
    for turn, key, side in order:
        if side not in checks[key]['valid']:
            continue
        _, stdout, stderr = expected[key]
        redirected = checks[key].get("stdin")
        row = invoke(commands[key][side], root, 15, stdout, stderr, launcher,
                     stdin_path=root/redirected if redirected else None)
        if not row['ok']:
            raise ValueError((key, side, turn, row))
        for stream in ('stdout', 'stderr'):
            del row[stream+'_b64']
        samples.append(dict(case=key, side=side, turn=turn, **row))
    for key, check in checks.items():
        path = root/(check.get("stdin") or check["argv"][-1])
        if sha256_file(path) != check['input']:
            raise ValueError(('input changed', key))
        stats[key] = {}
        for side in check['valid']:
            rows = [s for s in samples if s['case'] == key and s['side'] == side]
            if posix:
                metrics = run_metrics(rows)
                metrics["input_MB_s"] = check["size"] / (1000 * metrics["wall_ms"]["median"])
                stats[key][side] = metrics
                continue
            if [s['turn'] for s in rows] != list(range(MIN_ROUNDS + 1)):
                raise ValueError(('round inventory', key, side))
            wall = statistics([s['wall_ms'] for s in rows[1:]])
            cpu = statistics([s['cpu_ms'] for s in rows[1:]])
            stats[key][side] = dict(wall=wall, cpu=cpu, noise=noise_rules('run_wall_ms', wall))
    return dict(stats=stats, samples=samples)


def main(replay, upstream, previous, current, root, reports=False, inputs=False, gnu_wc=None, streams=False, terminal=False, period=False):
    sys.path.insert(0, str(replay))
    balanced = bool(gnu_wc or streams or terminal or period)
    if period:
        tools, workloads = ("ledger", "goawk"), period_workloads()
    elif terminal:
        tools, workloads = ("ledger",), terminal_workloads()
    elif streams:
        tools, workloads = ("tsort", "countwords"), stream_cases()
    elif gnu_wc:
        tools, workloads = ("cat", "sort", "wc"), posix_cases()
        os.environ.pop("POSIXLY_CORRECT", None)
    elif inputs:
        tools, workloads = ("cat", "jq", "ledger"), input_cases()
    elif reports:
        tools, workloads = ("xsv", "ledger"), report_cases()
    else:
        tools, workloads = ("jq", "rg", "leveldb"), cases()
    paths = {"cat": "sbase/cat", "tsort": "sbase/tsort", "leveldb": "level-build/leveldbutil"}
    if gnu_wc:
        paths.update(sort="sbase/sort", wc=gnu_wc.resolve())
    bins = {
        "reference": {tool: upstream / paths.get(tool, "bin/" + tool)
                      for tool in tools},
        "previous": {tool: previous / tool for tool in tools},
        "current": {tool: current / tool for tool in tools},
    }
    root.mkdir()
    os.environ.update(LC_ALL='C', TZ='UTC', TMPDIR=str(root))
    for name in ('RIPGREP_CONFIG_PATH', 'JQ_COLORS', 'NO_COLOR'):
        os.environ.pop(name, None)
    launcher = linux_launcher(root) if sys.platform == "linux" else None
    hashes = identities(bins)
    commands, expected, checks = prepare(root, bins, workloads)
    if (gnu_wc or streams) and not all(c["valid"] == list(bins) for c in checks.values()):
        raise ValueError("these workloads require all three outputs to match")
    save(root/'checks.json', dict(hashes=hashes, os=platform.system(), release=platform.release(),
                                   arch=platform.machine(), python=platform.python_version(), checks=checks))
    summary = []
    for label in ('a', 'b'):
        report = batch(root, commands, expected, checks, launcher, posix=balanced)
        if identities(bins) != hashes:
            raise ValueError('program changed during timing')
        save(root/f'batch-{label}.json', report)
        for key, sides in report['stats'].items():
            for side, data in sides.items():
                wall = data["wall_ms"] if balanced else data["wall"]
                noise = wall["noise"] if balanced else data["noise"]
                summary.append(f"{label} {key} {side} {wall['median']:.3f} {'+'.join(noise) or '-'}")
    (root/'medians.txt').write_text('batch case side median_wall_ms noise\n'+'\n'.join(summary)+'\n')
    print('\n'.join(summary))


if __name__ == '__main__':
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("replay", "upstream", "previous", "current", "root"):
        parser.add_argument(name, type=Path)
    groups = parser.add_mutually_exclusive_group()
    groups.add_argument("--inputs", action="store_true", help="measure cat, jq and Ledger")
    groups.add_argument("--reports", action="store_true", help="measure xsv and Ledger")
    groups.add_argument("--posix", type=Path, metavar="GNU_WC", help="measure sbase cat, sort and GNU wc")
    groups.add_argument("--streams", action="store_true", help="redirect matched files to tsort and countwords")
    groups.add_argument("--terminal", action="store_true", help="measure Ledger valuation and cutoff")
    groups.add_argument("--period", action="store_true", help="measure Ledger periods and GoAWK patterns")
    args = parser.parse_args()
    main(args.replay.resolve(), args.upstream.resolve(), args.previous.resolve(),
         args.current.resolve(), args.root.resolve(), args.reports, args.inputs, args.posix, args.streams, args.terminal, args.period)
