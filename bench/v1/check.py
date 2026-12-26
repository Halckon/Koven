"""Run the pinned user programs against unmodified upstream executables."""
import argparse
import ast
import hashlib
import re
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from baseline import build, harness, HERE, REV, frozen
from bench_run import sha256_file, write_json_atomic

SBASE = "52f075d1fbaea818ae220cf90f800cde38d7fe44"
WORDS = "d8c5cf3af2f58f4ca8b4f6d59cfd3329f815c453"


def execute(argv, data=b"", timeout=30):
    result = subprocess.run(argv, input=data, capture_output=True, timeout=timeout)
    return result.returncode, result.stdout, result.stderr


def gnu_wc():
    found = shutil.which("gwc") or shutil.which("wc")
    if not found or not execute([found, "--version"])[1].startswith(b"wc (GNU coreutils) 9.12\n"):
        raise ValueError("GNU coreutils wc 9.12 required")
    return Path(found).resolve()


def cases(up, tmp):
    for opt in ([], ["-r"], ["-u"], ["-r", "-u"]):
        yield "sort", "lines" + "".join(opt), opt, b"z\na\n\naa\na\nb"
    yield "sort", "empty", [], b""
    yield "sort", "utf8", [], "中\nA\na\né\n".encode()
    yield "sort", "crlf", [], b"z\r\na\r\n"
    yield "sort", "numeric", ["-n"], b"10\n2\n"
    yield "sort", "numeric-unique", ["-n", "-u"], b"01\n1\n"
    yield "countwords", "mixed", [], b"Tea\tcoffee tea\nCOFFEE! tea"
    yield "countwords", "empty", [], b""
    yield "countwords", "unicode-case", [], "Été été".encode()
    yield "countwords", "upstream-eof", [], (up / "countwords/no_end_newline.txt").read_bytes()
    yield "mapreduce", "original", [], b""
    # Extract only the unconditional input/output pairs, never execute Perl.
    pairs = re.findall(r"""\['(\w+)',\s*'([^']*)',\s*\{IN_PIPE=>(['"][^'"]*['"])\},\s*\{OUT=>("[^"]*")\}\]""",
                       (up / "wc.pl").read_text().split("my @mbTests")[0])
    if len(pairs) != 16:
        raise ValueError("unexpected wc.pl case count")
    for key, flag, source, answer in pairs:
        data = ast.literal_eval("b" + source)
        flags = [flag] if flag else []
        if execute([gnu_wc(), *flags], data) != (0, ast.literal_eval("b" + answer), b""):
            raise ValueError("upstream wc.pl failed: " + key)
        yield "wc", key, flags, data
    for key, data in [("eof",b"x"), ("lf",b"x\n"), ("crlf",b"x\r\n"),
                      ("binary",b"\0x\xff y\n")]:
        path = tmp / key
        path.write_bytes(data)
        for flag in ("-c","-l","-w"):
            yield "wc", key+flag, [flag, str(path)], b""


def reduction(out, expected=None):
    """Allow independent workers to finish in any order, with causal events."""
    lines = out.splitlines(keepends=True)
    if not lines:
        raise ValueError("empty reduction")
    launches, sums, results = [],[],{}
    for line in lines[:-1]:
        item = re.fullmatch(rb'data segment ([0-9]+) is "([0-9]+)"\n',line)
        if item and int(item[1])==len(launches):
            launches.append(line)
            sums.append(sum(c-48 for c in item[2]))
            continue
        match = re.fullmatch(rb'processed segment ([0-9]+), result=([0-9]+)\n',line)
        if not match:
            raise ValueError(f"interleaved line or invalid event: {line[:96]!r}")
        idx = int(match[1])
        if idx>=len(launches) or idx in results or int(match[2])!=sums[idx]:
            raise ValueError("duplicate, early or incorrect worker result")
        results[idx] = line
    if len(launches)!=len(results) or lines[-1]!=f"Final sum result: {sum(sums)}\n".encode():
        raise ValueError("incomplete or incorrect reduction")
    if expected is not None and (len(launches),sum(sums))!=expected:
        raise ValueError("different reduction workload")
    return b"".join([*launches,*(results[i] for i in range(len(results))),lines[-1]])


