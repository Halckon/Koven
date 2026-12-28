"""Compare the deterministic timer replay and complete PLB2 products on the native runner."""
from hashlib import sha256
import json
import math
from pathlib import Path
import subprocess
import sys


def run(*args, data=b""):
    p = subprocess.run(args, capture_output=True, input=data, timeout=60, check=True)
    if not p.stdout or p.stderr:
        raise ValueError((args, p.stderr[:120]))
    return p.stdout


def digest(data):
    return sha256(data).hexdigest()


def timer(exe):
    from terminal_cases import traces

    rows = []
    for words in traces():
        data = (words+"\n").encode()
        rows.append([digest(data), digest(run(exe, "timer-trace", data=data))])
    # The complete macOS reference stream uses Bubble Tea 5fa601554 and its real Update.
    if len(rows) != 66 or digest(json.dumps(rows).encode()) != "71107f326e5e275e563068d81f76db8bb4ed89ac3931ae1cff50de15ef08eb30":
        raise ValueError("timer trace drift")
    return rows


def matrix(root):
    checks = {}
    for n in (1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 31, 63, 96, 127, 128, 255, 256):
        size = str(n)
        center = run(root/"upstream/bin/matmul", size)
        if run(root/"matmul", size) != center:
            raise ValueError(("center", n))
        reference = run(root/"samples", size)
        output = run(root/"matmul", size, "--dump")
        a = list(map(float, reference.splitlines()))
        b = list(map(float, output.splitlines()))
        if (len(a) != n*n or len(b) != n*n or not all(
                math.isfinite(x) and math.isclose(x, y, rel_tol=1e-12, abs_tol=1e-12)
                for x, y in zip(a, b))):
            raise ValueError(("matrix", n))
        checks[n] = dict(elements=n*n, center=center.decode(), reference=digest(reference),
                         actual=digest(output), max_error=max(abs(x-y) for x, y in zip(a, b)))
    return checks


if __name__ == "__main__":
    work, evidence, replay = (Path(arg).resolve() for arg in sys.argv[1:])
    sys.path.insert(0, str(replay))
    checks = dict(timer=timer(work/"events"), matrix=matrix(work))
    (evidence/"terminal-matrix.json").write_text(json.dumps(checks, indent=2)+"\n")
    print("timer", len(checks["timer"]), "matrix", len(checks["matrix"]))
