"""Run pinned upstream b3sum CLI assertions against two unmodified programs."""
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


TESTS = (
    "test_hash_one", "test_hash_one_tag", "test_hash_one_raw", "test_hash_length_and_seek",
    "test_raw_with_multi_files_is_an_error", "test_missing_files", "test_no_mmap",
    "test_check", "test_check_invalid_characters",
)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def run(source, deps, reference, candidate, output):
    if digest(source) != "9d836093bbc4fa7de131cb91427f5b4f67b71af50e394bb3734df7ca146a47dd":
        raise ValueError("unexpected upstream CLI test source")
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        test = root / "cli_tests"
        app = root / "b3sum"
        # env! embeds a path at compile time. Keep Cargo outputs untouched
        # and point the private link at one binary for each serial run.
        env = dict(os.environ, TMPDIR=directory, CARGO_BIN_EXE_b3sum=str(app), LC_ALL="C")
        args = ["rustc", "--edition=2021", "--test", "-O", source,
                "-L", "dependency=" + str(deps), "-o", test]
        for name in ("duct", "tempfile", "blake3", "hex"):
            lib, = deps.glob(f"lib{name}-*.rlib")
            args.extend(["--extern", name + "=" + str(lib)])
        subprocess.run(args, env=env, cwd=root, check=True, timeout=180)
        report = {"source": digest(source), "driver": digest(test)}
        for side, exe in (("reference", reference), ("candidate", candidate)):
            app.symlink_to(exe)
            proc = subprocess.run([test, "--test-threads=1", "--exact", *TESTS],
                                  cwd=root, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                  text=True, errors="replace", timeout=120)
            app.unlink()
            # A CLI diagnostic can appear between the test name and its status.
            listing = proc.stdout.split("\nfailures:\n")[0]
            rows = re.findall(r"^test (\S+) \.\.\. (?:(?!test )[^\n]*\n)*?(ok|FAILED|ignored)\b",
                              listing, re.M)
            if sorted(k for k, _ in rows) != sorted(TESTS):
                raise ValueError(("unexpected CLI inventory", side, proc.stdout[-1500:]))
            report[side] = dict(binary=digest(exe), status=proc.returncode, tests=dict(rows))
            failures = [k for k, v in rows if v != "ok"]
            print(side, len(rows) - len(failures), "/", len(rows), failures)
            if proc.returncode:
                print(proc.stdout[-1200:], file=sys.stderr)
    output.write_text(json.dumps(report, sort_keys=True, indent=2) + "\n")
    return int(any(report[s]["status"] or set(report[s]["tests"].values()) != {"ok"}
                   for s in ("reference", "candidate")))


if __name__ == "__main__":
    sys.exit(run(*(Path(x).resolve() for x in sys.argv[1:])))
