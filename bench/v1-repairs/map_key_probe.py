"""Reproduce Ledger lookup and temporary-field lowering in both CLI modes."""
import argparse
from hashlib import sha256
import json
from pathlib import Path

from iteration_probe import probe


def source(mode):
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
    body = "val result = reduce(input,table)\n    println(result.n.toString())"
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


def main(cli, root):
    root.mkdir()
    compiler = sha256(cli.read_bytes()).hexdigest()
    cases = {}
    for mode in ("direct", "branch", "borrow", "clone", "temporary", "bound"):
        for kind in ("single", "project"):
            name = mode+"-"+kind
            row = probe(cli, root/name, source(mode), kind == "project")
            cases[name] = row
            print(name, "ok")
    if sha256(cli.read_bytes()).hexdigest() != compiler:
        raise ValueError("compiler changed")
    (root/"checks.json").write_text(json.dumps(dict(compiler=compiler, cases=cases), indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    main(args.compiler.resolve(), args.root.resolve())
