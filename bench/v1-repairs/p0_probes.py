"""Recheck ownership gaps 01, 02 and 04 against the additional.json cases."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import tempfile

from book_probes import CLEAN, DEFERRED, execute


ROOT = Path(__file__).resolve().with_name("additional")
PLACE = b"ownership checking failed: invalid compilation-unit argument place 17:18\n"
# Direct cases may start running after a fix. Controls must always run.
DIRECT = {
    "nested": b"lot42\n",
    "index": b"read\n1\n", "index_standalone": b"read\n1\n",
    "constant": b"1\n", "index_constant": b"1\n",
    "in": b"read\ntrue\n", "in_plain": b"read\ntrue\n",
    "dynamic": b"", "no-outer": b"",
}
CONTROLS = {
    "shallow": b"lot42\n", "tempkey": b"read\n1\n", "call": b"read\ntrue\n",
    "resource_helper": b"", "resource_both": b"", "control-retain": b"", "control-pure": b"",
}


def probe(cli, name, project, work, expected):
    source = (ROOT / (name + ".ko")).read_bytes()
    src = work / "main.ko"
    args, entry = [src], []
    if project:
        source = b"package app\n" + source
        src = work / "src/app/Main.ko"
        src.parent.mkdir(parents=True)
        manifest = work / "project.toml"
        manifest.write_text('schema = "koven.project"\nversion = 1\n[project]\n'
                            'language-version = "1"\nname = "repair"\nsource-roots = ["src"]\n')
        args, entry = ["--project", manifest], ["--entry", "app.main"]
    src.write_bytes(source)
    exe = work / "program"
    checked = execute(cli, "--message-format=json", "check", *args)
    built = execute(cli, "--message-format=json", "build", *args, *entry, "-o", exe)
    row = dict(source=sha256(source).hexdigest(), check=checked[0], build=built[0],
               diagnostic=checked[2].decode().rstrip("\n"), build_diagnostic=built[2].decode().rstrip("\n"))
    if checked == built == CLEAN and exe.is_file():
        run = execute(exe)
        if run != (0, expected, b""):
            raise ValueError((name, project, run))
        return dict(row, category="direct_ran" if name in DIRECT else "control",
                    output=[run[0], run[1].decode(), run[2].decode()])
    failure = PLACE if name == "nested" else DEFERRED
    prefix = b"error: project build failed: " if project else b"error: native build failed: "
    if (name in DIRECT and not exe.exists()
            and checked == (2, b"", b"error: check failed: " + failure)
            and built == (1 if project else 2, b"", prefix + failure)):
        return dict(row, category="internal", output=None)
    raise ValueError((name, project, checked, built, exe.exists()))


def main(cli, output):
    compiler = sha256(cli.read_bytes()).hexdigest()
    cases = {}
    for name, expected in {**DIRECT, **CONTROLS}.items():
        for mode in ("single", "project"):
            key = name + "/" + mode
            with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
                cases[key] = probe(cli, name, mode == "project", Path(tmp), expected)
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
    args = parser.parse_args()
    main(args.cli.resolve(), args.output.resolve())
