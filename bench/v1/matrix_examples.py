"""Validate full products without timing on the native runner."""
from pathlib import Path
import sys

sys.path.insert(0, str(Path.cwd()/"repair/bench/v1-repairs"))
import matrix_costs as matrix

cli, replay, work, output = (Path(arg).resolve() for arg in sys.argv[1:])
root = work/"products"
root.mkdir()
matrix.FLAGS = ["-O2"]
paths = matrix.build(cli, replay, work/"upstream", root)
hashes = {k: matrix.sha256_file(v) for k, v in paths.items()}
results = {n: matrix.check(root, n, paths["installed"]) for n in matrix.CHECK_SIZES}
if any(matrix.sha256_file(p) != hashes[k] for k, p in paths.items()):
    raise ValueError("matrix inputs changed")
matrix.save(output, dict(checks=results, hashes=hashes, plb2=matrix.PLB2, flags=matrix.FLAGS))
print(len(results), "complete products")
