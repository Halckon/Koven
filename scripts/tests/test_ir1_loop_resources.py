"""循环 Init 的动态身份、有限清理轨迹与固定点开销。"""

import argparse
from collections import Counter, deque
from dataclasses import replace
from pathlib import Path
import shutil
import subprocess
import tempfile
from unittest import TestCase
from unittest.mock import patch

from scripts.loan_kernel import drop_plan, ir0_graph as G, ir1_loop_resources as loop, ir1_ownership, ir1_straight_line
from scripts.loan_kernel.kernel_differential import CORPUS, sha256


SPAN = G.Span(0, 1)


def fixture():
    """只建资源操作和循环边，源码与循环条件不参与构图。"""
    fresh, moved = G.Place("fresh"), G.Place("moved")
    body = (
        G.GraphStmt("StorageLive", SPAN, local="fresh"),
        G.GraphStmt("Init", SPAN, place=fresh),
        G.GraphStmt("StorageLive", SPAN, local="moved"),
        G.GraphStmt("Transfer", SPAN, place=fresh, destination=moved),
        G.GraphStmt("StorageDead", SPAN, local="moved"),
        G.GraphStmt("StorageDead", SPAN, local="fresh"),
    )
    blocks = (
        G.BasicBlock("head", (), G.GraphTerminator("Branch", SPAN, targets=("body", "exit"))),
        G.BasicBlock("body", body, G.GraphTerminator("Goto", SPAN, target="head")),
        G.BasicBlock("exit", (), G.GraphTerminator("Return", SPAN)),
    )
    locals_ = {name: G.LocalDecl(name, "Resource", scope=1, drop_policy="LexicalRequired")
               for name in ("fresh", "moved")}
    return G.OwnershipGraph("observe", "Ok", locals_, "head", {b.block_id: b for b in blocks})


def path(rounds):
    return ("head",) + ("body", "head") * rounds + ("exit",)


def expected_native_trace():
    """源码的观察点位于循环体 Transfer 后、词法析构前。按实际清理动作插入 drop。"""
    lines = []
    graph = fixture()
    for rounds in (0, 1, 2):
        steps = path(rounds)
        result = loop.replay(graph, steps)
        if result.verdict != "accept":
            raise ValueError(result.detail)
        observed = 0
        for index, block in enumerate(steps):
            for stmt_index, stmt in enumerate(graph.blocks[block].stmts):
                for drop in result.drops:
                    if (drop.step, drop.statement_index) == (index, stmt_index):
                        lines.extend(("drop", str(drop.resource.occurrence)))
                if stmt.kind == "Transfer":
                    observed += 1
                    lines.extend(("use", str(observed)))
            if block == "exit":
                lines.append("exit")
    return lines


def fixed_point_work(graph):
    """仅在测量范围包装实际 transfer、merge 和 worklist，统计由原实现决定。"""
    queues = []
    changed_merges = []
    merge = ir1_ownership._State.merge

    def count_merge(previous, outgoing):
        combined = merge(previous, outgoing)
        changed_merges.append(combined != previous)
        return combined

    class CountQueue(deque):
        def __init__(self, items):
            super().__init__(items)
            self.enqueued = self.peak = len(self)
            queues.append(self)

        def append(self, name):
            super().append(name)
            self.enqueued += 1
            self.peak = max(self.peak, len(self))

    with (patch.object(ir1_ownership, "_transfer", wraps=ir1_ownership._transfer) as transfer,
          patch.object(ir1_ownership._State, "merge", count_merge),
          patch.object(ir1_ownership, "deque", CountQueue)):
        result = ir1_ownership.analyze(graph)
    # 可达性搜索与固定点分别构造一个队列；transfer 的有诊断参数调用属于最终诊断遍历。
    _, worklist = queues
    evaluations = Counter(call.args[0].block_id for call in transfer.call_args_list if len(call.args) == 4)
    checks = sum(len(call.args) == 5 for call in transfer.call_args_list)
    return result.verdict, evaluations, worklist.enqueued, worklist.peak, sum(changed_merges), checks


