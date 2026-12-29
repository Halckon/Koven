#!/usr/bin/env python3
"""Measure pinned native compilers serially against the same source and byte oracle."""

from __future__ import annotations

import argparse
import base64
from contextlib import ExitStack
from dataclasses import dataclass
from datetime import datetime, timezone
import math
import os
from pathlib import Path
import platform
import re
import signal
import subprocess
import sys
import tempfile
import time

from conformance_expectations import load_expectations, sha256_bytes
from e2_two_source_shadow_pilot import (
    detect_host_resources, rusage_maxrss_bytes, sha256_file, write_json_atomic,
)

ROOT = Path(__file__).resolve().parents[1]


@dataclass
class Program:
    source: bytes
    stdout: bytes
    stderr: bytes
    identity: dict


def load_programs(root: Path, names: list[str]) -> dict[str, Program]:
    corpus = root / "conformance"
    catalog = load_expectations(corpus / "expectations.json")["programs"]
    selected = names or sorted(catalog)
    if len(set(selected)) != len(selected):
        raise ValueError("duplicate --program")
    programs = {}
    for name in selected:
        if not re.fullmatch(r"[A-Za-z0-9_]+", name):
            raise ValueError(f"invalid program name {name!r}")
        spec = catalog.get(name)
        if spec is not None:
            if spec["kind"] != "run_ok":
                raise ValueError(f"{name} requires a run_ok oracle")
            directory = corpus / "programs" / name
            expected_path = corpus / spec["expected_file"]
        else:
            directory = root / "bench" / "workloads" / name
            expected_path = directory / "expected.txt"
        source = (directory / "main.ko").read_bytes()
        stdout = expected_path.read_bytes()
        identity = {
            "tier": 1 if spec is not None else 2,
            "source_sha256": sha256_bytes(source),
            "expected_sha256": sha256_bytes(stdout),
            "runtime_aggregate": name != "worker_pipeline",
        }
        if spec is not None:
            for key in ("source_sha256", "expected_sha256"):
                if identity[key] != spec[key]:
                    raise ValueError(f"{name} {key} differs from conformance expectations")
        stderr = (spec or {}).get("stderr", "").encode("utf-8")
        programs[name] = Program(source, stdout, stderr, identity)
    return programs


def schedule(programs: list[str], sides: list[str], rounds: int):
    """Round zero is warmup. Each program sees AB then BA in consecutive measured rounds."""
    for r in range(rounds + 1):
        offset = r % len(programs)
        for program in programs[offset:] + programs[:offset]:
            for side in sides if r == 0 or r % 2 else reversed(sides):
                yield r, program, side


def linux_launcher(scratch: Path) -> Path:
    """Compile once outside the measured cycles, using the native linker toolchain."""
    launcher = scratch / "bench-linux"
    subprocess.run(["/usr/bin/cc", "-std=c11", "-O2", str(ROOT / "scripts/bench_linux.c"),
                    "-o", str(launcher)], check=True)
    return launcher


