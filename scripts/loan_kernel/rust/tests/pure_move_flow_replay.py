"""从 #518 的六份 .lk 原图生成临时 Rust 测试。运行 python3 -m scripts.loan_kernel.rust.tests.pure_move_flow_replay。"""

import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from scripts.loan_kernel import checker, ir1_ownership, ir1_straight_line, kernel_differential as baseline


# 六份源码都先声明两个函数级局部；后续分支声明 moved，循环声明 fresh、moved。
SCOPED_COUNTS = {
    "move-to-local": 0, "use-after-move": 0,
    "move-other-owner-before-join": 1, "use-after-conditional-move": 1,
    "fresh-owner-on-loop-backedge": 2, "use-after-loop-backedge": 2,
}

PRIOR_LINES = {"use-after-move": 5, "use-after-conditional-move": 7, "use-after-loop-backedge": 8}

# 固定语料的正常返回路径，包含两条分支和执行两轮的回边。
RETURN_PATHS = {
    "move-to-local": [[0]],
    "move-other-owner-before-join": [[0, 1, 3], [0, 2, 3]],
    "fresh-owner-on-loop-backedge": [[0, 1, 3], [0, 1, 2, 1, 2, 1, 3]],
}

# 直接在 Rust 接收端检查每个实际局部和作用域事件，独立于下面的 Python 导出逻辑。
RUST_PRELUDE = """use lang_frontend_kernel::{Failure, cleanup::trace::Replay, input::*, ownership::{check_flow, unique_prior_move}};

fn check_fixture_shape(input: &Input, scoped_count: usize) {
    let local_count = 2 + scoped_count;
    assert_eq!(input.locals.len(), local_count);
    for (id, local) in input.locals.iter().enumerate() {
        assert_eq!(input.types[local.ty], TypeClass::PureMoveOnly, "local {id}");
        assert_eq!(local.scoped, id >= 2, "local {id}");
    }
    let storage: Vec<_> = input.blocks.iter().flat_map(|block| &block.statements)
        .filter_map(|stmt| match stmt.op {
            Op::StorageLive(id) => Some((id, true)),
            Op::StorageDead(id) => Some((id, false)),
            _ => None,
        }).collect();
    let expected: Vec<_> = (2..local_count).map(|id| (id, true))
        .chain((2..local_count).rev().map(|id| (id, false))).collect();
    assert_eq!(storage, expected);
}
"""


def span(source_span):
    return f"Span {{ start: {source_span.start}, end: {source_span.end} }}"


def rust_input(graph, source):
    if graph.borrow_return is not None:
        raise ValueError("borrow-return graph is outside this replay")
    model = checker.Checker(*checker.parse(source))
    resource, = {local.ty for local in graph.locals.values()}
    ty = model.cap_ty(resource)
    if (model.errors or resource not in model.classes or
            model.caps.requires(ty, "Copyable") is not checker.CAP.NEVER or
            model.caps.requires(ty, "EarlyDrop") != checker.CAP.ALWAYS):
        raise ValueError(f"{resource}: expected a non-Copyable, EarlyDrop class")

    locals_by_name = {name: i for i, name in enumerate(graph.locals)}
    blocks_by_name = {name: i for i, name in enumerate(graph.blocks)}
    locals_rust = []
    for local in graph.locals.values():
        if (not local.move_only or local.drop_policy != "Immediate" or local.mode != "Own" or
                local.is_temp or local.mutability not in ("Val", "Var")):
            raise ValueError(f"unsupported local: {local}")
        mutable = str(local.mutability == "Var").lower()
        scoped = str(bool(local.scope)).lower()
        locals_rust.append(f"Local {{ ty: 0, mutable: {mutable}, scoped: {scoped}, root: Root::Owned }}")

    blocks_rust = []
    for block in graph.blocks.values():
        statements = []
        for stmt in block.stmts:
            if any(place and place.projections for place in (stmt.place, stmt.destination)):
                raise ValueError(f"expected a whole local: {stmt}")
            if stmt.kind in ("StorageLive", "StorageDead"):
                op = f"Op::{stmt.kind}({locals_by_name[stmt.local]})"
            elif stmt.kind in ("Init", "Move"):
                op = f"Op::{stmt.kind}({locals_by_name[stmt.place.root]})"
            elif stmt.kind == "Transfer":
                origin = locals_by_name[stmt.place.root]
                destination = locals_by_name[stmt.destination.root]
                op = f"Op::Transfer {{ from: {origin}, to: {destination} }}"
            else:
                raise ValueError(f"unsupported operation: {stmt}")
            statements.append(f"Statement {{ op: {op}, span: {span(stmt.span)} }}")
        term = block.terminator
        if term.kind not in ("Return", "Goto", "Branch") or term.return_place is not None:
            raise ValueError(f"unsupported terminator: {term}")
        targets = [str(blocks_by_name[name]) for name in term.successors()]
        edge = f"Edge::{term.kind}" + ("(" + ", ".join(targets) + ")" if targets else "")
        blocks_rust.append(f"Block {{ statements: vec![{', '.join(statements)}], "
                           f"edge: {edge}, span: {span(term.span)} }}")
    return (f"Input {{ source_len: {len(source.encode('utf-8'))}, types: vec![TypeClass::PureMoveOnly], "
            f"locals: vec![{', '.join(locals_rust)}], callees: vec![], entry: {blocks_by_name[graph.entry]}, "
            f"blocks: vec![{', '.join(blocks_rust)}] }}")


