"""Recheck SPEC-1416 sources under SPEC-1424 without rewriting frozen evidence."""
import argparse
import json
from pathlib import Path
import sys
import tempfile


def lines_intact(data):
    return (len(data) == 4000 and data.count(b"a\n") == 1000
            and data.count(b"b\n") == 1000)


def main(cli, survey, out):
    sys.path.insert(0, str(survey))
    from check import execute, sha256_file
    from replay import runtime_case
    from repro_cases import DESIGN, OUTPUTS, REJECTIONS, RUNTIME, diagnostic, inventory

    # Some workarounds print additional observations. Use the original
    # program's own stdout as the oracle on both paths through the CLI.
    expected = {name: (value + "\n").encode() for name, value in {**OUTPUTS, **DESIGN}.items()}
    expected.update(assign_mutable=b"", borrowed_member=b"", field_contains=b"",
                    replace_job=b"1\n", enum_operands=b"3\n")
    reject = {k: v[2] for k, v in REJECTIONS.items() if v[3] in ("expected", "library")}
    root = survey / "repro"
    cases = sorted(path for folder in (root, root / "extended", root / "design")
                   for path in folder.glob("*.ko"))
    inventory(cases, set(REJECTIONS) | RUNTIME | set(DESIGN))
    report = dict(compiler=sha256_file(cli), results={})
    for path in cases:
        name = path.stem
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            source = directory / "src/app/Main.ko"
            source.parent.mkdir(parents=True)
            source.write_bytes(b"package app\n" + path.read_bytes())
            manifest = directory / "project.toml"
            manifest.write_text('schema = "koven.project"\nversion = 1\n[project]\n'
                                'language-version = "1"\nname = "repair"\nsource-roots = ["src"]\n')
            for mode, args in [("single", [path]), ("project", ["--project", manifest])]:
                exe = directory / mode
                check = execute([cli, "check", *args])
                entry = ["--entry", "app.main"] if mode == "project" else []
                build = execute([cli, "build", *args, *entry, "-o", exe])
                row = dict(original=sha256_file(path), check=check[0], build=build[0],
                           source=sha256_file(source if mode == "project" else path))
                if name in reject:
                    row["diagnostic"] = reject[name]
                    ok = (not exe.exists() and check == build and
                          diagnostic(check, 1, reject[name], "check"))
                elif check == build == (0, b"", b"") and exe.is_file():
                    if name == "interleaved":
                        broken = 0
                        for _ in range(20):
                            status, data, err = execute([exe])
                            if status or err:
                                raise ValueError((name, status, err))
                            broken += not lines_intact(data)
                        row.update(interleaved_runs=broken, trials=20)
                        ok = broken == 0
                    elif name == "line_end":
                        row.update(runtime_case(name, exe, False))
                        ok = row["matches"]
                    else:
                        run = execute([exe])
                        row["output"] = repr(run)
                        ok = run == (0, expected[name], b"")
                else:
                    ok = False
                if not ok:
                    raise ValueError((name, mode, row, check, build))
                report["results"][name + "/" + mode] = row
        print(name, reject.get(name, "run"), flush=True)
    if sha256_file(cli) != report["compiler"]:
        raise ValueError("compiler changed")
    with out.open("x") as handle:
        json.dump(report, handle, indent=2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("survey", type=Path, help="frozen SPEC-1416 bench/v1 directory")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    main(args.cli.resolve(), args.survey.resolve(), args.output)
