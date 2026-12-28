#!/usr/bin/env python3
"""Verify release archives against one successful GitHub Actions run attempt."""

import argparse
import ctypes
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile
from zlib import error as DeflateError

from check_preview_install import (
    EXAMPLE, TOOLS, load_json, sha256, sha256_stream, validate_contract, verify_archive_checksum,
)
from check_release_evidence import (
    SHA, SHA256, candidate_source_tree, git, object_from, verify_test_checkout,
)
from check_tutorial import TUTORIAL_EXAMPLES, TUTORIAL_MARKDOWN, parameter_report_files, parse_examples
from conformance_expectations import sha256_bytes


WORKFLOW_PATH = ".github/workflows/ci.yml"
CHECKOUT = "actions/checkout@v7"
UPLOAD = "actions/upload-artifact@v7"
DOWNLOAD = "actions/download-artifact@v8"
CONFORMANCE_STEP = "Public-entry conformance oracle and regression gate"
SANITIZER_STEP = "Linux native sanitizer contracts"
PROBE_SANITIZER_STEP = "Linux V1 run_ok probe sanitizers"
ABORT_SANITIZER_STEP = "Linux V1 expected-abort sanitizer contracts"
SANITIZER_UPLOAD_STEP = "Preserve Linux sanitizer evidence"
PRODUCE_STEP = "Build source-traceable release candidate"
CONSUME_STEP = "Install and run only the matching package"
LEGACY_MANAGE_STEP = "Manage the validated local version"
MANAGE_LIFECYCLE_STEP = "Manage the validated local version and record lifecycle"
PREVIEW_LIFECYCLE_FILES = ("managed.list.before.json", "managed.list.after.json")
PREVIEW_BOOTSTRAPS = ("check_preview_install.py", "preview_manager.py")
STRICT_CHECKS = ("v1-capabilities", "v1-program-sanitizers", "v1-probe-sanitizers", "v1-abort-sanitizers")


