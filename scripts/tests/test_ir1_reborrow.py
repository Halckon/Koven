"""离线图上单层整值重借的权限和生命周期。"""

import argparse
from dataclasses import replace
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest

from scripts.loan_kernel import ir0_graph as G, ir1_ownership as own
from scripts.loan_kernel import ir1_projected_reborrow as projected, kernel_differential as diff


def _span(start):
    return G.Span(start, start + 1)


def _access(kind, start):
    return G.GraphStmt(kind, _span(start), place=G.Place("value"))


def _begin(loan, kind, start, *, parent=None, place=G.Place("value")):
    return G.GraphStmt("LoanBegin", _span(start), place=place, loan=loan, loan_kind=kind, parent_loan=parent)


def _end(loan, start):
    return G.GraphStmt("LoanEnd", _span(start), loan=loan)


def _block(name, *stmts, kind="Return", **edges):
    return G.BasicBlock(name, stmts, G.GraphTerminator(kind, _span(0), **edges))


def _graph(*blocks):
    locals_by_name = {name: G.LocalDecl(name, "Resource", mutability="Var") for name in ("value", "other")}
    return G.OwnershipGraph("example", "Ok", locals_by_name, "entry", {block.block_id: block for block in blocks})


class Ir1ReborrowTests(unittest.TestCase):
    def test_each_child_can_release_its_rights_to_the_parent_at_call_return(self):
        setup = _block("entry", _access("Init", 1), _begin("parent", "Exclusive", 3),
                       _begin("first", "Exclusive", 5, parent="parent"), kind="Call", normal_bb="first_return")
        next_call = _block("first_return", _end("first", 7), _begin("second", "Shared", 9, parent="parent"),
                           kind="Call", normal_bb="second_return")
        for end_parent in (True, False):
            with self.subTest(end_parent=end_parent):
                tail = ((_end("parent", 12), _access("Move", 14)) if end_parent else
                        (_access("Move", 14), _end("parent", 16)))
                finish = _block("second_return", _end("second", 11), *tail)
                result = own.analyze(_graph(setup, next_call, finish))
                if end_parent:
                    self.assertEqual("accept", result.verdict)
                    self.assertFalse(result.diagnostics)
                else:
                    self.assertEqual("reject", result.verdict)
                    self.assertEqual((own.OwnershipDiagnostic("LOAN_CONFLICT", "value", _span(14), _span(3)),),
                                     result.diagnostics)

    def test_reborrow_skips_only_the_granting_parent_and_preserves_sibling_conflicts(self):
        for first, second, expected in (
            ("Shared", "Shared", "accept"),
            ("Shared", "Exclusive", "reject"),
            ("Exclusive", "Shared", "reject"),
            ("Exclusive", "Exclusive", "reject"),
        ):
            with self.subTest(first=first, second=second):
                graph = _graph(_block(
                    "entry", _access("Init", 1), _begin("parent", "Exclusive", 3),
                    _begin("left", first, 5, parent="parent"), _begin("right", second, 7, parent="parent"),
                    _end("right", 9), _end("left", 11), _end("parent", 13),
                ))
                result = own.analyze(graph)
                self.assertEqual(expected, result.verdict)
                diagnostics = ((own.OwnershipDiagnostic("LOAN_CONFLICT", "value", _span(7), _span(5)),)
                               if expected == "reject" else ())
                self.assertEqual(diagnostics, result.diagnostics)

    def test_a_parent_must_be_active_on_every_predecessor(self):
        graph = _graph(
            _block("entry", _access("Init", 1), kind="Branch", targets=("left", "right")),
            _block("left", _begin("parent", "Exclusive", 3), kind="Goto", target="join"),
            _block("right", kind="Goto", target="join"),
            _block("join", _begin("child", "Shared", 5, parent="parent"), _end("child", 7), _end("parent", 9)),
        )
        result = own.analyze(graph)
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn("父借用", result.detail)
        self.assertIn("LoanBegin", result.detail)
        self.assertFalse(result.diagnostics)

    def test_shared_parent_outlives_its_child_until_explicitly_ended(self):
        for end_parent in (True, False):
            with self.subTest(end_parent=end_parent):
                tail = ((_end("parent", 9), _access("Move", 11)) if end_parent else
                        (_access("Move", 11), _end("parent", 13)))
                graph = _graph(
                    _block("entry", _access("Init", 1), _begin("parent", "Shared", 3),
                           _begin("child", "Shared", 5, parent="parent"), kind="Call", normal_bb="after"),
                    _block("after", _end("child", 7), *tail),
                )
                result = own.analyze(graph)
                self.assertEqual("accept" if end_parent else "reject", result.verdict)
                diagnostics = () if end_parent else (own.OwnershipDiagnostic(
                    "LOAN_CONFLICT", "value", _span(11), _span(3),
                ),)
                self.assertEqual(diagnostics, result.diagnostics)

    def test_shared_parent_cannot_grant_exclusive_access_even_to_a_mutable_owner(self):
        for sibling in (False, True):
            with self.subTest(sibling=sibling):
                begin = (_begin("sibling", "Shared", 5, parent="parent"),) if sibling else ()
                end = (_end("sibling", 11),) if sibling else ()
                graph = _graph(_block(
                    "entry", _access("Init", 1), _begin("parent", "Shared", 3), *begin,
                    _begin("child", "Exclusive", 7, parent="parent"), _end("child", 9), *end, _end("parent", 13),
                ))
                result = own.analyze(graph)
                self.assertEqual("reject", result.verdict)
                self.assertEqual((own.OwnershipDiagnostic("LOAN_IMMUTABLE", "value", _span(7)),),
                                 result.diagnostics)

    def test_parent_cannot_end_when_a_child_may_still_be_active(self):
        for parent, child in (("Exclusive", "Shared"), ("Shared", "Shared"), ("Shared", "Exclusive")):
            with self.subTest(parent=parent, child=child):
                graph = _graph(
                    _block("entry", _access("Init", 1), _begin("parent", parent, 3),
                           kind="Branch", targets=("left", "right")),
                    _block("left", _begin("child", child, 5, parent="parent"), kind="Goto", target="join"),
                    _block("right", kind="Goto", target="join"),
                    _block("join", _end("parent", 9)),
                )
                result = own.analyze(graph)
                self.assertEqual("invalid-graph", result.verdict)
                self.assertIn("LoanEnd", result.detail)
                self.assertIn("child", result.detail)
                self.assertFalse(result.diagnostics)

    def test_missing_parent_ended_parent_and_wrong_root_are_graph_errors(self):
        init = _access("Init", 1)
        parent = _begin("parent", "Exclusive", 3)
        child = _begin("child", "Shared", 7, parent="parent")
        for ops, detail in (
            ((init, child, _end("child", 9)), "STRUCT_LOAN"),
            ((init, parent, _end("parent", 5), child, _end("child", 9)), "父借用"),
            ((init, _begin("parent", "Shared", 3), _end("parent", 5),
              _begin("child", "Exclusive", 7, parent="parent"), _end("child", 9)), "父借用"),
            ((init, parent, _begin("child", "Shared", 7, parent="parent", place=G.Place("other"))), "同根"),
            ((init, _begin("parent", "Shared", 3),
              _begin("child", "Exclusive", 7, parent="parent", place=G.Place("other"))), "同根"),
        ):
            with self.subTest(detail=detail):
                result = own.analyze(_graph(_block("entry", *ops)))
                self.assertEqual("invalid-graph", result.verdict)
                self.assertIn(detail, result.detail)
                self.assertFalse(result.diagnostics)

    def test_reborrowed_fields_require_disjoint_storage_and_writable_authority(self):
        for parent, right, access, same, expect in (
            ("Exclusive", "Var", "Exclusive", False, "accept"),
            ("Exclusive", "Var", "Exclusive", True, "LOAN_CONFLICT"),
            ("Shared", "Var", "Exclusive", False, "LOAN_IMMUTABLE"),
            ("Exclusive", "Val", "Exclusive", False, "LOAN_IMMUTABLE"),
            ("Shared", "Val", "Shared", True, "accept"),
        ):
            with self.subTest(parent=parent, right=right, access=access, same=same):
                first = G.Place("value", ("left",))
                second = first if same else G.Place("value", ("right",))
                graph = _graph(
                    _block("entry", _access("Init", 1), _begin("parent", parent, 3),
                           _begin("first", "Shared", 5, parent="parent", place=first),
                           _begin("second", access, 7, parent="parent", place=second), kind="Call", normal_bb="ret"),
                    _block("ret", _end("second", 9), _end("first", 11), _end("parent", 13), _access("Move", 15)))
                graph = replace(graph, ordinary_fields={"Resource": {"left": "Var", "right": right}})
                result = own.analyze(graph)
                self.assertEqual("accept" if expect == "accept" else "reject", result.verdict)
                self.assertEqual(() if expect == "accept" else (own.OwnershipDiagnostic(
                    expect, "value", _span(7), _span(5) if expect == "LOAN_CONFLICT" else None),), result.diagnostics)

    def test_owned_field_write_uses_the_field_declaration_for_both_binding_kinds(self):
        field = G.Place("value", ("target",))
        for binding in ("Val", "Var"):
            for declaration in ("Val", "Var"):
                with self.subTest(binding=binding, declaration=declaration):
                    graph = _graph(
                        _block("entry", _access("Init", 1), _begin("write", "Exclusive", 3, place=field),
                               kind="Call", normal_bb="ret"),
                        _block("ret", _end("write", 5), _access("Move", 7)),
                    )
                    local = replace(graph.locals["value"], mutability=binding)
                    graph = replace(graph, locals={"value": local}, ordinary_fields={"Resource": {"target": declaration}})
                    expected = (own.OwnershipResult("accept") if declaration == "Var" else own.OwnershipResult(
                        "reject", (own.OwnershipDiagnostic("LOAN_IMMUTABLE", "value", _span(3)),)))
                    self.assertEqual(expected, own.analyze(graph))

    def test_owned_field_call_detects_overlaps_in_argument_order(self):
        fields = {"Resource": {"left": "Var", "right": "Var"}}
        for first, second in (("Shared", "Exclusive"), ("Exclusive", "Shared")):
            for path in (("right",), ("left",), ()):
                with self.subTest(first=first, second=second, path=path):
                    # 整值与字段的前缀重叠要从两个实参方向核验，独占实参始终是字段。
                    target = G.Place("value", ("left",))
                    other = G.Place("value", path)
                    a, b = (other, target) if first == "Shared" else (target, other)
                    graph = _graph(
                        _block("entry", _access("Init", 1), _begin("first", first, 3, place=a),
                               _begin("second", second, 5, place=b), kind="Call", normal_bb="ret"),
                        _block("ret", _end("second", 7), _end("first", 9), _access("Move", 11)),
                    )
                    expected = (own.OwnershipResult("accept") if path == ("right",) else own.OwnershipResult(
                        "reject", (own.OwnershipDiagnostic("LOAN_CONFLICT", "value", _span(5), _span(3)),)))
                    self.assertEqual(expected, own.analyze(replace(graph, ordinary_fields=fields)))

    def test_owned_field_loan_requires_an_available_owner_and_blocks_whole_owner_moves(self):
        write = _begin("write", "Exclusive", 5, place=G.Place("value", ("target",)))
        for statements, diagnostic in (
            ((_access("Move", 3), write, _end("write", 9)),
             own.OwnershipDiagnostic("LOAN_UNAVAILABLE", "value", _span(5))),
            ((write, _access("Move", 7), _end("write", 9)),
             own.OwnershipDiagnostic("LOAN_CONFLICT", "value", _span(7), _span(5))),
        ):
            with self.subTest(diagnostic=diagnostic):
                graph = _graph(_block("entry", _access("Init", 1), *statements))
                graph = replace(graph, ordinary_fields={"Resource": {"target": "Var"}})
                self.assertEqual(own.OwnershipResult("reject", (diagnostic,)), own.analyze(graph))

    def test_parentless_field_write_requires_a_stable_owned_class_and_a_resolved_field(self):
        owner = G.LocalDecl("value", "Resource", mutability="Var")
        declared = {"Resource": {"target": "Var"}}
        field = ("target",)
        for local, fields, path, kind in (
            (owner, {}, field, "Exclusive"),
            (owner, {"Other": {"target": "Var"}}, field, "Exclusive"),
            (owner, declared, ("unknown",), "Exclusive"),
            (replace(owner, mode="Borrow"), declared, field, "Exclusive"),
            (replace(owner, mode="Inout"), declared, field, "Exclusive"),
            (replace(owner, is_temp=True), declared, field, "Exclusive"),
            (replace(owner, move_only=False), declared, field, "Exclusive"),
            (owner, declared, ("target", "nested"), "Exclusive"),
            (owner, declared, field, "Reserved"),
        ):
            with self.subTest(local=local, fields=fields, path=path, kind=kind):
                graph = _graph(_block("entry", _access("Init", 1),
                                      _begin("write", kind, 3, place=G.Place("value", path)), _end("write", 5)))
                result = own.analyze(replace(graph, locals={"value": local}, ordinary_fields=fields))
                self.assertEqual("unsupported", result.verdict)
                self.assertFalse(result.diagnostics)

    def test_direct_field_write_requires_both_slot_identity_and_binding_name(self):
        for slot, name in (("", "held"), ("slot", ""), ("slot", "id²")):
            with self.subTest(slot=slot, name=name):
                init = G.GraphStmt("Init", _span(1), place=G.Place(slot))
                write = _begin("write", "Exclusive", 3, place=G.Place(slot, ("right",)))
                graph = _graph(_block("entry", init, write, _end("write", 5)))
                graph = replace(graph, locals={slot: G.LocalDecl(name, "Holder")},
                                ordinary_fields={"Holder": {"right": "Var"}})
                self.assertEqual("accept" if slot and name else "invalid-graph", own.analyze(graph).verdict)

    def test_projected_fixture_graphs_preserve_the_original_diagnostic_offsets(self):
        for name, diagnostic in (
            ("distinct-fields", None),
            ("same-field", own.OwnershipDiagnostic("LOAN_CONFLICT", "held", G.Span(183, 184), G.Span(172, 181))),
            ("shared-parent", own.OwnershipDiagnostic("LOAN_IMMUTABLE", "held", G.Span(184, 185))),
            ("val-field", own.OwnershipDiagnostic("LOAN_IMMUTABLE", "held", G.Span(183, 184))),
        ):
            with self.subTest(name=name):
                source = diff.CORPUS / f"projected-reborrow-{name}.ko"
                result = own.analyze(projected.build_fixture(source, projected.FIXTURES[name]))
                self.assertEqual(own.OwnershipResult("reject", (diagnostic,)) if diagnostic
                                 else own.OwnershipResult("accept"), result)

    def test_malformed_projection_cannot_hide_an_overlapping_field(self):
        for path in (["left"], (["left"],), ("",)):
            with self.subTest(path=path):
                graph = _graph(_block("entry", _access("Init", 1), _begin("parent", "Exclusive", 3),
                    _begin("first", "Shared", 5, parent="parent", place=G.Place("value", ("left",))),
                    _begin("second", "Exclusive", 7, parent="parent", place=G.Place("value", path))))
                result = own.analyze(replace(graph, ordinary_fields={"Resource": {"left": "Var"}}))
                self.assertEqual("invalid-graph", result.verdict)

    def test_projected_fixture_requires_a_class_receiver_and_both_parameter_modes(self):
        source = diff.CORPUS / "projected-reborrow-distinct-fields.ko"
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / source.name
            for old, new in (("class Holder", "value class Holder"), ("borrow seen:", "seen:"),
                             ("inout target:", "borrow target:")):
                with self.subTest(new=new), self.assertRaises(ValueError):
                    path.write_text(source.read_text().replace(old, new))
                    projected.build_fixture(path, projected.FIXTURES["distinct-fields"])

    def test_foreign_missing_or_nested_fields_cannot_supply_a_reborrow(self):
        for fields, path, expected in (
            ({"Other": {"id²": "Var"}}, ("id²",), "unsupported"),
            ({"Resource": {"other": "Var"}}, ("id²",), "unsupported"),
            ({"Resource": {"id²": "Var"}}, ("id²", "nested"), "unsupported"),
            ({"Resource": {"id²": "Var"}}, ("id²",), "accept"),
            ({"Resource": {"id²": "Unknown"}}, ("id²",), "invalid-graph"),
        ):
            with self.subTest(fields=fields, path=path):
                graph = _graph(_block("entry", _access("Init", 1), _begin("parent", "Exclusive", 3),
                    _begin("child", "Shared", 5, parent="parent", place=G.Place("value", path)),
                    _end("child", 7), _end("parent", 9)))
                self.assertEqual(expected, own.analyze(replace(graph, ordinary_fields=fields)).verdict)

    def test_multi_level_reserved_and_undeclared_field_reborrows_remain_outside_slice(self):
        init = _access("Init", 1)
        parent = _begin("parent", "Exclusive", 3)
        shared = _begin("parent", "Shared", 3)
        field = G.Place("value", ("field",))
        for loans in (
            (parent, _begin("child", "Exclusive", 5, parent="parent"), _begin("grandchild", "Shared", 7, parent="child")),
            (shared, _begin("child", "Shared", 5, parent="parent"), _begin("grandchild", "Shared", 7, parent="child")),
            (parent, _begin("child", "Shared", 5, parent="parent", place=field)),
            (_begin("parent", "Shared", 3, place=field), _begin("child", "Shared", 5, parent="parent")),
            (_begin("parent", "Reserved", 3), _begin("child", "Shared", 5, parent="parent")),
            (shared, _begin("child", "Reserved", 5, parent="parent")),
        ):
            with self.subTest(loans=loans):
                result = own.analyze(_graph(_block("entry", init, *loans)))
                self.assertEqual("unsupported", result.verdict)
                self.assertFalse(result.diagnostics)


