from concurrent.futures import ThreadPoolExecutor
from contextlib import redirect_stderr, redirect_stdout
from hashlib import sha256
from io import StringIO
from itertools import product
import json
from pathlib import Path
from threading import Barrier
import sys
import tempfile
import unittest
import zipfile
from unittest import mock

import check_release_actions


class ReleaseActionsStagingTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.destination = self.root / "verified packages"
        self.archive = {lane: f"koven-preview-{lane}.tar.gz" for lane in ("macos", "linux")}
        self.bootstraps = {
            "check_preview_install.py": b"# Candidate installer\n",
            "preview_manager.py": b"# Candidate manager\n",
        }

    def run_gate(self, verifier, *, complete=True, stage=True):
        options = [
            "check_release_actions.py", "--repository", "Halckon/Koven",
            "--run-id", "31", "--attempt", "2", "--source-commit", "a" * 40,
        ]
        if complete:
            options.extend(f"--require-{check}" for check in check_release_actions.STRICT_CHECKS)
        if stage:
            options.extend(("--stage-dir", str(self.destination)))
        stdout, stderr = StringIO(), StringIO()
        with (mock.patch.object(sys, "argv", options),
              mock.patch.object(check_release_actions, "verify_actions", verifier),
              redirect_stdout(stdout), redirect_stderr(stderr)):
            try:
                code = check_release_actions.main()
            except SystemExit as exit_request:
                code = exit_request.code
        return code, stdout.getvalue(), stderr.getvalue()

    def checked_inputs(self, _args, directory, *, producer_bootstraps=None):
        candidates, artifacts = {}, {}
        for lane, name in self.archive.items():
            archive = name.encode()
            digest = sha256(archive).hexdigest()
            producer = directory / f"{lane}_preview_package"
            producer.mkdir()
            (producer / name).write_bytes(archive)
            checksum = f"{digest} *{name}\n".encode()
            (producer / (name + ".sha256")).write_bytes(checksum)
            tools = (producer_bootstraps or {}).get(lane, self.bootstraps)
            for tool, content in tools.items():
                (producer / tool).write_bytes(content)
            outer = producer.with_suffix(".zip")
            with zipfile.ZipFile(outer, "w") as entries:
                entries.writestr(name, archive)
                entries.writestr(name + ".sha256", checksum)
                for tool, content in tools.items():
                    entries.writestr(tool, content)
            candidates[lane] = {"archive": name, "archive_sha256": digest}
            artifacts[producer.name] = {"sha256": sha256(outer.read_bytes()).hexdigest()}
        self.preview = json.dumps({"candidates": candidates}).encode() + b"\n"
        (directory / "preview-release.json").write_bytes(self.preview)
        return {
            "run_id": 31,
            "artifacts": artifacts,
            "preview_tools_sha256": {f"tools/{name}": sha256(data).hexdigest()
                                     for name, data in self.bootstraps.items()},
            "release_evidence": {"preview_receipt_sha256": sha256(self.preview).hexdigest()},
        }

    def test_staging_preserves_packages_sidecars_bootstraps_and_both_receipts(self):
        code, stdout, stderr = self.run_gate(self.checked_inputs)
        self.assertEqual((code, stderr), (0, ""))
        receipt = self.destination / "actions-evidence.json"
        self.assertEqual(receipt.read_text(), stdout)
        self.assertEqual((self.destination / "preview-release.json").read_bytes(), self.preview)
        for lane, name in self.archive.items():
            data = name.encode()
            archive = self.destination / lane / name
            self.assertEqual(archive.read_bytes(), data)
            expected = f"{sha256(data).hexdigest()} *{name}\n".encode()
            self.assertEqual(archive.with_name(name + ".sha256").read_bytes(), expected)
            for tool, content in self.bootstraps.items():
                self.assertEqual((archive.parent / tool).read_bytes(), content)
        self.assertEqual(set(self.root.iterdir()), {self.destination})

    def test_staging_requires_complete_release_verification(self):
        verifier = mock.Mock()
        code, stdout, stderr = self.run_gate(verifier, complete=False)
        self.assertEqual((code, stdout), (2, ""))
        self.assertIn("--stage-dir requires", stderr)
        verifier.assert_not_called()
        verifier.side_effect = check_release_actions.ReleaseGateFailure(3, "coverage gap")
        code, stdout, stderr = self.run_gate(verifier)
        self.assertEqual((code, stdout), (3, ""))
        self.assertIn("coverage gap", stderr)
        self.assertEqual(list(self.root.iterdir()), [])

    def test_staging_does_not_overwrite_an_existing_directory(self):
        self.destination.mkdir()
        identity = self.destination.stat().st_ino
        code, stdout, _ = self.run_gate(self.checked_inputs)
        self.assertEqual((code, stdout), (1, ""))
        self.assertEqual(self.destination.stat().st_ino, identity)
        self.assertEqual(list(self.destination.iterdir()), [])
        self.destination.rmdir()
        self.destination.symlink_to("missing")
        code, stdout, _ = self.run_gate(self.checked_inputs)
        self.assertEqual((code, stdout), (1, ""))
        self.assertEqual(self.destination.readlink(), Path("missing"))
        self.assertEqual(set(self.root.iterdir()), {self.destination})

    def test_staging_rejects_copy_inputs_that_no_longer_match_verified_evidence(self):
        for relative in (
            "preview-release.json",
            "linux_preview_package.zip",
        ):
            with self.subTest(relative=relative):
                def substitute(args, directory):
                    receipt = self.checked_inputs(args, directory)
                    (directory / relative).write_bytes(b"mismatch")
                    return receipt

                code, stdout, stderr = self.run_gate(substitute)
                self.assertEqual((code, stdout), (1, ""))
                self.assertIn("release Actions evidence", stderr)
                self.assertEqual(list(self.root.iterdir()), [])

    def test_staging_uses_original_zip_bytes_and_checks_inner_digest(self):
        def modify_extraction(args, directory):
            receipt = self.checked_inputs(args, directory)
            name = self.archive["macos"] + ".sha256"
            extraction = directory / "macos_preview_package"
            (extraction / name).write_bytes(b"not the original checksum")
            (extraction / "preview_manager.py").write_bytes(b"not the original manager")
            return receipt

        code, _, _ = self.run_gate(modify_extraction)
        self.assertEqual(code, 0)
        name = self.archive["macos"] + ".sha256"
        self.assertIn(b" *", (self.destination / "macos" / name).read_bytes())
        self.assertEqual((self.destination / "macos" / "preview_manager.py").read_bytes(),
                         self.bootstraps["preview_manager.py"])

        self.destination = self.root / "inconsistent"

        def inconsistent_zip(args, directory):
            receipt = self.checked_inputs(args, directory)
            key = "linux_preview_package"
            outer = directory / (key + ".zip")
            archive = self.archive["linux"]
            data = b"another package"
            digest = sha256(data).hexdigest()
            with zipfile.ZipFile(outer, "w") as entries:
                entries.writestr(archive, data)
                entries.writestr(archive + ".sha256", f"{digest}  {archive}\n".encode())
                for tool, content in self.bootstraps.items():
                    entries.writestr(tool, content)
            receipt["artifacts"][key]["sha256"] = sha256(outer.read_bytes()).hexdigest()
            return receipt

        code, stdout, stderr = self.run_gate(inconsistent_zip)
        self.assertEqual((code, stdout), (1, ""))
        self.assertIn("preview linux package differs from the verified archive", stderr)
        self.assertFalse(self.destination.exists())

    def test_staging_refuses_missing_or_changed_bootstrap_before_publication(self):
        for lane, name, content in product(self.archive, self.bootstraps, (None, b"not the candidate bootstrap")):
            with (self.subTest(lane=lane, name=name, missing=content is None),
                  tempfile.TemporaryDirectory(dir=self.root) as parent):
                self.destination = Path(parent) / "verified"
                tools = dict(self.bootstraps)
                if content is None:
                    del tools[name]
                else:
                    tools[name] = content

                def substitute(args, directory):
                    return self.checked_inputs(args, directory, producer_bootstraps={lane: tools})

                code, stdout, stderr = self.run_gate(substitute)
                self.assertEqual((code, stdout), (1, ""))
                self.assertIn(f"preview {lane} bootstrap {name}", stderr)
                self.assertEqual(list(Path(parent).iterdir()), [])

    def test_concurrent_publication_preserves_the_winning_directory(self):
        sources = [self.root / "first", self.root / "second"]
        for source in sources:
            source.mkdir()
            (source / "origin").write_text(source.name)
        ready = Barrier(len(sources))

        def publish(source):
            ready.wait(timeout=5)
            try:
                check_release_actions.publish_release_directory(source, self.destination)
            except FileExistsError:
                return None
            return source.name

        with ThreadPoolExecutor(max_workers=2) as runners:
            outcomes = list(runners.map(publish, sources))
        self.assertEqual(outcomes.count(None), 1)
        winner, = [outcome for outcome in outcomes if outcome is not None]
        self.assertEqual((self.destination / "origin").read_text(), winner)
        self.assertEqual([source.name for source in sources if source.exists()],
                         [source.name for source in sources if source.name != winner])

    def test_stdout_only_remains_available_for_existing_checks(self):
        result = self.run_gate(self.checked_inputs, complete=False, stage=False)
        self.assertEqual(result[0], 0)
        self.assertEqual(json.loads(result[1])["run_id"], 31)
        self.assertEqual(result[2], "")
        self.assertEqual(list(self.root.iterdir()), [])
