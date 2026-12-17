#!/usr/bin/env python3
"""SPEC-0266: bounded checks of actual Koven LLVM, with replayable failure artifacts."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import signal
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
EXPORT_TEST = "native_sanitizer_tests::asan_instruments_generated_user_runtime_and_drop"
PROVIDER_EXPORT_TEST = "native_sanitizer_tests::map_provider::map_provider_resource_histories_export_real_ir"
MAP_EXPORT_TEST = "native_sanitizer_tests::map_sanitizer_program_exports_ir_and_runs_clean"
CONFORMANCE_EXPORT_TEST = "native_sanitizer_tests::conformance::v1_programs_export_verified_sanitizer_ir"
CONFORMANCE_EXPORT_COMMAND = (
    "bash", "scripts/run_codegen_default_tests.sh", "--offline",
    CONFORMANCE_EXPORT_TEST, "--", "--exact", "--nocapture",
)
CONFORMANCE_PROGRAMS = {
    "raii_state_machine": "Session.apply",
    "varint_codec": "Reader.next",
    "word_count": "countWords",
    "config_parse": "Cursor.peek",
    "expr_eval": "Parser.peek",
    "linked_stack": "Stack.push",
    "text_log_summary": "parseRecord",
    "query_pipeline": "countBy",
    "dag_refcount": "Edge.describe",
    "worker_pipeline": "runImplicitJoin",
    "text_pipeline_v2": "formatSummary",
    "enum_resource_custody": "dispatch",
    "net_listener_lifecycle": "probeListener",
}
CASES = {"clean", "user", "runtime", "drop", "leak"}


class ResourceLimit(RuntimeError):
    """A measured budget violation, never evidence of a Koven memory error."""


def process_group_usage(group):
    """Linux sampled resident pages and process count; not a kernel hard cap."""
    proc = Path("/proc")
    if not (proc / "self/stat").is_file():
        raise OSError("required Linux /proc accounting is unavailable")
    pages = count = 0
    for path in proc.glob("[0-9]*/stat"):
        try:
            # comm can contain spaces and parentheses; fields after its final )
            # begin at state (#3), pgrp is #5 and resident pages are #24.
            fields = path.read_text().rsplit(")", 1)[1].split()
        except (FileNotFoundError, ProcessLookupError):
            # Exit before open can yield ENOENT; exit before read can yield ESRCH.
            continue
        if int(fields[2]) == group:
            count += 1
            pages += int(fields[21])
    return pages * os.sysconf("SC_PAGE_SIZE"), count


def check_limits(directory, name, limits, observed, group=None):
    for suffix in ("stdout", "stderr"):
        size = (directory / f"{name}.{suffix}").stat().st_size
        observed[f"peak_{suffix}_bytes"] = max(observed.get(f"peak_{suffix}_bytes", 0), size)
        if size > limits.get("output_bytes", float("inf")):
            raise ResourceLimit(f"{suffix} exceeds byte budget")
    if "artifact_bytes" in limits:
        size = 0
        for path in Path(limits.get("artifact_root", directory)).rglob("*"):
            try:
                if path.is_file() and not path.is_symlink():
                    size += path.stat().st_size
            except FileNotFoundError:
                continue
        observed["peak_artifact_bytes"] = max(observed.get("peak_artifact_bytes", 0), size)
        if size > limits["artifact_bytes"]:
            raise ResourceLimit("artifact directory exceeds byte budget")
    if group is not None and ("rss_bytes" in limits or "processes" in limits):
        rss, count = process_group_usage(group)
        observed["peak_rss_bytes"] = max(observed.get("peak_rss_bytes", 0), rss)
        observed["peak_processes"] = max(observed.get("peak_processes", 0), count)
        if rss > limits.get("rss_bytes", float("inf")) or count > limits.get("processes", float("inf")):
            raise ResourceLimit("sampled process group RSS/process count exceeds budget")


def wait_with_limits(process, command, directory, name, timeout, limits, observed):
    started = time.monotonic()
    while True:
        check_limits(directory, name, limits, observed, process.pid)
        if process.poll() is not None:
            return process.returncode
        remaining = timeout - (time.monotonic() - started)
        if remaining <= 0:
            raise subprocess.TimeoutExpired(command, timeout)
        try:
            process.wait(timeout=min(.05, remaining))
        except subprocess.TimeoutExpired:
            pass


def run(command, directory, name, *, timeout=30, env=None, limits=None):
    """File-backed output avoids pipe limits; every attempt records its exact command."""
    command = [str(argument) for argument in command]
    directory.mkdir(parents=True, exist_ok=True)
    environment = os.environ.copy()
    for variable in ("ASAN_OPTIONS", "LSAN_OPTIONS", "UBSAN_OPTIONS", "ASAN_SYMBOLIZER_PATH"):
        environment.pop(variable, None)
    # 导出器测试二进制在此直接执行，不经 cargo，读不到 .cargo/config.toml 的 8 MiB 测试线程栈；
    # 默认 2 MiB 会让较深的 probe 编译溢出。非 Rust 进程忽略该变量，显式 env 仍可覆盖。
    environment.setdefault("RUST_MIN_STACK", "8388608")
    environment.update(env or {})
    (directory / f"{name}.command.json").write_text(json.dumps(
        dict(argv=command, cwd=str(ROOT), timeout_seconds=timeout, env=env or {}, limits=limits), indent=2) + "\n")
    observed = {}
    started = time.monotonic()
    with (directory / f"{name}.stdout").open("wb") as stdout, (directory / f"{name}.stderr").open("wb") as stderr:
        try:
            # Export Cargo owns its Rust test and plain counter compiler. The
            # sanitizer commands run afterwards, each in one fresh process group.
            # Kill that group on timeout, including ordinary child processes.
            with subprocess.Popen(command, cwd=ROOT, stdout=stdout, stderr=stderr,
                                  env=environment, start_new_session=True) as process:
                try:
                    code = (process.wait(timeout=timeout) if limits is None else
                            wait_with_limits(process, command, directory, name, timeout, limits, observed))
                finally:
                    # Also retire background descendants of a completed parent.
                    # Every command owns a fresh session, so no caller is killed.
                    if limits is not None or process.poll() is None:
                        try:
                            os.killpg(process.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                        process.wait()
            if limits is not None:
                # The group is now stopped: bytes written after the final poll
                # must not bypass the same budget enforced while it was live.
                check_limits(directory, name, limits, observed)
            result = subprocess.CompletedProcess(command, code)
        except (subprocess.TimeoutExpired, OSError, ResourceLimit) as error:
            truncated = False
            if limits and "output_bytes" in limits:
                for stream in (stdout, stderr):
                    if os.fstat(stream.fileno()).st_size > limits["output_bytes"]:
                        stream.truncate(limits["output_bytes"])
                        truncated = True
            (directory / f"{name}.result.json").write_text(json.dumps(
                dict(error=str(error), timed_out=isinstance(error, subprocess.TimeoutExpired),
                     classification=("resource_limit" if isinstance(error, ResourceLimit) else
                                     "timeout" if isinstance(error, subprocess.TimeoutExpired) else "tool_or_harness_failure"),
                     truncated=truncated, elapsed_seconds=time.monotonic()-started, **observed), indent=2) + "\n")
            raise
    (directory / f"{name}.result.json").write_text(json.dumps(dict(
        exit=result.returncode, signal=-result.returncode if result.returncode < 0 else None,
        timed_out=False, elapsed_seconds=time.monotonic()-started, **observed)) + "\n")
    result.stdout = (directory / f"{name}.stdout").read_bytes()
    result.stderr = (directory / f"{name}.stderr").read_bytes()
    return result


def checked(command, directory, name, **kwargs):
    result = run(command, directory, name, **kwargs)
    if result.returncode:
        raise AssertionError(f"{name} failed ({result.returncode}); artifacts: {directory}\n{result.stderr.decode(errors='replace')}")
    return result


def assert_export_ran(text, name=EXPORT_TEST):
    if (len(re.findall(rf"^test {re.escape(name)} \.\.\. ok$", text, re.M)) != 1
            or len(re.findall(r"test result: ok\. 1 passed; 0 failed; 0 ignored;", text)) != 1):
        raise AssertionError("the exact sanitizer exporter test must run once, without failures or ignores")


def function_body(text, function):
    bodies = []
    current = None
    for line in text.splitlines():
        if line.startswith("define ") and (f"@{function}(" in line or f'@"{function}"(' in line):
            current = []
        elif current is not None:
            if line == "}":
                bodies.append("\n".join(current))
                current = None
            else:
                current.append(line)
    if len(bodies) != 1:
        raise AssertionError(f"expected one actual definition of {function}, got {len(bodies)}")
    return bodies[0]


def assert_instrumented(text, function, access, enabled):
    body = function_body(text, function)
    actual = bool(re.search(rf"call void @__asan_report_{access}(?:\d+|_n)\(", body))
    if actual != enabled:
        raise AssertionError(f"{function}: expected ASan {access} checks={enabled}, got {actual}")


def assert_detected(result, detector, category):
    marker = re.escape(f"ERROR: {detector}: {category}".encode()) + rb"(?:\s|$)"
    if result.returncode == 0 or not re.search(marker, result.stderr):
        raise AssertionError(f"expected nonzero {detector} {category}; got {result!r}")


def assert_disabled(result):
    if b"AddressSanitizer" in result.stderr or b"LeakSanitizer" in result.stderr:
        raise AssertionError(f"disabled probe unexpectedly reported sanitizer detection: {result!r}")


def assert_clean(result, expected, expected_stderr=b""):
    if result.returncode or result.stdout != expected or result.stderr != expected_stderr:
        raise AssertionError(f"clean native fixture differs from its independent oracle: {result!r}")


def fixtures(directory):
    rows = [line.split("\t") for line in (directory / "fixtures.tsv").read_text().splitlines()]
    if any(len(row) != 3 for row in rows) or len(rows) != len(CASES) or {row[0] for row in rows} != CASES:
        raise AssertionError("expected exactly the five Koven sanitizer fixtures")
    return {row[0]: (row[1], row[2]) for row in rows}


def check_ir(directory, clang):
    """Both supported hosts check instrumentation; runtime acceptance is Linux-only."""
    version = checked([clang, "--version"], directory, "clang-version")
    if b"clang version 21.1." not in version.stdout:
        raise AssertionError("Koven IR checks require Clang 21.1, matching the emitter")
    rows = fixtures(directory)
    for name, (target, access) in rows.items():
        if name in {"clean", "leak"}:
            continue
        for mode in ("raw", "asan"):
            output = directory / f"{name}.{mode}.instrumented.ll"
            checked([clang, "-O0", "-fsanitize=address", "-S", "-emit-llvm",
                     directory / f"{name}.{mode}.ll", "-o", output], directory, f"ir-{name}-{mode}")
            assert_instrumented(output.read_text(), target, access, mode == "asan")
    print("Koven IR: three actual target functions instrumented; three attribute-off controls verified")


def linux_runtime_archives(directory, clang):
    # The pinned Debian package uses the legacy layout; --print-runtime-dir
    # can report a nonexistent per-target directory in Clang 21.
    resource = checked([clang, "--print-resource-dir"], directory, "resource-directory")
    runtime_dir = Path(resource.stdout.decode().strip()) / "lib/linux"
    archives = [runtime_dir / f"libclang_rt.{name}-x86_64.a" for name in ("asan", "lsan")]
    for path in archives:
        if not path.is_file():
            raise AssertionError(f"pinned LLVM sanitizer archive is missing: {path}")
    return archives


def assert_lsan_entry(text):
    # This adapter calls the current fixture's exact no-argument LLVM C entry.
    signatures = re.findall(r"^define (.+) @main\((.*?)\).*", text, re.M)
    if signatures != [("i32", "")]:
        raise AssertionError("LSan fixture adapter requires exactly define i32 @main()")


def check_map(directory, map_dir, clang, symbolizer, asan_env, lsan_entry):
    """Run the Map program under ASan (attribute-marked IR) and LSan (raw IR behind the C adapter)."""
    expected = (map_dir / "map.expected.stdout").read_bytes()
    functions = (map_dir / "map.functions").read_text().splitlines()
    if len(functions) < 4:
        raise AssertionError("Map fixture must instrument actual Koven callees and glue")
    check_clean_llvm(directory, "map", map_dir / "map.raw.ll", map_dir / "map.asan.ll",
                     expected, clang, symbolizer, asan_env, lsan_entry)
    return [f"ASan map: {len(functions)} Koven definitions instrumented; clean program, no sanitizer report",
            "LSan map: clean program, no leak report"]


def check_clean_llvm(directory, name, raw, asan_input, expected, clang, symbolizer, asan_env, lsan_entry,
                     expected_stderr=b""):
    asan_exe = directory / f"{name}-asan"
    checked([clang, "-O0", "-g", "-fno-omit-frame-pointer", "-fsanitize=address",
             asan_input, "-o", asan_exe], directory, f"build-{name}-asan")
    assert_clean(run([asan_exe], directory, f"run-{name}-asan", timeout=10, env=asan_env), expected,
                 expected_stderr)
    assert_lsan_entry(raw.read_text())
    lsan_exe = directory / f"{name}-lsan"
    checked([clang, "-O0", "-g", "-fno-omit-frame-pointer", "-fsanitize=leak", "-pthread",
             "-Wl,--wrap=main", raw, lsan_entry, "-o", lsan_exe], directory, f"build-{name}-lsan")
    options = f"detect_leaks=1:exitcode=87:external_symbolizer_path={symbolizer}"
    assert_clean(run([lsan_exe], directory, f"run-{name}-lsan", timeout=10, env={"LSAN_OPTIONS": options}), expected,
                 expected_stderr)


def conformance_witnesses(definitions, method, mode):
    # Only the project transform prepends the app package.
    package = r"\.app" if mode == "project" else ""
    pattern = re.compile(rf"f\d+\.koven{package}\.{re.escape(method)}\.[ds]\d+")
    return [function for function in definitions if pattern.fullmatch(function)]


def conformance_identities(export):
    # conformance_gate bootstraps the conformance modules when imported as a package.
    if __package__:
        from .conformance_gate import build_project_source
    else:
        from conformance_runner import build_project_source

    labels = {f"{program}-{mode}" for program in CONFORMANCE_PROGRAMS for mode in ("single", "project")}
    if {path.name for path in export.iterdir()} != labels:
        raise AssertionError("expected exactly the registered conformance program/mode exports")
    identities = []
    for program, method in CONFORMANCE_PROGRAMS.items():
        fixture = ROOT / "conformance/programs" / program
        original = (fixture / "main.ko").read_bytes()
        expected = (fixture / "expected.txt").read_bytes()
        project, transform = build_project_source(original)
        # The rooted Unit exporter consumes the source layout and bytes only.
        del transform["project_toml_sha256"]
        for mode, source in (("single", original), ("project", project)):
            label = f"{program}-{mode}"
            case = export / label
            for name, content in (("main.ko", source), ("expected.txt", expected)):
                if (case / name).read_bytes() != content:
                    raise AssertionError(f"{label}: exported {name} differs from the conformance input")
            definitions = (case / "functions.txt").read_text().splitlines()
            witnesses = conformance_witnesses(definitions, method, mode)
            if len(witnesses) != 1:
                raise AssertionError(f"{label}: expected one emitted {method} definition, got {witnesses}")
            identities.append(dict(case=label, fixture=str(fixture.relative_to(ROOT)),
                                   mode=mode, entry="main" if mode == "single" else "app.main",
                                   input_kind="rooted Unit", asan_witness=witnesses[0],
                                   project_transform=transform if mode == "project" else None,
                                   files={name: hashlib.sha256((case / name).read_bytes()).hexdigest()
                                          for name in ("main.ko", "expected.txt", "raw.ll", "asan.ll", "functions.txt")}))
    return identities


def check_conformance(directory, clang, symbolizer, asan_env, lsan_entry):
    export = directory / "conformance-fixtures"
    result = checked(list(CONFORMANCE_EXPORT_COMMAND), directory, "export-conformance",
                     timeout=900, env={"KOVEN_SANITIZER_CONFORMANCE_ARTIFACTS": str(export)})
    assert_export_ran(result.stdout.decode(), CONFORMANCE_EXPORT_TEST)
    identities = conformance_identities(export)
    (directory / "conformance-identities.json").write_text(json.dumps(identities, indent=2) + "\n")
    summary = []
    for identity in identities:
        label = identity["case"]
        case = export / label
        marked = case / "asan.ll"
        instrumented = case / "asan.instrumented.ll"
        checked([clang, "-O0", "-g", "-fno-omit-frame-pointer", "-fsanitize=address",
                 "-S", "-emit-llvm", marked, "-o", instrumented], case, "instrument-asan")
        witness = identity["asan_witness"]
        body = function_body(instrumented.read_text(), witness)
        if not re.search(r"call void @__asan_report_(?:load|store)(?:\d+|_n)\(", body):
            raise AssertionError(f"{label}: compiled ASan LLVM must check an access in {witness}")
        # Compile the checked IR itself. The ASan flag is used again only to link its runtime.
        asan_object = case / "asan.o"
        checked([clang, "-O0", "-g", "-fno-omit-frame-pointer", "-c", instrumented, "-o", asan_object],
                case, "build-asan-object")
        check_clean_llvm(case, label, case / "raw.ll", asan_object, (case / "expected.txt").read_bytes(),
                         clang, symbolizer, asan_env, lsan_entry)
        summary.append(f"{label}: ASan and LSan exited 0, matched expected.txt byte for byte and had empty stderr")
    return summary


def check_linux(directory):
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise RuntimeError("required dynamic acceptance needs Linux x86_64; other hosts must not pass by skipping")
    if directory.exists():
        raise RuntimeError("artifact directory must be new, so previous results cannot satisfy this run")
    directory.mkdir(parents=True)
    prefix = Path(os.environ["LLVM_SYS_211_PREFIX"])
    clang = prefix / "bin/clang"
    llvm = checked([prefix / "bin/llvm-config", "--version"], directory, "llvm-version")
    if llvm.stdout.strip() != b"21.1.8":
        raise AssertionError("Linux sanitizer contract requires pinned LLVM 21.1.8")
    version = checked([clang, "--version"], directory, "clang-version")
    if b"clang version 21.1.8" not in version.stdout:
        raise AssertionError("Linux sanitizer contract requires pinned Clang 21.1.8")
    checked([prefix / "bin/llvm-symbolizer", "--version"], directory, "symbolizer-version")
    checked(["dpkg-query", "--show", "llvm-21-dev", "clang-21", "libclang-rt-21-dev"], directory, "packages")
    archives = linux_runtime_archives(directory, clang)
    (directory / "runtime-sha256.json").write_text(json.dumps(
        {str(path): hashlib.sha256(path.read_bytes()).hexdigest() for path in archives}, indent=2) + "\n")
    checked(["git", "rev-parse", "HEAD"], directory, "compiler-sha")
    (directory / "host.json").write_text(json.dumps(dict(system=platform.system(), machine=platform.machine(),
                                                          platform=platform.platform()), indent=2) + "\n")
    fixture_dir = directory / "fixtures"
    exported = checked(["bash", "scripts/run_codegen_default_tests.sh", "--offline",
                        EXPORT_TEST, "--", "--exact", "--nocapture"], directory, "export-koven", timeout=900,
                       env={"KOVEN_SANITIZER_ARTIFACTS": str(fixture_dir)})
    assert_export_ran(exported.stdout.decode())
    check_ir(fixture_dir, clang)
    rows = fixtures(fixture_dir)
    expected = (fixture_dir / "expected.stdout").read_bytes()
    symbolizer = str(prefix / "bin/llvm-symbolizer")
    asan_env = {"ASAN_OPTIONS": "detect_leaks=0:halt_on_error=1:abort_on_error=0:exitcode=86",
                "ASAN_SYMBOLIZER_PATH": symbolizer}
    summary = []
    for name in ("clean", "user", "runtime", "drop"):
        for mode in ("asan", "raw"):
            executable = directory / f"{name}-{mode}"
            checked([clang, "-O0", "-g", "-fno-omit-frame-pointer", "-fsanitize=address",
                     fixture_dir / f"{name}.{mode}.ll", "-o", executable], directory, f"build-{name}-{mode}")
            result = run([executable], directory, f"run-{name}-{mode}", timeout=10, env=asan_env)
            if name == "clean":
                assert_clean(result, expected)
            elif mode == "asan":
                category = "heap-use-after-free" if name == "drop" else "heap-buffer-overflow"
                assert_detected(result, "AddressSanitizer", category)
                if rows[name][0].encode() not in result.stderr:
                    raise AssertionError(f"report must locate actual target function {rows[name][0]}")
            else:
                # UB without instrumentation need not have a stable exit code/output.
                # It must never be counted as a sanitizer detection.
                assert_disabled(result)
            summary.append(f"ASan {name}/{mode}: expected classification verified")
    # Both LSan controls retire the Koven stack before the default root scan.
    # Keep the actual LLVM unchanged and retain the exact C adapter as evidence.
    lsan_entry = directory / "lsan-entry.c"
    lsan_entry.write_bytes((ROOT / "scripts/native_lsan_entry.c").read_bytes())
    for name in ("clean", "leak"):
        executable = directory / f"{name}-lsan"
        assert_lsan_entry((fixture_dir / f"{name}.raw.ll").read_text())
        checked([clang, "-O0", "-g", "-fno-omit-frame-pointer", "-fsanitize=leak",
                 "-pthread", "-Wl,--wrap=main", fixture_dir / f"{name}.raw.ll", lsan_entry,
                 "-o", executable], directory, f"build-{name}-lsan")
        for enabled in (True, False):
            options = f"detect_leaks={int(enabled)}:exitcode=87:external_symbolizer_path={symbolizer}"
            result = run([executable], directory, f"run-{name}-lsan-{int(enabled)}", timeout=10,
                         env={"LSAN_OPTIONS": options})
            if name == "leak" and enabled:
                try:
                    assert_detected(result, "LeakSanitizer", "detected memory leaks")
                except AssertionError:
                    # Diagnose conservative roots without changing the original
                    # acceptance result or disabling any root scanning.
                    try:
                        run([executable], directory, "diagnose-leak-lsan", timeout=10,
                            env={"LSAN_OPTIONS": options + ":verbosity=1:log_threads=1:log_pointers=1"})
                    except (OSError, subprocess.TimeoutExpired):
                        pass  # run retained diagnostic failure evidence; keep the acceptance failure.
                    raise
                if (b"Direct leak of 4 byte(s) in 1 object(s)" not in result.stderr
                        or rows["runtime"][0].encode() not in result.stderr):
                    raise AssertionError("leak report must identify the actual four-byte Koven Cell allocation")
            else:
                assert_clean(result, expected)
            summary.append(f"LSan {name}/enabled={enabled}: expected classification verified")
    # SPEC-0288 G5: the Map program itself, not only the generic Cell fixtures.
    map_dir = directory / "map-fixture"
    map_export = checked(["bash", "scripts/run_codegen_default_tests.sh", "--offline",
                          MAP_EXPORT_TEST, "--", "--exact", "--nocapture"], directory, "export-map",
                         timeout=900, env={"KOVEN_SANITIZER_MAP_ARTIFACTS": str(map_dir)})
    assert_export_ran(map_export.stdout.decode(), MAP_EXPORT_TEST)
    summary.extend(check_map(directory, map_dir, clang, symbolizer, asan_env, lsan_entry))
    # Twelve actual Resource provider programs: all six finite histories through both lowering entries.
    provider_dir = directory / "provider-fixtures"
    provider_export = checked(["bash", "scripts/run_codegen_default_tests.sh", "--offline",
                               PROVIDER_EXPORT_TEST, "--", "--exact", "--nocapture"], directory,
                              "export-provider", timeout=900,
                              env={"KOVEN_SANITIZER_PROVIDER_ARTIFACTS": str(provider_dir)})
    assert_export_ran(provider_export.stdout.decode(), PROVIDER_EXPORT_TEST)
    labels = (provider_dir / "manifest.txt").read_text().splitlines()
    expected_labels = {f"{history}-{mode}-resource-{entry}"
                       for history in ("singleton", "overwrite", "growth")
                       for mode in ("own-map", "borrow-mutable") for entry in ("single", "unit")}
    if len(labels) != 12 or set(labels) != expected_labels:
        raise AssertionError("Resource provider sanitizer manifest must contain exactly all twelve original cases")
    # Bind all inputs before executing the first dynamic case; failures retain the complete ledger.
    identities = [dict(case=label, files={name: hashlib.sha256((provider_dir / label / name).read_bytes()).hexdigest()
                  for name in ("map-program.ko", "map.expected.stdout", "map.raw.ll", "map.asan.ll", "map.functions")})
                  for label in labels]
    (directory / "provider-identities.json").write_text(json.dumps(identities, indent=2) + "\n")
    for label in labels:
        artifacts = provider_dir / label
        output = directory / f"provider-{label}"
        output.mkdir()
        for result in check_map(output, artifacts, clang, symbolizer, asan_env, lsan_entry):
            summary.append(f"{label}: {result}")
    summary.extend(check_conformance(directory, clang, symbolizer, asan_env, lsan_entry))
    (directory / "acceptance.txt").write_text("\n".join(summary) + "\nUBSan on Koven LLVM IR: NOT COVERED\n")
    print("\n".join(summary))
    print(f"Linux sanitizer artifacts: {directory}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--ir-checks", type=Path)
    modes.add_argument("--linux", action="store_true")
    parser.add_argument("--clang", type=Path)
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    if args.linux:
        if args.artifacts is None:
            parser.error("--linux requires --artifacts")
        check_linux(args.artifacts.resolve())
    else:
        if args.clang is None:
            parser.error("--ir-checks requires --clang")
        check_ir(args.ir_checks.resolve(), args.clang)
