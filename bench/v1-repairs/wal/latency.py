"""Pair clean WAL timings with separate monotonic probes on the audited projects."""
import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
from tempfile import mkdtemp
import time

import probe
import timing
from probe import COUNT, inspect, sha
from timing import MIN_ROUNDS, invoke, linux_launcher, noise_rules, schedule, statistics

SIDES = ["control", "candidate"]
CAPACITIES = [4096, 65536]
BATCHES = 3
EXPECTED = ("".join(f"INSERTED {i}\n" for i in range(1, COUNT+1)) + "DELETED\n"*COUNT).encode()


def verify(root, compiler, audited):
    """Check clean inputs against probe.py, including the added control syncs."""
    for side in SIDES:
        row = audited[side]
        clean = root / side / "clean"
        files = probe.sources(clean)
        if side == "control":
            original = root / "original/clean/src/server/wal.ko"
            if (clean / "src/server/wal.ko").read_text() != probe.instrument(original.read_text(), side, False):
                raise ValueError("control sync policy changed")
            files["src/server/wal.ko"] = sha(original)
        if (row["mode"] != side or row["compiler_sha256"] != sha(compiler)
                or row["probe_sha256"] != sha(Path(probe.__file__))
                or row["binaries"]["clean"] != sha(root / side / "clean.bin")
                or files.pop("src/server/cost.ko") != sha256(probe.ENTRY.encode()).hexdigest()
                or row["source_digest"] != sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()):
            raise ValueError(f"{side} audit inputs changed")
    digests, segments = {}, {}
    for size in CAPACITIES:
        for side in SIDES:
            row, = [r for r in audited[side]["rows"] if (r["segment"], r["payload"]) == (size, 32)]
            if (segments.setdefault(size, row["segments"]) != row["segments"]
                    or row["allocation_bytes"] != size * row["segments"]
                    or row["file_syncs"] != row["segments"] + 2*COUNT or row["directory_syncs"] != row["segments"]
                    or row["publication_bytes"] != (2*COUNT if side == "candidate" else 0)
                    or digests.setdefault(size, row["normalized_wal_sha256"]) != row["normalized_wal_sha256"]):
                raise ValueError("unmatched WAL, sync or publication contract")
    return digests


def replace_once(code, marker, replacement):
    if code.count(marker) != 1:
        raise ValueError("unexpected WAL boundary: " + marker)
    return code.replace(marker, replacement)


def build_profile(root, out, compiler, side):
    """Accumulate elapsed ns in the scratch Journal. Emit once after the last reply."""
    project = out / side
    shutil.copytree(root / side / "clean", project)
    server = project / "src/server"
    wal = server / "wal.ko"
    code = probe.after(wal.read_text(), "package server", "import koven.time.markNow")
    # Allocation includes preparing the blank segment, but excludes both syncs.
    candidate = side == "candidate"
    allocation = (("val file = this.path(number)", "val result = File.writeBytes(file,blank)",
                   "if (result is Err) return false") if candidate else
                  ("if (!persist(this.path(number),blank)) return false",))
    stages = {
        "allocate": ("val blank = segmentBytes(this.capacity)", *allocation),
        "allocationSync": ("val synced = File.sync(file)", 'if (synced is Err) walFailure("allocation sync")'),
        "directorySync": ("val linked = Directory.sync(this.root)", 'if (linked is Err) walFailure("directory sync")'),
        "recordSync": ("val synced = File.sync(file)", 'if (synced is Err) walFailure("segment sync")'),
    }
    if candidate:
        stages["positioned"] = ("val result = File.writeBytesAt(file,start.toLong(),data)",
                                'if (result is Err) walFailure("segment write")')
        stages["publish"] = ("val published = File.writeBytesAt(file,start.toLong(),flag)",
                             'if (published is Err) walFailure("segment publish")')
    else:
        stages["whole"] = ('if (!persist(this.path(segment),this.image)) walFailure("segment write")',)
    for name, lines in stages.items():
        block = "\n        ".join(lines)
        code = replace_once(code, block, f"val {name}Start = markNow()\n        {block}\n"
                            f"        this.{name}Ns = this.{name}Ns+{name}Start.elapsedNow().inWholeNanoseconds")
    fields = "".join(f"var {name}Ns: Long, " for name in stages)
    initial = "Journal(" + "0L,"*len(stages)
    code = replace_once(code, "class Journal(", "class Journal(" + fields)
    wal.write_text(replace_once(code, "= Journal(", "= " + initial))
    recovery = server / "recovery.ko"
    recovery.write_text(replace_once(recovery.read_text(), "= Journal(", "= " + initial))
    entry = probe.after(probe.ENTRY, "package server", "import koven.io.*", "import koven.time.markNow")
    entry = replace_once(entry, "if (args.size != 3)", """if (args.size == 0) return
    val started = markNow()
    if (args.size != 3)""")
    values = " ".join("${q.log." + name + "Ns}" for name in stages)
    entry = probe.after(entry, "if (q.log.live != 0) exitProcess(6)",
                        "val total = started.elapsedNow().inWholeNanoseconds",
                        'val saved = File.writeText("profile.ns","${total} ' + values + '")',
                        "if (saved is Err) exitProcess(7)")
    (server / "cost.ko").write_text(entry)
    binary = out / (side + ".bin")
    subprocess.run([compiler, "build", "--project", project / "project.toml", "--entry",
                    "server.walCost", "-o", binary], check=True, cwd=out, timeout=90,
                   env=dict(os.environ, TMPDIR=str(out)))
    return binary, ["total", *stages]


