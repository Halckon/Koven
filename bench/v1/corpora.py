"""Replay the pinned interpreters' real scripts with isolated input and output."""
import argparse
from collections import Counter
from decimal import Decimal
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from baseline import build, sources, HERE
from candidate import REV, candidate as candidate_compiler
from bench_run import sha256_file, write_json_atomic


def digest(data):
    return hashlib.sha256(data).hexdigest()


# No host environment contents are exposed in receipts or argv.
JQ_ENV = dict(PAGER="less")


def execute(command, cwd, stdin):
    # Some upstream cases print environment variables or write relative paths.
    # Give both sides the same minimal environment and separate disposable cwd.
    env = dict(PATH="/usr/bin:/bin", HOME=str(cwd), LC_ALL="C", TZ="UTC", **JQ_ENV)
    try:
        p = subprocess.run(command, cwd=cwd, input=stdin, env=env, capture_output=True, timeout=8)
        return p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        return None, b"", b"timeout"


def lox_cases(root):
    # clox excludes early chapters, non-tests and benchmark programs in test.dart.
    for path in sorted((root / "test").rglob("*.lox")):
        rel = path.relative_to(root / "test")
        if rel.parts[0] in ("scanning", "expressions", "benchmark"):
            continue
        src = path.read_bytes()
        if b"// nontest" in src:
            continue
        yield rel.as_posix(), src, [path], b"", None


def lox_golden(src, result):
    status, output, error = result
    want = []
    errors = set()
    runtime = None
    for i, line in enumerate(src.splitlines(), 1):
        text = re.search(rb"// expect: ?(.*)", line)
        if text:
            want.append(text[1] + b"\n")
        msg = re.search(rb"// (Error.*)", line)
        if msg:
            errors.add((i, msg[1]))
        msg = re.search(rb"// \[(?:c )?line (\d+)\] (Error.*)", line)
        if msg:
            errors.add((int(msg[1]), msg[2]))
        msg = re.search(rb"// expect runtime error: (.+)", line)
        if msg:
            runtime = i, msg[1]
    if output != b"".join(want):
        return False
    if runtime is not None:
        where = re.search(rb"\[line (\d+)\]", error)
        return status == 70 and bool(where) and (int(where[1]), error.splitlines()[0]) == runtime
    if errors:
        actual = {(int(n), msg) for n, msg in re.findall(rb"^\[line (\d+)\] (Error.+)", error, re.M)}
        return status == 65 and actual == errors and len(error.splitlines()) == len(errors)
    return status == 0 and not error


def awk_cases(root):
    # Mirror input selection from goawk_test.go. Also retain the four GNU
    # extension cases outside the upstream Go suite in a separate group.
    for p in sorted(root.glob("[pt].*")):
        path = "test.countries" if p.name.startswith("p.") else "test.data"
        yield "awk/" + p.name, p.read_bytes(), ["-f", "testdata/"+p.name, "testdata/"+path], b"", root / "output" / p.name
    for p in sorted((root / "gawk").glob("*.awk")):
        stdin = p.with_suffix(".in")
        group = "extra" if p.stem in ("hex2", "rscompat", "rsstart2", "strtod") else "gawk"
        yield group + "/" + p.stem, p.read_bytes(), ["-v", "srcdir=testdata/gawk", "-f", "testdata/gawk/" + p.name], (
            stdin.read_bytes() if stdin.exists() else b""), p.with_suffix(".ok")


def normalize_awk(key, data):
    data = data.replace(b"\r\n", b"\n")
    if key in {"awk/p.43", "awk/t.in1", "awk/t.in2", "awk/t.intest2",
               "gawk/arryref2", "gawk/delargv", "gawk/delarpm2", "gawk/forref"}:
        data = b"\n".join(sorted(data.rstrip(b"\n").split(b"\n"))) + b"\n"
    return data


def jq_cases(root):
    for path in sorted((root / "tests").glob("*.test")):
        lines = path.read_bytes().split(b"\n")
        i = 0
        while i < len(lines):
            if not lines[i] or lines[i].startswith(b"#"):
                i += 1
                continue
            start = i
            while i < len(lines) and lines[i]:
                i += 1
            group = lines[start:i]
            if len(group) < 2:
                raise ValueError((path, start + 1, group))
            bad = group[0].startswith(b"%%FAIL")
            program = group[int(bad)]
            stdin = b"null\n" if bad else group[1] + b"\n"
            yield f"{path.stem}/{start+1}", program, ["-c", "--", os.fsdecode(program)], stdin, (
                (group[0], group[2]) if bad else [s for s in group[2:] if not s.startswith(b"#")])


