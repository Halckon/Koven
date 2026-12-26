"""Compare CLI effects, including failures, raw bytes, arguments and output files."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

from baseline import build, HERE, REV, frozen
from check import gnu_wc, sha256_file, write_json_atomic


def cases():
    data = b"\ta  b\rc\nd\x00e\xff\nlast"
    for flag in ("", "-l", "-c", "-m", "-w", "-L", "-clwmL", "--words"):
        for raw in (b"", b"one\r\ntwo", data):
            yield "wc", [flag] if flag else [], raw
    for flags in ([], ["-mcl"], ["--total=never"], ["--total=always"], ["--total=only"],
                  ["-Lw"], ["--bytes"], ["--lines"], ["--max-line-length"]):
        yield "wc", flags + ["a", "b", "empty"], b""
    for flags in (["missing","a"], ["a", "-", "b"], ["--files0-from=names"],
                  ["--files0-from=-"], ["-w", "--total=only","a"], ["-w", "none"]):
        yield "wc", flags, b"a\0b\0"
    for flags in ([], ["-u"], ["-"], ["a","empty","b"], ["a","-","b"],
                  ["raw"], ["missing", "b"], ["--","a"], ["-u","-","-"], ["-n"], ["a","raw","b"]):
        for raw in (b"no LF",b"ab\r\n",b"\xff\x00"):
            yield "cat", flags, raw
    for flags in ([], ["test"], ["a","missing"], ["term","raw"], ["","empty"], ["","a"],
                  ["","b"], ["rust","poem"], ["Rust","poem"], ["ǅ","poem"], ["β","poem"]):
        yield "minigrep", flags, b""
    for opt in ([],["-r"],["-u"],["-ru"],["-n"],["-nu"],["-f"],["-df"],["-i"],
                ["-c"],["-C"],["-m"],["-o","output"],["-k","2,2n"],["-t",":","-k","2,2n"]):
        for raw in (b"b\r\nA\nB\nA\nz", b"10.5\n2\n-10\n-2.1\n0\n2\n",
                    b"b 3\na 10\nz 1\n",b"z:2\na:10\nx:1\n"):
            yield "sort", opt, raw
    for opt in (["a","b"], ["--","a"], ["-m","b","a"], ["-o","output","a","b"]):
        yield "sort", opt, b""
    for raw in (b"a b\nb c",b"a b\tb\tc\n",b"1 2 2 1\n",b"x x",b"a b a c b c c d",
                b"deep a c d\n b\fdeep\vdeep c",b"single",b""):
        yield "tsort", [], raw
    yield "tsort", ["graph"], b""
    for size in (65534, 65535, 65536, 70000):
        yield "countwords", [], b"a" * size + b" "
    for data in (b"",b"x X\r\nY", "ÉCOLE école 汉字 狗\u3000狗".encode(),
                 "Σ σ Σ ǅ ǆ ß ẞ".encode(),b"\tbad\xffbad"):
        yield "countwords", [], data


def digest(data):
    return hashlib.sha256(data).hexdigest()


def run(exe, name, flags, stdin, root):
    output = root / "output"
    if output.exists():
        output.unlink()
    try:
        p = subprocess.run([name, *flags], executable=exe, cwd=root, input=stdin,
                           capture_output=True, timeout=20)
    except subprocess.TimeoutExpired:
        return {"timeout": True}
    # countwords orders equal-frequency words arbitrarily. Only sort within ties.
    stdout = p.stdout
    byteout = output.read_bytes() if output.is_file() else None
    if name == "cat" and flags[:2] == ["--bytes-to", "output"]:
        if byteout is None or stdout:
            return {"invalid_transport": True, "status": p.returncode}
        stdout, byteout = byteout, None
    if name == "countwords" and not p.returncode:
        import itertools
        ordered = []
        for _, group in itertools.groupby(stdout.splitlines(keepends=True), lambda x: x.rsplit(b' ',1)[-1]):
            ordered.extend(sorted(group))
        stdout = b"".join(ordered)
    return {"status":p.returncode, "stdout":repr(stdout), "stderr":repr(p.stderr),
            "file":repr(byteout) if byteout is not None else None}


def fixtures():
    fixture = {"a":b"short\r\nx", "b":b"\talpha beta\n", "empty":b"", "names":b"a\0b\0",
               "raw":b"one\0\xfftwo", "graph":b"a\tb c a\n"}
    fixture["poem"] = "Rust\r\nTrust me.\nǆ ǅ Ββ\n".encode()
    return fixture


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("--program", choices=["wc","cat","sort","tsort","countwords","minigrep"])
    args = parser.parse_args()
    work = args.work.resolve()
    compiler = frozen(work)
    up = work / "upstream"
    os.environ["LC_ALL"] = "C"
    os.environ.pop("IGNORE_CASE", None)
    out = Path(tempfile.mkdtemp(dir=work,prefix="cli-"))
    fixture = fixtures()
    for name,data in fixture.items():
        (out/name).write_bytes(data)
    # Homebrew names the program after the executable path. Use its wc symlink
    # to exercise the upstream diagnostic prefix without altering either stderr.
    native_wc = gnu_wc()
    link = out / "gnu" / "wc"
    link.parent.mkdir()
    link.symlink_to(native_wc)
    refs = dict(wc=link, minigrep=up/"bin/minigrep", countwords=up/"bin/countwords", sort=up/"sbase/sort",
                cat=up/"sbase/cat",tsort=up/"sbase/tsort")
    report = dict(revision=REV, compiler=sha256_file(compiler), driver=sha256_file(Path(__file__)),
                  fixtures={k:digest(v) for k,v in fixture.items()}, programs={}, cases={})
    for name, ref in refs.items():
        if args.program and name != args.program:
            continue
        exe = out/name
        source = build(compiler, name, exe)
        report["programs"][name] = dict(source=source, reference=sha256_file(ref),
                                      candidate=sha256_file(exe))
        failures = 0
        total = 0
        for case, flags, raw in cases():
            if name != case:
                continue
            expected = run(ref, name, flags, raw, out)
            if expected.get("timeout") or expected.get("status",0) < 0:
                raise ValueError((name,flags,expected))
            got = run(exe, name, flags, raw, out)
            if name == "cat" and flags != ["-n"]:
                adapted = run(exe, name, ["--bytes-to", "output", *flags], raw, out)
                report["cases"][f"cat-file/{total:03}"] = dict(
                    match=adapted == expected, reference=expected, candidate=adapted, args=flags, data=repr(raw))
            if name == "minigrep" and len(flags) == 2:
                os.environ["IGNORE_CASE"] = "1"
                want = run(ref, name, flags, raw, out)
                if want.get("timeout") or want.get("status", 0) < 0:
                    raise ValueError((name, flags, want))
                for mode, extra in (("env", []), ("argv", ["--ignore-case"])):
                    if mode == "argv":
                        del os.environ["IGNORE_CASE"]
                    actual = run(exe, name, [*flags, *extra], raw, out)
                    report["cases"][f"minigrep-{mode}/{total:03}"] = dict(
                        match=actual == want, reference=want, candidate=actual, args=flags)
            key = f"{name}/{total:03}"
            total += 1
            failures += expected != got
            report["cases"][key] = dict(match=got==expected, args=flags, data=repr(raw),
                                         reference=expected, candidate=got)
        print(name, total-failures, "/",total)
    write_json_atomic(out/"comparison.json", report)
    print(out)
    return int(any(not item["match"] for item in report["cases"].values()))


if __name__ == "__main__":
    raise SystemExit(main())
