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
    if project:
        args += ["--entry", "app.main"]
    app = work/"probe"
    code, out, err = execute(cli, "build", *args, "-o", app)
    case = path.stem
    result = dict(source=sha256(source).hexdigest(), check=checked[0], build=code)
    if case == "loop" and checked[0] != 0:
        if (checked == (code, out, err) and code == 1 and not out and not app.exists()
                and err.count(b"error[") == 1 and b"error[L0088]" in err
                and b"non-Unit function can reach the end of its body" in err):
            return dict(result, result="L0088")
        raise ValueError((case, checked, code, out, err))
    if checked != (0, b"", b""):
        raise ValueError((path, checked))
    if (case in ("arith_direct", "second_empty", "arg_last", "error_detail", "usage_prefix", "detail", "assign_exit") and code == (1 if project else 2) and not app.exists() and not out
            and err == (b"error: project build failed: " if project else b"error: native build failed: ")
            + b"native object InvalidModel: frontend lowering failed with InvalidModel\n"):
        return dict(result, result="InvalidModel")
    if code or out or err or not app.is_file():
        raise ValueError((path, code, out, err))
    if case in ("detail", "detail_alt"):
        for args, prefix in (([], b"error: invalid\n"), (["raw"], b"")):
            if execute(app, *args) != (1, b"", prefix + b"invalid\n"):
                raise ValueError((case, args))
        return dict(result, result="ran", inputs=2)
    if case in ("assign_exit", "assign_exit_alt"):
        for count, out in enumerate((b"no\narguments\n", b"one\nargument\n", b"many\narguments\n")):
            if execute(app, *(["arg"] * count)) != (1, out, b""):
                raise ValueError((case, count))
        return dict(result, result="ran", inputs=3)
    if case in ("loop", "loop_alt", "loop_direct"):
        if execute(app) != (0, b"1\n", b""):
            raise ValueError(case)
        return dict(result, result="ran", inputs=1)
    expected = {"arg_last": b"xa\n", "bound_arg": b"xa\n", "arg_first": b"ax\n"}
    if case.startswith("arith_"):
        expected[case] = b"1\n" if case == "arith_numeric" else b"x\n"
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
    cli, output = (Path(arg).resolve() for arg in sys.argv[1:3])
    if sys.argv[3:] not in ([], ["--ledger"], ["--arithmetic"]):
        raise SystemExit("expected COMPILER OUTPUT [--ledger|--arithmetic]")
    report = {}
    names = ("second_empty", "order_swap", "arg_last", "arg_first", "bound_arg", "pairfnhelper",
             "error_detail", "early_error", "usage_prefix", "assigned_prefix")
    if sys.argv[3:] == ["--arithmetic"]:
        names = ("arith_direct", "arith_prebound", "arith_swap", "arith_unitresult", "arith_numeric")
    elif sys.argv[3:]:
        names = ("detail", "detail_alt", "loop", "loop_alt", "loop_direct", "assign_exit", "assign_exit_alt")
    for name in names:
        path = Path(__file__).resolve().parent/"lowering"/(name+".ko")
        for mode in ("single", "project"):
            with tempfile.TemporaryDirectory() as tmp:
                row = probe(cli, path, mode == "project", Path(tmp))
                print(name, mode, row["result"])
                report[name+"/"+mode] = row
    output.write_text(json.dumps(report, sort_keys=True, indent=2) + "\n")
