"""在合法执行前缀上核对整值移动的唯一静态来源。"""

from dataclasses import replace
from pathlib import Path
import unittest

from scripts.loan_kernel import ir0_graph as G, ir1_ownership, ir1_straight_line
from scripts.loan_kernel.ir1_move_witness import unique_prior_move


CORPUS = Path(__file__).resolve().parents[1] / "loan_kernel" / "differential_cases"


def op(kind, start, name="x", destination=None):
    span = G.Span(start, start + 1)
    if kind in ("StorageLive", "StorageDead"):
        return G.GraphStmt(kind, span, local=name)
    return G.GraphStmt(kind, span, place=G.Place(name),
                       destination=None if destination is None else G.Place(destination))


def block(name, *steps, target=None, targets=()):
    kind = "Branch" if targets else "Goto" if target is not None else "Return"
    return G.BasicBlock(name, steps, G.GraphTerminator(kind, G.Span(0, 0), target=target, targets=targets))


def graph(*blocks):
    return G.OwnershipGraph("example", "Ok", {name: G.LocalDecl(name, "Resource") for name in ("x", "y")},
                            "entry", {bb.block_id: bb for bb in blocks})


class MoveWitnessTests(unittest.TestCase):
    def assert_single_move_failure(self, subject, span):
        result = ir1_ownership.analyze(subject)
        self.assertEqual("reject", result.verdict)
        self.assertEqual([("MOVE_UNAVAILABLE", "x", span)],
                         [(d.code, d.local, d.span) for d in result.diagnostics])

    def test_frozen_transfer_sites_include_the_earlier_iteration_of_the_same_operation(self):
        for case, origin in (("use-after-move", 99), ("use-after-conditional-move", 148),
                             ("use-after-loop-backedge", 180)):
            with self.subTest(case=case):
                source = (CORPUS / f"{case}.lk").read_bytes()
                subject = ir1_straight_line.build_graphs(source.decode("utf-8")).graphs["transfer"]
                expected = G.Span(origin, origin + len(b"move original"))
                self.assertEqual(b"move original", source[expected.start:expected.end])
                self.assertEqual(expected, unique_prior_move(subject))

    def test_new_storage_lifetime_and_initially_empty_loop_have_no_move_origin(self):
        subjects = (
            graph(block("entry", op("StorageLive", 1), op("Init", 2), op("Move", 3), op("StorageDead", 4),
                        op("StorageLive", 5), op("Move", 6), op("StorageDead", 7))),
            graph(block("entry", target="head"), block("head", targets=("body", "exit")),
                  block("body", op("Move", 6), target="head"), block("exit")),
        )
        for subject in subjects:
            with self.subTest(subject=subject.name, blocks=list(subject.blocks)):
                self.assert_single_move_failure(subject, G.Span(6, 7))
                self.assertIsNone(unique_prior_move(subject))

    def test_empty_arm_and_different_move_sites_cannot_prove_one_origin(self):
        for init, left, right in (
            ((), (op("Init", 1), op("Move", 2)), ()),
            ((op("Init", 1),), (op("Move", 2),), (op("Move", 3),)),
            # 两个操作可能有相同源码 span，操作身份仍由块和语句序号决定。
            ((op("Init", 1),), (op("Move", 2),), (op("Move", 2),)),
        ):
            with self.subTest(init=init, right=right):
                subject = graph(block("entry", *init, targets=("left", "right")),
                                block("left", *left, target="join"), block("right", *right, target="join"),
                                block("join", op("Move", 4)))
                self.assert_single_move_failure(subject, G.Span(4, 5))
                self.assertIsNone(unique_prior_move(subject))

    def test_unreachable_competing_move_cannot_hide_the_reachable_origin(self):
        subject = graph(block("entry", op("Init", 1), op("Move", 2), target="join"),
                        block("dead", op("Init", 4), op("Move", 5), target="join"),
                        block("join", op("Move", 8)))
        self.assert_single_move_failure(subject, G.Span(8, 9))
        self.assertEqual(G.Span(2, 3), unique_prior_move(subject))

    def test_move_reachable_only_after_a_failure_cannot_become_its_cause(self):
        subject = graph(block("entry", op("Init", 1), op("Move", 2), target="head"),
                        block("head", op("Move", 4), op("Init", 5), op("Move", 6), target="head"))
        self.assert_single_move_failure(subject, G.Span(4, 5))
        self.assertEqual(G.Span(2, 3), unique_prior_move(subject))

    def test_refilled_slot_cannot_report_the_previous_values_origin(self):
        for refill in (
            (op("Init", 4),),
            (op("Init", 3, "y"), op("Transfer", 4, "y", "x")),
        ):
            with self.subTest(refill=refill):
                subject = graph(block("entry", op("Init", 1), op("Move", 2), *refill,
                                      op("Move", 5), op("Move", 6)))
                self.assert_single_move_failure(subject, G.Span(6, 7))
                self.assertEqual(unique_prior_move(subject), G.Span(5, 6))

    def test_only_a_valid_single_whole_value_rejection_can_have_a_witness(self):
        one = graph(block("entry", op("Init", 1), op("Move", 2), op("Move", 3)))
        two = graph(block("entry", op("Transfer", 2, "y", "x"), op("Move", 3)))
        cases = (
            (replace(one, status="Poisoned"), "invalid-graph", 0),
            (graph(block("entry", op("Init", 1), op("Move", 2))), "accept", 0),
            (two, "reject", 2),
            (graph(block("entry", G.GraphStmt("LoanBegin", G.Span(1, 2), place=G.Place("x"),
                                              loan="L", loan_kind="Shared"),
                         G.GraphStmt("LoanEnd", G.Span(3, 4), loan="L"))), "reject", 1),
            (graph(block("entry", G.GraphStmt("Move", G.Span(3, 4), place=G.Place("x", ("field",))))),
             "unsupported", 0),
        )
        for subject, verdict, count in cases:
            with self.subTest(verdict=verdict):
                result = ir1_ownership.analyze(subject)
                self.assertEqual((verdict, count), (result.verdict, len(result.diagnostics)))
                self.assertIsNone(unique_prior_move(subject))
