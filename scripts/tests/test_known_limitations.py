"""SPEC-0944：已知限制页必须与实测一致；某条限制被修好时检查失败，迫使文档同步。"""
import json
import os
from pathlib import Path
import stat
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import check_known_limitations as kl  # noqa: E402

STDERR = "error: native build failed: native object UnsupportedSource: frontend lowering failed with UnsupportedNode\n"


def page(*fences):
    return "".join(f"```koven {name}\n{body}\n```\n\n" for name, body in fences)


def manifest(*rows):
    return json.dumps({"version": 1, "limitations": list(rows)})


# 假 CLI：源码含 STILL_BROKEN 时 build 以 2 失败，否则成功；run 打印源码里 PRINT: 之后的文本。
FAKE_CLI = f"""#!/usr/bin/env python3
import sys, pathlib
args = sys.argv[1:]
source = pathlib.Path(next(a for a in args if a.endswith('.ko'))).read_text()
if args[0] == 'check':
    sys.exit(0)
if args[0] == 'build':
    if 'STILL_BROKEN' in source:
        sys.stderr.write({STDERR!r})
        sys.exit(2)
    pathlib.Path(args[args.index('-o') + 1]).write_text('bin')
    sys.exit(0)
if args[0] == 'run':
    sys.stdout.write(source.split('PRINT:', 1)[1].strip() + '\\n')
    sys.exit(0)
"""


class ParseTests(unittest.TestCase):
    def test_each_entry_needs_exactly_one_limit_and_one_fix_fence(self):
        row = {"id": "a", "stderr": STDERR, "stdout": "ok\n"}
        rows = kl.parse(page(("limit-a", "x"), ("fix-a", "y")), manifest(row))
        self.assertEqual([r["id"] for r, _, _ in rows], ["a"])
        for broken in (page(("limit-a", "x")), page(("limit-a", "x"), ("fix-a", "y"), ("fix-b", "z")),
                       page(("limit-a", "x"), ("limit-a", "x"), ("fix-a", "y"))):
            with self.assertRaises(ValueError):
                kl.parse(broken, manifest(row))


class CheckTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.cli = Path(self.directory.name) / "kovenc"
        self.cli.write_text(FAKE_CLI)
        self.cli.chmod(self.cli.stat().st_mode | stat.S_IEXEC)

    def tearDown(self):
        self.directory.cleanup()

    def run_rows(self, limit_source, fix_source, stdout="ok\n"):
        row = {"id": "a", "stderr": STDERR, "stdout": stdout}
        rows = kl.parse(page(("limit-a", limit_source), ("fix-a", fix_source)), manifest(row))
        return kl.check(self.cli, rows)

    def test_reproducing_limitation_and_working_fix_pass(self):
        self.assertEqual(self.run_rows("STILL_BROKEN", "PRINT: ok"), 1)

    def test_fixed_limitation_fails_so_the_page_is_updated(self):
        with self.assertRaisesRegex(AssertionError, "no longer reproduces"):
            self.run_rows("now works", "PRINT: ok")

    def test_workaround_output_must_match(self):
        with self.assertRaisesRegex(AssertionError, "workaround"):
            self.run_rows("STILL_BROKEN", "PRINT: other")


if __name__ == "__main__":
    unittest.main()
