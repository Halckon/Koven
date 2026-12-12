import copy
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from scripts import agent_check


DRIVER = Path(__file__).resolve().parents[1] / "agent_check.py"


class AgentCheckTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.source = self.root / "app" / "view.ko"
        self.source.parent.mkdir()
        self.source.write_text("中😀source other\n", encoding="utf-8")
        self.cli = self.root / "kovenc"

    def invoke(self, body):
        self.cli.write_text(
            "#!/usr/bin/env python3\nimport json, sys\nfrom pathlib import Path\n"
            "assert sys.argv[1:3] == ['--message-format=json', 'check']\n"
            "name = sys.argv[3]\n" + body, encoding="utf-8",
        )
        self.cli.chmod(0o700)
        return subprocess.run(
            [sys.executable, str(DRIVER), "--cli", "./kovenc", "app/view.ko"],
            cwd=self.root, capture_output=True,
        )

    def test_spans_bind_to_checked_bytes_and_exact_source_instance(self):
        other = self.root / "elsewhere" / "view.ko"
        other.parent.mkdir()
        other.write_bytes(b"PRIVATE")
        raw = self.root / "raw"
        result = self.invoke(f"""
source = Path(name)
assert source.parts[-2:] == ('app', 'view.ko')
assert source.resolve() != Path({str(self.source)!r}).resolve()
Path({str(self.source)!r}).write_bytes(b'changed')
assert source.read_text() == '中😀source other\\n'
def loc(path, start, end, col1, col2):
    return dict(source=path, byte_start=start, byte_end=end, optional_flag=True,
                start=dict(line=1, column=col1), end=dict(line=1, column=col2))
row = dict(schema='koven.diagnostic', version=1, severity='error', code='L0162',
           message='diagnostic', optional_field=5, primary=loc(name, 14, 19, 10, 15), details=[
               dict(kind='note', message='note', optional_hint='text'),
               dict(kind='label', message='first', location=loc(name, 7, 13, 3, 9)),
               dict(kind='label', message='second', location=loc({str(other)!r}, 0, 7, 1, 8))])
lines = [json.dumps(row), json.dumps(dict(row, severity='warning', primary=loc(name, 3, 7, 2, 3)))]
raw = ('\\n'.join(lines) + '\\n').encode()
Path({str(raw)!r}).write_bytes(raw)
sys.stderr.buffer.write(raw)
sys.exit(1)
""")
        self.assertEqual(result.returncode, 1, result)
        self.assertEqual(result.stderr, raw.read_bytes())
        records = json.loads(result.stdout)["records"]
        self.assertEqual([row["record"] for row in records], [1, 2])
        self.assertEqual([row["primary"]["snippet"] for row in records], ["other", "😀"])
        labels = records[0]["labels"]
        self.assertEqual([label["detail_index"] for label in labels], [1, 2])
        self.assertEqual([label["message"] for label in labels], ["first", "second"])
        self.assertEqual(labels[0]["location"]["snippet"], "source")
        self.assertEqual(labels[1]["location"]["status"], "unavailable")
        self.assertNotIn(b"PRIVATE", result.stdout)

    def test_accepted_and_failures_have_distinct_outcomes(self):
        result = self.invoke("")
        self.assertEqual(result.returncode, 0, result)
        self.assertEqual(json.loads(result.stdout)["records"], [])
        for code, raw in [(1, b""), (1, b"malformed\n"), (2, b"tool failed\xff\n")]:
            with self.subTest(code=code, raw=raw):
                result = self.invoke(f"sys.stderr.buffer.write({raw!r})\nsys.exit({code})\n")
                self.assertEqual(result.returncode, 2, result)
                self.assertEqual(result.stderr, raw)
                self.assertEqual(json.loads(result.stdout)["status"], "error")

    def test_calibration_ignores_optional_fields_but_requires_exact_occurrences(self):
        with patch.object(sys, "path", [str(DRIVER.parent), *sys.path]):
            import check_agent_pilot as pilot

        source = pilot.DIRECT + "other"
        primary = pilot.location(self.source, source, 1, pilot.DIRECT, "other")
        declaration = pilot.location(self.source, source, 1, "fun view(", "source")
        detail = dict(kind="label", message="required borrow source declared here",
                      location=declaration, optional_id=3)
        record = dict(primary=primary, details=[detail], optional_hint="future")
        for span in [primary, declaration]:
            span.update(optional_kind="source")
            span["start"]["optional_flag"] = True
            span["end"]["optional_flag"] = False
        def check(row):
            pilot.check_mismatch(self.source, source, row, 1, "", pilot.DIRECT, "other")

        check(record)
        bad_byte = copy.deepcopy(record)
        bad_byte["details"][0]["location"]["byte_start"] += 1
        bad_column = copy.deepcopy(record)
        bad_column["primary"]["end"]["column"] -= 1
        duplicate = {**record, "details": [detail, detail]}
        for bad in [bad_byte, bad_column, duplicate]:
            with self.subTest(record=bad), self.assertRaises(ValueError):
                check(bad)

        missing_from = "fun view(source: String): borrow String "
        empty = pilot.location(self.source, missing_from + "= source", 1, missing_from, "")
        expected = {"primary": empty, "details": []}
        actual = {"primary": {**empty, "end": {**empty["end"], "optional_flag": True}}, "details": []}
        self.assertTrue(pilot.matches_fields(actual, expected))
        self.assertFalse(pilot.matches_fields({**actual, "details": [detail]}, expected))

    def test_unusable_records_do_not_produce_partial_views(self):
        source = "中😀source other\n".encode()
        record = dict(schema="koven.diagnostic", version=1, severity="error", code="L0162",
                      primary=dict(source="./view.ko", byte_start=0, byte_end=3,
                                   start=dict(line=1, column=1), end=dict(line=1, column=2)),
                      message="error", details=[])
        first = json.dumps(record).encode() + b"\n"
        invalid = [first.rstrip(b"\n"), first.rstrip(b"\n") + b"\r" + first, b"\n", b"\xff\n"]
        for field, value in [
            ("code", "L１２３４"), ("severity", "fatal"), ("version", True),
            ("message", "line\nbreak"), ("details", [dict(kind="lable", message="typo")]),
            ("details", [dict(kind="help")]), ("details", [dict(kind="note", message=2)]),
            ("details", [dict(kind="label", message="missing location")]),
        ]:
            invalid.append(json.dumps({**record, field: value}).encode() + b"\n")
        for change in [
            dict(byte_start=1), dict(byte_end=1000), dict(byte_start=False),
            dict(start=None), dict(end=dict(line=True, column=2)),
            dict(start=dict(line=1, column=0)), dict(end=dict(line=1, column=4)),
        ]:
            changed = copy.deepcopy(record)
            changed["primary"].update(change)
            invalid.append(json.dumps(changed).encode() + b"\n")
        missing_position = copy.deepcopy(record)
        del missing_position["primary"]["end"]
        missing_message = record.copy()
        del missing_message["message"]
        for missing in [missing_message, missing_position]:
            invalid.append(json.dumps(missing).encode() + b"\n")
        for suffix in invalid:
            with self.subTest(suffix=suffix):
                raw = first + suffix
                output = subprocess.CompletedProcess([], 1, b"", raw)
                stderr = io.BytesIO()
                stdout = io.StringIO()
                with patch.object(agent_check.subprocess, "run", return_value=output), \
                     patch.object(sys, "argv", ["driver", "--cli", sys.executable, "view.ko"]), \
                     patch.object(Path, "read_bytes", return_value=source), \
                     patch.object(sys, "stderr") as error_stream, patch.object(sys, "stdout", stdout):
                    error_stream.buffer = stderr
                    self.assertEqual(agent_check.main(), 2)
                self.assertEqual(stderr.getvalue(), raw)
                self.assertEqual(json.loads(stdout.getvalue())["status"], "error")
                self.assertNotIn("records", json.loads(stdout.getvalue()))
