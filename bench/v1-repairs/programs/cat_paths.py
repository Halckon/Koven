"""Compare cat with sbase, including mixed diagnostics and output ordering."""
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import os
import platform
import sys

from cat_checks import run
from tsort_paths import cases, digest, fixtures, directory_stdin


def check(original, candidate, report):
    os.environ["LC_ALL"] = "C"
    binaries = digest(original), digest(candidate)
    if binaries[0] == binaries[1]:
        raise ValueError("expected distinct binaries")
    rows = []
    with TemporaryDirectory(dir=report.parent) as temp:
        work = Path(temp)
        fixtures(work)

        def compare(group, mode, args):
            def invoke(exe):
                if mode == "dirfd":
                    return directory_stdin("cat", exe, work, args)
                return run(exe, work, args, b"\xff\0", mode)
            ref, got = invoke(original), invoke(candidate)
            if ref[0] != 1 or (mode != "append-merge" and not ref[2]):
                raise ValueError(("expected sbase read/open error", args, ref))
            if group == "host":
                fallback = "No such file or directory" if "/" in args[0] else "file operation failed"
                limit = (1, b"", f"cat: open {args[0]}: {fallback}\n".encode())
                if got not in (ref, limit):
                    raise ValueError(("unexpected host result", args, ref, got))
            rows.append(dict(group=group, mode=mode, args=args, reference=repr(ref),
                             candidate=repr(got), match=ref == got))

        for group, args in cases(work):
            if group in ("usage", "input", "directory-stdin"):
                continue
            compare(group, "pipe", args)
            if group != "host":
                compare(group, "append-merge", ["-u", "--", "input", args[-1], "-", "odd", "-"])
        for args in ([], ["--"], ["/dev/stdin"], ["-"], ["-u", "-", "-"], ["-", "input", "input/child", "-"]):
            compare("directory-stdin", "dirfd", args)
    if binaries != (digest(original), digest(candidate)) or len(rows) != 61:
        raise ValueError("incomplete replay or executable changed")
    with report.open("x") as f:
        json.dump(dict(system=platform.system(), machine=platform.machine(), driver=digest(Path(__file__)),
                       original=binaries[0], candidate=binaries[1], cases=rows), f, ensure_ascii=False, indent=2)
        f.write("\n")
    for group in dict.fromkeys(r["group"] for r in rows):
        subset = [r for r in rows if r["group"] == group]
        print(group, sum(r["match"] for r in subset), "/", len(subset))
    return int(any(not r["match"] for r in rows if r["group"] != "host"))


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
