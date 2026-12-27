"""Validate the one known Linux filename limitation independently of the Rust runner."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def inspect(app, folder):
    proc = subprocess.run([app, "--path-separator", "/", "--json", r"(?-u)\xFF"],
                          cwd=folder, stdin=subprocess.DEVNULL, capture_output=True, timeout=5)
    messages = [json.loads(line)["data"] for line in proc.stdout.splitlines()
                if json.loads(line)["type"] == "match"]
    return proc.returncode, messages, proc.stderr


def verify(report, ref, app, status):
    if report["reference"]["status"] != 0 or set(report["reference"]["tests"].values()) != {"ok"}:
        raise ValueError("ripgrep reference failed")
    candidate = report["candidate"]
    if len(candidate["tests"]) != 22 or candidate["tests"].keys() != report["reference"]["tests"].keys():
        raise ValueError("incomplete ripgrep inventory")
    gaps = {k: v for k, v in candidate["tests"].items() if v != "ok"}
    passed = status == 0 and candidate["status"] == 0 and not gaps
    known = status == 1 and candidate["status"] == 101 and gaps == {"json::notutf8": "FAILED"}
    if not (passed or known):
        raise ValueError(("unexpected ripgrep failures", gaps))
    with tempfile.TemporaryDirectory() as folder:
        file = Path(folder)/os.fsdecode(b"foo\xffbar")
        file.write_bytes(b"quux\xffbaz")
        ref_code, rows, err = inspect(ref, folder)
        if ref_code or err or len(rows) != 1 or rows[0]["path"] != {"bytes": "Zm9v/2Jhcg=="}:
            raise ValueError("missing upstream non-UTF-8 filename match")
        code, matches, diag = inspect(app, folder)
        if passed and (code, matches, diag) != (ref_code, rows, err):
            raise ValueError("Rust test returned without exercising a raw filename")
        if known and (code != 2 or matches or diag != b"rg: .: file operation failed\n"):
            raise ValueError(("unexpected failure mode", code, matches, diag))
        # Same contents, only change the filename. This must restore exact matches.
        file.rename(Path(folder)/"foo")
        fixed = inspect(ref, folder)
        if fixed[0] or fixed[2] or len(fixed[1]) != 1 or inspect(app, folder) != fixed:
            raise ValueError("UTF-8 filename control failed")
    if known:
        print("::warning::json::notutf8 FAILED with a raw 0xff in the filename. Same data under foo passed.")
    return {"test": "json::notutf8", "candidate": code, "diagnostic": diag.decode(),
            "reference": ref_code, "renamed_control": True}


if __name__ == "__main__":
    receipt, ref, app, out = map(Path, sys.argv[1:5])
    result = verify(json.loads(receipt.read_text()), ref, app, int(sys.argv[5]))
    out.write_text(json.dumps(result, indent=2) + "\n")
