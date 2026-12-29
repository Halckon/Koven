"""Reproduce the Ledger conversion-key lowering gap and measure legal workarounds."""
import argparse
import os
from pathlib import Path
from subprocess import run
import sys

from iteration_probe import probe
from record_costs import (THREE_ROUNDS, invoke, linux_launcher, run_metrics, save,
                          schedule, sha256_file)


def source(mode, repeated=False):
    if mode in ("temporary", "bound"):
        body = "println(make().n.toString())" if mode == "temporary" else (
            "val result = make()\n    println(result.n.toString())")
        return f"""class Value(val n: Long)
fun make(): Value = Value(3L)
fun main(): Unit {{
    {body}
}}
"""
    lookup = {
        "borrow": "borrow val key = a.next\n        borrow val row = table.requireValue(key)",
        "clone": "val key = a.next.clone()\n        borrow val row = table.requireValue(key)",
    }.get(mode, "borrow val row = table.requireValue(a.next)")
    loop = "if" if mode == "branch" else "while"
    body = """var total = 0L
    var i = 0
    while (i < 200000) {
        val result = reduce(input,table)
        total = total+result.n
        i = i+1
    }
    println(total.toString())""" if repeated else "val result = reduce(input,table)\n    println(result.n.toString())"
    return f"""class Value(val next: String, val n: Long)

fun reduce(input: Value, table: MutableMap<String,Value>): Value {{
    var a = Value(input.next.clone(),input.n)
    {loop} (table.contains(a.next)) {{
        {lookup}
        a = Value(row.next.clone(),a.n*row.n)
    }}
    return a
}}

fun main(): Unit {{
    var table: MutableMap<String,Value> = mutableMapOf()
    table["h"] = Value("m",3L)
    val input = Value("h",1L)
    {body}
}}
"""


def main(cli, root, measure):
    root.mkdir()
    os.environ["TMPDIR"] = str(root)
    cases = {}
    for mode in ("direct", "branch", "borrow", "clone", "temporary", "bound"):
        for kind in ("single", "project"):
            name = mode+"-"+kind
            row = probe(cli, root/name, source(mode), kind == "project")
            if row["build"] and mode in ("borrow", "clone", "bound"):
                raise ValueError((name, row))
            cases[name] = row
            print(name, row.get("failure", "ok"))
    save(root/"checks.json", dict(compiler=sha256_file(cli), cases=cases))
    if not measure:
        return
    sides = ["borrow", "clone"]
    launcher = linux_launcher(root) if sys.platform == "linux" else None
    hashes = {}
    for name in sides:
        path = root/(name+".ko")
        path.write_text(source(name, True))
        run([cli, "build", path, "-o", root/name], check=True, timeout=45)
        hashes[name] = sha256_file(root/name)
        hashes[path.name] = sha256_file(path)
    for label in ("a", "b"):
        samples = []
        for turn, _, side in schedule(["lookup"], sides, THREE_ROUNDS):
            row = invoke([str(root/side)], root, 15, b"600000\n", launcher=launcher)
            if not row["ok"]:
                raise ValueError((side, row))
            samples.append(dict(turn=turn, side=side, **row))
        if any(sha256_file(root/k) != v for k, v in hashes.items()):
            raise ValueError("lookup input changed")
        stats = {side: run_metrics([r for r in samples if r["side"] == side]) for side in sides}
        save(root/("batch-"+label+".json"), dict(hashes=hashes, stats=stats, samples=samples))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("--measure", action="store_true")
    args = parser.parse_args()
    main(args.compiler.resolve(), args.root.resolve(), args.measure)