class LoopResourceTests(TestCase):
    def test_each_transfer_retains_only_its_own_dynamic_init(self):
        for rounds in (0, 1, 2):
            with self.subTest(rounds=rounds):
                result = loop.replay(fixture(), path(rounds))
                expected = tuple(loop.Drop(2 * n - 1, 4, "moved", loop.Resource("body", 1, n))
                                 for n in range(1, rounds + 1))
                self.assertEqual(("accept", expected), (result.verdict, result.drops), result.detail)
                self.assertEqual("accept", loop.replay(fixture(), path(rounds), expected).verdict)

    def test_rejects_wrong_owner_omission_duplicate_and_prior_or_future_identity(self):
        graph = fixture()
        steps = path(2)
        first, second = loop.replay(graph, steps).drops
        for proposed in (
            (replace(first, owner="fresh"), second), (first,), (first, first, second),
            (first, replace(second, resource=first.resource)),
            (replace(first, resource=second.resource), second),
            (replace(first, step=second.step), second), (replace(first, statement_index=3), second),
        ):
            with self.subTest(proposed=proposed):
                result = loop.replay(graph, steps, proposed)
                self.assertEqual("invalid-plan", result.verdict, result.detail)

    def test_event_coordinates_must_be_integers_even_when_their_values_compare_equal(self):
        graph, steps = fixture(), path(1)
        event, = loop.replay(graph, steps).drops
        self.assertEqual("accept", loop.replay(graph, steps, (event,)).verdict)
        for candidate in (
            replace(event, step=True),
            replace(event, step=1.0),
            replace(event, statement_index=float(event.statement_index)),
            replace(event, resource=replace(event.resource, init_index=True)),
            replace(event, resource=replace(event.resource, occurrence=1.0)),
        ):
            with self.subTest(candidate=candidate):
                self.assertEqual("invalid-plan", loop.replay(graph, steps, (candidate,)).verdict)

    def test_whole_graph_rejected_before_even_the_zero_iteration_path(self):
        graph = fixture()
        body = graph.blocks["body"]
        stmts = body.stmts[:4] + (G.GraphStmt("Move", SPAN, place=G.Place("fresh")),) + body.stmts[4:]
        broken = replace(graph, blocks={**graph.blocks, "body": replace(body, stmts=stmts)})
        self.assertEqual("reject", loop.replay(broken, path(0)).verdict)

    def test_reachable_block_identity_is_checked_even_on_the_zero_iteration_path(self):
        graph = fixture()
        body = replace(graph.blocks["body"], block_id="exit")
        malformed = replace(graph, blocks={**graph.blocks, "body": body})
        errors = G.verify_structure(malformed)
        self.assertEqual(1, len(errors))
        self.assertTrue(errors[0].startswith("STRUCT_BLOCK_ID:"), errors)
        self.assertIn("body", errors[0])
        self.assertIn("exit", errors[0])
        self.assertEqual(errors, G.verify_ir2_invariants(malformed))
        self.assertEqual("invalid-graph", ir1_ownership.analyze(malformed).verdict)
        self.assertEqual("invalid-graph", loop.replay(malformed, path(0)).verdict)

        # 同一错误只存在于不可达块时，原 CFG 和选定路径仍有效。
        unreachable = replace(graph, blocks={**graph.blocks, "unused": body})
        self.assertEqual([], G.verify_structure(unreachable))
        self.assertEqual("accept", loop.replay(unreachable, path(0)).verdict)

    def test_path_must_follow_reachable_edges_all_the_way_to_return(self):
        for steps in ((), ("body", "head", "exit"), ("head", "gone"), ("head", "body", "exit"),
                      ("head", "body", "head"), ("head", "exit", "exit")):
            with self.subTest(steps=steps):
                self.assertEqual("invalid-path", loop.replay(fixture(), steps).verdict)

    def test_fixed_point_work_counts_on_the_real_backedge(self):
        self.assertEqual(
            ("accept", {"head": 1, "body": 1, "exit": 1}, 3, 2, 0, 3),
            fixed_point_work(fixture()),
        )

    def test_fixed_point_revisits_blocks_when_a_backedge_changes_owner_availability(self):
        cases = (
            ("fresh-owner-on-loop-backedge", "accept"),
            ("use-after-loop-backedge", "reject"),
        )
        for case, verdict in cases:
            with self.subTest(case=case):
                source = (CORPUS / f"{case}.lk").read_text(encoding="utf-8")
                graph = ir1_straight_line.build_graphs(source).graphs["transfer"]
                actual, evaluations, enqueued, peak, changed_merges, checks = fixed_point_work(graph)
                self.assertEqual(verdict, actual)
                self.assertEqual(sum(evaluations.values()), enqueued)
                self.assertEqual(2, peak)
                self.assertEqual(len(evaluations), checks)
                if verdict == "reject":
                    self.assertGreater(changed_merges, 0)
                    self.assertGreater(enqueued, checks)

    def test_equal_states_rejoin_before_work_reaches_the_loop(self):
        for diamonds in (1, 4, 8):
            graph = fixture()
            blocks = graph.blocks.copy()
            entry = graph.entry
            for level in range(diamonds):
                branch = f"branch{level}"
                arms = (f"left{level}", f"right{level}")
                for arm in arms:
                    blocks[arm] = G.BasicBlock(arm, (), G.GraphTerminator("Goto", SPAN, target=entry))
                blocks[branch] = G.BasicBlock(branch, (), G.GraphTerminator("Branch", SPAN, targets=arms))
                entry = branch
            with self.subTest(diamonds=diamonds):
                result, evaluations, enqueued, peak, growth, checks = fixed_point_work(
                    replace(graph, blocks=blocks, entry=entry),
                )
                self.assertEqual("accept", result)
                self.assertEqual({block: 1 for block in blocks}, evaluations)
                self.assertEqual((3 + 3 * diamonds, 2, 0, len(blocks)), (enqueued, peak, growth, checks))

    def test_long_trace_validates_the_original_graph_once_and_keeps_each_instance(self):
        graph = fixture()
        with patch.object(ir1_ownership, "analyze", wraps=ir1_ownership.analyze) as analyze:
            result = loop.replay(graph, path(128))
        self.assertEqual("accept", result.verdict, result.detail)
        self.assertEqual(tuple(range(1, 129)), tuple(drop.resource.occurrence for drop in result.drops))
        self.assertEqual(1, analyze.call_count)
        self.assertIs(graph, analyze.call_args.args[0])

    def test_reinitializing_the_transfer_source_keeps_two_distinct_sites_each_round(self):
        graph = fixture()
        body = graph.blocks["body"]
        body = replace(body, stmts=(*body.stmts[:4], body.stmts[1], *body.stmts[4:]))
        graph = replace(graph, blocks={**graph.blocks, "body": body})
        result = loop.replay(graph, path(2))
        expected = tuple(
            loop.Drop(step, index, owner, loop.Resource("body", site, visit))
            for visit, step in ((1, 1), (2, 3))
            for index, owner, site in ((5, "moved", 1), (6, "fresh", 4))
        )
        self.assertEqual(("accept", expected), (result.verdict, result.drops))

    def test_overwrite_on_a_selected_iteration_requires_a_complete_path(self):
        graph = fixture()
        body = graph.blocks["body"]
        # 再构造一次 fresh 会覆盖存活实例；零轮路径不会执行这条语句。
        body = replace(body, stmts=(*body.stmts[:2], body.stmts[1], *body.stmts[2:]))
        graph = replace(graph, blocks={**graph.blocks, "body": body})
        self.assertEqual("accept", loop.replay(graph, path(0)).verdict)
        self.assertEqual("invalid-path", loop.replay(graph, ("head", "body")).verdict)
        result = loop.replay(graph, path(1))
        self.assertEqual(("invalid-graph", ()), (result.verdict, result.drops))
        self.assertIn("fresh", result.detail)

    def test_nested_exits_match_native_drop_order_on_each_path(self):
        source = CORPUS / "nested-lexical-exits.dp"
        types, functions = drop_plan.parse(source.read_text(encoding="utf-8"))
        plan = drop_plan.Planner(types, drop_plan.Policy()).plan(functions["observe"])
        verifier = drop_plan.Verifier(types, explore_failure=False)
        self.assertEqual({}, verifier.run_all(plan))
        self.assertCountEqual([[(0, 2)], [(1, 2)]], [choices for choices, _ in verifier.traces])

        lines = source.with_suffix(".stdout").read_text(encoding="utf-8").splitlines()
        early = lines.index("early")
        native = {"fallthrough": lines[:early], "early": lines[early:]}
        for choices, actions in verifier.traces:
            path_name = "early" if choices == [(0, 2)] else "fallthrough"
            with self.subTest(path=path_name):
                suffix = ":drop(Resource)"
                self.assertTrue(all(action.endswith(suffix) for action in actions), actions)
                owners = [action.removesuffix(suffix) for action in actions]
                expected = [path_name, *owners]
                if path_name == "fallthrough":
                    # 两个内层声明先离域，函数根槽在 after-outer 之后离域。
                    expected = [path_name, *owners[:2], "after-inner",
                                *owners[2:-1], "after-outer", *owners[-1:]]
                self.assertEqual(expected, native[path_name])

    def test_native_observation_includes_the_drop_before_entering_the_next_iteration(self):
        self.assertEqual(
            "exit use 1 drop 1 exit use 1 drop 1 use 2 drop 2 exit".split(),
            expected_native_trace(),
        )


def compare_native(compiler):
    """用固定二进制执行独立 .ko，在临时目录对照原生 stdout 的每一行。"""
    compiler = compiler.resolve(strict=True)
    digest = sha256(compiler)
    print(f"kovenc SHA-256 {digest}", flush=True)
    source = CORPUS / "loop-resource-transfer.ko"
    with tempfile.TemporaryDirectory() as directory:
        shutil.copyfile(source, Path(directory) / source.name)
        result = subprocess.run([str(compiler), "run", source.name], cwd=directory,
                                capture_output=True, text=True, timeout=60)
    if result.returncode:
        raise SystemExit(f"kovenc run 退出 {result.returncode}\n{result.stdout}{result.stderr}")
    expected = expected_native_trace()
    if result.stdout.splitlines() != expected:
        raise SystemExit(f"轨迹不符，预期 {expected!r}，实际 {result.stdout!r}")
    print(f"循环 0/1/2 轮共 {len(expected)} 行轨迹一致")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=compare_native.__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    compare_native(parser.parse_args().compiler)