def canonical(name, result, up):
    code, out, err = result
    if name == "countwords" and not code:
        out = subprocess.run([sys.executable, up / "countwords/normalize.py"],
                             input=out, capture_output=True, check=True).stdout
    if name == "mapreduce":
        out = reduction(out,(8,1342))
    return code, out, err


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("--corpus", action="store_true", help="also run upstream countwords x10")
    args = parser.parse_args()
    work = args.work.resolve()
    up = work / "upstream"
    compiler = frozen(work)
    os.environ["LC_ALL"] = "C"
    refs = {"sort": up / "sbase/sort", "countwords": up / "bin/countwords",
            "mapreduce": up / "bin/mapreduce", "wc": gnu_wc()}
    binaries = Path(tempfile.mkdtemp(dir=work, prefix="programs-"))
    for repo, rev in [("sbase", SBASE), ("countwords", WORDS)]:
        if subprocess.check_output(["git", "-C", up/repo, "rev-parse", "HEAD"]).decode().strip() != rev:
            raise ValueError(f"unexpected revision: {repo}")
        subprocess.run(["git", "-C", up/repo, "diff", "--exit-code", "HEAD", "--"], check=True)
    report = {"revision": REV, "harness": harness(), "corpus": args.corpus, "directory": binaries.name, "compiler": sha256_file(compiler),
              "driver": sha256_file(Path(__file__)), "programs": {}, "cases": {},
              "references": {"sbase": SBASE, "countwords": WORDS, "wc": "9.12",
                             "mapreduce": sha256_file(up / "mapreduce.md")}}
    for name, ref in refs.items():
        exe = binaries / name
        source = build(compiler, name, exe)
        report["programs"][name] = dict(reference=sha256_file(ref), source=source,
                                        binary=sha256_file(exe))
    with tempfile.TemporaryDirectory() as temp:
        for name, key, flags, data in cases(up, Path(temp)):
            expected = canonical(name, execute([refs[name], *flags], data), up)
            if expected[0] or expected[2]:
                raise ValueError((name, key, expected))
            try:
                raw = execute([binaries/name, *flags], data)
                actual = canonical(name, raw, up)
            except (ValueError, subprocess.CalledProcessError) as exc:
                actual = ("invalid output", str(exc), raw)
            except subprocess.TimeoutExpired:
                actual = ("timeout",)
            if name == "wc" and flags and Path(flags[-1]).parent == Path(temp):
                data = Path(flags[-1]).read_bytes()
            label = name + "/" + key
            report["cases"][label] = dict(match=actual == expected, input_sha256=hashlib.sha256(data).hexdigest(),
                                          reference=repr(expected),
                                          candidate=repr(actual))
            if expected != actual:
                print(label, expected, actual)
    if args.corpus:
        data = (up / "countwords/kjvbible.txt").read_bytes() * 10
        golden = (up / "countwords/output.txt").read_bytes()
        match = False
        for target in (refs["countwords"], binaries / "countwords"):
            try:
                output = canonical("countwords", execute([target], data, timeout=180), up)
                match = output == (0, golden, b"")
                reason = None if match else "exit, stderr or normalized output mismatch"
            except (subprocess.TimeoutExpired, subprocess.CalledProcessError) as exc:
                match, reason = False, str(exc)
            if not match and target == refs["countwords"]:
                raise ValueError(f"10x corpus mismatch: {target}")
        report["cases"]["countwords/10x"] = dict(match=match, reason=reason, lines=golden.count(b"\n"),
            input_sha256=hashlib.sha256(data).hexdigest(), output_sha256=hashlib.sha256(golden).hexdigest())
    write_json_atomic(binaries / "comparison.json", report)
    print(binaries / "comparison.json")
    failures = sum(not item["match"] for item in report["cases"].values())
    print(len(report["cases"]), "cases,", failures, "differences")
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(main())
