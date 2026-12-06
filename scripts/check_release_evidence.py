#!/usr/bin/env python3
"""Verify local preview, conformance, and sanitizer identities for one release candidate."""

import argparse
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import tempfile

from check_abort_sanitizers import probe_layouts as abort_probe_layouts, verify as verify_abort_sanitizers
from check_preview_install import load_json
from conformance_catalogs import SCHEMA_RESULTS
from conformance_evidence import compare_dual_host_evidence
from conformance_expectations import sha256_bytes
from release_probe_sanitizers import (
    RUN_OK_BATCH, STANDARD_INPUT_SOURCES, ProbeSanitizerGap, require_v1_probe_sanitizers, verify_v1_probe_sanitizers,
)
from release_program_sanitizers import (
    LSAN_WORKER_SOURCE, ProgramSanitizerGap, bind_program_sanitizer_zip, bind_sanitizer_zip_members,
    verify_v1_program_sanitizers,
)


SHA = r"[a-f0-9]{40}"
SHA256 = r"[a-f0-9]{64}"
SANITIZER_FILES = ("compiler-sha.stdout", "compiler-sha.result.json", "host.json", "acceptance.txt")
ABORT_DIRECTORY = "expected-aborts"


def git(*args):
    return subprocess.check_output(
        ["git", "--no-replace-objects", *args],
        env={**os.environ, "GIT_NO_LAZY_FETCH": "1"},
        stderr=subprocess.DEVNULL,
        timeout=15,
    )


def object_from(data, label):
    result = load_json(data)
    if not isinstance(result, dict):
        raise ValueError(f"{label} must be a JSON object")
    return result


def conformance_identity(directory, label, host, test_commit):
    data = (directory / "results.json").read_bytes()
    result = object_from(data, f"{label} results")
    if result.get("schema") != SCHEMA_RESULTS:
        raise ValueError(f"{label} has an unexpected evidence schema")
    recorded_host = result.get("host")
    if not isinstance(recorded_host, dict) or (recorded_host.get("system"), recorded_host.get("machine")) != host:
        raise ValueError(f"{label} host differs from the expected host")
    compiler = result.get("compiler")
    commit = compiler.get("commit") if isinstance(compiler, dict) else None
    if (not isinstance(commit, str) or not re.fullmatch(r"[a-f0-9]{8,40}", commit)
            or not test_commit.startswith(commit)):
        raise ValueError(f"{label} checkout differs from the sanitizer checkout")
    if commit != test_commit and git("rev-parse", "--disambiguate=" + commit).splitlines() != [test_commit.encode("ascii")]:
        raise ValueError(f"{label} checkout abbreviation must identify one Git object")
    digest = compiler.get("sha256")
    if not isinstance(digest, str) or not re.fullmatch(SHA256, digest):
        raise ValueError(f"{label} compiler SHA-256 is missing or invalid")
    return sha256_bytes(data), digest


def candidate_source_tree(source_commit):
    if git("rev-parse", "--verify", source_commit + "^{commit}").strip().decode("ascii") != source_commit:
        raise ValueError("requested release commit does not match its Git object")
    return git("rev-parse", "--verify", source_commit + "^{tree}").strip().decode("ascii")


def verify_test_checkout(source_commit, source_tree, test_commit):
    if test_commit == source_commit:
        return
    if git("rev-parse", "--verify", test_commit + "^{commit}").strip().decode("ascii") != test_commit:
        raise ValueError("sanitizer checkout does not match its Git object")
    header = git("cat-file", "-p", test_commit).partition(b"\n\n")[0]
    parents = [line[len(b"parent "):].decode("ascii") for line in header.splitlines()
               if line.startswith(b"parent ")]
    if len(parents) != 2 or parents[1] != source_commit:
        raise ValueError("sanitizer checkout is not the candidate or its test merge")
    if git("rev-parse", "--verify", test_commit + "^{tree}").strip().decode("ascii") != source_tree:
        raise ValueError("test checkout tree differs from the release candidate")