def invoke(argv: list[str], cwd: Path, timeout: float, stdout: bytes, stderr: bytes = b"",
           launcher: Path | None = None, *, stdin_path: Path | None = None) -> dict:
    """Use a blocking wait4: polling would round short native launches up to the poll interval."""
    result = dict(ok=False, exit_code=None, timed_out=False, wall_ms=None, cpu_ms=None,
                  peak_rss_kib=None)
    with ExitStack() as files:
        out = files.enter_context(tempfile.TemporaryFile())
        err = files.enter_context(tempfile.TemporaryFile())
        pass_fds = ()
        if launcher:
            receipt = files.enter_context(tempfile.TemporaryFile())
            pass_fds = (receipt.fileno(),)
            argv = [str(launcher), str(receipt.fileno()), *argv]

        def timed_out(_signal, _frame):
            result["timed_out"] = True
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

        # File redirection happens before launch. Reopen for each measured child.
        source = files.enter_context(stdin_path.open("rb")) if stdin_path is not None else subprocess.DEVNULL
        started = time.perf_counter_ns()
        try:
            child = subprocess.Popen(argv, cwd=cwd, stdin=source, stdout=out,
                                     stderr=err, start_new_session=True, pass_fds=pass_fds)
        except OSError as exc:
            return dict(result, error=str(exc))
        previous = signal.signal(signal.SIGALRM, timed_out)
        try:
            signal.setitimer(signal.ITIMER_REAL, timeout)
            _, status, usage = os.wait4(child.pid, 0)
            elapsed = time.perf_counter_ns() - started
            child.returncode = os.waitstatus_to_exitcode(status)
        finally:
            signal.setitimer(signal.ITIMER_REAL, 0)
            signal.signal(signal.SIGALRM, previous)
            # A timeout already signalled the whole group before wait4 reaped its leader.
            if not result["timed_out"]:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            if child.returncode is None:
                child.wait()
        result.update(exit_code=child.returncode, wall_ms=elapsed / 1e6,
                      cpu_ms=(usage.ru_utime + usage.ru_stime) * 1000,
                      peak_rss_kib=rusage_maxrss_bytes(usage.ru_maxrss) / 1024)
        if launcher:
            # Never attribute the outer interpreter/launcher usage to the program.
            result.update(cpu_ms=None, peak_rss_kib=None)
            if child.returncode == 0 and not result["timed_out"]:
                receipt.seek(0)
                try:
                    status, ns, us, rss = map(int, receipt.read().split())
                    result.update(exit_code=os.waitstatus_to_exitcode(status), wall_ms=ns / 1e6,
                                  cpu_ms=us / 1000, peak_rss_kib=rss)
                except ValueError:
                    return dict(result, error="invalid Linux wait4 receipt")
            elif not result["timed_out"]:
                result["error"] = "Linux measurement launcher failed"
        result["ok"] = result["exit_code"] == 0 and not result["timed_out"]
        for name, handle, expected in [("stdout", out, stdout), ("stderr", err, stderr)]:
            length = os.fstat(handle.fileno()).st_size
            handle.seek(0)
            data = handle.read(max(len(expected), 4096))
            result[name + "_len"] = length
            result[name + "_b64"] = base64.b64encode(data).decode("ascii")
            if length != len(expected) or data != expected:
                result["ok"] = False
    return result


def measure_cycle(compiler: Path, program: Program, scratch: Path, hot: int, timeout: float,
                  launcher: Path | None = None, *, check_only: bool = False):
    """A private directory ties all launches to this build, including failure paths."""
    with tempfile.TemporaryDirectory(dir=scratch) as tmp:
        work = Path(tmp)
        (work / "main.ko").write_bytes(program.source)
        exe = work / "program"
        check = invoke([str(compiler), "check", "main.ko"], work, timeout, b"")
        if check_only:
            return dict(ok=check["ok"], check=check)
        sample = dict(ok=False, check=check, build=None, artifact_bytes=None,
                      first_run=None, warm_runs=[])
        if not check["ok"]:
            return sample
        build = invoke([str(compiler), "build", "main.ko", "-o", "program"], work, timeout, b"")
        sample["build"] = build
        if not build["ok"]:
            return sample
        if not exe.is_file() or not os.access(exe, os.X_OK):
            build.update(ok=False, error="build did not produce an executable artifact")
            return sample
        sample["artifact_bytes"] = exe.stat().st_size
        for i in range(hot + 1):
            run = invoke([str(exe)], work, timeout, program.stdout, program.stderr, launcher)
            if i == 0:
                sample["first_run"] = run
            else:
                sample["warm_runs"].append(run)
            if not run["ok"]:
                return sample
        sample["ok"] = True
        return sample


def probe(argv: list[str]) -> str:
    try:
        data = subprocess.check_output(argv, stderr=subprocess.DEVNULL, timeout=5, text=True)
        return data.strip().splitlines()[0] if data.strip() else "unknown"
    except (OSError, subprocess.SubprocessError):
        return "unknown"


def host_info(args) -> dict:
    darwin = sys.platform == "darwin"
    driver = "/usr/bin/clang" if darwin else "/usr/bin/cc"
    cpu = platform.machine()
    if darwin:
        cpu = probe(["/usr/sbin/sysctl", "-n", "machdep.cpu.brand_string"])
    elif Path("/proc/cpuinfo").is_file():
        model = re.search(r"^model name\s*:\s*(.+)$", Path("/proc/cpuinfo").read_text(), re.M)
        if model:
            cpu = model.group(1)
    return {
        "os": "macos" if darwin else "linux", "arch": platform.machine(),
        "runner": args.runner, "image": args.image, "cpu": cpu, **detect_host_resources(),
        "kernel": platform.release(), "macos_version": platform.mac_ver()[0] if darwin else None,
        "libc": None if darwin else " ".join(platform.libc_ver()), "ci": os.getenv("CI") == "true",
        "loadavg": os.getloadavg(), "linker_driver": driver, "linker_version": probe([driver, "--version"]),
    }


