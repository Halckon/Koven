"""离线 .lk 整值构图，从语法树保留移动、分支、循环与 UTF-8 字节位置。

共享演算的解析规则。产物只具备结构校验资格，所有权、借用和析构仍需分析。
"""

from __future__ import annotations

from dataclasses import dataclass, field

from scripts.loan_kernel import checker, ir0_graph


@dataclass(frozen=True)
class BuildReport:
    graphs: dict[str, ir0_graph.OwnershipGraph]
    unsupported: dict[str, str]
    unavailable_analyses: tuple[str, ...] = field(init=False, default=("ownership", "loan", "drop"))


class _SourceParser(checker.Parser):
    def __init__(self, source: str):
        super().__init__(source)
        self.token_spans = []
        offset = 0
        # 与共享 tokenizer 使用相同的 token 规则和空白/注释过滤。
        for match in checker.TOKEN.finditer(source):
            token = match[0]
            end = offset + len(token.encode("utf-8"))
            if token[0] not in " \t\r\n" and not token.startswith("//"):
                self.token_spans.append(ir0_graph.Span(offset, end))
            offset = end
        self.statement_tokens: dict[int, tuple[int, int]] = {}
        self.expression_tokens: dict[int, tuple[int, int]] = {}
        self.condition_spans: dict[int, ir0_graph.Span] = {}
        self.block_ends: dict[int, ir0_graph.Span] = {}

    def stmt(self):
        start = self.i
        stmt = super().stmt()
        self.statement_tokens[id(stmt)] = (start, self.i)
        return stmt

    def expr(self):
        start = self.i
        expr = super().expr()
        self.expression_tokens[expr.site] = (start, self.i)
        return expr

    def star_condition(self):
        start = self.i - 1  # 包含共享 Parser 已消费的 if/while 关键字。
        super().star_condition()
        self.condition_spans[start] = self.span(start, self.i)

    def block(self):
        body, end_line = super().block()
        self.block_ends[id(body)] = self.span(self.i - 1, self.i)
        return body, end_line

    def condition_span(self, stmt: checker.Stmt) -> ir0_graph.Span:
        start, _ = self.statement_tokens[id(stmt)]
        return self.condition_spans[start]

    def span(self, start: int, end: int) -> ir0_graph.Span:
        return ir0_graph.Span(self.token_spans[start].start, self.token_spans[end - 1].end)


class _OutsideSlice(Exception):
    pass


def _move(
    expr: checker.Expr, parser: _SourceParser, visible: set[str],
) -> ir0_graph.GraphStmt:
    if expr.kind != "move" or expr.place.fields or expr.place.root not in visible:
        raise _OutsideSlice(f"第 {expr.line} 行：仅支持显式移动当前作用域内已声明的整值局部绑定")
    start, end = parser.expression_tokens[expr.site]
    return ir0_graph.GraphStmt("Move", parser.span(start, end), place=ir0_graph.Place(expr.place.root))


