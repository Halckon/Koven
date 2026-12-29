"""Regression tests for the black-box sampler with a stand-in compiler."""

import base64
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import bench_run as bench


class BenchRunTests(unittest.TestCase):
    def test_rotation_balances_each_program_across_both_rounds(self):
        order = list(bench.schedule(["x", "y", "z"], ["base", "head"], 2))
        for name in ["x", "y", "z"]:
            self.assertEqual(
                [side for r, p, side in order if r > 0 and p == name],
                ["base", "head", "head", "base"],
            )
        self.assertNotEqual([p for r, p, s in order if r == 1], [p for r, p, s in order if r == 2])

    def test_inputs_are_tied_to_source_and_oracle_and_worker_is_separate(self):
        items = bench.load_programs(ROOT, [])
        self.assertEqual(len(items), 13)
        self.assertFalse(items["worker_pipeline"].identity["runtime_aggregate"])
        with self.assertRaises(ValueError):
            bench.load_programs(ROOT, ["../etc"])

    def test_drift_in_either_input_is_rejected_before_running(self):
        catalog = bench.load_expectations(ROOT / "conformance" / "expectations.json")
        spec = catalog["programs"]["word_count"]
        for key in ("source_sha256", "expected_sha256"):
            with self.subTest(key=key), patch.dict(spec, {key: "0" * 64}):
                with patch.object(bench, "load_expectations", return_value=catalog):
                    with self.assertRaisesRegex(ValueError, key):
                        bench.load_programs(ROOT, ["word_count"])

    def test_cli_keeps_failed_warmup_and_all_paired_records(self):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "raw.json"
            command = [
                sys.executable, str(ROOT / "scripts" / "bench_run.py"),
                "--base", "/usr/bin/false", "--base-revision", "a" * 40,
                "--head", "/usr/bin/false", "--head-revision", "b" * 40,
                "--rounds", "2", "--warm-runs", "1", "--program", "word_count",
                "--output", str(output),
            ]
            result = subprocess.run(command, capture_output=True)
            self.assertEqual(result.returncode, 1, result.stderr)
            raw = json.loads(output.read_bytes())
            self.assertEqual([r["side"] for r in raw["samples"]], ["base", "head"] * 2 + ["head", "base"])
            self.assertEqual([r["round"] for r in raw["samples"]], [0, 0, 1, 1, 2, 2])
            self.assertTrue(all(not r["check"]["ok"] and r["build"] is None for r in raw["samples"]))
            self.assertEqual(raw["compilers"]["head"]["sha256"], bench.sha256_file(Path("/usr/bin/false")))

    def test_fresh_artifact_and_every_launch_checked(self):
        with tempfile.TemporaryDirectory() as tmp:
            cwd = Path(tmp)
            compiler = cwd / "mock"
            compiler.write_text("""#!/bin/sh
[ "$1" = check ] && exit 0
cat > "$4" <<'EOF'
#!/bin/sh
if [ -f flag ]; then printf '\\377'; else printf 'expected\\n'; touch flag; fi
EOF
chmod +x "$4"
""")
            compiler.chmod(0o755)
            program = bench.Program(b"fun main() {}\n", b"expected\n", b"", {})
            # Invoke fixture scripts with their interpreter explicitly. Native program
            # launch and wait4 themselves are exercised using /bin/sh in the timeout test.
            native_invoke = bench.invoke
            def invoke_shell_fixture(argv, *args):
                return native_invoke(["/bin/sh", *argv], *args)

            with patch.object(bench, "invoke", side_effect=invoke_shell_fixture):
                sample = bench.measure_cycle(compiler, program, cwd, 2, 5)
            self.assertTrue(sample["first_run"]["ok"])
            self.assertEqual(len(sample["warm_runs"]), 1)
            failure = sample["warm_runs"][0]
            self.assertEqual(failure["exit_code"], 0)
            self.assertEqual(base64.b64decode(failure["stdout_b64"]), b"\xff")
            self.assertFalse(sample["ok"])
            self.assertEqual(sorted(p.name for p in cwd.iterdir()), ["mock"])

            compiler.write_text("#!/bin/sh\nexit 0\n")
            with patch.object(bench, "invoke", side_effect=invoke_shell_fixture):
                missing = bench.measure_cycle(compiler, program, cwd, 1, 5)
            self.assertFalse(missing["ok"])
            self.assertIsNone(missing["first_run"])
            self.assertIn("artifact", missing["build"]["error"])

    def test_command_failure_timeout_and_exact_stderr(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            for command, exit_code in [("printf err >&2", 0), ("exit 4", 4)]:
                row = bench.invoke(["/bin/sh", "-c", command], work, 3, b"")
                self.assertFalse(row["ok"])
                self.assertEqual(row["exit_code"], exit_code)
            with patch.object(bench.os, "killpg", wraps=bench.os.killpg) as kill_group:
                row = bench.invoke(["/bin/sh", "-c", "sleep 10 & wait"], work, 0.05, b"")
            # A reaped process group may already have disappeared or changed ownership.
            kill_group.assert_called_once()
            self.assertTrue(row["timed_out"])
            self.assertFalse(row["ok"])
            self.assertLess(row["wall_ms"], 2000)
            self.assertGreaterEqual(row["cpu_ms"], 0)

    def test_file_stdin_restarts_each_run_and_default_stays_empty(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            data = b"abc\x00\xff\n" * 13000
            source = work / "input"
            source.write_bytes(data)
            launcher = bench.linux_launcher(work) if sys.platform == "linux" else None
            for _ in range(2):
                row = bench.invoke(["/bin/cat"], work, 5, data, launcher=launcher, stdin_path=source)
                self.assertTrue(row["ok"])
            self.assertFalse(bench.invoke(["/bin/cat"], work, 5, data[:-1], stdin_path=source)["ok"])
            self.assertTrue(bench.invoke(["/bin/cat"], work, 5, b"")["ok"])

    def test_missing_binary_is_a_retained_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            row = bench.invoke([str(work / "absent")], work, 5, b"")
            self.assertFalse(row["ok"])
            self.assertIsNone(row["exit_code"])
            self.assertIsNone(row["peak_rss_kib"])


if __name__ == "__main__":
    unittest.main()
