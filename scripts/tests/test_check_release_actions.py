import hashlib
import json
from pathlib import Path
from types import SimpleNamespace
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import zipfile


sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from check_release_actions import (
    CHECKOUT, CONFORMANCE_STEP, CONSUME_STEP, DOWNLOAD, LEGACY_MANAGE_STEP, MANAGE_LIFECYCLE_STEP, PRODUCE_STEP,
    ABORT_SANITIZER_STEP, PROBE_SANITIZER_STEP, SANITIZER_STEP, SANITIZER_UPLOAD_STEP, UPLOAD, WORKFLOW_PATH,
    ReleaseGateFailure, extract_archive, gh_api,
    paginated_jobs, preview_management_step, run_identity, verify_actions,
    successful_job, successful_step, targeted_artifact_suffix, upload_identity, verify_artifact_record,
    verify_checkout, verify_preview_download,
    verify_preview_example_evidence, verify_preview_management_evidence, verify_preview_tool_sources,
    verify_step_order,
)
from check_preview_install import EXAMPLE, TOOLS
from check_tutorial import TUTORIAL_EXAMPLES, TUTORIAL_MARKDOWN


class ReleaseActionsTests(unittest.TestCase):
    source = "a" * 40
    digest = "b" * 64
    name = "preview-macos-12-2"

    def setUp(self):
        self.step = {
            "name": "Upload", "number": 5, "status": "completed", "conclusion": "success",
            "started_at": "2026-11-30T04:00:01Z", "completed_at": "2026-11-30T04:00:02Z",
        }
        self.job = {
            "name": "Targeted Tests (macos-15)", "id": 34, "run_id": 12, "run_attempt": 2,
            "head_sha": self.source, "status": "completed", "conclusion": "success", "steps": [self.step],
        }

    def log(self, *lines):
        return "\n".join(f"2026-11-30T04:00:{second}.345Z {line}" for second, line in lines)

    def test_run_and_jobs_must_be_for_the_requested_attempt(self):
        run = {
            "id": 12, "run_attempt": 2, "path": WORKFLOW_PATH, "workflow_id": 47,
            "repository": {"full_name": "Halckon/Koven", "id": 89}, "head_sha": self.source,
            "status": "completed", "conclusion": "success", "event": "pull_request",
        }
        self.assertEqual(run_identity("Halckon/Koven", run, 12, 2, self.source), 89)
        for changed in ({"run_attempt": 1}, {"conclusion": "failure"}, {"path": ".github/workflows/other.yml"}):
            with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, "workflow attempt"):
                run_identity("Halckon/Koven", {**run, **changed}, 12, 2, self.source)
        self.assertEqual(successful_job([self.job], self.job["name"], 12, 2, self.source), self.job)
        for changed in ({"run_attempt": 1}, {"conclusion": "skipped"}, {"head_sha": "c" * 40}):
            with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, "successful"):
                successful_job([{**self.job, **changed}], self.job["name"], 12, 2, self.source)
        with self.assertRaisesRegex(ValueError, "successful"):
            successful_job([self.job, self.job], self.job["name"], 12, 2, self.source)

    def test_preview_tools_and_executed_bootstraps_must_match_candidate_script_blobs(self):
        def read_script(*args):
            operation, object_type, tree_path = args
            self.assertEqual((operation, object_type), ("cat-file", "blob"))
            commit, path = tree_path.split(":", 1)
            self.assertEqual(commit, self.source)
            return path.encode()

        tools = {
            f"tools/{name}": hashlib.sha256(f"scripts/{name}".encode()).hexdigest()
            for name in TOOLS
        }
        candidates = {lane: {"tools_sha256": dict(tools)} for lane in ("macos", "linux")}
        receipt = {"candidates": candidates}
        with (tempfile.TemporaryDirectory() as work,
              mock.patch("check_release_actions.git", side_effect=read_script)):
            evidence = Path(work)
            for lane in candidates:
                package = evidence / f"{lane}_preview_package"
                package.mkdir()
                for name in ("check_preview_install.py", "preview_manager.py"):
                    (package / name).write_bytes(f"scripts/{name}".encode())
            self.assertEqual(verify_preview_tool_sources(receipt, self.source, evidence), tools)
            lifecycle = evidence / "linux_preview_package/check_preview_lifecycle.py"
            candidates["linux"]["binaries"] = {}
            with self.assertRaisesRegex(ValueError, "preview linux bootstrap check_preview_lifecycle.py"):
                verify_preview_tool_sources(receipt, self.source, evidence)
            lifecycle.write_bytes(b"scripts/check_preview_lifecycle.py")
            self.assertEqual(verify_preview_tool_sources(receipt, self.source, evidence), tools)
            for lane, name, replace in (("macos", "check_preview_install.py", None),
                                        ("linux", "preview_manager.py", b"wrong manager")):
                with self.subTest(lane=lane, bootstrap=name):
                    bootstrap = evidence / f"{lane}_preview_package" / name
                    if replace is None:
                        bootstrap.unlink()
                    else:
                        bootstrap.write_bytes(replace)
                    with self.assertRaisesRegex(ValueError, rf"preview {lane} bootstrap {name}.*Git blob"):
                        verify_preview_tool_sources(receipt, self.source, evidence)
                    bootstrap.write_bytes(f"scripts/{name}".encode())
            candidates["linux"]["tools_sha256"].pop("tools/preview_manager.py")
            with self.assertRaisesRegex(ValueError, "preview linux tool inventory"):
                verify_preview_tool_sources(receipt, self.source, evidence)
            for candidate in candidates.values():
                candidate["tools_sha256"]["tools/preview_manager.py"] = "d" * 64
            with self.assertRaisesRegex(ValueError, "preview macos tools/preview_manager.py.*Git blob"):
                verify_preview_tool_sources(receipt, self.source, evidence)

    def test_preview_example_inventory_and_managed_streams_must_match_candidate_tutorial(self):
        root = Path(__file__).resolve().parents[2]
        rows = json.loads((root / TUTORIAL_EXAMPLES).read_bytes())["examples"]
        row = next(item for item in rows if item["id"] == "parameter-report")
        texts = {path: f"// {source}: 中文\n" for path, source in row["files"].items()}
        markdown = "".join(f"```koven {source}\n{texts[path]}```\n"
                           for path, source in row["files"].items())
        files = {
            f"{self.source}:{TUTORIAL_MARKDOWN}": markdown.replace("\n", "\r\n").encode(),
            f"{self.source}:{TUTORIAL_EXAMPLES}": json.dumps({"examples": [row]}).encode(),
        }
        rendered = {
            **texts,
            "project.toml": ('schema = "koven.project"\nversion = 1\n\n[project]\nlanguage-version = "1"\n'
                             'name = "tutorial"\nsource-roots = ["src"]\n'),
            "contract.json": json.dumps(row, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        }
        expected = {f"{EXAMPLE}/{name}": hashlib.sha256(data.encode()).hexdigest()
                    for name, data in rendered.items()}

        def read_blob(action, kind, path):
            self.assertEqual((action, kind), ("cat-file", "blob"))
            return files[path]

        with (tempfile.TemporaryDirectory() as work,
              mock.patch("check_release_actions.git", side_effect=read_blob)):
            evidence = Path(work)
            managed = next(case["artifact"] for case in row["cases"] if case["args"] == ["alpha", "你好", "tail"])
            for lane in ("macos", "linux"):
                consumer = evidence / f"{lane}_preview_install"
                consumer.mkdir()
                for stream in ("stdout", "stderr"):
                    (consumer / f"managed.{stream}").write_bytes(managed[stream].encode())
            receipt = {"example_sha256": expected, "candidates": {"macos": {}, "linux": {}}}
            self.assertEqual(verify_preview_example_evidence(receipt, self.source, evidence), expected)
            receipt["candidates"]["linux"]["binaries"] = {}
            for label in ("managed.driver", "managed.rollback"):
                for stream in ("stdout", "stderr"):
                    with self.assertRaisesRegex(ValueError, f"preview linux {label}.{stream}"):
                        verify_preview_example_evidence(receipt, self.source, evidence)
                    path = evidence / "linux_preview_install" / f"{label}.{stream}"
                    path.write_bytes(managed[stream].encode())
            self.assertEqual(verify_preview_example_evidence(receipt, self.source, evidence), expected)
            for name in expected:
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, name):
                    recorded = {**expected, name: self.digest}
                    verify_preview_example_evidence({"example_sha256": recorded}, self.source, evidence)
            with self.assertRaisesRegex(ValueError, "input inventory"):
                verify_preview_example_evidence({"example_sha256": {}}, self.source, evidence)
            for lane in ("macos", "linux"):
                for stream in ("stdout", "stderr"):
                    path = evidence / f"{lane}_preview_install" / f"managed.{stream}"
                    original = path.read_bytes()
                    for changed in (None, original + b"\n"):
                        with self.subTest(lane=lane, stream=stream, missing=changed is None):
                            if changed is None:
                                path.unlink()
                            else:
                                path.write_bytes(changed)
                            with self.assertRaisesRegex(ValueError, rf"preview {lane} managed\.{stream}"):
                                verify_preview_example_evidence(receipt, self.source, evidence)
                            path.write_bytes(original)

    def test_management_step_is_verified_for_both_consumer_jobs(self):
        def consumer(*names):
            return {**self.job, "steps": [{**self.step, "name": name} for name in names]}

        legacy = consumer(LEGACY_MANAGE_STEP)
        lifecycle = consumer(MANAGE_LIFECYCLE_STEP)
        self.assertEqual(preview_management_step(legacy, legacy), LEGACY_MANAGE_STEP)
        self.assertEqual(preview_management_step(lifecycle, lifecycle), MANAGE_LIFECYCLE_STEP)
        for partial in (legacy, consumer(), consumer(LEGACY_MANAGE_STEP, MANAGE_LIFECYCLE_STEP)):
            with self.subTest(partial=partial["steps"]), self.assertRaisesRegex(ValueError, "both declare"):
                preview_management_step(lifecycle, partial)
        lifecycle["steps"][0]["conclusion"] = "skipped"
        with self.assertRaisesRegex(ValueError, "did not complete required step"):
            preview_management_step(consumer(MANAGE_LIFECYCLE_STEP), lifecycle)

    def test_lifecycle_receipts_bind_exact_managed_state_on_both_hosts(self):
        targets = {"macos": "aarch64-apple-darwin", "linux": "x86_64-unknown-linux-gnu"}
        receipt = {"candidates": {lane: {"target": target} for lane, target in targets.items()}}
        before_name = "managed.list.before.json"
        after_name = "managed.list.after.json"
        after = {"current": None, "versions": []}
        with tempfile.TemporaryDirectory() as work:
            evidence = Path(work)
            with self.assertRaisesRegex(ValueError, f"preview macos {before_name} is missing"):
                verify_preview_management_evidence(receipt, self.source, evidence)

            digests = {}
            before_states = {}
            for lane, target in targets.items():
                consumer = evidence / f"{lane}_preview_install"
                consumer.mkdir()
                version = f"{self.source}-{target}"
                versions = [{"id": version, "source_commit": self.source, "target": target}]
                before = {"current": version, "versions": versions}
                before_states[lane] = before
                digests[lane] = {}
                for name, state in ((before_name, before), (after_name, after)):
                    data = json.dumps(state).encode()
                    (consumer / name).write_bytes(data)
                    digests[lane][name] = hashlib.sha256(data).hexdigest()
            self.assertEqual(verify_preview_management_evidence(receipt, self.source, evidence), digests)
            receipt["candidates"]["linux"]["binaries"] = {}
            with self.assertRaisesRegex(ValueError, "preview linux managed.list.rollback.json is missing"):
                verify_preview_management_evidence(receipt, self.source, evidence)
            rollback = evidence / "linux_preview_install/managed.list.rollback.json"
            rollback.write_text(json.dumps(before_states["linux"]))
            with self.assertRaisesRegex(ValueError, "preview linux managed.list.rollback.json differs"):
                verify_preview_management_evidence(receipt, self.source, evidence)
            old_id = f"{'0' * 40}-{targets['linux']}"
            rollback.write_text(json.dumps({"current": old_id, "versions": [
                {"id": old_id, "source_commit": "0" * 40, "target": targets["linux"]}]}))
            digests["linux"][rollback.name] = hashlib.sha256(rollback.read_bytes()).hexdigest()
            self.assertEqual(verify_preview_management_evidence(receipt, self.source, evidence), digests)

            for lane, before in before_states.items():
                cases = (
                    (before_name, {**before, "current": None}),
                    (before_name, {**before, "versions": [{}]}),
                    (before_name, before_states["linux" if lane == "macos" else "macos"]),
                    (after_name, {**after, "versions": before["versions"]}),
                    (after_name, {**after, "current": before["current"]}),
                )
                for name, changed in cases:
                    path = evidence / f"{lane}_preview_install" / name
                    original = path.read_bytes()
                    path.write_text(json.dumps(changed))
                    with self.subTest(lane=lane, state=changed), self.assertRaisesRegex(
                            ValueError, f"preview {lane} {name} differs"):
                        verify_preview_management_evidence(receipt, self.source, evidence)
                    path.write_bytes(original)

    def test_strict_sanitizer_options_bind_the_same_actions_archive(self):
        args = SimpleNamespace(source_commit=self.source, test_commit=self.source,
                               run_id=12, attempt=2)
        run = {"workflow_id": 47, "repository": {"full_name": "Halckon/Koven"}}
        names = (f"Run {CHECKOUT}", CONFORMANCE_STEP, "Preserve conformance gate evidence",
                 SANITIZER_STEP, SANITIZER_UPLOAD_STEP, PRODUCE_STEP, "Upload this run's candidate and bootstrap",
                 f"Run {DOWNLOAD}", CONSUME_STEP, LEGACY_MANAGE_STEP, "Preserve installation and command evidence")
        steps = [{**self.step, "name": name, "number": number * 3} for number, name in enumerate(names, 1)]
        job = {**self.job, "steps": steps}
        linux = {**job, "name": "Targeted Tests (ubuntu-26.04)"}
        probe = {**self.step, "name": PROBE_SANITIZER_STEP, "number": 13}
        abort = {**self.step, "name": ABORT_SANITIZER_STEP, "number": 14}
        checkout_log = self.log(("01", f"##[group]Run {CHECKOUT}"), ("01", "  repository: Halckon/Koven"),
                                ("01", "##[endgroup]"), ("02", "[command]/usr/bin/git log -1 --format=%H"),
                                ("02", self.source))

        def capture(*values):
            target = values[-1]
            expected = {
                "macos_conformance": f"conformance-macOS-{self.source}-2",
                "linux_conformance": f"conformance-Linux-{self.source}-2",
                "linux_sanitizers": f"native-sanitizers-Linux-{self.source}-2",
            }
            if target.name in expected:
                self.assertEqual(values[-2], expected[target.name])
            target.mkdir()
            if target.name == "linux_sanitizers":
                (target / "compiler-sha.stdout").write_text(self.source + "\n")
            if target.name.endswith("_preview_package"):
                (target / "candidate.tar.gz").touch()
            return {"sha256": self.digest}

        release = mock.Mock(return_value=b'{"candidates":{"linux":{},"macos":{}}}')
        management = {lane: {name: self.digest for name in ("managed.list.before.json", "managed.list.after.json")}
                      for lane in ("macos", "linux")}
        boundaries = {
            "candidate_source_tree": mock.Mock(),
            "git": mock.Mock(return_value=(Path(__file__).resolve().parents[2] / WORKFLOW_PATH).read_bytes()),
            "verify_test_checkout": mock.Mock(),
            "get_actions_attempt": mock.Mock(return_value=("prefix", run, 89, [])),
            "successful_job": mock.Mock(side_effect=lambda _jobs, name, *_: linux if name == linux["name"] else job),
            "job_logs": mock.Mock(return_value=checkout_log),
            "capture_actions_artifact": mock.Mock(side_effect=capture),
            "verify_preview_download": mock.Mock(),
            "release_gate": release,
            "verify_preview_tool_sources": mock.Mock(return_value={}),
            "verify_preview_example_evidence": mock.Mock(return_value={}),
            "verify_preview_management_evidence": mock.Mock(return_value=management),
        }
        with mock.patch.multiple("check_release_actions", **boundaries):
            modes = ((False, False, False, False), (True, False, False, False), (False, True, False, False),
                     (False, False, True, False), (False, False, False, True), (True, True, True, True))
            for capabilities, program, normal_probes, expected_aborts in modes:
                with self.subTest(program=program, probes=normal_probes, aborts=expected_aborts), \
                        tempfile.TemporaryDirectory() as work:
                    args.v1_capabilities = capabilities
                    args.v1_program_sanitizers = program
                    args.v1_probe_sanitizers = normal_probes
                    args.v1_abort_sanitizers = expected_aborts
                    linux["steps"] = [*steps, *(step for enabled, step in ((normal_probes, probe), (expected_aborts, abort))
                                                if enabled)]
                    complete = capabilities and program and normal_probes and expected_aborts
                    if complete:
                        job["steps"] = [{**step, "name": MANAGE_LIFECYCLE_STEP}
                                        if step["name"] == LEGACY_MANAGE_STEP else step for step in steps]
                    release.reset_mock()
                    receipt = verify_actions(args, Path(work))
                    preview, evidence = [call.args for call in release.call_args_list]
                    self.assertEqual(preview[0], "check_preview_release.py")
                    self.assertIn("--require-dependency-preparation", preview)
                    self.assertEqual(evidence[0], "check_release_evidence.py")
                    flags = []
                    if capabilities:
                        flags.append("--require-v1-capabilities")
                    if program:
                        flags.append("--require-v1-program-sanitizers")
                    if normal_probes:
                        flags.append("--require-v1-probe-sanitizers")
                    if expected_aborts:
                        flags.append("--require-v1-abort-sanitizers")
                    if program or normal_probes or expected_aborts:
                        flags.extend(("--sanitizer-artifact-zip", str(Path(work) / "linux_sanitizers.zip"),
                                      "--sanitizer-artifact-sha256", self.digest))
                    self.assertEqual(evidence[evidence.index("--sanitizer-evidence") + 2:], tuple(flags))
                    self.assertEqual(receipt["schema"], "koven.release.actions-evidence.v1")
                    if complete:
                        self.assertEqual(receipt["preview_management_sha256"], management)
                    else:
                        self.assertNotIn("preview_management_sha256", receipt)

            job["steps"] = steps
            with tempfile.TemporaryDirectory() as work:
                with self.assertRaisesRegex(ValueError, "complete v1 release requires Preview management lifecycle"):
                    verify_actions(args, Path(work))

            # Prefer the genuine coverage gap when both gates are incomplete.
            release.side_effect = [release.return_value, ReleaseGateFailure(3, "incomplete coverage")]
            with tempfile.TemporaryDirectory() as work:
                with self.assertRaises(ReleaseGateFailure) as incomplete:
                    verify_actions(args, Path(work))
            self.assertEqual(incomplete.exception.code, 3)
            self.assertEqual(str(incomplete.exception), "incomplete coverage")
            release.side_effect = None

            args.v1_program_sanitizers = False
            with tempfile.TemporaryDirectory() as work:
                release.return_value = b'{"candidates":{"linux":{"binaries":{}},"macos":{"binaries":{}}}}'
                with self.assertRaisesRegex(ValueError, "dual-tool Preview requires management lifecycle"):
                    verify_actions(args, Path(work))
            for checking_aborts, producer in ((False, probe), (True, abort)):
                args.v1_probe_sanitizers = not checking_aborts
                args.v1_abort_sanitizers = checking_aborts
                for invalid, error in (([], "did not complete required step"),
                                       ([{**producer, "conclusion": "skipped"}], "did not complete required step"),
                                       ([producer, producer], "did not complete required step"),
                                       ([{**producer, "number": 1}], "checkout must precede step"),
                                       ([{**producer, "number": 16}], f"must precede '{SANITIZER_UPLOAD_STEP}'")):
                    with self.subTest(producer=producer["name"], invalid=invalid), tempfile.TemporaryDirectory() as work:
                        linux["steps"] = [*steps, *invalid]
                        release.reset_mock()
                        with self.assertRaisesRegex(ValueError, error):
                            verify_actions(args, Path(work))
                        release.assert_not_called()

    def test_targeted_upload_cannot_reuse_an_inherited_attempt(self):
        old = (b"name: conformance-${{ runner.os }}-${{ github.sha }}",
               b"name: native-sanitizers-${{ runner.os }}-${{ github.sha }}")
        modern = tuple(name + b"-${{ github.run_attempt }}" for name in old)
        with mock.patch("check_release_actions.git", return_value=b"\n".join(old)):
            self.assertEqual(targeted_artifact_suffix(self.source, 1), "")
        with mock.patch("check_release_actions.git", return_value=b"\n".join(modern)):
            suffix = targeted_artifact_suffix(self.source, 2)
        with mock.patch("check_release_actions.git", return_value=b"\n".join((old[0], modern[1]))):
            with self.assertRaisesRegex(ValueError, "no consistent targeted evidence artifact naming"):
                targeted_artifact_suffix(self.source, 2)

        for kind in ("conformance", "native-sanitizers"):
            base = f"{kind}-Linux-{self.source}"
            expected = base + suffix
            for name in (base, base + "-1", expected):
                logs = self.log(("01", f"##[group]Run {UPLOAD}"), ("01", f"  name: {name}"),
                                ("02", f"SHA256 digest of uploaded artifact is {self.digest}"),
                                ("02", f"Artifact {name} successfully finalized. Artifact ID 42"))
                with self.subTest(name=name):
                    if name == expected:
                        self.assertEqual(upload_identity(self.job, self.step, logs, expected), (42, self.digest))
                    else:
                        with self.assertRaisesRegex(ValueError, "no unique"):
                            upload_identity(self.job, self.step, logs, expected)

    def test_green_job_does_not_establish_skipped_gate(self):
        self.step["conclusion"] = "skipped"
        with self.assertRaisesRegex(ValueError, "did not complete required step"):
            successful_step(self.job, "Upload")

    def test_job_pagination_requires_complete_distinct_list(self):
        two = {"id": 56}
        pages = [{"total_count": 2, "jobs": [self.job]}, {"total_count": 2, "jobs": [two]}]
        self.assertEqual(paginated_jobs(pages), [self.job, two])
        for incomplete in (pages[:1], [pages[0], pages[0]]):
            with self.subTest(incomplete=incomplete), self.assertRaisesRegex(ValueError, "incomplete"):
                paginated_jobs(incomplete)

    def test_checkout_must_prove_the_commit_inside_its_successful_step(self):
        self.step["name"] = f"Run {CHECKOUT}"
        conformance = {**self.step, "number": 6, "name": CONFORMANCE_STEP}
        self.job["steps"].append(conformance)
        repository = "Halckon/Koven"
        command = "[command]/opt/homebrew/bin/git log -1 --format=%H"
        checkout = [("01", f"##[group]Run {CHECKOUT}"), ("01", f"  repository: {repository}"),
                    ("01", "##[endgroup]")]
        head = [("02", command), ("02", self.source)]
        next_step = [("02", "##[group]Run next action"), ("02", command), ("02", "c" * 40)]
        verify_checkout(self.job, self.log(*checkout, *head, *next_step), repository, self.source, CONFORMANCE_STEP)
        for lines in (
            [*checkout, ("02", command), ("02", "c" * 40), *next_step],
            [*checkout, *next_step[:2], ("02", self.source)],
            [*checkout, *head, *head, *next_step],
            [*checkout, ("02", command), ("03", self.source)],
        ):
            with self.subTest(lines=lines), self.assertRaisesRegex(ValueError, "expected commit"):
                verify_checkout(self.job, self.log(*lines), repository, self.source, CONFORMANCE_STEP)
        conformance["number"] = 4
        with self.assertRaisesRegex(ValueError, "checkout must precede step"):
            verify_checkout(self.job, self.log(*checkout, *head), repository, self.source, CONFORMANCE_STEP)

    def test_artifact_identity_must_come_from_its_own_action_group_within_upload_step(self):
        lines = [
            ("01", f"##[group]Run {UPLOAD}"),
            ("01", f"  name: {self.name}"),
            ("01", f"SHA256 digest of uploaded artifact is {self.digest}"),
            ("02", f"Artifact {self.name} successfully finalized. Artifact ID 51"),
            # The following step may begin in the same second.
            ("02", f"##[group]Run {UPLOAD}"),
            ("02", "  name: unrelated"),
            ("02", f"SHA256 digest of uploaded artifact is {'d' * 64}"),
        ]
        self.assertEqual(upload_identity(self.job, self.step, self.log(*lines), self.name), (51, self.digest))
        with self.assertRaisesRegex(ValueError, "its uploaded"):
            upload_identity(self.job, self.step, self.log(*lines[:2], *lines[3:]), self.name)
        with self.assertRaisesRegex(ValueError, "its uploaded"):
            upload_identity(self.job, self.step, self.log(*lines[:3], *lines[4:], lines[3]), self.name)
        with self.assertRaisesRegex(ValueError, "its uploaded"):
            upload_identity(self.job, self.step, self.log(*lines[:3], ("03", lines[3][1])), self.name)

    def test_artifact_rest_must_match_the_upload_and_run(self):
        run = {"id": 12, "repository_id": 89, "head_sha": self.source}
        record = {
            "id": 51, "name": self.name, "digest": "sha256:" + self.digest, "expired": False,
            "workflow_run": run, "size_in_bytes": 99,
        }
        verify_artifact_record(record, 51, self.name, self.digest, 89, 12, self.source)
        for changed in ({"id": 52}, {"workflow_run": {**run, "id": 11}},
                        {"digest": "sha256:" + "d" * 64}, {"expired": True}):
            with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, "disagrees"):
                verify_artifact_record({**record, **changed}, 51, self.name, self.digest, 89, 12, self.source)

    def test_preview_consumer_must_report_same_producer_artifact_id_and_digest(self):
        self.step["name"] = f"Run {DOWNLOAD}"
        lines = [
            ("01", f"##[group]Run {DOWNLOAD}"),
            ("01", "  artifact-ids: 51"),
            ("02", f"SHA256 digest of downloaded artifact is {self.digest}"),
        ]
        producer = {"artifact_id": 51, "sha256": self.digest}
        verify_preview_download(self.job, self.log(*lines), producer)
        with self.assertRaisesRegex(ValueError, "unique"):
            verify_preview_download(self.job, self.log(*lines), {**producer, "artifact_id": 50})
        with self.assertRaisesRegex(ValueError, "did not download"):
            verify_preview_download(self.job, self.log(*lines), {**producer, "sha256": "d" * 64})

    def test_preview_evidence_requires_download_install_management_and_upload_in_order(self):
        for manager in (LEGACY_MANAGE_STEP, MANAGE_LIFECYCLE_STEP):
            names = (f"Run {DOWNLOAD}", CONSUME_STEP, manager, "Preserve installation and command evidence")
            for index in range(len(names) - 1):
                recorded = list(names)
                recorded[index], recorded[index + 1] = recorded[index + 1], recorded[index]
                job = {**self.job, "steps": [
                    {**self.step, "number": number, "name": name}
                    for number, name in enumerate(recorded, start=1)
                ]}
                with self.subTest(manager=manager, order=recorded), self.assertRaisesRegex(ValueError, "must precede"):
                    verify_step_order(job, names)

    def test_retry_discards_incomplete_download(self):
        def attempts(command, *, stdout, timeout, **_options):
            self.assertEqual(stdout.tell(), 0)
            self.assertEqual(stdout.read(), b"")
            if run.call_count == 1:
                stdout.write(b"incomplete response")
                if local_timeout:
                    raise subprocess.TimeoutExpired(command, timeout)
                return mock.Mock(returncode=1, stderr=b"gh: Bad Gateway (HTTP 502)")
            stdout.write(b"ZIP")
            return mock.Mock(returncode=0, stdout=None)

        for local_timeout in (False, True):
            with self.subTest(local_timeout=local_timeout), tempfile.TemporaryFile() as archive:
                with (mock.patch("check_release_actions.subprocess.run", side_effect=attempts) as run,
                      mock.patch("check_release_actions.time.sleep")):
                    gh_api("repos/Halckon/Koven/actions/artifacts/51/zip", stdout=archive)
                archive.seek(0)
                self.assertEqual(archive.read(), b"ZIP")
                self.assertEqual(run.call_count, 2)

    def test_repeated_local_timeouts_exhaust_the_existing_retry_budget(self):
        timeout = subprocess.TimeoutExpired(["gh", "api"], 180)
        with (mock.patch("check_release_actions.subprocess.run", side_effect=timeout) as run,
              mock.patch("check_release_actions.time.sleep")):
            with self.assertRaisesRegex(ValueError, r"GitHub API request failed for .*\(local timeout\)"):
                gh_api("repos/Halckon/Koven/actions/artifacts/51/zip")
            self.assertEqual(run.call_count, 3)

    def test_unreadable_actions_zip_member_is_an_evidence_error(self):
        with tempfile.TemporaryDirectory() as work:
            archive = Path(work) / "test.zip"
            with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
                bundle.writestr("results.json", b"release evidence")
            with mock.patch.object(zipfile, "zlib", None):
                with self.assertRaisesRegex(ValueError, "unreadable Actions artifact ZIP member: results.json"):
                    extract_archive(archive, Path(work) / "output")

    def test_extract_only_ordinary_unambiguous_paths(self):
        for name, mode in (("nested/safe.txt", stat.S_IFREG), ("../escape", stat.S_IFREG),
                           ("nested/./alias", stat.S_IFREG), ("link", stat.S_IFLNK)):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as work:
                archive = Path(work) / "test.zip"
                destination = Path(work) / "output"
                member = zipfile.ZipInfo(name)
                member.external_attr = mode << 16
                with zipfile.ZipFile(archive, "w") as zip_file:
                    zip_file.writestr(member, b"release evidence")
                if name == "nested/safe.txt":
                    extract_archive(archive, destination)
                    self.assertEqual((destination / name).read_bytes(), b"release evidence")
                else:
                    with self.assertRaisesRegex(ValueError, "unsafe member"):
                        extract_archive(archive, destination)


if __name__ == "__main__":
    unittest.main()