def collect(args) -> dict:
    programs = load_programs(ROOT, args.program)
    paths = {"head": args.head}
    if args.base:
        paths = {"base": args.base, **paths}
    identities = {}
    for side, exe in paths.items():
        if not exe.is_file() or not os.access(exe, os.X_OK):
            raise ValueError(f"{side} compiler is not executable: {exe}")
        identities[side] = dict(revision=getattr(args, side + "_revision"), sha256=sha256_file(exe),
                                profile=args.profile, rustc=args.rustc, llvm=args.llvm)
    raw = {
        "schema": "koven-bench-raw/1", "protocol": "v1",
        "collected_at": datetime.now(timezone.utc).isoformat(),
        "host": host_info(args), "compilers": identities,
        "config": dict(rounds=args.rounds, warm_runs=args.warm_runs,
                       timeout_seconds=args.timeout, order="AB/BA" if args.base else "single",
                       file_cache="uncontrolled"),
        "programs": {name: p.identity for name, p in programs.items()}, "samples": [],
    }
    with tempfile.TemporaryDirectory(prefix="koven-bench-") as temp:
        launcher = None
        if args.check_only:
            raw.update(schema="koven-bench-check-raw/1", protocol="check-v1")
            del raw["config"]["warm_runs"]
        else:
            if sys.platform == "linux":
                launcher = linux_launcher(Path(temp))
            raw["config"]["runtime_measurement"] = "linux-fork-wait4" if launcher else "direct-wait4"
        for r, name, side in schedule(list(programs), list(paths), args.rounds):
            cycle = measure_cycle(paths[side].resolve(), programs[name], Path(temp),
                                  args.warm_runs if r else 0, args.timeout, launcher, check_only=args.check_only)
            raw["samples"].append(dict(round=r, program=name, side=side, **cycle))
    for side, exe in paths.items():
        if sha256_file(exe) != identities[side]["sha256"]:
            raise ValueError(f"{side} compiler changed during collection")
    return raw


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    for side in ("base", "head"):
        parser.add_argument("--" + side, type=Path, required=side == "head", metavar="KOVENC")
        parser.add_argument("--" + side + "-revision", required=side == "head", metavar="FULL_SHA")
    parser.add_argument("--program", action="append", default=[], metavar="NAME")
    parser.add_argument("--rounds", type=int, default=10, help="measured rounds per side and program")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check-only", action="store_true", help="measure check without building or running")
    mode.add_argument("--warm-runs", type=int, help="hot launches per measured build (default: 20)")
    parser.add_argument("--timeout", type=float, default=60, help="seconds per command")
    for name in ("profile", "rustc", "llvm"):
        parser.add_argument("--" + name, default="unknown", help="declared compiler build metadata")
    parser.add_argument("--runner", default="local")
    parser.add_argument("--image", default="unknown")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    # Older argparse versions can miss a conflict when the explicit value is the default.
    if args.warm_runs is None:
        args.warm_runs = 20
    if sys.platform not in {"darwin", "linux"}:
        parser.error("supported hosts are macOS and Linux")
    if args.rounds < 1 or args.warm_runs < 1 or not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error("rounds, warm-runs and timeout must be positive")
    if bool(args.base) != bool(args.base_revision) or args.base and args.rounds % 2:
        parser.error("A/B requires --base, --base-revision and an even number of rounds")
    for revision in [args.head_revision, args.base_revision]:
        if revision is not None and not re.fullmatch(r"[0-9a-f]{40}", revision):
            parser.error("compiler revisions must be full 40-digit lowercase git SHAs")
    try:
        result = collect(args)
        write_json_atomic(args.output, result)
    except (ValueError, OSError, subprocess.CalledProcessError) as exc:
        parser.exit(2, f"bench_run: {exc}\n")
    return int(any(not row["ok"] for row in result["samples"]))


if __name__ == "__main__":
    sys.exit(main())
