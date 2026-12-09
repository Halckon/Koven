"""Check the Abort source frame through the ordinary and offline Conformance entries."""

import base64
import contextlib
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest

from scripts.tests.test_conformance_gate import _make_mock_compiler, _sha256, gate


class ConformanceAbortTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory(prefix="koven-conf-abort-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.corpus = self.root / "conformance"
        self.probe_abort_src = 'fun main(): Unit { /* 界 */ error("boom") }\n'
        probe = self.corpus / "probes/p03_abort.ko"
        probe.parent.mkdir(parents=True)
        probe.write_text(self.probe_abort_src, encoding="utf-8")
        # A corpus has both sections, although this test selects only the Abort probe.
        program_dir = self.corpus / "programs/word_count"
        program_dir.mkdir(parents=True)
        program_src = 'fun main(): Unit { println("word") }\n'
        (program_dir / "main.ko").write_text(program_src, encoding="utf-8")
        (program_dir / "expected.txt").write_text("word\n", encoding="utf-8")
        self.expectations_path = self.corpus / "expectations.json"
        self.expectations_path.write_text(json.dumps({
            "schema": gate.SCHEMA_EXPECTATIONS,
            "probes": {"p03_abort": {
                "kind": "runtime_abort",
                "source_sha256": _sha256(self.probe_abort_src),
                "abort_message": "boom",
            }},
            "programs": {"word_count": {
                "kind": "run_ok",
                "source_sha256": _sha256(program_src),
                "expected_file": "programs/word_count/expected.txt",
                "expected_sha256": _sha256("word\n"),
            }},
        }), encoding="utf-8")

    def test_abort_stderr_is_checked_by_the_runner_and_offline_entry(self) -> None:
        column = self.probe_abort_src.index("error") + 1
        header = b"abort: boom\n"
        frames = {
            "single": header + f"  at p03_abort.ko:1:{column}\n".encode(),
            "project": header + f"  at src/app/main.ko:2:{column}\n".encode(),
        }
        options = ["--corpus", str(self.corpus), "--expectations", str(self.expectations_path)]

        def invoke(arguments):
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as stderr:
                return gate.main([*options, *arguments]), stderr.getvalue()

        def run(frames_for_compiler, evidence):
            compiler = _make_mock_compiler(
                self.root / "kovenc",
                f"frames = {frames_for_compiler!r}\n"
                'mode = "project" if "--project" in sys.argv else "single"\n'
                'sys.stderr.buffer.write(frames[mode])\n'
                'sys.exit(134)\n',
            )
            return invoke(["--cli", str(compiler), "--probe", "p03_abort", "--no-programs",
                           "--evidence", str(evidence)])

        correct = self.root / "correct"
        self.assertEqual(run(frames, correct), (0, ""))
        self.assertEqual(invoke(["--verify-evidence", str(correct)]), (0, ""))
        ledger_path = correct / "results.json"
        original = ledger_path.read_bytes()
        for mode, malformed in (
            ("single", frames["single"] + b"unexpected terminal output\n"),
            ("single", header + b"  at p03_abort.ko\n"),
            ("single", frames["project"]),
            ("project", header + b"  at src/app/main.ko:1:3\n"),
            ("single", header + b"  at p03_abort.ko:9999:1\n"),
            ("single", header + f"  at p03_abort.ko:1:{len(self.probe_abort_src.rstrip()) + 1}\n".encode()),
        ):
            with self.subTest(entry="run", mode=mode, stderr=malformed):
                status, error = run({**frames, mode: malformed}, self.root / "malformed")
                self.assertEqual(status, 1, error)
                self.assertIn("runtime_abort", error)

            with self.subTest(entry="verify", mode=mode, stderr=malformed):
                ledger = json.loads(original)
                entry, = ledger["probes"]
                entry["execution"][mode].update(
                    stderr_len=len(malformed),
                    stderr_sha256=hashlib.sha256(malformed).hexdigest(),
                    stderr_b64=base64.b64encode(malformed).decode("ascii"),
                )
                ledger_path.write_text(json.dumps(ledger), encoding="utf-8")
                stderr_path = correct / "raw" / f"p03_abort.{mode}.stderr"
                stderr_path.write_bytes(malformed)
                try:
                    status, error = invoke(["--verify-evidence", str(correct)])
                finally:
                    stderr_path.write_bytes(frames[mode])
                self.assertEqual(status, 1, error)
                self.assertIn("comparison mismatch for probes.p03_abort", error)
