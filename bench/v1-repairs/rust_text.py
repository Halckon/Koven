"""Run selected upstream Rust integration tests against both CLIs, with no argument relay."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from stage import HERE

sys.path.insert(0, str(HERE.parents[1]/"scripts"))
from bench_run import sha256_file


SUITES = {
    "xsv": (["test_" + name + "::" for name in ("count", "select", "fmt", "slice", "fixlengths", "sort", "search")],
            "e2756645d02b72639d78969ca97139f40476088275c5fff665d0b724fb5c103f"),
    "xsv-slice": (["test_slice::", "test_stats::"],
                  "0f6ef9dc480c7bc2c1b7bd9c4ebcef6d7f31502b2c815828b6d70d16e1c3b581"),
    "xsv-join": (["test_join::", "test_select::", "test_flatten::", "test_table::", "test_headers::", "test_frequency::"],
                 "069aea8f2a03ba2f591f43f4127346c982e598656c2819fab536f6835dcd5fe5"),
    "rg": (["max_columns", "encoding", "byte_offset", "utf16", "crlf", "notutf8"],
           "17b5bfe7ec8e869949652dfedc9640a66743ead7d6ca1bbeff7c641638793b80"),
}
PATH_TEST = "json::notutf8"


def run(name, driver, app):
    filters, inventory = SUITES[name]
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        # xsv resolves the executable relative to the test binary. rg uses
        # the runtime Cargo variable. Each side gets fresh fixture directories.
        test = root/"test"
        shutil.copy(driver, test)
        (root/name.split("-")[0]).symlink_to(app)
        env = dict(os.environ, TMPDIR=tmp)
        env.pop("CROSS_RUNNER", None)
        if name == "rg":
            env["CARGO_BIN_EXE_rg"] = str(app)
        else:
            # A zero QuickCheck count reports success without launching xsv.
            env = {k: v for k, v in env.items() if not k.startswith("QUICKCHECK_")}
            env.update(QUICKCHECK_TESTS="100", QUICKCHECK_MAX_TESTS="10000",
                       QUICKCHECK_MIN_TESTS_PASSED="100")
        proc = subprocess.run([test, *filters, "--test-threads=1", "--format=pretty"],
                              cwd=root, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, errors="replace", timeout=300)
        results = re.findall(r"^test (\S+) \.\.\. (ok|FAILED|ignored)$", proc.stdout, re.MULTILINE)
        ids = sorted(key for key, result in results)
        if len(set(ids)) != len(ids) or sha256("\n".join(ids).encode()).hexdigest() != inventory:
            raise ValueError(("incomplete Rust test inventory", name, proc.stdout[-2000:]))
        tests = dict(results)
        if proc.returncode and "FAILED" not in tests.values():
            raise ValueError((name, proc.returncode, proc.stdout[-2000:]))
        if proc.returncode:
            print(proc.stdout[proc.stdout.find("failures:"):][-3000:], file=sys.stderr)
        if name == "rg" and sys.platform == "darwin":
            # Upstream explicitly returns before attempting its non-UTF-8 filename.
            if tests[PATH_TEST] != "ok":
                raise ValueError(tests[PATH_TEST])
            tests[PATH_TEST] = "skipped-by-upstream"
        return dict(binary=sha256_file(app), status=proc.returncode, tests=tests)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", choices=SUITES)
    for arg in ("driver", "reference", "candidate", "output"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    report = {"driver": sha256_file(args.driver)}
    for side in ("reference", "candidate"):
        result = run(args.program, args.driver, getattr(args, side).resolve())
        report[side] = result
        nonpassing = {k: v for k, v in result["tests"].items() if v != "ok"}
        print(args.program, side, len(result["tests"])-len(nonpassing), "passed", nonpassing)
    args.output.write_text(json.dumps(report, sort_keys=True, indent=2) + "\n")
    for side in ("reference", "candidate"):
        result = report[side]
        if result["status"] or set(result["tests"].values()) - {"ok", "skipped-by-upstream"}:
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
