"""Record iteration lowering and two source workarounds without requiring the compiler to keep failing."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


def run(args):
    return subprocess.run(args, timeout=45, capture_output=True)


def source(kind, factory, mode):
    param = "inout " if mode != "borrow" else ""
    arg = "&" if param else ""
    loop = "for (n in items) { total = total+n }"
    if mode == "index":
        loop = """var i = 0
    while (i < items.size) {
        total = total+items[i]
        i = i+1
    }"""
    operation = "var total = 0\n    " + loop + "\n    return total"
    if mode == "size":
        operation = "return items.size+1"
    if mode == "read":
        operation = "return items[0]+items[1]"
    return f"""fun sum({param}items: {kind}<Int>): Int {{
    {operation}
}}
fun main(): Unit {{
    var items = {factory}(1,2)
    println(sum({arg}items).toString())
}}
"""


def probe(cli, root, text, project):
    src = root / "src/app/Main.ko" if project else root / "main.ko"
    src.parent.mkdir(parents=True, exist_ok=True)
    src.write_text(("package app\n" if project else "") + text)
    args = [src]
    entry = []
    if project:
        manifest = root / "project.toml"
        manifest.write_text('schema = "koven.project"\nversion = 1\n[project]\n'
                            'language-version = "1"\nname = "repair"\nsource-roots = ["src"]\n')
        args = ["--project", manifest]
        entry = ["--entry", "app.main"]
    output = root / "program"
    checked = run([cli, "check", *args])
    built = run([cli, "build", *args, *entry, "-o", output])
    status = dict(source=hashlib.sha256(src.read_bytes()).hexdigest(),
                  check=checked.returncode, build=built.returncode)
    if checked.returncode or checked.stderr or checked.stdout:
        raise ValueError((status, checked.stderr))
    if built.returncode:
        if (built.returncode != (1 if project else 2) or output.exists() or built.stdout or
                b"frontend lowering failed with UnsupportedNode" not in built.stderr):
            raise ValueError((status, built.stderr))
        return dict(status, failure="UnsupportedNode")
    if built.stdout or built.stderr:
        raise ValueError((status, built.stdout, built.stderr))
    result = run([output])
    if (result.returncode, result.stdout, result.stderr) != (0, b"3\n", b""):
        raise ValueError((status, result))
    return dict(status, output=3)


def main(cli, path):
    report = {}
    for kind, factory in (("MutableList", "mutableListOf"), ("List", "listOf"), ("Array", "arrayOf")):
        for mode in ("direct", "borrow", "index", "size", "read"):
            for project in (False, True):
                case = f"{kind}/{mode}/" + ("project" if project else "single")
                with tempfile.TemporaryDirectory() as temp:
                    row = probe(cli, Path(temp), source(kind, factory, mode), project)
                report[case] = row
                print(case, row.get("failure", "ok"), flush=True)
                allowed = mode == "direct" or (mode in ("index", "read") and kind == "List")
                if row["build"] and not allowed:
                    raise ValueError((case, row))
    rejected = [k for k, row in report.items() if row["build"]]
    print("UnsupportedNode", len(rejected), "of", len(report))
    path.write_text(json.dumps(dict(compiler=hashlib.sha256(cli.read_bytes()).hexdigest(),
                                   cases=report), indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("receipt", type=Path)
    args = parser.parse_args()
    main(args.compiler.resolve(), args.receipt)