def compare_native(compiler):
    """按已选父子权限构图，与固定编译器的真实调用和源码锚点对照。"""
    compiler = compiler.resolve(strict=True)
    source = diff.CORPUS / "shared-parent-reborrow.ko"
    shared = source.read_text(encoding="utf-8")
    calls = "    read(held)\n    read(held)"
    if shared.count(calls) != 1:
        raise ValueError("语料应包含连续两次只读重借")
    denied = shared.replace(calls, "    edit(&held)\n    read(held)")
    exclusive = denied.replace("relay(borrow held", "relay(inout held").replace("relay(item)", "relay(&item)")
    print(f"kovenc SHA-256 {diff.sha256(compiler)}", flush=True)
    for parent, child, text, output in (
        ("Shared", "Shared", shared, b"original\noriginal\ndone\noriginal\n"),
        ("Shared", "Exclusive", denied, None),
        ("Exclusive", "Exclusive", exclusive, b"original\nreplacement\ndone\nreplacement\n"),
    ):
        with TemporaryDirectory() as directory:
            path = Path(directory) / source.name
            path.write_text(text, encoding="utf-8")
            token = b"&" if child == "Exclusive" else b"held"
            prefix = b"edit(" if child == "Exclusive" else b"read("
            _, start, end = diff.source_span(path, 7, token, prefix)
            events = (_access("Init", 1), _begin("parent", parent, 3),
                      _begin("first", child, start, parent="parent"), _end("first", end),
                      _begin("second", "Shared", end + 1, parent="parent"), _end("second", end + 2),
                      _end("parent", end + 3))
            graph = own.analyze(_graph(_block("entry", *events)))
            verdict = diff.v1_check(compiler, path, ownership_codes=("L0134",))
            if output is None:
                expected = own.OwnershipDiagnostic("LOAN_IMMUTABLE", "value", G.Span(start, end))
                if graph.verdict != "reject" or graph.diagnostics != (expected,) or verdict["verdict"] != "REJECT":
                    raise AssertionError((graph, verdict))
                diagnostic, = verdict["diagnostics"]
                locations = [item["location"] for item in diagnostic["details"] if item["kind"] == "label"]
                anchors = [(6, b"held", b"borrow "), (5, b"inout value: Token", b"edit(")]
                if (not diff.matches_v1_location(diagnostic["primary"], path, 7, token, prefix)
                        or len(locations) != len(anchors)
                        or not all(any(diff.matches_v1_location(loc, path, *anchor) for loc in locations)
                                   for anchor in anchors)):
                    raise AssertionError(diagnostic)
            else:
                if graph.verdict != "accept" or verdict["verdict"] != "ACCEPT":
                    raise AssertionError((graph, verdict))
                ran = subprocess.run([str(compiler), "run", path.name], cwd=directory, capture_output=True, timeout=60)
                if (ran.returncode, ran.stdout, ran.stderr) != (0, output, b""):
                    raise AssertionError((ran.returncode, ran.stdout, ran.stderr))
            print(f"{parent} -> {child}: {verdict['verdict']}")


def compare_owned_field_writeback(compiler):
    """在静态接受后观测两个独立对象，读实参、兄弟字段和写回目标均须命中。"""
    compiler = compiler.resolve(strict=True)
    fixture = diff.CORPUS / "owned-field-writeback.ko"
    expected = b"left-one\nleft-one\nnew\nleft-two\nleft-two\nnew\n"
    with TemporaryDirectory() as directory:
        source = Path(directory) / fixture.name
        source.write_bytes(fixture.read_bytes())
        verdict = diff.v1_check(compiler, source)
        if verdict["verdict"] != "ACCEPT":
            raise AssertionError(verdict)
        ran = subprocess.run([str(compiler), "run", source.name], cwd=directory, capture_output=True, timeout=60)
        if (ran.returncode, ran.stdout, ran.stderr) != (0, expected, b""):
            raise AssertionError((ran.returncode, ran.stdout, ran.stderr))
    print(f"{fixture.name}: {expected!r}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=compare_native.__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    compiler = parser.parse_args().compiler
    compare_native(compiler)
    compare_owned_field_writeback(compiler)
