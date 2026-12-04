"""Exercise the two Git inputs without building a compiler."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
KERNEL = "scripts/loan_kernel"
RUNNER = KERNEL + "/replay_phase2_baseline.sh"
MANIFEST = KERNEL + "/phase2_replay/Cargo.toml"
STALE_TEST = KERNEL + "/phase2_replay/tests/frontend_only.rs"
FIXTURE = "crates/lang-frontend/tests/fixtures/phase3/structural-fail/partial-move.ko"
DISPLAY = "crates/lang-std/koven/core/display.ko"


class Phase2BaselineReplayTests(unittest.TestCase):
    def test_host_owns_suite_and_fixtures_while_frontend_owns_compiler_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            repo = base / "source tree"
            repo.mkdir()

            def git(*args):
                return subprocess.check_output(["git", "-c", "user.name=Test",
                                                "-c", "user.email=test@example.invalid",
                                                "-c", "commit.gpgSign=false",
                                                "-c", "tag.gpgSign=false", *args],
                                               cwd=repo, text=True).strip()

            def put(name, data):
                path = repo / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(data)

            git("init", "--quiet")
            put(MANIFEST, "host suite")
            put(FIXTURE, "original anchors")
            git("add", ".")
            git("commit", "-qm", "host baseline")
            git("tag", "-a", "host", "-m", "fixed host")
            host = git("rev-parse", "HEAD")

            put(MANIFEST, "stale suite")
            put(STALE_TEST, "stale integration test")
            put(FIXTURE, "shifted anchors")
            put(DISPLAY, "new display support")
            git("add", ".")
            git("commit", "-qm", "frontend revision")
            frontend = git("rev-parse", "HEAD")
            put(DISPLAY, "uncommitted display support")
            shutil.copy2(ROOT / RUNNER, repo / RUNNER)
            status = git("status", "--porcelain")

            inputs = {MANIFEST: "host suite", FIXTURE: "original anchors",
                      DISPLAY: "new display support", STALE_TEST: None}
            capture = base / "cargo.json"
            cargo = base / "cargo"
            cargo.write_text("""#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
paths = map(Path, json.loads(os.environ["REPLAY_INPUTS"]))
files = {str(p): p.read_text() if p.exists() else None for p in paths}
Path(os.environ["CAPTURE"]).write_text(json.dumps([str(Path.cwd()), sys.argv[1:], files]))
sys.exit(int(os.environ["CARGO_EXIT"]))
""")
            cargo.chmod(0o755)
            env = dict(os.environ, PATH=str(base) + os.pathsep + os.environ["PATH"],
                       CAPTURE=str(capture), REPLAY_INPUTS=json.dumps(list(inputs)),
                       TMPDIR=str(base), CARGO_EXIT="0")

            def replay(**overrides):
                result = subprocess.run(["bash", RUNNER, "host", "HEAD"], cwd=repo,
                                        env=dict(env, **overrides), capture_output=True,
                                        text=True, timeout=15)
                self.assertFalse(list(base.glob("koven-phase2-replay.*")))
                return result

            for exit_code in (0, 37):
                with self.subTest(cargo_exit=exit_code):
                    result = replay(CARGO_EXIT=str(exit_code))
                    self.assertEqual(exit_code, result.returncode, result.stderr)
                    self.assertEqual([f"host={host}", f"frontend={frontend}"],
                                     result.stdout.splitlines()[:2])
                    cwd, args, actual = json.loads(capture.read_text())
                    capture.unlink()
                    self.assertEqual("test", args[0])
                    self.assertCountEqual(["--locked", "--offline", "--manifest-path", MANIFEST], args[1:])
                    self.assertEqual(MANIFEST, args[args.index("--manifest-path") + 1])
                    self.assertEqual(inputs, actual)
                    self.assertFalse(Path(cwd).exists(), cwd)
                    self.assertEqual(status, git("status", "--porcelain"))
                    self.assertEqual("uncommitted display support", (repo / DISPLAY).read_text())

            # Valid tar padding may outlive the reader. Make it larger than the pipe
            # so an early close reliably reaches the producer before it exits.
            producer = base / "git"
            producer.write_text("""#!/bin/sh
set -e
if [ "$1" != archive ]; then exec "$REAL_GIT" "$@"; fi
"$REAL_GIT" "$@"
dd if=/dev/zero bs=65536 count=32
exit "$ARCHIVE_EXIT"
""")
            producer.chmod(0o755)
            env["REAL_GIT"] = shutil.which("git")
            for archive_exit in (0, 41):
                with self.subTest(archive_exit=archive_exit):
                    result = replay(ARCHIVE_EXIT=str(archive_exit))
                    self.assertEqual(archive_exit, result.returncode, result.stderr)
                    self.assertEqual(capture.exists(), archive_exit == 0)
                    capture.unlink(missing_ok=True)

            # A failed extractor must stop the replay even if the producer succeeds.
            extractor = base / "tar"
            extractor.write_text("#!/bin/sh\ncat >/dev/null\nexit 43\n")
            extractor.chmod(0o755)
            result = replay(ARCHIVE_EXIT="0")
            self.assertEqual(43, result.returncode, result.stderr)
            self.assertFalse(capture.exists())


if __name__ == "__main__":
    unittest.main()