def run(folder, binary, launcher, kind, size, digest, fields):
    folder.mkdir()
    empty = kind == "launch"
    argv = [str(binary)] + ([] if empty else [str(size), str(COUNT), "32"])
    start = time.time_ns()
    result = invoke(argv, folder, 90, b"" if empty else EXPECTED, launcher=launcher)
    stop = time.time_ns()
    if not result["ok"]:
        raise ValueError((argv, result))
    if empty:
        if list(folder.iterdir()):
            raise ValueError("launch probe performed I/O")
    elif inspect(folder, size, 32, start, stop)[1] != digest:
        raise ValueError("timed WAL differs from audit")
    metrics = {k: result[k] for k in ("wall_ms", "cpu_ms")}
    # Includes launch, I/O wait and descheduling. It is not a scheduler-only metric.
    metrics["wall_minus_cpu_ms"] = result["wall_ms"] - result["cpu_ms"]
    if kind == "profile":
        ns = list(map(int, (folder / "profile.ns").read_text().split()))
        if min(ns) < 0 or sum(ns[1:]) > ns[0]:
            raise ValueError("overlapping timing intervals")
        metrics.update({k+"_ms": v/1e6 for k, v in zip(fields, ns, strict=True)})
        metrics["other_ms"] = (ns[0] - sum(ns[1:]))/1e6
    return metrics


def describe(values):
    stats = statistics(values)
    return dict(**stats, p95=sorted(values)[math.ceil(.95*len(values))-1],
                noise=noise_rules("run_wall_ms", stats))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    receipt, compiler = args.receipt.resolve(), args.compiler.resolve()
    root = receipt.parent
    receipt_hash = sha(receipt)
    audited = json.loads(receipt.read_text())
    digests = verify(root, compiler, audited)
    args.out.mkdir(parents=True, exist_ok=True)
    out = Path(mkdtemp(dir=args.out.resolve(), prefix="latency-"))
    print(out, flush=True)
    launcher = linux_launcher(out) if sys.platform == "linux" else None
    profiles = {s: build_profile(root, out, compiler, s) for s in SIDES}
    profile_hashes = {s: sha(p) for s, (p, _) in profiles.items()}
    samples, summary = [], {}
    for kind in ("clean", "launch", "profile"):
        for size in ([0] if kind == "launch" else CAPACITIES):
            groups = {s: [] for s in SIDES}
            for batch in range(BATCHES):
                for i, _, side in schedule([size], SIDES, MIN_ROUNDS):
                    binary, fields = profiles[side]
                    if kind == "clean":
                        binary = root / side / "clean.bin"
                    folder = out / f"{kind}-{size}-{batch}-{i}-{side}"
                    metrics = run(folder, binary, launcher, kind, size, digests.get(size), fields)
                    samples.append(dict(kind=kind, segment=size, batch=batch, iteration=i, mode=side, **metrics))
                    if i:
                        groups[side].append(metrics)
            for side, rows in groups.items():
                key = f"{kind}-{size}-{side}"
                summary[key] = {k: describe([r[k] for r in rows]) for k in rows[0]}
                print(key, summary[key]["wall_ms"], flush=True)
            if kind == "clean":
                pairs = [b["wall_ms"] - a["wall_ms"] for a, b in zip(*groups.values(), strict=True)]
                summary[f"clean-{size}-paired"] = dict(candidate_minus_control_ms=describe(pairs),
                    batch_medians_ms=[statistics(pairs[j:j+MIN_ROUNDS])["median"]
                                      for j in range(0, len(pairs), MIN_ROUNDS)])
    verify(root, compiler, audited)
    if sha(receipt) != receipt_hash or any(sha(p) != profile_hashes[s] for s, (p, _) in profiles.items()):
        raise ValueError("receipt or profile binary changed during measurement")
    report = dict(host=platform.platform(), receipt_sha256=receipt_hash, compiler_sha256=sha(compiler),
                  scripts={p.name: sha(p) for p in map(Path, (__file__, timing.__file__, probe.__file__))},
                  profile_binaries=profile_hashes,
                  batches=BATCHES, rounds=MIN_ROUNDS, warmup_iteration=0,
                  normalized_wal_sha256=digests, samples=samples, summary=summary)
    (out / "latency.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
