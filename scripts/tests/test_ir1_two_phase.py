"""中立图上的整值两阶段接收者借用。"""

import unittest

from scripts.loan_kernel import ir0_graph as G, ir1_ownership as own


def _span(start):
    return G.Span(start, start + 1)


def _access(kind, start, *, local="worker"):
    return G.GraphStmt(kind, _span(start), place=G.Place(local))


def _borrow(loan, kind, start, *, place=G.Place("worker"), parent=None):
    origin = "TwoPhaseReceiver" if kind == "Reserved" else "Direct"
    return G.GraphStmt("LoanBegin", _span(start), origin, place=place, loan=loan, loan_kind=kind, parent_loan=parent)


def _activate(loan, start):
    return G.GraphStmt("LoanActivate", _span(start), "TwoPhaseReceiver", loan=loan)


def _end(loan, start):
    return G.GraphStmt("LoanEnd", _span(start), loan=loan)


def _block(name, *stmts, kind="Return", **edges):
    return G.BasicBlock(name, stmts, G.GraphTerminator(kind, _span(0), **edges))


def _graph(*blocks, mutability="Var"):
    locals_by_name = {
        "worker": G.LocalDecl("worker", "Worker", mutability=mutability),
        "other": G.LocalDecl("other", "Worker"),
    }
    return G.OwnershipGraph("example", "Ok", locals_by_name, "entry", {block.block_id: block for block in blocks})


