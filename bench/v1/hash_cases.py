"""Functional interoperability on the public inputs of the two checksum tools."""
from collections import Counter
import hashlib
import json
from pathlib import Path
import sys
import tempfile

from baseline import build
from candidate import REV, candidate as candidate_compiler
from check import execute, sha256_file, write_json_atomic


def main():
    work = Path(sys.argv[1]).resolve()
    up = work / "upstream"
    compiler = candidate_compiler(work)
    out = Path(tempfile.mkdtemp(dir=work, prefix="hash-"))
    print(out, flush=True)
    report = dict(revision=REV, compiler=sha256_file(compiler), driver=sha256_file(Path(__file__)),
                  programs={}, cases={})
    for name, vectors in (("b2sum", up / "blake2/testvectors/blake2-kat.json"),
                          ("b3sum", up / "BLAKE3/test_vectors/test_vectors.json")):
        source = build(compiler, name, out / name)
        report["programs"][name] = dict(source=source, vectors=sha256_file(vectors),
                                        binary=sha256_file(out/name), reference=sha256_file(up/"bin"/name))

    def compare(name, key, args, stdin, expected=None):
        want = execute([up / "bin" / name, *args], stdin)
        if want[0] or want[2] or not want[1] or (expected is not None and want[1] != expected):
            raise ValueError(f"reference disagrees with vector {key}")
        got = execute([out / name, *args], stdin)
        if key in report["cases"]:
            raise ValueError("duplicate vector " + key)
        message = stdin if name == "b2sum" else data.read_bytes()
        report["cases"][key] = dict(match=want == got, message_sha256=hashlib.sha256(message).hexdigest(),
                                    bytes=len(message), stdin_sha256=hashlib.sha256(stdin).hexdigest(),
                                    expected=hashlib.sha256(want[1]).hexdigest(),
                                    status=got[0], stderr=got[2][:160].decode(errors="replace"),
                                    actual=hashlib.sha256(got[1]).hexdigest())

    # The reference b2sum CLI exposes the four unkeyed modes. Its standalone
    # library's keyed and BLAKE2X tests run in the upstream C self-test.
    rows = json.loads((up / "blake2/testvectors/blake2-kat.json").read_text())
    for mode in ("blake2b", "blake2s", "blake2bp", "blake2sp"):
        selected = [v for v in rows if v["hash"] == mode and not v["key"]]
        if len(selected) != 256:
            raise ValueError("unexpected BLAKE2 corpus")
        for i, vector in enumerate(selected):
            compare("b2sum", f"{mode}/{i}", ["-a", mode], bytes.fromhex(vector["in"]),
                    (vector["out"] + "  -\n").encode())
        for length in (8, 128, 248):
            for size in (0, 511, 512, 513, 1024, 8193):
                compare("b2sum", f"{mode}/tag/{length}/{size}", ["-a", mode, "-l", str(length), "--tag"],
                        bytes(i % 251 for i in range(size)))

    vectors = json.loads((up / "BLAKE3/test_vectors/test_vectors.json").read_text())
    if len(vectors["cases"]) != 35:
        raise ValueError("unexpected BLAKE3 corpus")
    data = out / "input"
    for case in vectors["cases"]:
        size = case["input_len"]
        data.write_bytes(bytes(i % 251 for i in range(size)))
        for key, args, stdin in (("hash", [], b""), ("keyed_hash", ["--keyed"], vectors["key"].encode()),
                                 ("derive_key", ["--derive-key", vectors["context_string"]], b"")):
            n = len(case[key]) // 2
            compare("b3sum", f"{key}/{size}", [*args, "--length", str(n), "--no-names", data],
                    stdin, (case[key] + "\n").encode())
        compare("b3sum", f"seek/{size}", ["--seek=63", "--length=67", "--no-names", data],
                b"", (case["hash"][126:260] + "\n").encode())
    write_json_atomic(out / "comparison.json", report)
    print(Counter((k.split("/")[0], v["match"]) for k, v in report["cases"].items()))
    return int(any(not item["match"] for item in report["cases"].values()))


if __name__ == "__main__":
    raise SystemExit(main())
