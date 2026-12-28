"""同码多错不能按集合匹配，CLI 和 LSP 也不能共同漂移。"""

from copy import deepcopy
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import check_ownership_k02_entries as gate  # noqa: E402


class K02EntriesTest(unittest.TestCase):
    def setUp(self):
        self.path = gate.CASES / "rejected.ko"
        self.records = gate.expected_errors(self.path, self.path.read_text(encoding="utf-8"))
        self.published = gate.publication(self.path, self.records)
        self.errors = self.published["diagnostics"]

    def test_parameter_at_same_offset_in_same_named_caller_is_not_the_callee(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            caller = root / "Transfer.ko"
            callee = root / "peer/Transfer.ko"
            callee.parent.mkdir()
            for path in (caller, callee):
                path.write_bytes(self.path.read_bytes())
            records = gate.expected_errors(caller, caller.read_text(encoding="utf-8"))
            local = gate.publication(caller, records)
            for error in records:
                error["details"][1]["location"]["source"] = "peer/Transfer.ko"
            with self.assertRaises(ValueError):
                gate.verify(caller, records, records, local)
            for error in local["diagnostics"]:
                error["relatedInformation"][1]["location"]["uri"] = callee.as_uri()
            gate.verify(caller, records, records, local)

    def test_late_old_errors_cannot_follow_the_final_clear(self):
        replies = {1: {"capabilities": {"positionEncoding": "utf-16"}}}
        replies.update({key: None for key in (2, 3, 4, 6, 5, 99)})
        stale = {key: [] for key in (2, 3, 4, 6, 5)}
        with patch.object(gate.subprocess, "check_output", return_value=b""), \
                patch.object(gate, "results", return_value=(replies, stale)):
            with self.assertRaisesRegex(ValueError, "sequence"):
                gate.lsp_batches("lang-lsp", {}, [], unit={})

    def test_named_call_preserves_label_order_and_multiplicity_per_error(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            sources = gate.project_sources(root, named=True)
            for path, text in sources.items():
                path.parent.mkdir(parents=True)
                path.write_text(text, encoding="utf-8")
            (_, _, _, previous), after, *_ = gate.named_edits(root, sources)
            caller, version, text, errors = after
            caller.write_text(text, encoding="utf-8")

            def published(records):
                return {4: [gate.publication(caller, records, root=root, version=version)]}

            # 同码、同主区间、同首次移动。旧版本的两个形参区间都还在，但归属互换。
            self.assertEqual([d["primary"] for d in errors], [d["primary"] for d in previous])
            self.assertEqual([d["details"][0] for d in errors], [d["details"][0] for d in previous])
            self.assertEqual([d["details"][1] for d in errors], [d["details"][1] for d in reversed(previous)])
            expected = published(errors)
            with self.assertRaises(ValueError):
                gate.check_batches(published(previous), expected)
            for mutation in ("reverse", "duplicate"):
                with self.subTest(mutation=mutation):
                    bad = deepcopy(errors)
                    labels = bad[0]["details"]
                    if mutation == "reverse":
                        labels.reverse()
                    else:
                        labels.insert(0, labels[0])
                    with self.assertRaises(ValueError):
                        gate.check_batches(published(bad), expected)

    def test_only_callee_changes_move_both_labels_then_close_restores_them(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            sources = gate.project_sources(root, named=True)
            caller, peer = sources
            edits = list(gate.named_edits(root, sources))
            self.assertEqual([(p, version) for p, version, _, _ in edits], [
                (caller, 1), (caller, 2), (peer, 1), (peer, 3), (peer, None),
                (caller, 3), (caller, None),
            ])
            self.assertEqual([len(errors) for _, _, _, errors in edits], [2, 2, 2, 2, 2, 0, 0])
            for path in sources:
                path.parent.mkdir(parents=True)
            caller.write_text(edits[1][2], encoding="utf-8")
            batches = {}
            versions = {caller: 2, peer: None}
            for key, (path, version, text, errors) in enumerate(edits[2:], 5):
                path.write_text(text, encoding="utf-8")
                versions[path] = version
                batches[key] = [
                    gate.publication(caller, errors, root=root, version=versions[caller]),
                    gate.publication(peer, [], root=root, version=versions[peer]),
                ]
            before, shifted, restored = (batches[key][0] for key in (5, 6, 7))
            self.assertEqual(before, restored)
            for old, new in zip(before["diagnostics"], shifted["diagnostics"]):
                self.assertEqual(old["range"], new["range"])
                first, formal = old["relatedInformation"]
                self.assertEqual(first, new["relatedInformation"][0])
                moved = new["relatedInformation"][1]["location"]
                self.assertEqual(moved["uri"], peer.as_uri())
                for point in ("start", "end"):
                    prior = formal["location"]["range"][point]
                    self.assertEqual(moved["range"][point], {
                        "line": prior["line"] + 1,
                        "character": prior["character"] + len(gate.MARKER.encode("utf-16-le")) // 2,
                    })
            for key in (8, 9):
                stale = deepcopy(batches)
                stale[key][0]["diagnostics"] = restored["diagnostics"]
                with self.assertRaises(ValueError):
                    gate.check_batches(stale, batches)
            for key, previous in ((6, 5), (7, 6)):
                for index in (0, 1):
                    with self.subTest(key=key, index=index):
                        stale = deepcopy(batches)
                        stale[key][0]["diagnostics"][index] = batches[previous][0]["diagnostics"][index]
                        with self.assertRaises(ValueError):
                            gate.check_batches(stale, batches)
            for key, document, wrong_version in [(6, 0, 3), (6, 1, 1), (7, 1, 3)]:
                with self.subTest(key=key, document=document):
                    stale = deepcopy(batches)
                    stale[key][document]["version"] = wrong_version
                    with self.assertRaises(ValueError):
                        gate.check_batches(stale, batches)

    def test_named_session_starts_with_both_disk_files_different_from_the_source_set(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            sources = gate.project_sources(root, named=True)
            caller, peer = sources
            unit = {"sources": [{"uri": p.as_uri(), "text": text} for p, text in sources.items()]}
            uris = {p.relative_to(root / "src").as_posix(): p.as_uri() for p in sources}
            edits = list(gate.named_edits(root, sources))
            outputs = []
            for _, version, _, errors in edits:
                raw = b"".join(json.dumps(d).encode() + b"\n" for d in errors)
                outputs.append(raw)
                if version is None:
                    outputs.append(raw)

            def at_start(*_, unit):
                self.assertEqual([s["text"] for s in unit["sources"]], list(sources.values()))
                self.assertEqual(caller.read_text(encoding="utf-8"), edits[1][2])
                self.assertEqual(peer.read_text(encoding="utf-8"), edits[3][2])
                return {}

            with patch.object(gate, "source_set", return_value=(unit, uris)), \
                    patch.object(gate, "cli_check", side_effect=outputs), \
                    patch.object(gate, "lsp_batches", side_effect=at_start) as session, \
                    patch.object(gate, "check_batches"), patch("builtins.print"):
                gate.check_project("cli", "lsp", root, named=True)
                session.assert_called_once()

    def test_disabled_project_check_must_not_emit_a_shadow_line(self):
        output = gate.subprocess.CompletedProcess([], 0, b"", b"ownership-shadow-k02: unexpected\n")
        with patch.object(gate.subprocess, "run", return_value=output):
            with self.assertRaisesRegex(ValueError, "shadow"):
                gate.cli_check("cli", Path.cwd(), ["--project", "project.toml"], {}, 0, 4)

    def test_lsp_boolean_and_float_do_not_match_integer_fields(self):
        for field, key, value in (
            (self.published, "version", True),
            (self.errors[0], "severity", True),
            (self.errors[0]["range"]["start"], "character", 9.0),
        ):
            with self.subTest(key=key), patch.dict(field, {key: value}):
                with self.assertRaises(ValueError):
                    gate.verify(self.path, self.records, self.records, self.published)

    def test_cli_duplicate_code_fails_even_if_last_value_matches(self):
        raw = b"".join(json.dumps(d).encode() + b"\n" for d in self.records)
        raw = raw.replace(b'"code":', b'"code":"L9999","code":', 1)
        header = (b"ownership-shadow-k02: functions=3 agree_diag=2 agree_cleanup=0 without_unit_drops=1 "
                  b"divergences=0 out_of_scope=0 frontend_unsupported=0\n")
        runs = [gate.subprocess.CompletedProcess([], 1, b"", err) for err in (raw, header + raw, raw)]
        with patch.object(gate.subprocess, "run", side_effect=runs), \
                patch.object(gate, "lsp_publication", return_value=self.published):
            with self.assertRaisesRegex(ValueError, "duplicate JSON field.*code"):
                gate.check("cli", "lsp", self.path, 2, 1)

    def test_lsp_wire_rejects_ambiguous_keys_and_ids(self):
        def frame(message, duplicate=False):
            body = json.dumps({"jsonrpc": "2.0", **message}).encode()
            if duplicate:
                body = body.replace(b'"code":', b'"code":"L9999","code":', 1)
            return f"Content-Length: {len(body)}\r\n\r\n".encode() + body

        for request_id, duplicate, error in (
            (1, True, "duplicate JSON field.*code"),
            (True, False, "integer response id"),
        ):
            response = b"".join([
                frame({"id": request_id, "result": {"capabilities": {"positionEncoding": "utf-16"}}}),
                frame({"method": "textDocument/publishDiagnostics", "params": self.published}, duplicate),
                frame({"id": 99, "result": None}),
            ])
            with self.subTest(error=error), patch.object(gate.subprocess, "check_output", return_value=response):
                with self.assertRaisesRegex(ValueError, error):
                    gate.lsp_publication("lsp", self.path, self.path.read_text(encoding="utf-8"), {})

    def test_shared_wrong_order_and_swapped_moves_fail(self):
        for mutation in ("order", "label"):
            with self.subTest(mutation=mutation):
                records = deepcopy(self.records)
                if mutation == "order":
                    records.reverse()
                else:
                    records[1]["details"][0] = records[2]["details"][0]
                with self.assertRaises(ValueError):
                    gate.verify(self.path, self.records, records, gate.publication(self.path, records))

    def test_scalar_column_instead_of_utf16_fails(self):
        source = self.path.read_text(encoding="utf-8").replace("take(", "take(" + gate.MARKER)
        with TemporaryDirectory() as tmp:
            variant = Path(tmp).resolve() / "utf16.ko"
            variant.write_text(source, encoding="utf-8")
            records = gate.expected_errors(variant, source, gate.MARKER)
            published = gate.publication(variant, records)
            start = published["diagnostics"][0]["range"]["start"]
            # 同行有一个非 BMP 字符，零基标量列会少一个 UTF-16 单位。
            start["character"] = records[0]["primary"]["start"]["column"] - 1
            with self.assertRaises(ValueError):
                gate.verify(variant, records, records, published)

    def test_lsp_missing_error_or_wrong_related_end_fails(self):
        self.errors[1]["relatedInformation"][1]["location"]["range"]["end"]["character"] += 1
        with self.assertRaises(ValueError):
            gate.verify(self.path, self.records, self.records, self.published)
        self.errors.pop(1)
        with self.assertRaises(ValueError):
            gate.verify(self.path, self.records, self.records, self.published)
