"""Build only the six affected entry points. Run with the staged baseline helpers."""
import argparse
import gzip
import json
from pathlib import Path
import subprocess
import sys

from baseline import build, sha256_file


def main(compiler, out, upstream):
    out.mkdir()
    root = Path(__file__).resolve().parent
    extra = ["--upstream", upstream] if upstream else []
    sources = {}
    binaries = {}

    def compile_entry(name, label):
        exe = out/label
        sources[label] = build(compiler, name, exe)
        binaries[label] = sha256_file(exe)
        return exe

    def verify(name, *args):
        subprocess.run([sys.executable, "-B", root/name, *args], check=True, timeout=120)

    identity = sha256_file(compiler)
    topo = compile_entry("tsort", "tsort")
    verify("tsort_checks.py", topo)
    sort = compile_entry("sort", "sort")
    awk = compile_entry("goawk", "goawk")
    verify("byte_checks.py", sort, awk, out/"bytes.json", *extra)
    if upstream:
        verify("tsort_checks.py", upstream/"sbase/tsort", "--sbase")
        verify("unicode_checks.py", awk, upstream/"bin/goawk")
    # The frozen driver calls gzip.run "minigzip" and gzip.minigzip "minigzip-stream".
    mini = compile_entry("minigzip-stream", "minigzip")
    pigz = compile_entry("minigzip", "pigz")
    verify("gzip_checks.py", mini, pigz, *extra)
    unpack = compile_entry("unpigz", "unpigz")
    data = bytes(range(256))
    result = subprocess.run([unpack, "-c"], input=gzip.compress(data, mtime=0),
                            capture_output=True, timeout=5)
    if (result.returncode, result.stdout, result.stderr) != (0, data, b""):
        raise ValueError("unpigz binary stdout")
    if identity != sha256_file(compiler) or any(sha256_file(out/k) != v for k,v in binaries.items()):
        raise ValueError("compiler or programs changed during validation")
    report = dict(compiler=identity, sources=sources, binaries=binaries,
                  streams=sha256_file(out/"bytes.json"), upstream=bool(upstream))
    (out/"receipts.json").write_text(json.dumps(report, sort_keys=True, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--upstream", type=Path, help="also run against locally built original CLIs")
    opts = parser.parse_args()
    main(opts.compiler.resolve(), opts.out.resolve(), opts.upstream.resolve() if opts.upstream else None)