def decoded(output):
    # Preserve booleans, multiplicity, ordering and all object members.
    def typed(value):
        if isinstance(value, dict):
            return ("object", {k: typed(v) for k, v in value.items()})
        if isinstance(value, list):
            return ("array", [typed(v) for v in value])
        return (type(value).__name__, value)

    return [typed(json.loads(line, parse_int=Decimal, parse_float=Decimal))
            for line in output.split(b"\n") if line.strip()]


def jq_golden(row, golden, *, runtime_end=False):
    code, data, error = row
    if isinstance(golden, tuple):
        flag, diagnostic = golden
        return code == 3 and not data and bool(error) and (
            b"IGNORE MSG" in flag or diagnostic in error)
    try:
        terminal = code == 5 and runtime_end and error.startswith(b"jq: error (at ")
        return (terminal or code == 0) and decoded(data) == decoded(b"\n".join(golden))
    except (ValueError, UnicodeError):
        return False


def awk_error(data, source):
    # The library returns an error string, whereas the CLI renders a full
    # location and source excerpt. Retain coordinates and the full message.
    head = re.match(re.escape(os.fsencode(source))+rb":(\d+):(\d+): ([^\n]+)\n",data)
    if head:
        return b"parse error at "+head[1]+b":"+head[2]+b": "+head[3]
    return data.removesuffix(b"\n")


def awk_golden(key, row, golden):
    if not golden.is_file():
        return None
    code, data, err = row
    expected = normalize_awk(key, golden.read_bytes())
    if key.startswith("awk/"):
        error = key in ("awk/t.exit", "awk/t.exit1", "awk/t.gsub4", "awk/t.split3")
        if code is None or code < 0 or (code != 0) != error:
            return False
        data = data.replace(b"\0", b"<00>")
    else:
        # GNU fixtures compare library diagnostics. Keep differences from
        # the CLI's source location and formatting separate from output.
        if code is None or code < 0 or (code and not err):
            return False
        data += awk_error(err, "testdata/gawk/"+key.split("/")[1]+".awk") if code else err
    return normalize_awk(key, data) == expected


def needs_bytes(row):
    return row[0] == 64 and b"non-UTF-8 stdout; use --bytes-to" in row[2]


def describe(row):
    code, stdout, stderr = row
    return dict(status=code, stdout=digest(stdout), stderr=digest(stderr),
                preview=repr(stdout[:120]), diagnostic=repr(stderr[:150]))


def jq_reference(root, ref):
    # jq_test.c accepts an invalid jq_next() after the last expected value,
    # including a runtime error. Confirm each whole suite before considering
    # this path, then still demand exact CLI status and diagnostic parity.
    suites = {}
    expected = Counter(k.split("/")[0] for k,*_ in jq_cases(root))
    for name,n in sorted(expected.items()):
        status, stdout, stderr = execute([ref,"-L",root/"tests/modules","--run-tests",
                                          root/"tests"/(name+".test")],root,b"")
        summary = f"{n} of {n} tests passed (0 malformed, 0 skipped)".encode()
        if status or summary not in stdout.splitlines() or status is None:
            raise ValueError((name,status,stdout[-180:],stderr[-180:]))
        suites[name] = dict(cases=n,status=status,stdout=digest(stdout),stderr=digest(stderr))
    return suites