class _FunctionBuilder:
    def __init__(self, resource: checker.ClassDecl, parser: _SourceParser):
        self.resource = resource
        self.parser = parser
        self.locals: dict[str, ir0_graph.LocalDecl] = {}
        self.blocks: dict[str, ir0_graph.BasicBlock] = {}
        self.block_number = 0

    def _new_block(self) -> tuple[str, int]:
        self.block_number += 1
        return f"bb{self.block_number}", self.block_number

    def _finish(self, block: str, ops: list[ir0_graph.GraphStmt], terminator: ir0_graph.GraphTerminator) -> None:
        self.blocks[block] = ir0_graph.BasicBlock(block, tuple(ops), terminator)

    def _lower_scope(
        self, body: list[checker.Stmt], entry: tuple[str, int], visible: set[str],
        target: str, condition: ir0_graph.Span,
    ) -> None:
        block, scope = entry
        tail, ops, declared = self.lower(body, block, visible.copy(), scope)
        # 省略的 else 无源码块，空路径锚定分支条件。
        end = self.parser.block_ends.get(id(body), condition)
        ops.extend(ir0_graph.GraphStmt("StorageDead", end, local=name) for name in reversed(declared))
        self._finish(tail, ops, ir0_graph.GraphTerminator("Goto", end, target=target))

    def _lower_if(self, stmt: checker.Stmt, block: str, ops: list[ir0_graph.GraphStmt], visible: set[str]) -> str:
        then_entry, else_entry = self._new_block(), self._new_block()
        join, _ = self._new_block()
        condition = self.parser.condition_span(stmt)
        targets = (then_entry[0], else_entry[0])
        self._finish(block, ops, ir0_graph.GraphTerminator("Branch", condition, targets=targets))
        self._lower_scope(stmt.body, then_entry, visible, join, condition)
        self._lower_scope(stmt.orelse, else_entry, visible, join, condition)
        return join

    def _lower_while(self, stmt: checker.Stmt, block: str, ops: list[ir0_graph.GraphStmt], visible: set[str]) -> str:
        header, _ = self._new_block()
        body_entry = self._new_block()
        exit_block, _ = self._new_block()
        condition = self.parser.condition_span(stmt)
        # 回边只重查条件。循环前的初始化保留在独立基本块中。
        self._finish(block, ops, ir0_graph.GraphTerminator("Goto", condition, target=header))
        self._finish(header, [], ir0_graph.GraphTerminator("Branch", condition, targets=(body_entry[0], exit_block)))
        self._lower_scope(stmt.body, body_entry, visible, header, condition)
        return exit_block

    def lower(
        self, body: list[checker.Stmt], block: str, visible: set[str], scope: int,
    ) -> tuple[str, list[ir0_graph.GraphStmt], list[str]]:
        ops: list[ir0_graph.GraphStmt] = []
        declared: list[str] = []
        for stmt in body:
            if stmt.kind == "if":
                block, ops = self._lower_if(stmt, block, ops, visible), []
                continue
            if stmt.kind == "while":
                block, ops = self._lower_while(stmt, block, ops, visible), []
                continue
            if stmt.kind != "val":
                raise _OutsideSlice(f"第 {stmt.line} 行：仅支持 val 初始化、if (*) 和 while (*)，实际为 {stmt.kind}")
            if stmt.name in self.locals:
                raise _OutsideSlice(f"第 {stmt.line} 行：不支持重复声明局部绑定 {stmt.name}")

            span = self.parser.span(*self.parser.statement_tokens[id(stmt)])
            if scope:
                ops.append(ir0_graph.GraphStmt("StorageLive", span, local=stmt.name))
            expr = stmt.expr
            if expr.kind == "move":
                ops.append(_move(expr, self.parser, visible))
            elif not (expr.kind == "call" and expr.name == self.resource.name
                      and len(expr.args) == len(self.resource.fields) and all(arg.kind == "int" for arg in expr.args)):
                raise _OutsideSlice(f"第 {expr.line} 行：仅支持整值移动或以 Int 字面量构造同一资源类型")

            self.locals[stmt.name] = ir0_graph.LocalDecl(stmt.name, self.resource.name, scope=scope)
            visible.add(stmt.name)
            declared.append(stmt.name)
            ops.append(ir0_graph.GraphStmt("Init", span, place=ir0_graph.Place(stmt.name)))
        return block, ops, declared

    def build(self, fun: checker.Fun) -> ir0_graph.OwnershipGraph:
        visible: set[str] = set()
        tail, ops, _ = self.lower(fun.body, "entry", visible, scope=0)
        ops.append(_move(fun.ret, self.parser, visible))
        start, end = self.parser.expression_tokens[fun.ret.site]
        # Parser 在调用 ret 表达式解析前已经消费紧邻的 return token。
        self._finish(tail, ops, ir0_graph.GraphTerminator("Return", self.parser.span(start - 1, end)))
        return ir0_graph.OwnershipGraph(fun.name, "Ok", self.locals, "entry", self.blocks)


def _build_function(
    fun: checker.Fun, classes: dict[str, checker.ClassDecl], parser: _SourceParser,
) -> ir0_graph.OwnershipGraph:
    if (fun.params or fun.trusted or fun.deinit_of or fun.owner or fun.tparams or fun.suspend
            or fun.flows or fun.sources or fun.result[0] or fun.ret is None):
        raise _OutsideSlice("仅支持无参数、按值返回且有函数体的普通同步函数")

    resource = classes.get(fun.result[1])
    if resource is None or (
        resource.is_view or resource.deinit or resource.implements or resource.private or resource.cell
        or resource.local or resource.carrier or resource.empty
        or any(kind or ty != "Int" for kind, _, ty in resource.fields)
    ):
        raise _OutsideSlice("仅支持由 Int 字段组成的普通资源类")

    return _FunctionBuilder(resource, parser).build(fun)


def build_graphs(source: str) -> BuildReport:
    """生成支持的函数图，其余函数附原因；语法错误由共享 Parser 报告。"""
    parser = _SourceParser(source)
    classes, functions, _ = parser.program()
    graphs: dict[str, ir0_graph.OwnershipGraph] = {}
    unsupported: dict[str, str] = {}
    for name, fun in functions.items():
        try:
            graph = _build_function(fun, classes, parser)
        except _OutsideSlice as error:
            unsupported[name] = str(error)
            continue
        errors = ir0_graph.verify_structure(graph)
        if errors:
            raise ValueError(f"{name}: {', '.join(errors)}")
        graphs[name] = graph
    return BuildReport(graphs, unsupported)
