"""从 .lk 语法输入验证独立整值构图。"""

from pathlib import Path
import unittest
from unittest.mock import patch

from scripts.loan_kernel import ir0_graph, ir1_straight_line


CORPUS = Path(__file__).resolve().parents[1] / "loan_kernel" / "differential_cases"


def build_without_old_checker(source):
    with (
        patch.object(ir1_straight_line.checker, "check", side_effect=AssertionError("old verdict")),
        patch.object(ir1_straight_line.checker, "Checker", side_effect=AssertionError("old checker")),
        patch.object(ir1_straight_line.checker.DP, "Verifier", side_effect=AssertionError("old drop")),
    ):
        return ir1_straight_line.build_graphs(source)


class Ir1StraightLineTests(unittest.TestCase):
    def test_both_move_fixtures_build_without_using_the_ownership_checker(self):
        for case, returned_local in (("move-to-local", "moved"), ("use-after-move", "original")):
            with self.subTest(case=case):
                source = (CORPUS / f"{case}.lk").read_text(encoding="utf-8")
                report = build_without_old_checker(source)

                self.assertEqual({}, report.unsupported)
                self.assertEqual(("ownership", "loan", "drop"), report.unavailable_analyses)
                graph = report.graphs["transfer"]
                self.assertEqual([], ir0_graph.verify_structure(graph))
                self.assertEqual({"original": "Resource", "moved": "Resource"}, {
                    name: local.ty for name, local in graph.locals.items()
                })
                block = graph.blocks[graph.entry]
                raw = source.encode("utf-8")
                self.assertEqual([
                    ("Init", "original", b"val original = Resource(1)"),
                    ("Move", "original", b"move original"),
                    ("Init", "moved", b"val moved = move original"),
                    ("Move", returned_local, f"move {returned_local}".encode("ascii")),
                ], [(stmt.kind, stmt.place.root, raw[stmt.span.start:stmt.span.end]) for stmt in block.stmts])
                self.assertEqual("Return", block.terminator.kind)
                span = block.terminator.span
                self.assertEqual(f"return move {returned_local}".encode("ascii"), raw[span.start:span.end])

    def test_two_same_line_moves_have_distinct_utf8_spans(self):
        source = """// 中文注释
class Resource(id: Int)
fun transfer(): Resource {
    val original = Resource(1) val moved = move original return move original
}
"""
        graph = ir1_straight_line.build_graphs(source).graphs["transfer"]
        raw = source.encode("utf-8")
        needle = b"move original"
        starts = (raw.index(needle), raw.rindex(needle))
        self.assertNotEqual(starts[0], starts[1])
        self.assertEqual([ir0_graph.Span(start, start + len(needle)) for start in starts], [
            stmt.span for stmt in graph.blocks[graph.entry].stmts if stmt.kind == "Move"
        ])

    def test_branch_fixtures_keep_both_paths_and_the_exact_join_move(self):
        for case, branch_owner in (("move-other-owner-before-join", "unrelated"),
                                   ("use-after-conditional-move", "original")):
            with self.subTest(case=case):
                raw = (CORPUS / f"{case}.lk").read_bytes()
                report = build_without_old_checker(raw.decode("utf-8"))
                self.assertEqual({}, report.unsupported)
                graph = report.graphs["transfer"]
                self.assertEqual([], ir0_graph.verify_structure(graph))
                branch = graph.blocks[graph.entry].terminator
                self.assertEqual("Branch", branch.kind)
                header = raw.index(b"if (*)")
                self.assertEqual(ir0_graph.Span(header, header + len(b"if (*)")), branch.span)
                then_id, else_id = branch.targets
                self.assertNotEqual(then_id, else_id)
                then_block, else_block = graph.blocks[then_id], graph.blocks[else_id]
                self.assertEqual(("StorageLive", "Move", "Init", "StorageDead"),
                                 tuple(op.kind for op in then_block.stmts))
                self.assertEqual("moved", then_block.stmts[0].local)
                moved = then_block.stmts[1]
                self.assertEqual(branch_owner, moved.place.root)
                spelling = f"move {branch_owner}".encode("ascii")
                offset = raw.index(spelling, branch.span.end)
                self.assertEqual(ir0_graph.Span(offset, offset + len(spelling)), moved.span)
                self.assertEqual("moved", then_block.stmts[-1].local)
                self.assertGreater(graph.locals["moved"].scope, 0)
                self.assertEqual((), else_block.stmts)
                self.assertEqual(("Goto", "Goto"), (then_block.terminator.kind, else_block.terminator.kind))
                self.assertEqual(then_block.terminator.target, else_block.terminator.target)
                closing_brace = raw.index(b"}", moved.span.end)
                self.assertEqual(ir0_graph.Span(closing_brace, closing_brace + 1), then_block.terminator.span)
                self.assertEqual(then_block.terminator.span, then_block.stmts[-1].span)
                self.assertEqual(branch.span, else_block.terminator.span)

                join = graph.blocks[then_block.terminator.target]
                returned, = join.stmts
                self.assertEqual(("Move", "original"), (returned.kind, returned.place.root))
                offset = raw.rindex(b"move original")
                self.assertEqual(ir0_graph.Span(offset, offset + len(b"move original")), returned.span)
                self.assertEqual("Return", join.terminator.kind)

    def test_nested_branch_ends_only_its_own_storage(self):
        source = """class Resource(id: Int)
fun transfer(): Resource {
    val survivor = Resource(1)
    if (*) {
        val first = Resource(2)
        val second = Resource(3)
        if (*) { val inner = move first } else { val alternative = Resource(4) }
    } else { val outer_alternative = Resource(5) }
    return move survivor
}
"""
        graph = ir1_straight_line.build_graphs(source).graphs["transfer"]
        self.assertEqual([], ir0_graph.verify_structure(graph))
        outer_then, outer_else = graph.blocks[graph.entry].terminator.targets
        nested_then, nested_else = graph.blocks[outer_then].terminator.targets
        self.assertEqual(tuple(("StorageDead", name) for name in ("inner", "alternative")),
                         tuple((graph.blocks[arm].stmts[-1].kind, graph.blocks[arm].stmts[-1].local)
                               for arm in (nested_then, nested_else)))
        inner_join = graph.blocks[graph.blocks[nested_then].terminator.target]
        self.assertEqual(inner_join.block_id, graph.blocks[nested_else].terminator.target)
        self.assertEqual((("StorageDead", "second"), ("StorageDead", "first")),
                         tuple((op.kind, op.local) for op in inner_join.stmts))
        self.assertEqual(inner_join.terminator.target, graph.blocks[outer_else].terminator.target)
        raw = source.encode("utf-8")
        closing_brace = raw.index(b"}", raw.index(b"val alternative"))
        self.assertEqual(ir0_graph.Span(closing_brace, closing_brace + 1), graph.blocks[nested_else].terminator.span)

    def test_branch_local_cannot_be_used_in_sibling_or_after_join(self):
        prefix = """class Resource(id: Int)
fun transfer(): Resource {
    val survivor = Resource(1)
    if (*) { val arm_local = Resource(2) }
"""
        for suffix in ("return move arm_local\n}",
                       "else { val bad = move arm_local }\nreturn move survivor\n}"):
            with self.subTest(suffix=suffix):
                report = ir1_straight_line.build_graphs(prefix + suffix)
                self.assertEqual({}, report.graphs)
                self.assertIn("当前作用域", report.unsupported["transfer"])

    def test_loop_returns_to_header_after_leaving_nested_body_scopes(self):
        source = """class Resource(id: Int)
fun transfer(): Resource {
    val survivor = Resource(1)
    while (*) {
        val fresh = Resource(2)
        if (*) { val moved = move fresh }
    }
    return move survivor
}
"""
        report = build_without_old_checker(source)
        self.assertEqual({}, report.unsupported)
        graph = report.graphs["transfer"]
        self.assertEqual([], ir0_graph.verify_structure(graph))
        entry = graph.blocks[graph.entry]
        self.assertEqual((("Init", "survivor"),), tuple((stmt.kind, stmt.place.root) for stmt in entry.stmts))
        self.assertEqual("Goto", entry.terminator.kind)
        header = graph.blocks[entry.terminator.target]
        self.assertEqual((), header.stmts)
        self.assertEqual("Branch", header.terminator.kind)
        raw = source.encode("utf-8")
        start = raw.index(b"while (*)")
        self.assertEqual(ir0_graph.Span(start, start + len(b"while (*)")), header.terminator.span)
        body, exit_block = (graph.blocks[block] for block in header.terminator.targets)
        self.assertEqual(("StorageLive", "Init"), tuple(stmt.kind for stmt in body.stmts))
        then_block, else_block = (graph.blocks[block] for block in body.terminator.targets)
        nested_join = graph.blocks[then_block.terminator.target]
        self.assertEqual(nested_join.block_id, else_block.terminator.target)
        self.assertEqual(("StorageDead", "moved"), (then_block.stmts[-1].kind, then_block.stmts[-1].local))
        self.assertEqual((("StorageDead", "fresh"),), tuple((stmt.kind, stmt.local) for stmt in nested_join.stmts))
        closing_brace = raw.index(b"\n    }") + len(b"\n    ")
        self.assertEqual(ir0_graph.Span(closing_brace, closing_brace + 1), nested_join.stmts[0].span)
        self.assertEqual(nested_join.stmts[0].span, nested_join.terminator.span)
        self.assertEqual("Goto", nested_join.terminator.kind)
        self.assertEqual(header.block_id, nested_join.terminator.target)
        self.assertEqual(("Move", "survivor"), (exit_block.stmts[0].kind, exit_block.stmts[0].place.root))
        self.assertEqual("Return", exit_block.terminator.kind)

    def test_loop_fixtures_end_iteration_locals_and_keep_the_actual_move(self):
        for case, moved_owner in (("fresh-owner-on-loop-backedge", "fresh"),
                                 ("use-after-loop-backedge", "original")):
            with self.subTest(case=case):
                raw = (CORPUS / f"{case}.lk").read_bytes()
                report = build_without_old_checker(raw.decode("utf-8"))
                self.assertEqual({}, report.unsupported)
                graph = report.graphs["transfer"]
                self.assertEqual([], ir0_graph.verify_structure(graph))
                entry = graph.blocks[graph.entry]
                self.assertEqual((("Init", "original"), ("Init", "output")),
                                 tuple((stmt.kind, stmt.place.root) for stmt in entry.stmts))
                header = graph.blocks[entry.terminator.target]
                body, exit_block = (graph.blocks[block] for block in header.terminator.targets)
                self.assertEqual(header.block_id, body.terminator.target)
                self.assertEqual("Goto", body.terminator.kind)
                self.assertEqual([
                    ("StorageLive", "fresh"), ("Init", "fresh"), ("StorageLive", "moved"),
                    ("Move", moved_owner), ("Init", "moved"),
                    ("StorageDead", "moved"), ("StorageDead", "fresh"),
                ], [(stmt.kind, stmt.place.root if stmt.place else stmt.local) for stmt in body.stmts])
                spelling = f"move {moved_owner}".encode("ascii")
                offset = raw.index(spelling, header.terminator.span.end)
                self.assertEqual(ir0_graph.Span(offset, offset + len(spelling)), body.stmts[3].span)
                self.assertEqual(0, graph.locals["original"].scope)
                self.assertEqual(graph.locals["fresh"].scope, graph.locals["moved"].scope)
                self.assertGreater(graph.locals["fresh"].scope, 0)
                self.assertEqual("output", exit_block.stmts[0].place.root)
                self.assertEqual("Return", exit_block.terminator.kind)

    def test_break_or_shadow_in_loop_leaves_function_outside_slice(self):
        for body, reason in (("break", "break"), ("val survivor = Resource(2)", "重复声明")):
            with self.subTest(body=body):
                report = ir1_straight_line.build_graphs(f"""class Resource(id: Int)
fun transfer(): Resource {{
    val survivor = Resource(1)
    while (*) {{ {body} }}
    return move survivor
}}
""")
                self.assertEqual({}, report.graphs)
                self.assertIn(reason, report.unsupported["transfer"])

    def test_out_of_scope_projection_does_not_publish_a_partial_graph(self):
        source = (CORPUS / "move-to-local.lk").read_text(encoding="utf-8") + """
fun project(): Resource {
    val original = Resource(1)
    return move original.id
}
"""
        report = ir1_straight_line.build_graphs(source)
        self.assertEqual({"transfer"}, set(report.graphs))
        self.assertIn("整值", report.unsupported["project"])

    def test_syntax_failure_does_not_masquerade_as_out_of_scope(self):
        with self.assertRaises(ir1_straight_line.checker.SyntaxProblem):
            ir1_straight_line.build_graphs("class Resource(id: Int) %")
        with self.assertRaises(ir1_straight_line.checker.SyntaxProblem):
            ir1_straight_line.build_graphs("fun transfer(): Resource { if (invalid) { } }")
        with self.assertRaises(ir1_straight_line.checker.SyntaxProblem):
            ir1_straight_line.build_graphs("fun transfer(): Resource { while (invalid) { } }")