class Ir1TwoPhaseTests(unittest.TestCase):
    def test_reserved_receiver_accepts_nested_shared_read_that_ends_before_activation(self):
        graph = _graph(
            _block("entry", _access("Init", 1), _borrow("receiver", "Reserved", 3), _borrow("read", "Shared", 5),
                   kind="Call", normal_bb="read_return"),
            _block("read_return", _end("read", 7), _activate("receiver", 9), kind="Call", normal_bb="update_return"),
            _block("update_return", _end("receiver", 11), _access("Move", 13)),
        )
        result = own.analyze(graph)
        self.assertEqual("accept", result.verdict)
        self.assertFalse(result.diagnostics)

    def test_activation_reports_the_retained_borrow_operand_and_reserved_receiver(self):
        graph = _graph(
            _block("entry", _access("Init", 1), _borrow("receiver", "Reserved", 3), _borrow("argument", "Shared", 5),
                   _activate("receiver", 7), kind="Call", normal_bb="method_return"),
            _block("method_return", _end("argument", 9), _end("receiver", 11)),
        )
        result = own.analyze(graph)
        self.assertEqual("reject", result.verdict)
        self.assertEqual((own.OwnershipDiagnostic("LOAN_ACTIVATION_CONFLICT", "worker", _span(5), _span(3)),),
                         result.diagnostics)

    def test_shared_loan_to_another_owner_does_not_block_receiver_activation(self):
        graph = _graph(_block(
            "entry", _access("Init", 1), _access("Init", 2, local="other"), _borrow("receiver", "Reserved", 3),
            _borrow("argument", "Shared", 5, place=G.Place("other")), _activate("receiver", 7),
            _end("argument", 9), _end("receiver", 11),
        ))
        result = own.analyze(graph)
        self.assertEqual("accept", result.verdict)
        self.assertFalse(result.diagnostics)

    def test_creating_reservation_rejects_a_preexisting_shared_loan(self):
        graph = _graph(_block(
            "entry", _access("Init", 1), _borrow("earlier", "Shared", 3), _borrow("receiver", "Reserved", 5),
            _end("earlier", 7), _activate("receiver", 9), _end("receiver", 11),
        ))
        result = own.analyze(graph)
        self.assertEqual("reject", result.verdict)
        self.assertEqual((own.OwnershipDiagnostic("LOAN_CONFLICT", "worker", _span(5), _span(3)),),
                         result.diagnostics)

    def test_reservation_rejects_move_mutation_immediate_inout_and_another_reservation(self):
        for later, suffix in (
            (_access("Move", 5), ()),
            (_access("Init", 5), ()),
            (G.GraphStmt("Transfer", _span(5), place=G.Place("worker"), destination=G.Place("other")), ()),
            (_borrow("inout", "Exclusive", 5), (_end("inout", 6),)),
            (_borrow("another", "Reserved", 5), (_activate("another", 6), _end("another", 7))),
        ):
            with self.subTest(later=later.kind, loan=later.loan_kind):
                graph = _graph(_block("entry", _access("Init", 1), _borrow("receiver", "Reserved", 3),
                                      later, *suffix, _activate("receiver", 9), _end("receiver", 11)))
                result = own.analyze(graph)
                self.assertEqual("reject", result.verdict)
                self.assertEqual((own.OwnershipDiagnostic("LOAN_CONFLICT", "worker", _span(5), _span(3)),),
                                 result.diagnostics)

    def test_activated_receiver_and_ordinary_inout_both_block_new_shared_borrow(self):
        for opening in (
            (_borrow("receiver", "Reserved", 3), _activate("receiver", 4)),
            (_borrow("receiver", "Exclusive", 3),),
        ):
            with self.subTest(opening=opening):
                graph = _graph(_block("entry", _access("Init", 1), *opening, _borrow("later", "Shared", 5),
                                      _end("later", 7), _end("receiver", 9)))
                result = own.analyze(graph)
                self.assertEqual("reject", result.verdict)
                self.assertEqual((own.OwnershipDiagnostic("LOAN_CONFLICT", "worker", _span(5), _span(3)),),
                                 result.diagnostics)

    def test_activation_requires_the_same_reservation_on_every_predecessor(self):
        reserve = _borrow("receiver", "Reserved", 3)
        first_activate = _activate("receiver", 5)
        for prefix, left, verdict in (
            ((), (reserve,), "invalid-graph"),
            ((reserve,), (first_activate,), "invalid-graph"),
            ((reserve,), (), "accept"),
        ):
            with self.subTest(prefix=prefix, left=left):
                graph = _graph(
                    _block("entry", _access("Init", 1), *prefix, kind="Branch", targets=("left", "right")),
                    _block("left", *left, kind="Goto", target="join"),
                    _block("right", kind="Goto", target="join"),
                    _block("join", _activate("receiver", 7), _end("receiver", 9)),
                )
                result = own.analyze(graph)
                self.assertEqual(verdict, result.verdict)
                if verdict == "invalid-graph":
                    self.assertIn("LoanActivate", result.detail)
                self.assertFalse(result.diagnostics)

    def test_activate_requires_a_reserved_id_and_normal_end_requires_activation(self):
        init = _access("Init", 1)
        reserve = _borrow("receiver", "Reserved", 3)
        activate = _activate("receiver", 5)
        end = _end("receiver", 9)
        for stmts, detail in (
            ((_borrow("receiver", "Exclusive", 3), activate, end), "LoanActivate"),
            ((reserve, activate, _activate("receiver", 7), end), "LoanActivate"),
            ((reserve, end), "LoanEnd"),
            ((reserve,), "Return"),
        ):
            with self.subTest(stmts=stmts):
                result = own.analyze(_graph(_block("entry", init, *stmts)))
                self.assertEqual("invalid-graph", result.verdict)
                self.assertIn(detail, result.detail)
                self.assertFalse(result.diagnostics)

    def test_projected_unproven_mutability_and_reborrow_reservations_remain_unsupported(self):
        for ops, mutability in (
            ((_borrow("receiver", "Reserved", 3, place=G.Place("worker", ("field",))),), "Var"),
            ((_borrow("receiver", "Reserved", 3),), "Val"),
            ((_borrow("parent", "Exclusive", 2), _borrow("receiver", "Reserved", 3, parent="parent")), "Var"),
            ((_borrow("receiver", "Reserved", 3), _activate("receiver", 5),
              _borrow("child", "Shared", 7, parent="receiver")), "Var"),
        ):
            with self.subTest(ops=ops, mutability=mutability):
                result = own.analyze(_graph(_block("entry", _access("Init", 1), *ops), mutability=mutability))
                self.assertEqual("unsupported", result.verdict)
                self.assertFalse(result.diagnostics)