def case_test(name):
    path = baseline.CORPUS / f"{name}.lk"
    source = path.read_bytes().decode("utf-8")
    built = ir1_straight_line.build_graphs(source)
    if built.unsupported:
        raise ValueError(f"{name}: {built.unsupported}")
    graph, = built.graphs.values()
    result = ir1_ownership.analyze(graph)
    expected = "Ok(())"
    prior = "None"
    if name in baseline.REJECT_LINES:
        _, start, end = baseline.source_span(path, baseline.REJECT_LINES[name], b"move original")
        _, prior_start, prior_end = baseline.source_span(path, PRIOR_LINES[name], b"move original")
        prior = f"Some(Span {{ start: {prior_start}, end: {prior_end} }})"
        diagnostic, = result.diagnostics
        if (result.verdict, diagnostic.code, diagnostic.local, diagnostic.span.start, diagnostic.span.end,
                diagnostic.conflict_span) != ("reject", "MOVE_UNAVAILABLE", "original", start, end, None):
            raise AssertionError(f"{name}: {result}")
        index = list(graph.locals).index(diagnostic.local)
        expected = (f'Err(Failure::Reject {{ code: "MOVE_UNAVAILABLE", local: {index}, '
                    f'span: {span(diagnostic.span)}, conflict: None }})')
    elif result.verdict != "accept" or result.diagnostics:
        raise AssertionError(f"{name}: {result}")
    if name in baseline.REJECT_LINES:
        trace = f"    assert_eq!(Replay::new(&input).map(|_| ()), {expected});\n"
    else:
        trace = "    let replay = Replay::new(&input).unwrap();\n" + "".join(
            f"    assert_eq!(replay.replay(&{path}), Ok(vec![]));\n" for path in RETURN_PATHS[name])
    return (f"#[test]\nfn {name.replace('-', '_')}() {{\n"
            f"    let input = {rust_input(graph, source)};\n"
            f"    check_fixture_shape(&input, {SCOPED_COUNTS[name]});\n"
            f"    assert_eq!(unique_prior_move(&input), Ok({prior}));\n"
            f"{trace}"
            f"    assert_eq!(check_flow(input), {expected});\n}}\n")


def main():
    kernel = Path(__file__).resolve().parents[4] / "crates" / "lang-frontend-kernel"
    tests = "\n".join(case_test(name) for name in SCOPED_COUNTS)
    with TemporaryDirectory(prefix="koven-pure-move-") as directory:
        package = Path(directory)
        (package / "tests").mkdir()
        (package / "Cargo.toml").write_text(
            '[package]\nname = "pure-move-flow-replay"\nversion = "0.0.0"\nedition = "2024"\n'
            f'[dependencies]\nlang-frontend-kernel = {{ path = {json.dumps(str(kernel), ensure_ascii=False)} }}\n',
            encoding="utf-8")
        (package / "tests" / "flow.rs").write_text(RUST_PRELUDE + tests, encoding="utf-8")
        subprocess.run(["cargo", "test", "--offline", "--manifest-path", str(package / "Cargo.toml"),
                        "--test", "flow"], check=True)


if __name__ == "__main__":
    main()
