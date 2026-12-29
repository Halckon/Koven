"""Replay Rust Book, Ledger, GoAWK, LevelDB, pigz or clox source gaps in both CLI modes. Compiler fixes must run the same oracle."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().with_name("book-probes")
# Design and library boundaries are not compiler bugs. An API change needs a new oracle.
TRANSFER = [("L0139", "cross-thread delivery requires a Transferable value")]
REJECTIONS = {
    "jobs": ("expected", TRANSFER),
    "shared": ("expected", [("L0080", "receiver has no clone member")]),
    "stream": ("boundary", TRANSFER),
    "env": ("library", [("L0148", "unresolved exact import target"), ("L0080", "unresolved name")]),
}
# reduced calls no network code. It only checks compilation of the accept loop.
OUTPUTS = {"basic": b"ok\n", "index-mini": b"true\n", "send-index": b"ok\n42\n", "reduced": b""}
DEFERRED = b"ownership analysis contains deferred codegen facts\n"
LOWERING = b"native object UnsupportedSource: frontend lowering failed with UnsupportedNode\n"
CLEAN = (0, b"", b"")


def execute(*args):
    proc = subprocess.run(args, capture_output=True, timeout=45)
    return proc.returncode, proc.stdout, proc.stderr


def probe(cli, path, project, work, outputs):
    # Match recheck.py's package and entry without requiring a frozen survey checkout.
    original = path.read_bytes()
    source = original
    args, entry = [path], []
    if project:
        source = b"package app\n" + original
        src = work / "src/app/Main.ko"
        src.parent.mkdir(parents=True)
        src.write_bytes(source)
        manifest = work / "project.toml"
        manifest.write_text('schema = "koven.project"\nversion = 1\n[project]\n'
                            'language-version = "1"\nname = "repair"\nsource-roots = ["src"]\n')
        args, entry = ["--project", manifest], ["--entry", "app.main"]
    exe = work / "program"
    checked = execute(cli, "--message-format=json", "check", *args)
    built = execute(cli, "--message-format=json", "build", *args, *entry, "-o", exe)
    row = dict(original=sha256(original).hexdigest(), source=sha256(source).hexdigest(),
               check=checked[0], build=built[0])
    name = path.stem
    rejection = REJECTIONS.get(name)
    if name == "map_index" and path.parent.name == "direct":
        rejection = ("expected", [("L0136", "cannot move MoveOnly map value by index; use requireValue or withValue")])
    # A different failure phase is a regression, even if another suite
    # permits that same lowering failure. A repaired compiler must run.
    if (path.parent.parent.name == "goawk-probes" and path.parent.name == "direct"
            and name != "split_parts" and not (checked == built == CLEAN)):
        rejection = ("flow", [("L0113", "enum case payload is not uniquely available in the current flow")])
    if rejection:
        category, expected = rejection
        if checked == built and checked[:2] == (1, b"") and not exe.exists():
            errors = [json.loads(line) for line in checked[2].splitlines()]
            if (all(e["severity"] == "error" for e in errors)
                    and [(e["code"], e["message"]) for e in errors] == expected):
                return dict(row, category=category, diagnostics=[e["code"] for e in errors])
    elif name == "nested" and path.parent.name == "direct" and checked[0] == 1:
        errors = [json.loads(line) for line in checked[2].splitlines()]
        codes = [e["code"] for e in errors]
        if (checked == built and not checked[1] and not exe.exists() and codes == ["L0164", "L0164"]
                and all(e["severity"] == "error" and e["message"] ==
                        "borrowing this container element is not yet supported" for e in errors)):
            return dict(row, category="boundary", diagnostics=codes)
    elif checked == built == CLEAN and exe.is_file():
        run = execute(exe)
        if run != (0, outputs[name], b""):
            raise ValueError((path, project, run))
        category = "repaired" if path.parent.name == "direct" else "alternative"
        return dict(row, category=category, output=run[1].decode())
    elif path.parent.name == "direct" and not exe.exists():
        # Only the observed phase, exit status and exact diagnostic may stand in for execution.
        code = 1 if project else 2
        prefix = b"error: project build failed: " if project else b"error: native build failed: "
        if name == "reduced":
            if (checked == (2, b"", b"error: check failed: " + DEFERRED)
                    and built == (code, b"", prefix + DEFERRED)):
                return dict(row, category="internal", failure="deferred codegen facts")
        elif path.parent.parent.name == "sibling-probes":
            invalid = b"native object InvalidModel: frontend lowering failed with InvalidModel\n"
            if checked == CLEAN and built == (code, b"", prefix + invalid):
                return dict(row, category="invalid", failure="InvalidModel")
        elif name != "nested" and checked == CLEAN and built == (code, b"", prefix + LOWERING):
            return dict(row, category="lowering", failure="UnsupportedNode")
    raise ValueError((path, project, checked, built, exe.exists()))


def main(cli, output, suite):
    root = ROOT.with_name(suite + "-probes")
    outputs = {
        "book": OUTPUTS,
        "goawk": {**dict.fromkeys(("short_or", "param_or", "param_split"), b"0\n1\n0\n"),
                  "split_parts": b"ab\n"},
        "ledger": {"nested": b"ok\n", "lines": b"ok\n", "map_index": b"USD\nBBB\n",
                   "map_iteration": b"USD\n12\n", "map_field": b"ab\n", "quote_slot": b"AAPL\n"},
        "clox": {"borrow_try": b"3\n0\n", "inout_loop": b"1\n"},
        "sibling": {"map": b"1\n0\n", "reverse": b"1\n0\n", "list": b"1\n0\n", "string": b"a\n"},
        "temporary": {"lines_field": b"a!\nb!\n", "list_field": b"a!\nb!\n", "lines_join": b"ab\n"},
        "loop": {"result": b"1\n", "payload": b"1\n"},
        "nested": {"nested_arg": b"0\n"},
        "capture": {"array": b"a\n"},
        "payload": {"paren": b"42\n"},
        "map-remove": {"remove": b"0\n"},
        "leveldb": {"map_receiver": b"ok\n"},
    }[suite]
    expected = {root / kind / (name + ".ko") for kind in ("direct", "alternative") for name in outputs}
    if suite == "sibling":
        expected.update(root / "alternative" / (name + ".ko") for name in ("int", "root"))
        outputs.update(int=b"1\n", root=b"1\n0\n")
    if suite == "temporary":
        expected.update(root / "alternative" / (name + ".ko") for name in ("lines_clone", "lines_print"))
        outputs.update(lines_clone=b"a!\nb!\n", lines_print=b"!\n!\n")
    if suite == "loop":
        for kind, names in (("direct", ("bound", "borrowed", "scalar")),
                            ("alternative", ("single_loop", "string", "access", "single_payload"))):
            expected.update(root / kind / (name + ".ko") for name in names)
            outputs.update(dict.fromkeys(names, b"1\n"))
    if suite == "nested":
        for name in ("list", "array", "cell", "unused"):
            expected.add(root / "direct" / (name + ".ko"))
        for name in ("forward", "int", "shallow", "size", "string"):
            expected.add(root / "alternative" / (name + ".ko"))
        outputs.update(dict.fromkeys(("list", "array", "cell", "int"), b"1\n"))
        outputs.update(dict.fromkeys(("forward", "shallow", "size"), b"0\n"))
        outputs.update(unused=b"ok\n", string=b"ok\n")
    if suite == "capture":
        expected.update((root / "direct/outer.ko", root / "alternative/literal.ko"))
        outputs.update(outer=b"a\n", literal=b"a\n")
    if suite == "payload":
        # The guard is a separate negative control for the earlier flow fix.
        expected.add(root / "alternative/guard.ko")
        outputs["guard"] = b"42\n"
    if suite == "ledger":
        # Binding a field to a borrowed alias is a separate control, not
        # the working alternative of passing the map to a read-only helper.
        expected.add(root / "direct" / "map_alias.ko")
        outputs["map_alias"] = outputs["map_field"]
    if suite == "book":
        expected.update(root / "direct" / (name + ".ko") for name in REJECTIONS)
    mismatch = expected.symmetric_difference(root.rglob("*.ko"))
    if mismatch:
        raise ValueError(("unexpected or missing probes", sorted(mismatch)))
    compiler = sha256(cli.read_bytes()).hexdigest()
    cases = {}
    for path in sorted(expected):
        for mode in ("single", "project"):
            key = path.relative_to(root).with_suffix("").as_posix() + "/" + mode
            with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
                cases[key] = probe(cli, path, mode == "project", Path(tmp), outputs)
            print(key, cases[key]["category"], flush=True)
    if sha256(cli.read_bytes()).hexdigest() != compiler:
        raise ValueError("compiler changed")
    summary = Counter(row["category"] for row in cases.values())
    with output.open("x") as handle:
        json.dump(dict(compiler=compiler, summary=summary, cases=cases), handle, indent=2)
        handle.write("\n")
    print(dict(summary))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("output", type=Path)
    choices = parser.add_mutually_exclusive_group()
    for name in ("ledger", "leveldb", "clox", "goawk", "map-remove", "payload", "capture", "nested", "loop", "temporary", "sibling"):
        choices.add_argument("--"+name, dest="suite", action="store_const", const=name,
                             help=f"run the {name} cases instead of Rust Book")
    parser.set_defaults(suite="book")
    args = parser.parse_args()
    main(args.cli.resolve(), args.output.resolve(), args.suite)
