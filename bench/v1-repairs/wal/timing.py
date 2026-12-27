"""Time uninstrumented executables only after the WAL byte audit has passed."""
import argparse
import json
from pathlib import Path
import sys
import time
from tempfile import mkdtemp

from probe import COUNT, inspect, sha

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "scripts"))
from bench_run import invoke, linux_launcher, schedule
from bench_compare import MIN_ROUNDS, noise_rules, statistics


def time_writes(receipt):
    audited = json.loads(receipt.read_text())
    root = receipt.parent
    out = Path(mkdtemp(dir=root, prefix="timing-"))
    launch = linux_launcher(out) if sys.platform == "linux" else None
    sides = ["original", "control", "candidate"]
    expected = ("".join(f"INSERTED {i}\n" for i in range(1, COUNT+1)) + "DELETED\n"*COUNT).encode()
    binaries = {s: root / s / "clean.bin" for s in sides}
    samples = []
    for i, capacity, side in schedule([4096, 65536], sides, MIN_ROUNDS):
        folder = out / f"{capacity}-{side}-{i}"
        folder.mkdir()
        command = [str(binaries[side]), str(capacity), str(COUNT), "32"]
        begin = time.time_ns()
        row = invoke(command, folder, 90, expected, launcher=launch)
        end = time.time_ns()
        if not row["ok"]:
            raise ValueError((command, row))
        _, digest, _ = inspect(folder, capacity, 32, begin, end)
        baseline = next(v for v in audited[side]["rows"]
                        if (v["segment"], v["payload"]) == (capacity, 32))
        if digest != baseline["normalized_wal_sha256"]:
            raise ValueError("timed WAL disagrees with audited records")
        if i:
            samples.append(dict(iteration=i, segment=capacity, mode=side, **row))
    summary = {}
    for side, binary in binaries.items():
        if sha(binary) != audited[side]["binaries"]["clean"]:
            raise ValueError("timed binary differs from audited build")
        for capacity in (4096, 65536):
            key = f"{capacity}-{side}"
            summary[key] = {}
            for metric in ("wall_ms", "cpu_ms", "peak_rss_kib"):
                stats = statistics([s[metric] for s in samples
                                    if s["segment"] == capacity and s["mode"] == side])
                summary[key][metric] = dict(**stats, noise=noise_rules("run_"+metric, stats))
            print(key, summary[key]["wall_ms"])
    (out / "timing.json").write_text(json.dumps(dict(
        receipt=sha(receipt), samples=samples, summary=summary), indent=2))
    print(out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path)
    time_writes(parser.parse_args().receipt.resolve())
