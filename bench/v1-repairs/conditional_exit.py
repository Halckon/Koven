"""Distinguish known conditional String lowering failures from successful native execution."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def execute(*args):
    proc = subprocess.run(args, capture_output=True, timeout=90)
    return proc.returncode, proc.stdout, proc.stderr


def probe(cli, path, project, work):
    source = path.read_bytes()
    args = [path]
    if project:
        source = b"package app\n" + source
        (work/"src/app").mkdir(parents=True)
        (work/"src/app/Main.ko").write_bytes(source)
        manifest = work/"project.toml"
        manifest.write_text('schema = "koven.project"\nversion = 1\n[project]\n'
                            'language-version = "1"\nname = "probe"\nsource-roots = ["src"]\n')
        args = ["--project", manifest]
    checked = execute(cli, "check", *args)
    if checked != (0, b"", b""):
        raise ValueError((path, checked))
    if project:
        args += ["--entry", "app.main"]
    app = work/"probe"
    code, out, err = execute(cli, "build", *args, "-o", app)
    case = path.stem
    result = dict(source=sha256(source).hexdigest(), check=0, build=code)
    if (case in ("second_empty", "arg_last", "error_detail", "usage_prefix") and code == (1 if project else 2) and not app.exists() and not out
            and err == (b"error: project build failed: " if project else b"error: native build failed: ")
            + b"native object InvalidModel: frontend lowering failed with InvalidModel\n"):
        return dict(result, result="InvalidModel")
    if code or out or err or not app.is_file():
        raise ValueError((path, code, out, err))
    expected = {"arg_last": b"xa\n", "bound_arg": b"xa\n", "arg_first": b"ax\n"}
    messages = [b"right: yb\n", b"right: ya\n", b"left: xb\n", b"left: xa\n"] if case == "pairfnhelper" else [b""]
    if case in ("usage_prefix", "assigned_prefix"):
        for args, status, stderr in (([], 0, b"usage\n"), (["bad"], 2, b"bad\nusage\n")):
            actual = execute(app, *args)
            if actual != (status, b"", stderr):
                raise ValueError((case, args, actual))
        return dict(result, result="ran", inputs=2)
    if case in ("error_detail", "early_error"):
        for args, line in (([], b"open: missing\n"), (["raw"], b"plain\n")):
            if execute(app, *args) != (2, line, b""):
                raise ValueError((case, args))
        return dict(result, result="ran", inputs=2)
    for count, stderr in enumerate(messages):
        actual = execute(app, *(["x"] * count))
        if actual != (2, expected.get(case, b""), stderr):
            raise ValueError((case, count, actual))
    return dict(result, result="ran", inputs=len(messages))


if __name__ == "__main__":
    cli, output = (Path(arg).resolve() for arg in sys.argv[1:])
    report = {}
    for name in ("second_empty", "order_swap", "arg_last", "arg_first", "bound_arg", "pairfnhelper",
                 "error_detail", "early_error", "usage_prefix", "assigned_prefix"):
        path = Path(__file__).resolve().parent/"lowering"/(name+".ko")
        for mode in ("single", "project"):
            with tempfile.TemporaryDirectory() as tmp:
                row = probe(cli, path, mode == "project", Path(tmp))
                print(name, mode, row["result"])
                report[name+"/"+mode] = row
    output.write_text(json.dumps(report, sort_keys=True, indent=2) + "\n")
