"""Compare jq ordering with the local 1.7.1 binary, keeping decimal text intact."""
from hashlib import sha256
from itertools import permutations
import json
from pathlib import Path
import subprocess
import sys


def batches():
    terms = ("1e-324", "null", "-1e-324", "2e-324", "-2e-324", "1", "-1")
    convert = "map(if . == null then (0+0) else . end) | "
    order = "[sort,unique,group_by(.),sort_by(.),unique_by(.),[min,max,min_by(.),max_by(.)]]"
    # A computed zero ties each tiny literal although they differ from each other.
    yield "relations", convert+"[.[0] < .[1],.[0] == .[1],.[0] > .[1]]", permutations(terms[:4], 2)
    for n in range(3, 8):
        yield "order-"+str(n), convert+order, permutations(terms[:n])
    near = ("1.0000000000000001", "1", "null", "0.99999999999999999", "1.00")
    around = "map(if . == null then (1+0) else . end) | "
    yield "near-one", around+order, permutations(near)
    yield "indexed", around+(
        "to_entries | [sort_by(.value),group_by(.value),unique_by(.value),"
        "sort_by([.value]),min_by(.value),max_by(.value)]"), permutations(near)

    # Exercise pivot sampling and merge boundaries without expanding n!.
    def longer():
        for n in (8, 9, 10, 17, 39, 40, 41, 65, 96):
            seq = terms + tuple(str(i) for i in range(2, n-5))
            for values in (seq, seq[::-1]):
                for cut in (0, 1, n//2, n-2):
                    yield values[cut:]+values[:cut]
    yield "large", convert+order, longer()
    # jq compares two NaNs as less in either direction. Do not reverse
    # the callback to implement a greater-than test.
    for expr, name in (("nan", "nan"), ("$n", "bound")):
        keys = ("sort_by", "group_by", "unique_by", "min_by", "max_by")
        program = "["+",".join(f"{key}({expr})" for key in keys)+"]"
        if expr == "$n":
            program = "nan as $n | "+program
        yield name, program, (tuple(map(str, range(n))) for n in (1, 2, 3, 7, 8, 10, 16))
    # Shared containers compare by contents for ordering but by identity
    # for equality, including when their contents include NaN.
    for expr, name in (("[nan]", "array-nan"), ('{"k":nan}', "object-nan")):
        program = expr+" as $n | [sort_by($n,.),group_by($n),unique_by($n),min_by($n),max_by($n)]"
        yield name, program, (tuple(map(str, reversed(range(n)))) for n in (2, 3, 7, 8, 10, 16))
    functions = ("sort", "sort_by(.)", "group_by(.)", "unique", "unique_by(.)",
                 "min", "min_by(.)", "max", "max_by(.)", "group_by(error(42))")
    catches = "["+",".join(f"try {op} catch ." for op in functions)+"]"
    yield "nonarray", ".[0] | "+catches, ((x,) for x in (
        "null", "true", "1", '"abc"', "{}", '{"a":1}', '{"a":1,"b":3}'))


def invoke(app, program, data):
    p = subprocess.run([app, "-c", program], input=data, capture_output=True, timeout=120)
    if p.returncode or p.stderr or not p.stdout.endswith(b"\n"):
        raise ValueError((p.returncode, p.stderr[:400]))
    return p.stdout


def check(reference, candidate, output):
    report = {}
    failed = []
    for name, program, rows in batches():
        lines = [("["+",".join(row)+"]\n").encode() for row in rows]
        data = b"".join(lines)
        ref, got = [invoke(app, program, data) for app in (reference, candidate)]
        if len(ref.splitlines()) != len(lines) or len(set(lines)) != len(lines):
            raise ValueError(("reference or inputs", name))
        bad = [i for i, (x, y) in enumerate(zip(ref.splitlines(), got.splitlines(), strict=True)) if x != y]
        report[name] = dict(count=len(lines), input=sha256(program.encode()+b"\n"+data).hexdigest(),
                            reference=sha256(ref).hexdigest(), candidate=sha256(got).hexdigest(), different=bad)
        if ref != got:
            failed.append((name, len(bad), bad[:4]))
    output.write_text(json.dumps(report, indent=2)+"\n")
    total = sum(r["count"] for r in report.values())
    print("jq ordering", total, "differences", failed)
    if total != 6267 or failed:
        raise ValueError("unexpected jq ordering")


if __name__ == "__main__":
    check(*(Path(arg).resolve() for arg in sys.argv[1:]))
