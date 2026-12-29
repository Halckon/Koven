"""Replay selected upstream regex inputs against the real CLI and the rewrite."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from corpora import awk_cases, awk_golden, digest, execute, jq_cases


REVISIONS = {
    "goawk": "3ac14d1fcb42a3a28b7b6d7c855edc33ae757c0c",
    "jq": "71c2ab509a8628dbbad4bc7b3f98a64aa90d3297",
}


def programs(tool, checkout, work):
    if tool == "jq":
        for key, source, args, data, _ in jq_cases(checkout):
            if key.startswith(("onig/", "manonig/")):
                yield key, source, args, data, None
        return
    root = work / "testdata"
    shutil.copytree(checkout / "testdata", root)
    for key, source, args, data, golden in awk_cases(root):
        if key.startswith(("awk/t.re", "awk/t.gsub", "awk/t.sub", "gawk/gsub",
                           "gawk/reg", "gawk/widesub", "gawk/anchgsub", "gawk/dfastress")):
            yield key, source, args, data, golden
    # Use the four timing programs for correctness only.
    for f in sorted(root.glob("tt.*regex*")):
        yield "timing/"+f.name, f.read_bytes(), ["-f", "testdata/"+f.name, "testdata/test.data"], b"", None


def check(tool, checkout, reference, candidate, output):
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=checkout, text=True).strip()
    if revision != REVISIONS[tool]:
        raise ValueError(("unexpected upstream revision", revision))
    rows = {}
    with tempfile.TemporaryDirectory() as tmp:
        ref, app = Path(tmp)/"reference", Path(tmp)/"candidate"
        ref.mkdir()
        app.mkdir()
        if tool == "goawk":
            shutil.copytree(checkout/"testdata", app/"testdata")
        for key, source, args, data, golden in programs(tool, checkout, ref):
            expected = execute([reference, *args], ref, data)
            if key in rows or expected[0] is None or expected[0] < 0:
                raise ValueError((key, expected[0]))
            if golden is not None:
                if not awk_golden(key, expected, golden):
                    raise ValueError(("reference disagrees with golden", key))
            elif tool == "goawk" and expected[0]:
                raise ValueError(("timing reference failed", key))
            actual = execute([candidate, *args], app, data)
            rows[key] = dict(program=digest(source), stdin=digest(data), exit=expected[0],
                             stdout=digest(expected[1]), stderr=digest(expected[2]),
                             golden=golden is not None, match=actual == expected)
    output.write_text(json.dumps(rows, indent=2, sort_keys=True)+"\n")
    failed = [key for key, row in rows.items() if not row["match"]]
    count = sum(row["golden"] for row in rows.values())
    print(tool, len(rows)-len(failed), "/", len(rows), "original goldens", count, failed)
    return int(bool(failed) or (len(rows), count) != ((43, 39) if tool == "goawk" else (57, 0)))


if __name__ == "__main__":
    sys.exit(check(sys.argv[1], *(Path(x).resolve() for x in sys.argv[2:])))
