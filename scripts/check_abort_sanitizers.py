#!/usr/bin/env python3
"""Run and verify the original V1 expected-abort probes on Linux x86_64."""

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import re
import resource
import signal

from check_native_sanitizers import ROOT, assert_export_ran, checked, function_body, run
from check_preview_install import load_json
from conformance_expectations import load_expectations, sha256_bytes
from conformance_runner import build_project_source
from release_program_sanitizers import rooted_entry

EXPORT_TEST = "native_sanitizer_tests::conformance::v1_abort_probes_export_verified_sanitizer_ir"
PROBE_EXPRESSIONS = {
    "p04_overflow": "x + 1",
    "p45_abort_message": 'error("boom")',
    "v12_convert_abort": "a.toULong()",
    "z17_float_to_int_abort": "missing.toInt()",
}
ASAN_OPTIONS = "detect_leaks=0:halt_on_error=1:abort_on_error=0:handle_abort=0:exitcode=86"
CONTROL = b"""#include <unistd.h>

static char message[2] = {'o', 'k'};

int main(int argc, char **argv) {
    return write(2, message, argc == 1 ? sizeof(message) : sizeof(message) + 1) < 0;
}
"""


def probe_layouts(corpus):
    probes = load_expectations(corpus / "expectations.json")["probes"]
    if {name for name, oracle in probes.items() if oracle["kind"] == "runtime_abort"} != PROBE_EXPRESSIONS.keys():
        raise ValueError("candidate differs from the V1 abort probe catalog")
    for name, expression in PROBE_EXPRESSIONS.items():
        original = (corpus / "probes" / f"{name}.ko").read_bytes()
        oracle = probes[name]
        if sha256_bytes(original) != oracle["source_sha256"]:
            raise ValueError(f"{name}: candidate abort probe differs from its recorded digest")
        project, transform = build_project_source(original)
        for mode, entry, path, source in (
            ("single", "main", f"{name}.ko", original),
            ("project", "app.main", transform["target_relpath"], project),
        ):
            text = source.decode("utf-8")
            if text.count(expression) != 1:
                raise ValueError(f"{name}-{mode}: abort expression must have one source position")
            prefix = text.split(expression, 1)[0]
            line = prefix.count("\n") + 1
            column = len(prefix.rsplit("\n", 1)[-1]) + 1
            stderr = f"abort: {oracle['abort_message']}\n  at {path}:{line}:{column}\n".encode()
            yield f"{name}-{mode}", entry, source, stderr


def artifact(case, filename, digests):
    data = (case / filename).read_bytes()
    if not data:
        raise ValueError(f"{case.name}: empty {filename}")
    digests[filename] = sha256_bytes(data)
    return data


def verify_command(case, name, argv, env, status, digests):
    command = load_json(artifact(case, f"{name}.command.json", digests))
    result = load_json(artifact(case, f"{name}.result.json", digests))
    expected_signal = -status if status < 0 else None
    if (not isinstance(command, dict) or command.get("argv") != [str(arg) for arg in argv]
            or command.get("env") != env or not isinstance(result, dict)
            or result.get("timed_out") is not False or type(result.get("exit")) is not int
            or result["exit"] != status or "signal" not in result
            or type(result["signal"]) is not type(expected_signal) or result["signal"] != expected_signal):
        raise ValueError(f"{case.name}: {name} differs from the required command or exit {status}")
    streams = []
    for stream in ("stdout", "stderr"):
        filename = f"{name}.{stream}"
        data = (case / filename).read_bytes()
        digests[filename] = sha256_bytes(data)
        streams.append(data)
    return tuple(streams)


def assert_asan_attribute(llvm, name):
    symbol = re.escape(name)
    header = re.search(rf'^define [^\n]*@(?:"{symbol}"|{symbol})\([^\n]+$', llvm, re.M)
    group = re.search(r" #(\d+)(?: |$)", header[0]) if header else None
    if not group or not re.search(rf"^attributes #{group[1]} = \{{[^}}]*\bsanitize_address\b", llvm, re.M):
        raise ValueError(f"missing sanitize_address on {name}")


