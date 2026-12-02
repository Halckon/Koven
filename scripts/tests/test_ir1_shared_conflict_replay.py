"""保持拒绝码正确时，L0135 的来源、权限及消费形参仍须逐项成立。"""

from contextlib import redirect_stdout
from copy import deepcopy
from dataclasses import replace
from io import StringIO
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from scripts.loan_kernel import ir1_shared_conflict_replay as replay
from scripts.loan_kernel import ir0_graph, ir1_ownership, ir1_straight_line
from scripts.loan_kernel import kernel_differential as baseline


def native_rejection(_compiler, source):
    # 独立从测试语料定位真实的三个位置；不复用被测 witness 的定位逻辑。
    raw = source.read_bytes()
    borrow = baseline.BORROW_REJECT_ANCHORS[source.stem].encode()
    call = raw.index(b"inspect(" + borrow)
    first = call + len(b"inspect(")
    second = raw.index(b"original", first + len(borrow))
    formal = b"own second: Resource"

    def location(start, token):
        line = raw[:start].count(b"\n") + 1
        column = len(raw[:start].rsplit(b"\n", 1)[-1].decode()) + 1
        return {"source": source.name, "byte_start": start, "byte_end": start + len(token),
                "start": {"line": line, "column": column},
                "end": {"line": line, "column": column + len(token)}}

    return {"verdict": "REJECT", "diagnostics": [{
        "severity": "error", "code": "L0135", "message": "move conflicts with an active loan",
        "primary": location(second, b"original"), "details": [
            {"kind": "label", "message": "conflicting loan starts here", "location": location(first, borrow)},
            {"kind": "label", "message": "selected parameter declared here",
             "location": location(raw.index(formal), formal)}]}]}


class SharedConflictReplay(unittest.TestCase):
    def run_layouts(self, expected, mutate=None):
        def observe(compiler, source):
            result = native_rejection(compiler, source)
            if mutate:
                mutate(result["diagnostics"][0])
            return result

        with patch.object(baseline, "v1_check", side_effect=observe):
            for case in baseline.BORROW_REJECT_ANCHORS:
                for layout in ("original", "split"):
                    with self.subTest(case=case, layout=layout):
                        self.assertEqual(expected, replay.compare(case, layout, None)["status"])

    def test_original_and_split_distinguish_move_from_shared_origin(self):
        self.run_layouts("matched")

    def test_native_evidence_requires_the_distinct_roles_and_exact_spans(self):
        def swap_roles(diagnostic):
            loan, formal = diagnostic["details"]
            loan["message"], formal["message"] = formal["message"], loan["message"]

        for change in (lambda d: d["details"].pop(), swap_roles,
                       lambda d: d["details"].append(deepcopy(d["details"][0])),
                       lambda d: d["details"][1]["location"].update(byte_end=0),
                       lambda d: d["details"][0]["location"].update(source="other.ko"),
                       lambda d: d.update(primary=d["details"][0]["location"])):
            with self.subTest(change=change):
                self.run_layouts("mismatch", change)

    def test_reference_cause_requires_both_shared_permission_and_acquisition_line(self):
        real_check = baseline.prototype_check

        def corrupted(source):
            result = real_check(source)
            message = result["diagnostics"][0]["message"]
            result["diagnostics"][0]["message"] = message.replace(before, after)
            return result

        for before, after in (("shared", "exclusive"), ("第 8 行", "第 1 行"), ("第 8 行", "第 9 行")):
            with self.subTest(after=after), patch.object(baseline, "prototype_check", side_effect=corrupted):
                self.run_layouts("mismatch")

    def test_graph_conflict_must_identify_the_actual_borrow_and_moved_root(self):
        real_analyze = ir1_ownership.analyze

        def corrupted(graph):
            result = real_analyze(graph)
            diag, = result.diagnostics
            return replace(result, diagnostics=(replace(diag, **edit),))

        for edit in ({"local": "unrelated"}, {"conflict_span": ir0_graph.Span(0, 1)}):
            with self.subTest(edit=edit), patch.object(ir1_ownership, "analyze", side_effect=corrupted):
                self.run_layouts("mismatch")

    def test_diagnostic_and_witness_must_use_the_same_graph(self):
        name = "move-during-field-borrow-call"
        for layout in ("original", "split"):
            _, source = replay.case_sources(name, layout)
            built = ir1_straight_line.build_graphs(source.decode())
            graph, = built.graphs.values()
            entry = graph.blocks[graph.entry]
            loan, = (s for s in entry.stmts if s.kind == "LoanBegin")
            # 错误的字段投影与正确投影可产生完全相同的 L0135 和区间。
            # 再构图若取到了正常投影，就会把错误原因记作匹配。
            altered = replace(loan, place=replace(loan.place, projections=()))
            stmts = tuple(altered if s is loan else s for s in entry.stmts)
            wrong = replace(graph, blocks={**graph.blocks, graph.entry: replace(entry, stmts=stmts)})
            first = replace(built, graphs={graph.name: wrong})
            self.assertEqual(ir1_ownership.analyze(wrong).diagnostics,
                             ir1_ownership.analyze(graph).diagnostics)
            with self.subTest(layout=layout), patch.object(
                    ir1_straight_line, "build_graphs", side_effect=(first, built)) as build, patch.object(
                    baseline, "v1_check", side_effect=native_rejection):
                row = replay.compare(name, layout, None)
                self.assertFalse(row["graph_cause_matched"])
                self.assertEqual("mismatch", row["status"])
                build.assert_called_once()

    def test_missing_compiler_leaves_all_four_cases_unverified(self):
        with tempfile.TemporaryDirectory() as directory, redirect_stdout(StringIO()) as output:
            self.assertNotEqual(0, replay.main(["--compiler", str(Path(directory) / "missing")]))
        report = json.loads(output.getvalue())
        self.assertIn("failure", report)
        self.assertEqual((4, 0, 0), tuple(report["summary"][k] for k in ("expected", "observed", "matched")))

    def test_an_altered_native_input_is_excluded(self):
        def changed(compiler, source):
            result = native_rejection(compiler, source)
            source.write_bytes(source.read_bytes() + b"\n")
            return result

        with patch.object(baseline, "v1_check", side_effect=changed):
            row = replay.compare("move-during-shared-call", "original", None)
        self.assertEqual("not_compared", row["status"])
        self.assertIsNone(row["v1_cause_matched"])
