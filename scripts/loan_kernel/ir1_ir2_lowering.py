"""P0-1：将 .lk 检查器已生成的析构计划转成图并对照两套校验器。

非规范、不被编译器引用。对齐 docs/proposals/ir0-ownership-graph-draft.md §2 与之八 §2.5（IR1–IR3）：
- 将 checker.py 对受支持切片产出的显式析构程序（含 let/set/move/drop/if/loop/break/call/suspend 与失败清理清单）
  构图为标准 CFG 形态的 ir0_graph.OwnershipGraph；
- ir0_graph.verify_ir2_invariants 先校验图结构，再校验 IR2 不变量；
- 与 DP.Verifier 对照同一份析构计划的校验结果。独立所有权分析与 IR3 准入需要另外验证。
"""
from __future__ import annotations

from dataclasses import dataclass
import importlib.util
from os.path import commonpath
from pathlib import Path
import sys
from typing import Dict, List, Optional, Set, Tuple

ROOT = Path(__file__).resolve().parent


def _load_sibling(name: str):
    mod_name = f"loan_kernel_{name}"
    if mod_name in sys.modules:
        return sys.modules[mod_name]
    spec = importlib.util.spec_from_file_location(mod_name, ROOT / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules[mod_name] = module
    spec.loader.exec_module(module)
    return module


CHECKER = _load_sibling("checker")
IR0 = _load_sibling("ir0_graph")

UNSUPPORTED_PARTIAL_KINDS = frozenset({"open", "take", "replace", "this"})


def _has_unsupported_stmt(stmts) -> bool:
    for s in stmts:
        if s.kind in UNSUPPORTED_PARTIAL_KINDS:
            return True
        if _has_unsupported_stmt(s.body) or _has_unsupported_stmt(s.orelse):
            return True
    return False


def _collect_locals(types: Dict[str, object], stmts) -> Dict[str, IR0.LocalDecl]:
    locals_map: Dict[str, IR0.LocalDecl] = {}

    def walk(body) -> None:
        for s in body:
            if s.kind in ("let", "set") and s.var:
                ty_name = s.ty or "Unknown"
                tdecl = types.get(ty_name)
                policy = "LexicalRequired" if (tdecl is not None and getattr(tdecl, "deinit", False)) else "Immediate"
                locals_map.setdefault(
                    s.var,
                    IR0.LocalDecl(
                        name=s.var,
                        ty=ty_name,
                        move_only=True,
                        drop_policy=policy,
                        is_temp=s.var.startswith("#tmp"),
                    ),
                )
            walk(s.body)
            walk(s.orelse)

    walk(stmts)
    return locals_map


class _GraphBuilder:
    def __init__(self, fun_name: str, locals_map: Dict[str, IR0.LocalDecl]):
        self.fun_name = fun_name
        self.locals = locals_map
        self.blocks: Dict[str, IR0.BasicBlock] = {}
        self._counter = 0
        self.cur_id = self._new_id("bb_entry")
        self.cur_stmts: List[IR0.GraphStmt] = []

    def _new_id(self, prefix: str) -> str:
        self._counter += 1
        return f"{prefix}_{self._counter}"

    def _span(self, line: int) -> IR0.Span:
        start = max(0, int(line))
        return IR0.Span(start, start + 1)

    def _finish_block(self, term: IR0.GraphTerminator) -> None:
        self.blocks[self.cur_id] = IR0.BasicBlock(self.cur_id, tuple(self.cur_stmts), term)
        self.cur_stmts = []

    def _start_block(self, block_id: str) -> None:
        self.cur_id = block_id
        self.cur_stmts = []

    def _drop_stmt(self, var: str, line: int, if_owned: bool) -> List[IR0.GraphStmt]:
        decl = self.locals.get(var)
        policy = decl.drop_policy if decl is not None else "Immediate"
        span = self._span(line)
        flag = f"flag_{var}" if if_owned else None
        out = [
            IR0.GraphStmt(
                "Drop",
                span,
                "ImplicitDrop",
                place=IR0.Place(var),
                drop_policy=policy,
                drop_flag=flag,
            )
        ]
        if not if_owned:
            out.append(IR0.GraphStmt("SetFlag", span, "ImplicitDrop", drop_flag=f"flag_{var}", flag_value=False))
        return out

    def _emit_cleanup_block(self, cleanup: List[Tuple[str, bool]], line: int) -> str:
        fail_id = self._new_id("bb_fail")
        stmts: List[IR0.GraphStmt] = []
        for var, if_owned in cleanup:
            if var in self.locals:
                stmts.extend(self._drop_stmt(var, line, if_owned))
        self.blocks[fail_id] = IR0.BasicBlock(
            fail_id,
            tuple(stmts),
            IR0.GraphTerminator("Return", self._span(line), "ImplicitDrop"),
        )
        return fail_id

    def lower_seq(self, stmts, loop_exit: Optional[str] = None) -> bool:
        """返回序列末尾是否仍可达（False 表示已由 break 提前跳出）。"""
        for s in stmts:
            span = self._span(s.line)
            if s.kind == "let":
                if s.cleanup:
                    fail_id = self._emit_cleanup_block(s.cleanup, s.line)
                    cont_id = self._new_id("bb_let_ok")
                    self._finish_block(IR0.GraphTerminator("Call", span, "Direct", normal_bb=cont_id, failure_bb=fail_id))
                    self._start_block(cont_id)
                self.cur_stmts.append(IR0.GraphStmt("Init", span, "Direct", place=IR0.Place(s.var)))
                self.cur_stmts.append(
                    IR0.GraphStmt("SetFlag", span, "ImplicitDrop", drop_flag=f"flag_{s.var}", flag_value=True)
                )
            elif s.kind == "set":
                self.cur_stmts.append(IR0.GraphStmt("Init", span, "Direct", place=IR0.Place(s.var)))
                self.cur_stmts.append(
                    IR0.GraphStmt("SetFlag", span, "ImplicitDrop", drop_flag=f"flag_{s.var}", flag_value=True)
                )
            elif s.kind == "move":
                self.cur_stmts.append(IR0.GraphStmt("Move", span, "Direct", place=IR0.Place(s.var)))
                self.cur_stmts.append(
                    IR0.GraphStmt("SetFlag", span, "ImplicitDrop", drop_flag=f"flag_{s.var}", flag_value=False)
                )
            elif s.kind == "drop":
                self.cur_stmts.extend(self._drop_stmt(s.var, s.line, bool(s.if_owned)))
            elif s.kind == "use":
                # 借用/使用不改变所有权状态，不发射重复 Move
                continue
            elif s.kind in ("call", "suspend"):
                if s.kind == "suspend":
                    self.cur_stmts.append(IR0.GraphStmt("SuspendPoint", span, "Direct"))
                fail_id = self._emit_cleanup_block(s.cleanup, s.line)
                cont_id = self._new_id(f"bb_{s.kind}_ok")
                self._finish_block(IR0.GraphTerminator("Call", span, "Direct", normal_bb=cont_id, failure_bb=fail_id))
                self._start_block(cont_id)
            elif s.kind == "block":
                if not self.lower_seq(s.body, loop_exit=loop_exit):
                    return False
            elif s.kind == "break":
                assert loop_exit is not None
                self._finish_block(IR0.GraphTerminator("Goto", span, "Direct", target=loop_exit))
                return False
            elif s.kind == "if":
                then_id = self._new_id("bb_then")
                else_id = self._new_id("bb_else")
                join_id = self._new_id("bb_join")
                self._finish_block(IR0.GraphTerminator("Branch", span, "Direct", targets=(then_id, else_id)))

                self._start_block(then_id)
                then_live = self.lower_seq(s.body, loop_exit=loop_exit)
                if then_live:
                    self._finish_block(IR0.GraphTerminator("Goto", span, "Direct", target=join_id))

                self._start_block(else_id)
                else_live = self.lower_seq(s.orelse, loop_exit=loop_exit)
                if else_live:
                    self._finish_block(IR0.GraphTerminator("Goto", span, "Direct", target=join_id))

                if not then_live and not else_live:
                    return False
                self._start_block(join_id)
            elif s.kind == "loop":
                head_id = self._new_id("bb_loop_head")
                body_id = self._new_id("bb_loop_body")
                exit_id = self._new_id("bb_loop_exit")
                self._finish_block(IR0.GraphTerminator("Goto", span, "Direct", target=head_id))

                self._start_block(head_id)
                self._finish_block(IR0.GraphTerminator("Branch", span, "Direct", targets=(body_id, exit_id)))

                self._start_block(body_id)
                body_live = self.lower_seq(s.body, loop_exit=exit_id)
                if body_live:
                    self._finish_block(IR0.GraphTerminator("Goto", span, "Direct", target=head_id))

                self._start_block(exit_id)
        return True

    def build(self, stmts) -> IR0.OwnershipGraph:
        entry_id = self.cur_id
        if self.lower_seq(stmts):
            self._finish_block(IR0.GraphTerminator("Return", self._span(0), "Direct"))
        return IR0.OwnershipGraph(
            name=self.fun_name,
            status="Ok",
            locals=self.locals,
            entry=entry_id,
            blocks=self.blocks,
        )


def lower_lk_to_ownership_graphs(
    text: str,
    early_drop: bool = False,
) -> Tuple[Dict[str, IR0.OwnershipGraph], List[str]]:
    """将 .lk 源码中所有被接受且位于整值切片内的函数构图为 IR0 OwnershipGraph。

    返回 (graphs_by_fun, skipped_unsupported_funs)。
    """
    lowered: Dict[str, tuple] = {}
    CHECKER.check(text, early_drop=early_drop, lowered=lowered)
    return _graphs_from_lowered(lowered)


def _graphs_from_lowered(lowered: Dict[str, tuple]) -> Tuple[Dict[str, IR0.OwnershipGraph], List[str]]:
    graphs: Dict[str, IR0.OwnershipGraph] = {}
    skipped: List[str] = []
    for fun_name, (dp_types, program, accepted) in sorted(lowered.items()):
        if not accepted:
            continue
        if fun_name.startswith("deinit ") or _has_unsupported_stmt(program):
            skipped.append(fun_name)
            continue
        locals_map = _collect_locals(dp_types, program)
        graphs[fun_name] = _GraphBuilder(fun_name, locals_map).build(program)
    return graphs, skipped


@dataclass(frozen=True)
class CorpusDropComparison:
    """原始拒绝诊断逐字相同才记录为 matching_rejections；没有跨校验器的诊断映射。"""

    case_files: int
    lowered_functions: int
    filtered_functions: int
    unsupported_functions: int
    compared_functions: int
    accepted_by_both: int
    matching_rejections: Tuple[str, ...]
    unexplained: Tuple[str, ...]
    reference_drop_errors: Dict[str, Tuple[str, ...]]
    structure_errors: Dict[str, Tuple[str, ...]]
    graph_drop_errors: Dict[str, Tuple[str, ...]]


def run_corpus_shadow_diff(
    case_paths: List[Path],
    early_drop: bool = False,
) -> CorpusDropComparison:
    """对照同一旧析构计划的校验结果，分母从 checker 记录的函数产物开始。"""
    reference_outcomes: Dict[str, IR0.DiagnosticOutcome] = {}
    graph_outcomes: Dict[str, IR0.DiagnosticOutcome] = {}
    reference_drop_errors: Dict[str, Tuple[str, ...]] = {}
    structure_errors: Dict[str, Tuple[str, ...]] = {}
    graph_drop_errors: Dict[str, Tuple[str, ...]] = {}
    lowered_functions = 0
    filtered_functions = 0
    unsupported_functions = 0

    paths = sorted({path.resolve() for path in case_paths})
    case_root = Path(commonpath([path.parent for path in paths])) if paths else Path()
    for path in paths:
        text = path.read_text(encoding="utf-8")
        lowered: Dict[str, tuple] = {}
        CHECKER.check(text, early_drop=early_drop, lowered=lowered)
        graphs, skipped = _graphs_from_lowered(lowered)
        lowered_functions += len(lowered)
        filtered_functions += len(lowered) - len(graphs) - len(skipped)
        unsupported_functions += len(skipped)
        case_file = path.relative_to(case_root).as_posix()
        for fun_name, graph in sorted(graphs.items()):
            cid = f"{case_file}::{fun_name}"
            dp_types, program, _ = lowered[fun_name]
            dp_codes = tuple(sorted(CHECKER.DP.Verifier(dp_types).run_all(program)))
            graph_codes = tuple(IR0.verify_ir2_invariants(graph))
            reference_outcomes[cid] = IR0.DiagnosticOutcome(cid, accepted=not dp_codes, codes=dp_codes)
            graph_outcomes[cid] = IR0.DiagnosticOutcome(cid, accepted=not graph_codes, codes=graph_codes)
            if dp_codes:
                reference_drop_errors[cid] = dp_codes
            if graph_codes:
                if graph_codes[0].startswith("STRUCT_"):
                    structure_errors[cid] = graph_codes
                else:
                    graph_drop_errors[cid] = graph_codes

    diff = IR0.evaluate_shadow_diff(reference_outcomes, graph_outcomes)
    matching_rejections = tuple(
        cid for cid in reference_drop_errors if reference_outcomes[cid] == graph_outcomes[cid]
    )
    return CorpusDropComparison(
        case_files=len(paths),
        lowered_functions=lowered_functions,
        filtered_functions=filtered_functions,
        unsupported_functions=unsupported_functions,
        compared_functions=diff.total,
        accepted_by_both=diff.matched - len(matching_rejections),
        matching_rejections=matching_rejections,
        unexplained=diff.unexplained,
        reference_drop_errors=reference_drop_errors,
        structure_errors=structure_errors,
        graph_drop_errors=graph_drop_errors,
    )