def verify_export(case, source, entry, digests):
    if artifact(case, "main.ko", digests) != source:
        raise ValueError(f"{case.name}: exported source differs from the original layout")
    raw, marked, instrumented = [
        artifact(case, name, digests).decode("utf-8")
        for name in ("raw.ll", "asan.ll", "asan.instrumented.ll")
    ]
    entry_symbol = rooted_entry(raw, entry)
    if rooted_entry(marked, entry) != entry_symbol or rooted_entry(instrumented, entry) != entry_symbol:
        raise ValueError(f"{case.name}: ASan changed the selected source entry")
    for llvm in (raw, marked, instrumented):
        if not re.search(r'^target triple = "x86_64-(?:unknown|pc)-linux-gnu"$', llvm, re.M):
            raise ValueError(f"{case.name}: expected LLVM targeting Linux x86_64")
        report = function_body(llvm, "koven.abort.report")
        if ("@koven.abort.report(" not in function_body(llvm, entry_symbol)
                or "@koven.abort.write(" not in report or "@abort(" not in report
                or "@write(" not in function_body(llvm, "koven.abort.write")):
            raise ValueError(f"{case.name}: missing original abort runtime path")
    functions = artifact(case, "functions.txt", digests).decode("utf-8").splitlines()
    for name in (entry_symbol, "koven.abort.report", "koven.abort.write"):
        if functions.count(name) != 1:
            raise ValueError(f"{case.name}: missing unique ASan attribute witness for {name}")
        assert_asan_attribute(marked, name)
        assert_asan_attribute(instrumented, name)
    constructor = function_body(instrumented, "asan.module_ctor")
    if (not re.search(r"^@llvm\.global_ctors = [^\n]*ptr @asan\.module_ctor\b", instrumented, re.M)
            or "call void @__asan_init(" not in constructor
            or "call void @__asan_register_elf_globals(" not in constructor):
        raise ValueError(f"{case.name}: missing Clang ASan initialization or global registration")
    for name in ("abort.prefix", "abort.location"):
        if not re.search(rf'^@__asan_global_{re.escape(name)} = [^\n]*section "asan_globals"', instrumented, re.M):
            raise ValueError(f"{case.name}: ASan registration missing actual {name} bytes")


def compiler_commands(case, clang):
    flags = [clang, "-O0", "-g", "-fno-omit-frame-pointer"]
    return (
        ("build-plain", [*flags, case / "raw.ll", "-o", case / "plain"]),
        ("instrument-asan", [*flags, "-fsanitize=address", "-S", "-emit-llvm", case / "asan.ll",
                            "-o", case / "asan.instrumented.ll"]),
        ("build-asan-object", [*flags, "-c", case / "asan.instrumented.ll", "-o", case / "asan.o"]),
        ("build-asan", [*flags, "-fsanitize=address", case / "asan.o", "-o", case / "asan"]),
    )


def control_command(directory, clang):
    return [clang, "-O0", "-g", "-fno-omit-frame-pointer", "-fsanitize=address",
            directory / "write-control.c", "-o", directory / "write-control"]


def verify_expected_abort(case, binary, target, options, expected, digests):
    streams = verify_command(case, f"run-{binary}", [target], options, -signal.SIGABRT, digests)
    if streams != (b"", expected):
        raise ValueError(f"{case.name}: {binary} abort output differs from the exact oracle")


def exporter_command(binary=None):
    if binary is None:
        return ["bash", "scripts/run_codegen_default_tests.sh", "--offline", EXPORT_TEST, "--", "--exact", "--nocapture"]
    if not binary.is_absolute() or ".." in binary.parts or not re.fullmatch(r"lang_codegen-[0-9a-f]+", binary.name):
        raise ValueError("expected the absolute path of a Cargo lang-codegen lib test executable")
    return [binary, EXPORT_TEST, "--exact", "--nocapture"]


def execute(directory, corpus, exporter):
    if (platform.system(), platform.machine()) != ("Linux", "x86_64"):
        raise RuntimeError("abort sanitizer evidence requires Linux x86_64")
    directory.mkdir()
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    clang = Path(os.environ["LLVM_SYS_211_PREFIX"]) / "bin/clang"
    env = {"ASAN_OPTIONS": ASAN_OPTIONS, "ASAN_SYMBOLIZER_PATH": str(clang.with_name("llvm-symbolizer"))}
    version = checked([clang, "--version"], directory, "clang-version")
    if b"clang version 21.1.8" not in version.stdout:
        raise ValueError("expected pinned Linux Clang 21.1.8")
    checked(["git", "rev-parse", "HEAD"], directory, "compiler-head")
    export = directory / "abort-probes"
    if exporter is not None:
        with exporter.open("rb") as handle:
            (directory / "exporter.sha256").write_text(hashlib.file_digest(handle, "sha256").hexdigest() + "\n")
    checked(exporter_command(exporter), directory, "export-abort", timeout=900,
            env={"KOVEN_SANITIZER_ABORT_ARTIFACTS": str(export)})
    (directory / "write-control.c").write_bytes(CONTROL)
    checked(control_command(directory, clang), directory, "build-write-control")
    run([directory / "write-control"], directory, "run-write-good", timeout=10, env=env)
    run([directory / "write-control", "overread"], directory, "run-write-overread", timeout=10, env=env)
    for label, _, _, _ in probe_layouts(corpus):
        case = export / label
        for name, argv in compiler_commands(case, clang):
            checked(argv, case, name)
        run([case / "plain"], case, "run-plain", timeout=10)
        run([case / "asan"], case, "run-asan", timeout=10, env=env)


