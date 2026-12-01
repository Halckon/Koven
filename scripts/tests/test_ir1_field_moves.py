"""验证普通字段值读取不会产生部分移动状态。"""

import unittest
from dataclasses import replace
from copy import deepcopy
from pathlib import Path
from unittest.mock import patch

from scripts.loan_kernel import ir1_field_moves as fields
from scripts.loan_kernel.ir0_graph import Place, Span


class FieldMoveTests(unittest.TestCase):
    def setUp(self):
        self.owner = fields.Owner("x", "Pair<Resource, Int>", Span(2, 3),
                                  {"left": fields.Field("Resource", Span(0, 1)),
                                   "number": fields.Field("Int", Span(1, 2))})
        self.caps = {"Resource": False, "Int": True, "Pair<Resource, Int>": False}

    def access(self, *path, start=10):
        return fields.ValueUse(Place("x", path), Span(start, start + 1), Span(4, 9))

    def assert_invalid_at(self, owner, caps, uses, span):
        result = fields.analyze(owner, caps, uses)
        self.assertEqual(("invalid-input", span, None), (result.verdict, result.span, result.cleanup))

    def test_reversing_source_operands_cannot_turn_a_use_after_move_into_a_transfer(self):
        source = fields.tdv.CORPUS / "field-move-read-after-consume.ko"
        # 从正式对照入口取同一组已解析的操作数，只反转传给分析器的次序。
        with patch.object(fields, "analyze", wraps=fields.analyze) as analyze, \
                patch.object(fields.tdv, "v1_check", return_value={"verdict": "ERROR"}):
            fields.compare(Path("unused-kovenc"), source, fields.FIXTURES[source])
        owner, caps, (moved, read) = analyze.call_args.args
        self.assertEqual((Span(212, 216), Span(234, 240)), (moved.span, read.span))
        original = fields.analyze(owner, caps, [moved, read])
        self.assertEqual(("L0131", read.span, moved.span), (original.code, original.span, original.moved_at))
        self.assert_invalid_at(owner, caps, [read, moved], moved.span)

    def test_only_operand_ranges_must_follow_each_other_in_source_order(self):
        owner = replace(self.owner, span=Span(80, 81), fields=dict(reversed(self.owner.fields.items())))
        first = replace(self.access("number"), span=Span(10, 14), parameter=Span(60, 68))
        adjacent = replace(self.access(), span=Span(14, 18), parameter=Span(40, 49))
        result = fields.analyze(owner, self.caps, [first, adjacent])
        self.assertEqual(("accept", ()), (result.verdict, result.cleanup.actions))
        for bad in (Span(13, 18), first.span):
            with self.subTest(bad=bad):
                self.assert_invalid_at(owner, self.caps, [first, replace(adjacent, span=bad)], bad)

    def test_empty_input_anchors_identify_the_offending_declaration_or_operand(self):
        read = self.access("number")
        empty = Span(7, 7)
        for member in ("number", "left"):
            with self.subTest(member=member):
                declarations = {**self.owner.fields, member: replace(self.owner.fields[member], span=empty)}
                self.assert_invalid_at(replace(self.owner, fields=declarations), self.caps, [read], empty)
        for label, owner, use in (
            ("owner", replace(self.owner, span=empty), read),
            ("operand", self.owner, replace(read, span=empty)),
            ("parameter", self.owner, replace(read, parameter=empty)),
        ):
            with self.subTest(anchor=label):
                self.assert_invalid_at(owner, self.caps, [use], empty)

    def test_malformed_later_anchor_precedes_capability_and_partial_move_decisions(self):
        empty = Span(21, 21)
        later = replace(self.access("number", start=20), parameter=empty)
        for caps, earlier in (({}, self.access()), ({self.owner.ty: False}, self.access("number")),
                              (self.caps, self.access("left"))):
            with self.subTest(caps=caps, earlier=earlier):
                self.assert_invalid_at(self.owner, caps, [earlier, later], empty)

    def test_move_only_field_has_no_partial_cleanup_and_points_to_member(self):
        bad = self.access("left", start=20)
        result = fields.analyze(self.owner, self.caps, [self.access("number"), bad])
        self.assertEqual(("reject", "L0132", bad.span), (result.verdict, result.code, result.span))
        self.assertEqual((self.owner.fields["left"].span, bad.parameter), (result.field, result.parameter))
        self.assertIsNone(result.cleanup)

    def test_copyable_field_preserves_only_whole_owner_cleanup(self):
        reads = [self.access("number"), self.access("number", start=20)]
        result = fields.analyze(self.owner, self.caps, reads)
        self.assertEqual("accept", result.verdict)
        self.assertEqual(["x"], [action.owner for action in result.cleanup.actions])
        consumed = fields.analyze(self.owner, self.caps, [*reads, self.access(start=30)])
        self.assertEqual(("accept", ()), (consumed.verdict, consumed.cleanup.actions))

    def test_use_after_whole_consume_cannot_read_copyable_field(self):
        late = self.access("number", start=20)
        moved = replace(self.access(), parameter=Span(30, 40))
        result = fields.analyze(self.owner, self.caps, [moved, late])
        self.assertEqual(("reject", "L0131", late.span), (result.verdict, result.code, result.span))
        self.assertEqual((moved.span, late.parameter), (result.moved_at, result.parameter))
        self.assertIsNone(result.cleanup)

    def test_type_capability_comes_from_declared_field_type(self):
        renamed = replace(self.owner, fields={"left": self.owner.fields["number"], "number": self.owner.fields["left"]})
        self.assertEqual("accept", fields.analyze(renamed, self.caps, [self.access("left")]).verdict)
        self.assertEqual("L0132", fields.analyze(renamed, self.caps, [self.access("number")]).code)

    def test_unresolved_place_and_unsupported_inputs_are_distinct_from_rejections(self):
        for use, caps, expected in (
            (self.access("number", "nested"), self.caps, "unsupported"),
            (self.access("missing"), self.caps, "invalid-input"),
            (replace(self.access(), place=Place("other")), self.caps, "invalid-input"),
            (self.access("number"), {self.owner.ty: False}, "unsupported"),
        ):
            with self.subTest(use=use, caps=caps):
                result = fields.analyze(self.owner, caps, [use])
                self.assertEqual(expected, result.verdict)
                self.assertIsNone(result.cleanup)

    def check_anchors(self, source, code, primary, related):
        def location(line, column, start, end):
            return {"source": source.name, "byte_start": start, "byte_end": end,
                    "start": {"line": line, "column": column}, "end": {"line": line, "column": column + end - start}}
        labels = [{"kind": "label", "message": message, "location": location(*anchor)} for message, anchor in related]
        error = {"severity": "error", "code": code, "primary": location(*primary), "details": labels}

        def status(diagnostic):
            with patch.object(fields.tdv, "v1_check", return_value={"verdict": "REJECT", "diagnostics": [diagnostic]}):
                return fields.compare(Path("unused-kovenc"), source, fields.FIXTURES[source])["status"]

        self.assertEqual("matched", status(error))
        self.assertEqual("diagnostic_mismatch", status(dict(error, primary=dict(error["primary"], byte_start=0))))
        for index in range(2):
            altered = deepcopy(error)
            altered["details"][index]["location"]["byte_end"] -= 1
            self.assertEqual("diagnostic_mismatch", status(altered))
            altered["details"].pop(index)
            self.assertEqual("diagnostic_mismatch", status(altered))

    def test_partial_move_checks_both_declarations(self):
        self.check_anchors(fields.STRUCTURAL / "partial-move.ko", "L0132", (5, 27, 182, 187), (
            ("non-Copyable component declared here", (2, 28, 45, 50)),
            ("selected parameter declared here", (3, 10, 79, 97)),
        ))

    def test_read_after_consume_checks_move_site_and_current_callee_parameter(self):
        self.check_anchors(fields.tdv.CORPUS / "field-move-read-after-consume.ko", "L0131", (7, 17, 234, 240), (
            ("value was moved here", (6, 10, 212, 216)),
            ("selected parameter declared here", (4, 12, 130, 144)),
        ))

    def test_failed_compiler_and_unsupported_diagnostics_do_not_count_as_a_disagreement(self):
        for verdict, status in (("ERROR", "tool_error"), ("TIMEOUT", "tool_error"), ("OUT_OF_SCOPE", "not_compared")):
            with self.subTest(verdict=verdict), patch.object(fields.tdv, "v1_check", return_value={"verdict": verdict}):
                source = fields.STRUCTURAL / "partial-move.ko"
                report = fields.compare(Path("unused-kovenc"), source, fields.FIXTURES[source])
                self.assertEqual(status, report["status"])
                self.assertFalse(report["matched"])