class ReleaseGateFailure(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def gh_api(endpoint, *options, stdout=subprocess.PIPE):
    # gh performs authenticated, read-only requests and handles artifact/log redirects.
    command = ["gh", "api", "--hostname", "github.com", "--method", "GET", *options, endpoint]
    for attempt in range(3):
        if attempt:
            time.sleep(attempt)
            if stdout != subprocess.PIPE:
                stdout.seek(0)
                stdout.truncate()
        try:
            result = subprocess.run(command, stdout=stdout, stderr=subprocess.PIPE, timeout=180, check=False)
        except subprocess.TimeoutExpired:
            reason = "local timeout"
            continue
        if result.returncode == 0:
            return result.stdout
        status_match = re.search(rb"\bHTTP (\d{3})\b", result.stderr)
        status = int(status_match[1]) if status_match else None
        reason = f"HTTP {status}" if status else f"exit {result.returncode}"
        retryable = status in (429, 500, 502, 503, 504) or re.search(
            rb"unexpected EOF|connection (reset|refused)|stream error|timeout|deadline exceeded",
            result.stderr, re.I,
        )
        if not retryable:
            break
    raise ValueError(f"GitHub API request failed for {endpoint} ({reason})")


def integer_id(value):
    return type(value) is int and value > 0


def run_identity(repo, run, run_id, attempt, source_commit):
    repository = run.get("repository") or {}
    if (run.get("id") != run_id or run.get("run_attempt") != attempt
            or run.get("path") != WORKFLOW_PATH or not integer_id(run.get("workflow_id"))
            or str(repository.get("full_name", "")).lower() != repo.lower()
            or not integer_id(repository.get("id")) or run.get("head_sha") != source_commit
            or run.get("event") not in ("pull_request", "push", "workflow_dispatch")
            or run.get("status") != "completed" or run.get("conclusion") != "success"):
        raise ValueError("requested repository workflow attempt did not succeed for the requested candidate")
    return repository["id"]


def paginated_jobs(pages):
    jobs = [job for page in pages for job in page["jobs"]]
    identifiers = [job.get("id") for job in jobs]
    if (not pages or any(page.get("total_count") != len(jobs) for page in pages)
            or not all(integer_id(job_id) for job_id in identifiers)
            or len(set(identifiers)) != len(jobs)):
        raise ValueError("incomplete or inconsistent GitHub attempt jobs")
    return jobs


def successful_job(jobs, name, run_id, attempt, source_commit):
    matches = [job for job in jobs if job.get("name") == name]
    if len(matches) == 1:
        job = matches[0]
        if (job.get("run_id") == run_id and job.get("run_attempt") == attempt
                and job.get("head_sha") == source_commit and job.get("status") == "completed"
                and job.get("conclusion") == "success"):
            return job
    raise ValueError(f"attempt does not contain one successful {name} job")


def successful_step(job, name):
    matches = [step for step in job["steps"] if step.get("name") == name]
    if len(matches) == 1:
        step = matches[0]
        if (step.get("status") == "completed" and step.get("conclusion") == "success"
                and integer_id(step.get("number"))):
            return step
    raise ValueError(f"{job['name']} did not complete required step {name!r} successfully")


def verify_step_order(job, step_names):
    steps = [successful_step(job, step_name) for step_name in step_names]
    for before, after in zip(steps, steps[1:]):
        if before["number"] >= after["number"]:
            raise ValueError(f"{job['name']} step {before['name']!r} must precede {after['name']!r}")


def action_messages(job, step, logs, action, argument):
    # REST step bounds have second precision. Select the provider's action group
    # inside those bounds, including the action's own arguments and completion.
    start, end = (step.get(key) for key in ("started_at", "completed_at"))
    if not all(isinstance(value, str) and re.fullmatch(
            r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", value) for value in (start, end)):
        raise ValueError(f"{job['name']} has no usable bounds for step {step['name']!r}")
    groups = []
    messages = None
    for line in logs.split("\n"):
        timestamp, _, content = line.partition(" ")
        if not re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z", timestamp):
            continue
        if timestamp[:19] < start[:19] or timestamp[:19] > end[:19]:
            continue
        if content.startswith("##[group]Run "):
            messages = None
            if content == f"##[group]Run {action}":
                messages = []
                groups.append(messages)
        elif messages is not None:
            messages.append(content)
    matches = [group for group in groups if group.count(argument) == 1]
    if len(matches) != 1:
        raise ValueError(f"{job['name']} has no unique {action} log in step {step['name']!r}")
    return matches[0]


def verify_checkout(job, logs, repository, expected_commit, *gate_steps):
    step = successful_step(job, f"Run {CHECKOUT}")
    for name in gate_steps:
        if step["number"] >= successful_step(job, name)["number"]:
            raise ValueError(f"{job['name']} checkout must precede step {name!r}")
    messages = action_messages(job, step, logs, CHECKOUT, f"  repository: {repository}")
    # The checkout action prints its HEAD after the command, within this step.
    outputs = [index + 1 for index, line in enumerate(messages)
               if re.fullmatch(r"\[command\]/(?:[^/]+/)*git log -1 --format=%H", line)]
    if len(outputs) != 1 or messages[outputs[0]:outputs[0] + 1] != [expected_commit]:
        raise ValueError(f"{job['name']} checkout log does not establish expected commit {expected_commit}")


def upload_identity(job, step, logs, name):
    messages = action_messages(job, step, logs, UPLOAD, f"  name: {name}")
    digests = [match[1] for line in messages
               if (match := re.fullmatch(r"SHA256 digest of uploaded artifact is (" + SHA256 + ")", line))]
    finalized = [match[1] for line in messages if (match := re.fullmatch(
        rf"Artifact {re.escape(name)} successfully finalized\. Artifact ID ([1-9][0-9]*)", line))]
    if len(digests) != 1 or len(finalized) != 1:
        raise ValueError(f"{job['name']} did not uniquely identify its uploaded {name} ZIP")
    return int(finalized[0]), digests[0]


def verify_artifact_record(artifact, artifact_id, name, digest, repository_id, run_id, source_commit):
    workflow_run = artifact.get("workflow_run") or {}
    if (artifact.get("id") != artifact_id or artifact.get("name") != name
            or artifact.get("expired") is not False or artifact.get("digest") != "sha256:" + digest
            or not integer_id(artifact.get("size_in_bytes")) or workflow_run.get("id") != run_id
            or workflow_run.get("repository_id") != repository_id
            or workflow_run.get("head_sha") != source_commit):
        raise ValueError(f"GitHub artifact {artifact_id} disagrees with its job upload or run: {name}")


def verify_preview_download(job, logs, producer):
    step = successful_step(job, f"Run {DOWNLOAD}")
    artifact_id_input = f"  artifact-ids: {producer['artifact_id']}"
    messages = action_messages(job, step, logs, DOWNLOAD, artifact_id_input)
    ids = [line for line in messages if line.startswith("  artifact-ids:")]
    digests = [line for line in messages if line.startswith("SHA256 digest of downloaded artifact is ")]
    if (ids != [artifact_id_input]
            or digests != [f"SHA256 digest of downloaded artifact is {producer['sha256']}"]):
        raise ValueError(f"{job['name']} did not download that attempt's producer archive")


def extract_archive(archive, directory):
    # Never extract symlinks, escaping/ambiguous paths, or repeated files.
    directory.mkdir()
    names = set()
    with zipfile.ZipFile(archive) as bundle:
        for member in bundle.infolist():
            name = member.orig_filename
            path = PurePosixPath(name)
            mode = stat.S_IFMT(member.external_attr >> 16)
            if (not path.parts or path.is_absolute() or ".." in path.parts or "\\" in name
                    or path.as_posix() != name.removesuffix("/") or name in names
                    or mode not in (0, stat.S_IFDIR if member.is_dir() else stat.S_IFREG)):
                raise ValueError(f"unsafe member in Actions artifact ZIP: {name!r}")
            names.add(name)
            destination = directory.joinpath(*path.parts)
            if member.is_dir():
                destination.mkdir(parents=True, exist_ok=True)
                continue
            destination.parent.mkdir(parents=True, exist_ok=True)
            try:
                with bundle.open(member) as src, destination.open("xb") as dst:
                    shutil.copyfileobj(src, dst)
            except (EOFError, RuntimeError, DeflateError) as error:
                raise ValueError(f"unreadable Actions artifact ZIP member: {name}: {error}") from error


def preview_inputs(producer, consumer):
    archives = list(producer.glob("*.tar.gz"))
    if len(archives) != 1:
        raise ValueError(f"expected one candidate tarball in {producer.name} artifact")
    archive = archives[0]
    return [str(archive), str(archive.with_name(archive.name + ".sha256")), str(consumer / "results.json")]


def verify_preview_tool_sources(receipt, source_commit, evidence):
    expected = {
        f"tools/{name}": sha256_bytes(git("cat-file", "blob", f"{source_commit}:scripts/{name}"))
        for name in TOOLS
    }
    for lane in ("macos", "linux"):
        recorded = receipt["candidates"][lane].get("tools_sha256")
        if not isinstance(recorded, dict) or recorded.keys() != expected.keys():
            raise ValueError(f"preview {lane} tool inventory differs from the candidate tool set")
        for name, digest in expected.items():
            if recorded[name] != digest:
                raise ValueError(f"preview {lane} {name} differs from the candidate Git blob")
        # The independent consumer executes these copies from the outer ZIP.
        bootstraps = {name: expected[f"tools/{name}"] for name in PREVIEW_BOOTSTRAPS}
        if "binaries" in receipt["candidates"][lane]:
            # The CI-only lifecycle probe is outside the installable archive.
            name = "check_preview_lifecycle.py"
            bootstraps[name] = sha256_bytes(git("cat-file", "blob", f"{source_commit}:scripts/{name}"))
        for name, digest in bootstraps.items():
            bootstrap = evidence / f"{lane}_preview_package" / name
            if not bootstrap.is_file() or sha256(bootstrap) != digest:
                raise ValueError(f"preview {lane} bootstrap {name} is missing or differs from the candidate Git blob")
    return expected


def verify_preview_example_evidence(receipt, source_commit, evidence):
    markdown = git("cat-file", "blob", f"{source_commit}:{TUTORIAL_MARKDOWN}").decode("utf-8")
    manifest = git("cat-file", "blob", f"{source_commit}:{TUTORIAL_EXAMPLES}").decode("utf-8")
    row, files = parameter_report_files(parse_examples(markdown, manifest))
    validate_contract(row)
    expected = {f"{EXAMPLE}/{name}": sha256_bytes(data) for name, data in files.items()}
    recorded = receipt.get("example_sha256")
    if not isinstance(recorded, dict) or recorded.keys() != expected.keys():
        raise ValueError("preview parameter-report input inventory differs from the candidate source")
    for name, digest in expected.items():
        if recorded[name] != digest:
            raise ValueError(f"preview {name} differs from the candidate source")

    # The managed CI step invokes the built program directly with this argv.
    managed = next(case["artifact"] for case in row["cases"] if case["args"] == ["alpha", "你好", "tail"])
    for lane in ("macos", "linux"):
        labels = ["managed"]
        if "binaries" in receipt["candidates"][lane]:
            labels.extend(["managed.driver", "managed.rollback"])
        for label in labels:
            for stream in ("stdout", "stderr"):
                path = evidence / f"{lane}_preview_install" / f"{label}.{stream}"
                if not path.is_file() or path.read_bytes() != managed[stream].encode("utf-8"):
                    raise ValueError(f"preview {lane} {path.name} is missing or differs from the candidate oracle")
    return expected


def preview_management_step(macos, linux):
    names = {LEGACY_MANAGE_STEP, MANAGE_LIFECYCLE_STEP}
    matched = [{step["name"] for step in job["steps"] if step["name"] in names}
               for job in (macos, linux)]
    if len(matched[0]) != 1 or matched[0] != matched[1]:
        raise ValueError("preview consumer jobs must both declare the same version management step")
    name = matched[0].pop()
    for job in (macos, linux):
        successful_step(job, name)
    return name


def verify_preview_management_evidence(receipt, source_commit, evidence):
    digests = {}
    for lane in ("macos", "linux"):
        target = receipt["candidates"][lane]["target"]
        version = f"{source_commit}-{target}"
        before = {"current": version, "versions": [{"id": version, "source_commit": source_commit, "target": target}]}
        after = {"current": None, "versions": []}
        digests[lane] = {}
        states = dict(zip(PREVIEW_LIFECYCLE_FILES, (before, after), strict=True))
        if "binaries" in receipt["candidates"][lane]:
            legacy = f"{'0' * 40}-{target}"
            states["managed.list.rollback.json"] = {
                "current": legacy, "versions": [{"id": legacy, "source_commit": "0" * 40, "target": target}]}
        for name, expected in states.items():
            path = evidence / f"{lane}_preview_install" / name
            if not path.is_file():
                raise ValueError(f"preview {lane} {name} is missing")
            data = path.read_bytes()
            if load_json(data) != expected:
                raise ValueError(f"preview {lane} {name} differs from the expected managed state")
            digests[lane][name] = sha256_bytes(data)
    return digests


def release_gate(name, *args):
    # Consume the same private extraction for provenance and the existing content gates.
    path = Path(__file__).with_name(name)
    result = subprocess.run([sys.executable, str(path), *args], stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, check=False, timeout=300)
    if result.returncode:
        code = 3 if result.returncode == 3 else 1
        raise ReleaseGateFailure(code, result.stderr.decode("utf-8", errors="replace").strip())
    return result.stdout


def job_logs(prefix, job):
    return gh_api(f"{prefix}/jobs/{job['id']}/logs", "--allow-escape-sequences").decode("utf-8")


def get_actions_attempt(args):
    prefix = f"repos/{args.repository}/actions"
    attempt_url = f"{prefix}/runs/{args.run_id}/attempts/{args.attempt}"
    run = object_from(gh_api(attempt_url), "GitHub run attempt")
    repo_id = run_identity(args.repository, run, args.run_id, args.attempt, args.source_commit)
    jobs = paginated_jobs(json.loads(gh_api(f"{attempt_url}/jobs?per_page=100", "--paginate", "--slurp")))
    return prefix, run, repo_id, jobs


def capture_actions_artifact(prefix, repo_id, job, logs, step_name, name, destination):
    step = successful_step(job, step_name)
    artifact_id, digest = upload_identity(job, step, logs, name)
    endpoint = f"{prefix}/artifacts/{artifact_id}"
    artifact = object_from(gh_api(endpoint), "GitHub artifact")
    verify_artifact_record(artifact, artifact_id, name, digest, repo_id, job["run_id"], job["head_sha"])
    archive = destination.with_suffix(".zip")
    with archive.open("xb") as file:
        gh_api(f"{endpoint}/zip", "--allow-escape-sequences", stdout=file)
    if archive.stat().st_size != artifact["size_in_bytes"] or sha256(archive) != digest:
        raise ValueError(f"downloaded {name} ZIP differs from the trusted artifact digest or size")
    extract_archive(archive, destination)
    return {
        "name": name, "artifact_id": artifact_id, "sha256": digest,
        "job_id": job["id"], "upload_step": step["number"],
    }


def targeted_artifact_suffix(source_tree, attempt):
    # GitHub's partial reruns can expose old successful jobs as jobs of the new attempt.
    # The candidate's workflow selects its artifact naming contract before reading logs.
    workflow = git("cat-file", "blob", f"{source_tree}:{WORKFLOW_PATH}").decode("utf-8")
    lines = {line.strip() for line in workflow.splitlines()}
    template = "-${{ runner.os }}-${{ github.sha }}"
    legacy = {f"name: {kind}{template}" for kind in ("conformance", "native-sanitizers")}
    scoped = {name + "-${{ github.run_attempt }}" for name in legacy}
    if scoped <= lines and legacy.isdisjoint(lines):
        return f"-{attempt}"
    if legacy <= lines and scoped.isdisjoint(lines):
        return ""
    raise ValueError("candidate workflow has no consistent targeted evidence artifact naming")


def verify_actions(args, directory):
    source_tree = candidate_source_tree(args.source_commit)
    verify_test_checkout(args.source_commit, source_tree, args.test_commit)
    targeted_suffix = targeted_artifact_suffix(source_tree, args.attempt)
    prefix, run, repo_id, jobs = get_actions_attempt(args)
    repository = run["repository"]["full_name"]
    extra_sanitizer_steps = tuple(step for enabled, step in (
        (args.v1_probe_sanitizers, PROBE_SANITIZER_STEP),
        (args.v1_abort_sanitizers, ABORT_SANITIZER_STEP),
    ) if enabled)

    artifacts = {}
    selected = {}
    for lane, target, preview_host in (("macos", "macos-15", "macos-15"),
                                       ("linux", "ubuntu-26.04", "ubuntu-24.04")):
        names = (f"Targeted Tests ({target})", f"Preview Producer ({preview_host})",
                 f"Preview Independent Consumer ({preview_host})")
        targeted, producer, consumer = [
            successful_job(jobs, name, args.run_id, args.attempt, args.source_commit) for name in names
        ]
        successful_step(consumer, CONSUME_STEP)
        selected[lane] = targeted, producer, consumer
    manager_step = preview_management_step(selected["macos"][2], selected["linux"][2])

    def capture(key, name, job, logs, *step_names):
        verify_step_order(job, step_names)
        artifacts[key] = capture_actions_artifact(prefix, repo_id, job, logs, step_names[-1], name, directory / key)

    for lane, (targeted, producer, consumer) in selected.items():
        system = "macOS" if lane == "macos" else "Linux"
        suffix = f"{args.run_id}-{args.attempt}"
        targeted_logs = job_logs(prefix, targeted)
        targeted_steps = (CONFORMANCE_STEP,)
        if lane == "linux":
            targeted_steps += (SANITIZER_STEP, *extra_sanitizer_steps)
        verify_checkout(targeted, targeted_logs, repository, args.test_commit, *targeted_steps)
        producer_logs = job_logs(prefix, producer)
        verify_checkout(producer, producer_logs, repository, args.source_commit, PRODUCE_STEP)
        capture(f"{lane}_conformance", f"conformance-{system}-{args.test_commit}{targeted_suffix}", targeted,
                targeted_logs, CONFORMANCE_STEP, "Preserve conformance gate evidence")
        if lane == "linux":
            for step in extra_sanitizer_steps:
                verify_step_order(targeted, (step, SANITIZER_UPLOAD_STEP))
            capture("linux_sanitizers", f"native-sanitizers-Linux-{args.test_commit}{targeted_suffix}", targeted,
                    targeted_logs, SANITIZER_STEP, SANITIZER_UPLOAD_STEP)
        key = f"{lane}_preview_package"
        capture(key, f"preview-{lane}-{suffix}", producer, producer_logs,
                PRODUCE_STEP, "Upload this run's candidate and bootstrap")
        consumer_logs = job_logs(prefix, consumer)
        verify_preview_download(consumer, consumer_logs, artifacts[key])
        capture(f"{lane}_preview_install", f"preview-{lane}-consumer-evidence-{suffix}", consumer,
                consumer_logs, f"Run {DOWNLOAD}", CONSUME_STEP, manager_step,
                "Preserve installation and command evidence")

    if (directory / "linux_sanitizers" / "compiler-sha.stdout").read_bytes() != (args.test_commit + "\n").encode():
        raise ValueError("sanitizer checkout differs from the requested tested commit")
    source = ["--source-commit", args.source_commit]
    preview_data = release_gate(
        "check_preview_release.py", *source, "--require-dependency-preparation",
        "--macos", *preview_inputs(directory / "macos_preview_package", directory / "macos_preview_install"),
        "--linux", *preview_inputs(directory / "linux_preview_package", directory / "linux_preview_install"),
    )
    preview_receipt = object_from(preview_data, "preview release receipt")
    preview_tools = verify_preview_tool_sources(preview_receipt, args.source_commit, directory)
    preview_example = verify_preview_example_evidence(preview_receipt, args.source_commit, directory)
    management = {}
    if manager_step != MANAGE_LIFECYCLE_STEP and any(
            "binaries" in candidate for candidate in preview_receipt["candidates"].values()):
        raise ValueError("dual-tool Preview requires management lifecycle")
    if manager_step == MANAGE_LIFECYCLE_STEP:
        management = {"preview_management_sha256": verify_preview_management_evidence(
            preview_receipt, args.source_commit, directory,
        )}
    preview = directory / "preview-release.json"
    preview.write_bytes(preview_data)
    strict = [f"--require-{check}" for check in STRICT_CHECKS if getattr(args, check.replace("-", "_"))]
    complete_v1 = len(strict) == len(STRICT_CHECKS)
    if args.v1_program_sanitizers or extra_sanitizer_steps:
        strict.extend(("--sanitizer-artifact-zip", str(directory / "linux_sanitizers.zip"),
                       "--sanitizer-artifact-sha256", artifacts["linux_sanitizers"]["sha256"]))
    identity = release_gate(
        "check_release_evidence.py", *source, "--preview-receipt", str(preview),
        "--macos-conformance", str(directory / "macos_conformance"),
        "--linux-conformance", str(directory / "linux_conformance"),
        "--sanitizer-evidence", str(directory / "linux_sanitizers"), *strict,
    )
    if complete_v1 and not management:
        raise ValueError("complete v1 release requires Preview management lifecycle evidence from both hosts")
    return {
        "schema": "koven.release.actions-evidence.v1",
        "workflow_path": WORKFLOW_PATH,
        "workflow_id": run["workflow_id"],
        "repository": repository,
        "repository_id": repo_id,
        "run_id": args.run_id,
        "run_attempt": args.attempt,
        "artifacts": artifacts,
        "preview_tools_sha256": preview_tools,
        "preview_example_sha256": preview_example,
        **management,
        "release_evidence": object_from(identity, "release identity"),
    }


def publish_release_directory(prepared, destination):
    # POSIX rename may replace an existing empty directory. Use the host's exclusive variant.
    library = ctypes.CDLL(None, use_errno=True)
    source, target = os.fsencode(prepared), os.fsencode(destination)
    if sys.platform == "darwin":
        rename = getattr(library, "renamex_np", None)
        signature = (ctypes.c_char_p, ctypes.c_char_p, ctypes.c_uint)
        arguments = (source, target, 0x00000004)  # RENAME_EXCL
    elif sys.platform == "linux":
        rename = getattr(library, "renameat2", None)
        signature = (ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint)
        arguments = (-100, source, -100, target, 1)  # AT_FDCWD, RENAME_NOREPLACE
    else:
        rename = None
    if rename is None:
        raise ValueError("exclusive release staging is unavailable on this host")
    rename.argtypes = signature
    rename.restype = ctypes.c_int
    if rename(*arguments) != 0:
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error), destination)


def stage_verified_release(directory, destination, receipt, actions_data):
    preview_data = (directory / "preview-release.json").read_bytes()
    if sha256_bytes(preview_data) != receipt["release_evidence"]["preview_receipt_sha256"]:
        raise ValueError("preview receipt changed before staging")
    candidates = object_from(preview_data, "preview release receipt")["candidates"]
    tool_digests = receipt["preview_tools_sha256"]

    with tempfile.TemporaryDirectory(prefix=".koven-release-", dir=destination.parent) as temporary:
        prepared = Path(temporary) / "packages"
        prepared.mkdir()
        for lane in ("macos", "linux"):
            candidate = candidates[lane]
            key = f"{lane}_preview_package"
            archive, checksum, _ = map(Path, preview_inputs(directory / key, directory / f"{lane}_preview_install"))
            if archive.name != candidate["archive"]:
                raise ValueError(f"preview {lane} package name changed before staging")
            producer_zip = directory / (key + ".zip")
            target = prepared / lane
            target.mkdir()
            with producer_zip.open("rb") as snapshot:
                if sha256_stream(snapshot) != receipt["artifacts"][key]["sha256"]:
                    raise ValueError(f"preview {lane} ZIP changed before staging")
                snapshot.seek(0)
                with zipfile.ZipFile(snapshot) as producer:
                    members = set(producer.namelist())
                    for name in PREVIEW_BOOTSTRAPS:
                        if name not in members:
                            raise ValueError(f"preview {lane} bootstrap {name} is missing from the verified ZIP")
                    for name in (archive.name, checksum.name, *PREVIEW_BOOTSTRAPS):
                        with producer.open(name) as original, (target / name).open("xb") as copy:
                            shutil.copyfileobj(original, copy)
            digest = verify_archive_checksum(target / archive.name, target / checksum.name)
            if digest != candidate["archive_sha256"]:
                raise ValueError(f"preview {lane} package differs from the verified archive")
            for name in PREVIEW_BOOTSTRAPS:
                if sha256(target / name) != tool_digests[f"tools/{name}"]:
                    raise ValueError(f"preview {lane} bootstrap {name} differs from the candidate Git blob")

        (prepared / "preview-release.json").write_bytes(preview_data)
        (prepared / "actions-evidence.json").write_bytes(actions_data)
        publish_release_directory(prepared, destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", required=True, help="trusted github.com OWNER/REPO")
    parser.add_argument("--run-id", type=int, required=True)
    parser.add_argument("--attempt", type=int, required=True)
    parser.add_argument("--source-commit", required=True)
    parser.add_argument("--test-commit", help="defaults to the source commit")
    parser.add_argument("--stage-dir", type=Path, help="new local directory for the fully verified packages and receipts")
    for check in STRICT_CHECKS:
        parser.add_argument(f"--require-{check}", dest=check.replace("-", "_"), action="store_true")
    args = parser.parse_args()
    if args.stage_dir is not None and not all(getattr(args, check.replace("-", "_")) for check in STRICT_CHECKS):
        parser.error("--stage-dir requires all four strict V1 coverage checks")
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", args.repository):
        parser.error("--repository must be a GitHub OWNER/REPO")
    if not integer_id(args.run_id) or not integer_id(args.attempt):
        parser.error("--run-id and --attempt must be positive integers")
    if args.test_commit is None:
        args.test_commit = args.source_commit
    if not all(re.fullmatch(SHA, commit) for commit in (args.source_commit, args.test_commit)):
        parser.error("source and test commits must be full lowercase Git commit IDs")
    try:
        with tempfile.TemporaryDirectory(prefix="koven-release-actions-") as work:
            directory = Path(work)
            receipt = verify_actions(args, directory)
            actions_data = (json.dumps(receipt, indent=2, sort_keys=True) + "\n").encode("utf-8")
            if args.stage_dir is not None:
                stage_verified_release(directory, args.stage_dir, receipt, actions_data)
    except ReleaseGateFailure as error:
        print(f"release Actions content: {error}", file=sys.stderr)
        return error.code
    except (OSError, KeyError, TypeError, ValueError, zipfile.BadZipFile, tarfile.TarError,
            subprocess.SubprocessError) as error:
        print(f"release Actions evidence: {error}", file=sys.stderr)
        return 1
    sys.stdout.write(actions_data.decode("utf-8"))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