def verify_identity(source_commit, preview_file, sanitizer_dir, macos_dir, linux_dir):
    preview_data = preview_file.read_bytes()
    preview = object_from(preview_data, "preview receipt")
    if preview.get("schema") != "koven.preview.release-receipt.v1" or preview.get("source_commit") != source_commit:
        raise ValueError("preview receipt does not identify the requested release commit")
    source_tree = candidate_source_tree(source_commit)
    if preview.get("source_tree") != source_tree:
        raise ValueError("preview tree does not match the requested release commit")
    lock_digest = sha256_bytes(git("show", f"{source_commit}:Cargo.lock"))
    if preview.get("lock_sha256") != lock_digest:
        raise ValueError("preview lock does not match the requested release commit")

    sanitizer = {name: (sanitizer_dir / name).read_bytes() for name in SANITIZER_FILES}
    status = object_from(sanitizer["compiler-sha.result.json"], "sanitizer Git command result")
    if (type(status.get("exit")) is not int or status["exit"] != 0 or status.get("timed_out") is not False
            or "signal" not in status or status["signal"] is not None):
        raise ValueError("sanitizer Git command did not complete successfully")
    host = object_from(sanitizer["host.json"], "sanitizer host")
    if (host.get("system"), host.get("machine")) != ("Linux", "x86_64"):
        raise ValueError("sanitizer evidence must come from Linux x86_64")
    if not sanitizer["acceptance.txt"].strip():
        raise ValueError("sanitizer acceptance.txt is empty")
    test_commit = sanitizer["compiler-sha.stdout"].decode("ascii").removesuffix("\n")
    if not re.fullmatch(SHA, test_commit):
        raise ValueError("sanitizer checkout must contain a full Git commit")
    verify_test_checkout(source_commit, source_tree, test_commit)

    macos_results, macos_compiler = conformance_identity(macos_dir, "macOS conformance", ("Darwin", "arm64"), test_commit)
    linux_results, linux_compiler = conformance_identity(linux_dir, "Linux conformance", ("Linux", "x86_64"), test_commit)
    if macos_compiler == linux_compiler:
        raise ValueError("macOS and Linux conformance record the same compiler SHA-256")

    return {
        "schema": "koven.release.evidence-identity.v1",
        "source_commit": source_commit,
        "test_commit": test_commit,
        "source_tree": source_tree,
        "lock_sha256": lock_digest,
        "preview_receipt_sha256": sha256_bytes(preview_data),
        "conformance_results_sha256": {"macos": macos_results, "linux": linux_results},
        "sanitizer_sha256": {name: sha256_bytes(data) for name, data in sanitizer.items()},
    }


def materialize_candidate_corpus(source_tree, directory, *, include_lsan_worker=False, include_probe_inputs=False):
    # Read Git blobs directly so export-ignore and export-subst cannot alter the inputs.
    records = git("ls-tree", "-rz", "--full-tree", source_tree, "--", "conformance")
    if not records:
        raise ValueError("candidate Git tree has no conformance files")
    auxiliary_sources = STANDARD_INPUT_SOURCES if include_probe_inputs else ()
    if include_lsan_worker:
        auxiliary_sources += (LSAN_WORKER_SOURCE,)
    if auxiliary_sources:
        records += git("ls-tree", "-z", "--full-tree", source_tree, "--", *auxiliary_sources)
    for record in records.removesuffix(b"\0").split(b"\0"):
        metadata, raw_path = record.split(b"\t", 1)
        mode, kind, oid = metadata.decode("ascii").split()
        name = raw_path.decode("utf-8")
        path = PurePosixPath(name)
        if (kind != "blob" or mode not in ("100644", "100755")
                or (name not in auxiliary_sources and (path.parts[:1] != ("conformance",) or len(path.parts) < 2))
                or path.as_posix() != name or ".." in path.parts or "\\" in name):
            raise ValueError(f"invalid regular file in candidate conformance tree: {name!r}")
        destination = directory.joinpath(*path.parts)
        destination.parent.mkdir(parents=True, exist_ok=True)
        with destination.open("xb") as file:
            file.write(git("cat-file", "blob", oid))
    return directory / "conformance"