def jq_files(root):
    return {p.relative_to(root).as_posix(): sha256_file(p)
            for p in sorted((root / "tests").rglob("*"))
            if p.is_file() and (p.suffix == ".test" or "modules" in p.relative_to(root).parts)}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("name", choices=["jq", "lox", "goawk"])
    parser.add_argument("--filter", default="")
    args = parser.parse_args()
    work = args.work.resolve()
    up = work / "upstream"
    compiler = candidate_compiler(work)
    name = args.name
    out = Path(tempfile.mkdtemp(dir=work, prefix=name + "-corpus-"))
    print(out, flush=True)
    exe = out / name
    source = build(compiler, name, exe)
    if name == "lox":
        root = up / "craftinginterpreters"
        ref = up / "bin/clox"
        cases = lox_cases(root)
    elif name == "jq":
        root = work / "extended/ref/jq"
        ref = up/"bin/jq"
        cases = jq_cases(root)
    else:
        root = up / "goawk/testdata"
        ref = up / "bin/goawk"
        cases = awk_cases(root)
    report = dict(revision=REV, compiler=sha256_file(compiler), source=source,
                  driver=sha256_file(Path(__file__)), reference=sha256_file(ref),
                  candidate=sha256_file(exe), cases={}, selected=args.filter)
    if name == "jq":
        report.update(fixtures=jq_files(root), forwarded=JQ_ENV, suites=jq_reference(root,ref))
    if name == "goawk":
        report["transport"] = {name:sha256_file(HERE/name) for name in ("host_io.py","host_awk.py")}
    count = Counter()
    with tempfile.TemporaryDirectory() as temp:
        a, b = [Path(temp) / side for side in ("upstream", "candidate")]
        for directory in (a, b):
            if name == "goawk":
                shutil.copytree(root, directory / "testdata")
            else:
                directory.mkdir()
        for key, src, flags, stdin, golden in cases:
            if not re.search(args.filter, key):
                continue
            refargs = ["-L", root / "tests/modules", *flags] if name == "jq" else flags
            expected = execute([ref, *refargs], a, stdin)
            actual = execute([exe, *refargs], b, stdin)
            status_ok = expected[0] is not None and expected[0] >= 0 and expected[0] == actual[0]
            exact = status_ok and expected == actual
            differential = exact
            if name == "lox":
                valid = lox_golden(src, expected)
                golden_ok = lox_golden(src, actual)
            elif name == "goawk":
                left, right = normalize_awk(key, expected[1]), normalize_awk(key, actual[1])
                differential = status_ok and left == right and expected[2] == actual[2]
                valid = awk_golden(key, expected, golden)
                golden_ok = awk_golden(key, actual, golden)
            else:
                terminal = expected[0] == 5 and key.split("/")[0] in report["suites"]
                valid = jq_golden(expected, golden, runtime_end=terminal)
                golden_ok = jq_golden(actual, golden, runtime_end=terminal)
                if not terminal and not isinstance(golden, tuple):
                    try:
                        differential = (status_ok and expected[2] == actual[2]
                                        and decoded(actual[1]) == decoded(expected[1]))
                    except (ValueError, UnicodeError):
                        differential = False
            match = bool(valid and golden_ok and status_ok and differential)
            entry = dict(program=digest(src), stdin=digest(stdin), reference=describe(expected),
                         candidate=describe(actual), valid=valid, exact=exact, match=match,
                         differential=differential, golden=golden_ok)
            if name == "jq":
                entry["runtime_end"] = terminal
                entry["fixture"] = digest(b"\n".join(golden))
            if name == "jq" and not match and valid and not terminal:
                # V1 has no getenv. Only the fixture's explicit PAGER value
                # is forwarded. The unmodified CLI result remains primary.
                other = execute([exe, "--argjson", "ENV", json.dumps(JQ_ENV), *refargs], b, stdin)
                equivalent = other == expected
                if not isinstance(golden, tuple):
                    try:
                        equivalent = (other[0] == expected[0] and other[2] == expected[2]
                                      and decoded(other[1]) == decoded(expected[1]))
                    except (ValueError, UnicodeError):
                        equivalent = False
                entry["adapter"] = describe(other)
                entry["adapted"] = bool(equivalent and jq_golden(other, golden))
            if name == "goawk":
                pipe = actual[0] == 64 and b"unsupported: external command" in actual[2]
                if needs_bytes(actual) or pipe:
                    transport = "host_awk.py" if pipe else "host_io.py"
                    entry["transport"] = transport
                    other = execute([sys.executable,HERE/transport,exe,*flags], b, stdin)
                    entry["adapter"] = describe(other)
                    entry["adapted"] = bool(valid and awk_golden(key,other,golden) and other==expected)
                if key.startswith("awk/"):
                    entry["file_input"] = sha256_file(root.parent / flags[-1])
                entry["golden_file"] = sha256_file(golden) if golden.is_file() else None
            if key in report["cases"]:
                raise ValueError("duplicate case " + key)
            report["cases"][key] = entry
            count[(key.split("/")[0] if name != "lox" else str(expected[0]), valid, match)] += 1
    expected_count = {"goawk": 464, "jq": 738, "lox": 246}.get(name)
    if not report["cases"] or (expected_count and not args.filter and len(report["cases"]) != expected_count):
        raise ValueError("unexpected corpus size")
    if (source != sources(name) or sha256_file(candidate_compiler(work)) != report["compiler"]
            or sha256_file(ref) != report["reference"] or sha256_file(exe) != report["candidate"]
            or (name == "jq" and jq_files(root) != report["fixtures"])):
        raise ValueError("interpreter or fixture changed during replay")
    write_json_atomic(out / "comparison.json", report)
    print(count)
    print(sum(r["match"] for r in report["cases"].values()), "/", len(report["cases"]))
    return int(any(not r["match"] or not r["valid"] for r in report["cases"].values()))


if __name__ == "__main__":
    raise SystemExit(main())
