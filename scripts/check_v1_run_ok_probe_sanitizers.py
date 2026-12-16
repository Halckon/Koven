#!/usr/bin/env python3
"""Run a selected batch of original V1 run_ok probes under Linux ASan and LSan."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess

if __package__:
    # The conformance package entry point also supports direct script imports.
    from .conformance_gate import build_project_source, load_expectations, sha256_bytes
    from . import check_native_sanitizers as native
    from .check_generated_owners import Failure as CargoArtifactError, test_binary
    from .release_probe_sanitizers import (
        BUILD_RUN_OK_EXPORTER, RUN_OK_EXPORT_TEST, batch_asan_command, standard_inputs, verify_batch_ir,
    )
else:
    import check_native_sanitizers as native
    from check_generated_owners import Failure as CargoArtifactError, test_binary
    from conformance_expectations import load_expectations, sha256_bytes
    from conformance_runner import build_project_source
    from release_probe_sanitizers import (
        BUILD_RUN_OK_EXPORTER, RUN_OK_EXPORT_TEST, batch_asan_command, standard_inputs, verify_batch_ir,
    )

ROOT = native.ROOT
EXPORTED_FILES = ("main.ko", "expected.txt", "raw.ll", "asan.ll", "functions.txt")


def select_probes(names):
    if not names or len(set(names)) != len(names):
        raise ValueError("select at least one original probe, with no duplicates")
    corpus = ROOT / "conformance"
    probes = load_expectations(corpus / "expectations.json")["probes"]
    selected = {}
    for name in names:
        spec = probes.get(name)
        if not spec or spec["kind"] != "run_ok":
            raise ValueError(f"{name}: expected an original probe with a live run_ok oracle")
        original = (corpus / "probes" / f"{name}.ko").read_bytes()
        if sha256_bytes(original) != spec["source_sha256"]:
            raise ValueError(f"{name}: original source hash differs from the conformance oracle")
        selected[name] = spec
    return selected


def select_all_run_ok():
    """SPEC-0953：按 oracle 全集选择，新增 run_ok probe 自动进入门禁。"""
    probes = load_expectations(ROOT / "conformance" / "expectations.json")["probes"]
    return select_probes(sorted(name for name, spec in probes.items() if spec["kind"] == "run_ok"))


def verify_exports(export, probes):
    labels = {f"{name}-{mode}" for name in probes for mode in ("single", "project")}
    if {path.name for path in export.iterdir()} != labels:
        raise ValueError("expected exactly the selected original probe layouts")
    identities = []
    for name, spec in probes.items():
        fixture = f"conformance/probes/{name}.ko"
        original = (ROOT / fixture).read_bytes()
        if sha256_bytes(original) != spec["source_sha256"]:
            raise ValueError(f"{name}: source hash changed during export")
        project, transform = build_project_source(original)
        del transform["project_toml_sha256"]  # The exporter uses the rooted Unit, including its exact path.
        for mode, source, entry, metadata in (
            ("single", original, "main", None),
            ("project", project, "app.main", transform),
        ):
            label = f"{name}-{mode}"
            case = export / label
            if (case / "main.ko").read_bytes() != source:
                raise ValueError(f"{label}: exported source differs from the original oracle layout")
            (case / "expected.txt").write_bytes(spec["stdout"].encode("utf-8"))
            files = {filename: (case / filename).read_bytes() for filename in EXPORTED_FILES}
            files.update(standard_inputs(case, name, ROOT))
            identities.append(dict(
                case=label, fixture=fixture, mode=mode, entry=entry, input_kind="rooted Unit",
                project_transform=metadata,
                files={filename: sha256_bytes(data) for filename, data in files.items()},
            ))
    return identities


def check_batch(directory, probes, exporter=None):
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise RuntimeError("run_ok sanitizer acceptance requires Linux x86_64")
    directory.mkdir(parents=True)  # A prior run must not satisfy this attempt.
    (directory / "probe-selection.txt").write_text("\n".join(probes) + "\n", encoding="utf-8")
    host = dict(system=platform.system(), machine=platform.machine(), platform=platform.platform())
    (directory / "host.json").write_text(json.dumps(host, indent=2) + "\n")
    prefix = Path(os.environ["LLVM_SYS_211_PREFIX"])
    clang = prefix / "bin/clang"
    symbolizer = prefix / "bin/llvm-symbolizer"
    llvm_version = native.checked([prefix / "bin/llvm-config", "--version"], directory, "llvm-version")
    clang_version = native.checked([clang, "--version"], directory, "clang-version")
    if llvm_version.stdout.strip() != b"21.1.8" or b"clang version 21.1.8" not in clang_version.stdout:
        raise RuntimeError("run_ok sanitizer acceptance requires LLVM and Clang 21.1.8")
    native.checked([symbolizer, "--version"], directory, "symbolizer-version")
    archives = native.linux_runtime_archives(directory, clang)
    toolchain = {str(path): sha256_bytes(path.read_bytes()) for path in archives}
    (directory / "runtime-sha256.json").write_text(json.dumps(toolchain, indent=2) + "\n")

    if exporter is None:
        native.checked(["git", "rev-parse", "HEAD"], directory, "compiler-head")
        built = native.checked(BUILD_RUN_OK_EXPORTER, directory, "build-exporter", timeout=900)
        exporter = test_binary(built.stdout.decode())
    with exporter.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    (directory / "exporter-sha256.txt").write_text(digest + "\n")
    result = native.checked([exporter, RUN_OK_EXPORT_TEST, "--exact", "--nocapture"], directory, "export-probes",
                            timeout=900, env={"KOVEN_SANITIZER_RUN_OK_ARTIFACTS": str(directory)})
    native.assert_export_ran(result.stdout.decode(), RUN_OK_EXPORT_TEST)

    identities = verify_exports(directory / "probe-fixtures", probes)
    # SPEC-0884：stderr 同属 oracle（如 z12）；未声明的探针仍要求为空。
    stderr_oracles = {name: spec.get("stderr", "").encode("utf-8") for name, spec in probes.items()}
    return check_layouts(directory, identities, clang, symbolizer, stderr_oracles)


def check_layouts(directory, identities, clang, symbolizer, stderr_oracles=None):
    asan_env = dict(
        ASAN_OPTIONS="detect_leaks=0:halt_on_error=1:abort_on_error=0:exitcode=86",
        ASAN_SYMBOLIZER_PATH=str(symbolizer),
    )
    lsan_entry = directory / "lsan-entry.c"
    lsan_entry.write_bytes((ROOT / "scripts/native_lsan_entry.c").read_bytes())
    completed = []
    failed = []
    for identity in identities:
        label = identity["case"]
        case = directory / "probe-fixtures" / label
        try:
            probe = Path(identity["fixture"]).stem
            expected_stderr = (stderr_oracles or {}).get(probe, b"")
            access = check_layout(case, identity, clang, asan_env, lsan_entry, expected_stderr)
        except (AssertionError, OSError, ValueError, subprocess.TimeoutExpired) as error:
            failed.append(dict(case=label, error=str(error)))
            continue
        completed.append(identity | access)
        print(f"{label}: ASan and LSan matched the clean run_ok oracle ({access['classification']})")
    if failed:
        report = directory / "probe-partial.json"
        report.write_text(json.dumps(dict(completed=completed, failed=failed), indent=2) + "\n")
        labels = ", ".join(row["case"] for row in failed)
        raise ValueError(f"run_ok sanitizer batch failed for {labels}; details: {report}")
    (directory / "probe-identities.json").write_text(json.dumps(completed, indent=2) + "\n")
    return completed


def check_layout(case, identity, clang, asan_env, lsan_entry, expected_stderr=b""):
    raw = case / "raw.ll"
    marked = case / "asan.ll"
    instrumented = case / "asan.instrumented.ll"
    label = identity["case"]
    native.checked(batch_asan_command(clang, marked, instrumented, label), case, "instrument-asan")
    raw_text, marked_text, instrumented_text = (path.read_text() for path in (raw, marked, instrumented))
    access = verify_batch_ir(raw_text, marked_text, instrumented_text, identity["entry"], label)
    asan_object = case / "asan.o"
    native.checked([clang, "-O0", "-g", "-fno-omit-frame-pointer", "-c", instrumented, "-o", asan_object],
                   case, "build-asan-object")
    native.check_clean_llvm(case, label, raw, asan_object, (case / "expected.txt").read_bytes(),
                            clang, asan_env["ASAN_SYMBOLIZER_PATH"], asan_env, lsan_entry, expected_stderr)
    return access


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifacts", required=True, type=Path)
    parser.add_argument("--exporter", type=Path, help="reuse a lang-codegen library test binary built from this checkout")
    parser.add_argument("--require-user-asan", action="store_true",
                        help="require a user ASan insertion witness in every selected layout")
    parser.add_argument("--all-run-ok", action="store_true",
                        help="select every original probe whose conformance oracle is run_ok")
    parser.add_argument("probes", nargs="*", metavar="PROBE")
    args = parser.parse_args()
    if args.all_run_ok == bool(args.probes):
        parser.error("pass either --all-run-ok or an explicit probe list")
    try:
        probes = select_all_run_ok() if args.all_run_ok else select_probes(args.probes)
        identities = check_batch(args.artifacts.resolve(), probes, args.exporter.resolve() if args.exporter else None)
        if args.require_user_asan:
            missing = sorted(row["case"] for row in identities if row["asan_witness"] is None)
            if missing:
                raise ValueError(f"run_ok sanitizer batch lacks a user ASan witness: {', '.join(missing)}")
    except (CargoArtifactError, ValueError, RuntimeError, AssertionError, OSError, subprocess.TimeoutExpired) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