class V1CapabilityGap(ValueError):
    """Verified dual-host evidence falls short of V1 coverage."""


def verify_v1_candidate(identity, corpus, macos_dir, linux_dir):
    results = identity["conformance_results_sha256"]
    parity = compare_dual_host_evidence(
        evidence_dir_a=macos_dir,
        evidence_dir_b=linux_dir,
        expectations_path=corpus / "expectations.json",
        corpus_root=corpus,
        baseline_path=corpus / "baseline-aef3f4f8.tsv",
        # verify_identity bound both ledgers to the same Git object. Their abbreviations can differ.
        require_same_commit=False,
        require_distinct_systems=True,
        require_complete=True,
        expected_results_sha256=(results["macos"], results["linux"]),
    )
    probes, total_probes = parity["probe_capability_passed"], parity["total_probes"]
    programs, total_programs = parity["program_run_passed"], parity["total_programs"]
    if not parity["gate_passed"] or probes != total_probes or programs != total_programs:
        raise V1CapabilityGap(f"v1 capability check failed: probes_cap_passed={probes}/{total_probes} "
                              f"programs_passed={programs}/{total_programs}")
    return {key: parity[key] for key in (
        "total_probes", "probe_capability_passed", "total_programs", "program_run_passed",
    )}


def bind_v1_abort_sanitizers(evidence, corpus, receipt, archive, digest):
    directory = evidence / ABORT_DIRECTORY
    members = dict(receipt["sanitizer_sha256"])
    report = None
    if directory.exists():
        report = verify_abort_sanitizers(directory, corpus)
        if report["compiler_base"] != receipt["test_commit"]:
            raise ValueError("abort sanitizer checkout differs from the tested commit")
        members.update({f"{ABORT_DIRECTORY}/{name}": sha for name, sha in report["controls_sha256"].items()})
        members.update({f"{ABORT_DIRECTORY}/abort-probes/{layout}/{name}": sha
                        for layout, files in report["layouts_sha256"].items() for name, sha in files.items()})
    bind_sanitizer_zip_members(archive, digest, members, exact_subdirectory=ABORT_DIRECTORY)
    if report is None:
        layouts = sorted(label for label, _, _, _ in abort_probe_layouts(corpus))
        return f"abort_probes_passed=0/{len(layouts) // 2} layouts_passed=0/{len(layouts)}; missing {', '.join(layouts)}"
    receipt["abort_sanitizers"] = {**report, "artifact_zip_sha256": digest}
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-commit", required=True, help="full release commit in the local Git object database")
    parser.add_argument("--preview-receipt", required=True, type=Path)
    parser.add_argument("--sanitizer-evidence", required=True, type=Path)
    parser.add_argument("--macos-conformance", required=True, type=Path)
    parser.add_argument("--linux-conformance", required=True, type=Path)
    parser.add_argument("--require-v1-capabilities", action="store_true",
                        help="also require full dual-host capability against the candidate Git tree")
    parser.add_argument("--require-v1-program-sanitizers", action="store_true",
                        help="also require Linux ASan/LSan evidence for all V1 program layouts")
    parser.add_argument("--require-v1-probe-sanitizers", action="store_true",
                        help="also require Linux ASan/LSan evidence for all original V1 run_ok probe layouts")
    parser.add_argument("--require-v1-abort-sanitizers", action="store_true",
                        help="also require original V1 plain and ASan expected-abort evidence")
    parser.add_argument("--sanitizer-artifact-zip", type=Path, help="original Linux sanitizer artifact ZIP")
    parser.add_argument("--sanitizer-artifact-sha256",
                        help="trusted artifact SHA-256 (optionally prefixed by sha256:)")
    args = parser.parse_args()
    archive, digest = args.sanitizer_artifact_zip, args.sanitizer_artifact_sha256
    require_lsan = args.require_v1_program_sanitizers or args.require_v1_probe_sanitizers
    require_sanitizers = require_lsan or args.require_v1_abort_sanitizers
    if require_sanitizers:
        if archive is None or digest is None or not re.fullmatch(r"(?:sha256:)?" + SHA256, digest):
            mode = "abort"
            if require_lsan:
                mode = "program" if args.require_v1_program_sanitizers else "probe"
            parser.error(f"{mode} sanitizer mode requires the artifact ZIP and its full lowercase SHA-256")
        digest = digest.removeprefix("sha256:")
    elif archive is not None or digest is not None:
        parser.error("sanitizer artifact ZIP and SHA-256 require a strict V1 sanitizer option")
    if not re.fullmatch(SHA, args.source_commit):
        parser.error("--source-commit must be a full lowercase Git commit ID")
    try:
        receipt = verify_identity(args.source_commit, args.preview_receipt, args.sanitizer_evidence,
                                  args.macos_conformance, args.linux_conformance)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"release evidence: {error}", file=sys.stderr)
        return 1
    if args.require_v1_capabilities or require_sanitizers:
        stage = "release capability" if args.require_v1_capabilities else "release sanitizer"
        gaps = []
        try:
            with tempfile.TemporaryDirectory(prefix="koven-release-corpus-") as directory:
                corpus = materialize_candidate_corpus(
                    receipt["source_tree"], Path(directory), include_lsan_worker=require_lsan,
                    include_probe_inputs=args.require_v1_probe_sanitizers,
                )
                if args.require_v1_capabilities:
                    try:
                        receipt["conformance_capabilities"] = verify_v1_candidate(
                            receipt, corpus, args.macos_conformance, args.linux_conformance)
                    except V1CapabilityGap as error:
                        gaps.append(f"{stage}: {error}")
                if args.require_v1_program_sanitizers:
                    stage = "release program sanitizer"
                    report = verify_v1_program_sanitizers(args.sanitizer_evidence, corpus)
                    try:
                        bind_program_sanitizer_zip(archive, digest, receipt["sanitizer_sha256"], report)
                    except ProgramSanitizerGap as error:
                        gaps.append(f"{stage}: {error}")
                    receipt["program_sanitizers"] = report
                if args.require_v1_probe_sanitizers:
                    stage = "release probe sanitizer"
                    report = verify_v1_probe_sanitizers(
                        args.sanitizer_evidence, corpus, expected_test_commit=receipt["test_commit"],
                    )
                    members = dict(receipt["sanitizer_sha256"])
                    if batch := report.get("run_ok_batch"):
                        members.update({f"{RUN_OK_BATCH}/{name}": sha
                                        for name, sha in batch["artifacts_sha256"].items()})
                    bind_sanitizer_zip_members(archive, digest, members)
                    try:
                        require_v1_probe_sanitizers(report)
                    except ProbeSanitizerGap as error:
                        gaps.append(f"{stage}: {error}")
                    receipt["probe_sanitizers"] = {**report, "artifact_zip_sha256": digest}
                if args.require_v1_abort_sanitizers:
                    stage = "release abort sanitizer"
                    gap = bind_v1_abort_sanitizers(args.sanitizer_evidence, corpus, receipt, archive, digest)
                    if gap is not None:
                        gaps.append(f"{stage}: {gap}")
        except (OSError, ValueError, AssertionError, subprocess.SubprocessError) as error:
            print(*gaps, f"{stage} evidence: {error}", sep="\n", file=sys.stderr)
            return 1
        if gaps:
            print(*gaps, sep="\n", file=sys.stderr)
            return 3
    print(json.dumps(receipt, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
