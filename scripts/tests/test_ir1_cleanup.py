"""离线析构义务的资源身份、路径和候选计划验证。"""

from dataclasses import replace
from pathlib import Path
import unittest
from unittest.mock import patch

from scripts.loan_kernel import ir0_graph as G, ir1_cleanup as cleanup, ir1_straight_line


SPAN = G.Span(0, 1)
CORPUS = Path(__file__).resolve().parents[1] / "loan_kernel" / "differential_cases"


def _stmt(kind, local=None, **operands):
    if local is not None:
        if kind in ("StorageLive", "StorageDead"):
            operands["local"] = local
        else:
            operands["place"] = G.Place(local)
    return G.GraphStmt(kind, SPAN, **operands)


def _block(name, *stmts, kind="Return", **edges):
    return G.BasicBlock(name, stmts, G.GraphTerminator(kind, SPAN, **edges))


def _graph(*blocks, scopes=None):
    scopes = scopes or {}
    locals_by_name = {name: G.LocalDecl(name, "Resource", scope=scopes.get(name, 0))
                      for name in ("original", "moved", "unrelated")}
    return G.OwnershipGraph("ex", "Ok", locals_by_name, "entry", {block.block_id: block for block in blocks})


class Ir1CleanupTests(unittest.TestCase):
    def test_real_lk_preserves_the_branch_owner_without_the_legacy_plan(self):
        parser_module = ir1_straight_line.checker
        with (
            patch.object(parser_module, "check", side_effect=AssertionError("旧判定不能参与资源跟踪")),
            patch.object(parser_module, "Checker", side_effect=AssertionError("旧析构计划不能参与资源跟踪")),
            patch.object(parser_module.DP, "Verifier", side_effect=AssertionError("旧验证器不能参与资源跟踪")),
            patch.object(G, "verify_ir2_invariants", side_effect=AssertionError("旧 IR2 不能参与资源跟踪")),
        ):
            graphs = []
            for case in ("move-other-owner-before-join", "move-to-local"):
                source = (CORPUS / f"{case}.lk").read_text(encoding="utf-8")
                built = ir1_straight_line.build_graphs(source)
                self.assertFalse(built.unsupported)
                graphs.append(built.graphs["transfer"])
            branch, returning = graphs

            entry = branch.blocks[branch.entry]
            then, otherwise = entry.terminator.targets
            cleanup_index = next(index for index, stmt in enumerate(branch.blocks[then].stmts)
                                 if stmt.kind == "StorageDead" and stmt.local == "moved")
            join = branch.blocks[otherwise].terminator.target
            self.assertEqual(join, branch.blocks[then].terminator.target)
            self.assertEqual("Return", branch.blocks[join].terminator.kind)
            allocation = next(index for index, stmt in enumerate(entry.stmts)
                              if stmt.kind == "Init" and stmt.place == G.Place("unrelated"))
            resource = cleanup.ResourceId(branch.entry, allocation)
            planned = cleanup.plan_cleanup(branch)
            self.assertEqual("accept", planned.verdict)
            self.assertEqual((
                cleanup.CleanupAction((branch.entry, then), cleanup_index, "moved", resource),
                cleanup.CleanupAction((branch.entry, otherwise, join), len(branch.blocks[join].stmts), "unrelated", resource),
            ), planned.actions)
            self.assertEqual("accept", cleanup.verify_cleanup(branch, planned.actions).verdict)

            planned = cleanup.plan_cleanup(returning)
            self.assertEqual(("accept", ()), (planned.verdict, planned.actions))
            self.assertEqual("accept", cleanup.verify_cleanup(returning, planned.actions).verdict)

    def test_transfer_preserves_the_initial_resource_at_the_new_owner(self):
        graph = _graph(_block("entry", _stmt("Init", "original"),
                              _stmt("Transfer", "original", destination=G.Place("moved"))))
        planned = cleanup.plan_cleanup(graph)
        self.assertEqual("accept", planned.verdict)
        self.assertEqual((cleanup.CleanupAction(("entry",), 2, "moved", cleanup.ResourceId("entry", 0)),),
                         planned.actions)
        self.assertEqual("accept", cleanup.verify_cleanup(graph, planned.actions).verdict)

    def test_outbound_move_consumes_the_transferred_resource(self):
        graph = _graph(_block(
            "entry", _stmt("Init", "original"), _stmt("Transfer", "original", destination=G.Place("moved")),
            _stmt("Move", "moved"),
        ))
        planned = cleanup.plan_cleanup(graph)
        self.assertEqual("accept", planned.verdict)
        self.assertFalse(planned.actions)
        self.assertEqual("accept", cleanup.verify_cleanup(graph, ()).verdict)

    def test_join_keeps_the_owner_for_each_control_flow_path(self):
        graph = _graph(
            _block("entry", _stmt("Init", "original"), kind="Branch", targets=("left", "right")),
            _block("left", _stmt("Transfer", "original", destination=G.Place("moved")), kind="Goto", target="join"),
            _block("right", kind="Goto", target="join"),
            _block("join"),
        )
        planned = cleanup.plan_cleanup(graph)
        self.assertEqual("accept", planned.verdict)
        resource = cleanup.ResourceId("entry", 0)
        self.assertEqual((
            cleanup.CleanupAction(("entry", "left", "join"), 0, "moved", resource),
            cleanup.CleanupAction(("entry", "right", "join"), 0, "original", resource),
        ), planned.actions)
        self.assertEqual("accept", cleanup.verify_cleanup(graph, planned.actions).verdict)

    def test_early_and_normal_returns_keep_separate_cleanup_obligations(self):
        # 中立图对应真假分支返回不同资源。提前返回的值经本地 moved 交给调用者。
        graph = _graph(
            _block("entry", _stmt("Init", "original"), _stmt("Init", "unrelated"),
                   kind="Branch", targets=("early", "continue")),
            _block("early", _stmt("StorageLive", "moved"),
                   _stmt("Transfer", "original", destination=G.Place("moved")), _stmt("Move", "moved"),
                   _stmt("StorageDead", "moved")),
            _block("continue", kind="Goto", target="normal"),
            _block("normal", _stmt("Move", "unrelated")),
            scopes={"moved": 1},
        )
        old_checker = ir1_straight_line.checker
        with (
            patch.object(old_checker, "check", side_effect=AssertionError("旧返回判定不能参与资源跟踪")),
            patch.object(old_checker, "Checker", side_effect=AssertionError("旧析构计划不能参与资源跟踪")),
            patch.object(old_checker.DP, "Verifier", side_effect=AssertionError("旧验证器不能参与资源跟踪")),
            patch.object(G, "verify_ir2_invariants", side_effect=AssertionError("旧 IR2 不能参与资源跟踪")),
        ):
            planned = cleanup.plan_cleanup(graph)
            self.assertEqual("accept", planned.verdict)
            self.assertEqual((
                cleanup.CleanupAction(("entry", "early"), 4, "unrelated", cleanup.ResourceId("entry", 1)),
                cleanup.CleanupAction(("entry", "continue", "normal"), 1, "original", cleanup.ResourceId("entry", 0)),
            ), planned.actions)
            self.assertEqual("accept", cleanup.verify_cleanup(graph, planned.actions).verdict)

            early, normal = planned.actions
            moved_to_normal = replace(early, path=normal.path, statement_index=normal.statement_index)
            missing = cleanup.verify_cleanup(graph, (moved_to_normal, normal))
            self.assertEqual(("invalid-plan", "MISSING_CLEANUP"), (missing.verdict, missing.code))
            self.assertIn("early[4] unrelated", missing.detail)

            moved_to_early = replace(normal, path=early.path, statement_index=early.statement_index)
            wrong = cleanup.verify_cleanup(graph, (moved_to_early, moved_to_normal))
            self.assertEqual(("invalid-plan", "WRONG_OWNER"), (wrong.verdict, wrong.code))
            self.assertIn("early[4] original", wrong.detail)

    def test_storage_close_cleans_the_scoped_owner_and_preserves_another_resource(self):
        graph = _graph(_block(
            "entry", _stmt("Init", "original"), _stmt("Init", "unrelated"),
            _stmt("StorageLive", "moved"), _stmt("Transfer", "original", destination=G.Place("moved")),
            _stmt("StorageDead", "moved"),
        ), scopes={"moved": 1})
        planned = cleanup.plan_cleanup(graph)
        self.assertEqual("accept", planned.verdict)
        self.assertEqual((
            cleanup.CleanupAction(("entry",), 4, "moved", cleanup.ResourceId("entry", 0)),
            cleanup.CleanupAction(("entry",), 5, "unrelated", cleanup.ResourceId("entry", 1)),
        ), planned.actions)
        self.assertEqual("accept", cleanup.verify_cleanup(graph, planned.actions).verdict)

    def test_same_owner_at_a_join_cannot_swap_distinct_init_identities(self):
        graph = _graph(
            _block("entry", kind="Branch", targets=("left", "right")),
            _block("left", _stmt("Init", "moved"), kind="Goto", target="join"),
            _block("right", _stmt("Init", "moved"), kind="Goto", target="join"),
            _block("join"),
        )
        planned = cleanup.plan_cleanup(graph)
        self.assertEqual("accept", planned.verdict)
        left, right = planned.actions
        self.assertEqual(cleanup.ResourceId("left", 0), left.resource)
        self.assertEqual(cleanup.ResourceId("right", 0), right.resource)
        self.assertEqual("accept", cleanup.verify_cleanup(graph, planned.actions).verdict)
        bad = cleanup.verify_cleanup(graph, (replace(left, resource=right.resource), right))
        self.assertEqual(("invalid-plan", "WRONG_OWNER"), (bad.verdict, bad.code))

    def test_missing_double_and_wrong_owner_cleanups_have_separate_failures(self):
        graph = _graph(_block("entry", _stmt("Init", "original"),
                              _stmt("Transfer", "original", destination=G.Place("moved"))))
        planned, = cleanup.plan_cleanup(graph).actions
        for actions, reason in (
            ((), "MISSING_CLEANUP"),
            ((planned, planned), "DOUBLE_CLEANUP"),
            ((replace(planned, owner="original"),), "WRONG_OWNER"),
            ((replace(planned, resource=cleanup.ResourceId("entry", 1)),), "WRONG_OWNER"),
        ):
            with self.subTest(reason=reason):
                result = cleanup.verify_cleanup(graph, actions)
                self.assertEqual("invalid-plan", result.verdict)
                self.assertEqual(reason, result.code)

    def test_does_not_use_a_static_init_id_to_model_multiple_loop_iterations(self):
        graph = _graph(
            _block("entry", kind="Goto", target="head"),
            _block("head", kind="Branch", targets=("body", "exit")),
            _block("body", _stmt("StorageLive", "moved"), _stmt("Init", "moved"), _stmt("StorageDead", "moved"),
                   kind="Goto", target="head"),
            _block("exit"),
            scopes={"moved": 1},
        )
        result = cleanup.plan_cleanup(graph)
        self.assertEqual("unsupported", result.verdict)
        self.assertEqual("CYCLIC_GRAPH", result.code)
        self.assertFalse(result.actions)

    def test_rejected_ownership_graph_does_not_produce_cleanup_obligations(self):
        graph = _graph(_block("entry", _stmt("Move", "original")))
        result = cleanup.plan_cleanup(graph)
        self.assertEqual("reject", result.verdict)
        self.assertEqual("OWNERSHIP_REJECT", result.code)
        self.assertFalse(result.actions)

    def test_init_cannot_silently_replace_a_live_resource(self):
        graph = _graph(_block("entry", _stmt("Init", "original"), _stmt("Init", "original")))
        result = cleanup.plan_cleanup(graph)
        self.assertEqual(("invalid-graph", "INIT_OVERWRITE"), (result.verdict, result.code))
        self.assertFalse(result.actions)

    def test_distinct_cfg_keys_cannot_report_one_init_identity(self):
        graph = _graph(
            _block("entry", _stmt("Init", "original"), kind="Goto", target="next"),
            _block("next", _stmt("Init", "moved")),
        )
        conflicting = {name: replace(block, block_id="reused") for name, block in graph.blocks.items()}
        result = cleanup.plan_cleanup(replace(graph, blocks=conflicting))
        self.assertEqual("invalid-graph", result.verdict)
        self.assertFalse(result.actions)