def command_anchor(directory, name):
    command = load_json((directory / f"{name}.command.json").read_bytes())
    argv = command.get("argv") if isinstance(command, dict) else None
    if not isinstance(argv, list) or not argv or not isinstance(argv[0], str):
        raise ValueError(f"{name}: expected an executable in the recorded argv")
    return command


def verify(directory, corpus):
    anchor = command_anchor(directory, "export-abort")
    env = anchor.get("env")
    path = env.get("KOVEN_SANITIZER_ABORT_ARTIFACTS") if isinstance(env, dict) else None
    if not isinstance(path, str):
        raise ValueError("exporter did not record its Linux abort-probe artifact path")
    export = PurePosixPath(path)
    if not export.is_absolute() or ".." in export.parts or export.name != "abort-probes":
        raise ValueError("exporter did not use a Linux abort-probe artifact path")
    remote = export.parent
    digests = {}
    binary = None
    if anchor["argv"][0] != "bash":
        binary = PurePosixPath(anchor["argv"][0])
        if not re.fullmatch(rb"[0-9a-f]{64}\n", artifact(directory, "exporter.sha256", digests)):
            raise ValueError("invalid recorded Cargo lib test executable digest")
    exported, _ = verify_command(directory, "export-abort", exporter_command(binary),
                                  {"KOVEN_SANITIZER_ABORT_ARTIFACTS": str(export)}, 0, digests)
    assert_export_ran(exported.decode(), EXPORT_TEST)
    clang_record = command_anchor(directory, "clang-version")
    clang = PurePosixPath(clang_record["argv"][0])
    if not clang.is_absolute() or ".." in clang.parts or clang.name != "clang":
        raise ValueError("invalid Linux Clang path")
    version, _ = verify_command(directory, "clang-version", [clang, "--version"], {}, 0, digests)
    if b"clang version 21.1.8" not in version:
        raise ValueError("missing pinned Linux Clang 21.1.8 version")
    head, _ = verify_command(directory, "compiler-head", ["git", "rev-parse", "HEAD"], {}, 0, digests)
    if not re.fullmatch(rb"[0-9a-f]{40}\n", head):
        raise ValueError("missing compiler base commit")
    env = {"ASAN_OPTIONS": ASAN_OPTIONS, "ASAN_SYMBOLIZER_PATH": str(clang.with_name("llvm-symbolizer"))}
    if artifact(directory, "write-control.c", digests) != CONTROL:
        raise ValueError("write interceptor control differs from the registered C input")
    verify_command(directory, "build-write-control", control_command(remote, clang), {}, 0, digests)
    artifact(directory, "write-control", digests)
    control = remote / "write-control"
    if verify_command(directory, "run-write-good", [control], env, 0, digests) != (b"", b"ok"):
        raise ValueError("ASan write interceptor control rejected a valid range")
    stdout, report = verify_command(directory, "run-write-overread", [control, "overread"], env, 86, digests)
    errors = re.findall(rb"^==[0-9]+==ERROR: ([^\n]+)", report, re.M)
    if (stdout or len(errors) != 1 or not errors[0].startswith(b"AddressSanitizer: global-buffer-overflow on address ")
            or not re.search(rb"^READ of size 3 at 0x[0-9a-f]+ ", report, re.M)
            or not re.search(rb"^\s*#0 0x[0-9a-f]+ in write(?:\s|$)", report, re.M)):
        raise ValueError("ASan write interceptor control failed to detect the invalid range")
    layouts = list(probe_layouts(corpus))
    cases = directory / "abort-probes"
    if {path.name for path in cases.iterdir()} != {label for label, _, _, _ in layouts}:
        raise ValueError("abort export must contain exactly the six original layouts")
    reports = {}
    for label, entry, source, expected in layouts:
        case = cases / label
        remote_case = export / label
        observed = {}
        verify_export(case, source, entry, observed)
        for name, argv in compiler_commands(remote_case, clang):
            verify_command(case, name, argv, {}, 0, observed)
        artifact(case, "asan.o", observed)
        for binary, options in (("plain", {}), ("asan", env)):
            artifact(case, binary, observed)
            verify_expected_abort(case, binary, remote_case / binary, options, expected, observed)
        reports[label] = observed
    return {
        "compiler_base": head.decode().strip(),
        "probes_passed": len(PROBE_EXPRESSIONS),
        "layouts_passed": len(reports),
        "termination": "SIGABRT",
        "lsan_exit_scan": "not_run",
        "controls_sha256": digests,
        "layouts_sha256": reports,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifacts", type=Path)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--verify-existing", action="store_true")
    modes.add_argument("--exporter-bin", type=Path)
    args = parser.parse_args()
    directory = args.artifacts.resolve()
    corpus = ROOT / "conformance"
    if not args.verify_existing:
        execute(directory, corpus, args.exporter_bin)
    print(json.dumps(verify(directory, corpus), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
