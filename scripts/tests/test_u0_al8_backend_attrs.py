"""U0 §3.3（AL8）参数模式到后端别名与捕获属性映射单元测试。"""
from __future__ import annotations

from dataclasses import replace
import importlib.util
from pathlib import Path
import sys
import unittest

PATH = Path(__file__).resolve().parents[1] / "loan_kernel" / "u0_al8_backend_attrs.py"
SPEC = importlib.util.spec_from_file_location("u0_al8_backend_attrs", PATH)
AL8 = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = AL8
SPEC.loader.exec_module(AL8)


class U0Al8BackendAttrsTests(unittest.TestCase):
    def setUp(self):
        self.types = {
            "Int": AL8.TypeDef("Int"),
            "RawCellInt": AL8.TypeDef("RawCellInt", is_raw_cell=True),
            "PlainBox": AL8.TypeDef("PlainBox", fields=("Int",)),
            "NestedCellBox": AL8.TypeDef("NestedCellBox", fields=("PlainBox", "RawCellInt")),
            "RecPlain": AL8.TypeDef("RecPlain", fields=("RecPlain", "Int")),
            "RecWithCell": AL8.TypeDef("RecWithCell", fields=("RecWithCell", "NestedCellBox")),
            "RcBox": AL8.TypeDef("RcBox", fields=("PlainBox",), is_shared_handle=True),
        }

    def test_borrow_plain_vs_recursive_rawcell(self):
        """AL8：不含 RawCell 的 borrow 可发 readonly+nocapture；递归含 RawCell（含环类型）严禁 readonly 与 noalias。"""
        safe = AL8.BodyEffects()
        p_plain = AL8.ParamSpec("x", "borrow", "RecPlain")
        self.assertEqual(
            frozenset({"readonly", "nonnull", "align", "nocapture"}),
            AL8.derive_backend_attrs(p_plain, self.types, safe),
        )

        p_cell = AL8.ParamSpec("c", "borrow", "RecWithCell")
        self.assertEqual(
            frozenset({"nonnull", "align", "nocapture"}),
            AL8.derive_backend_attrs(p_cell, self.types, safe),
        )
        errs = AL8.audit_proposed_attrs(p_cell, frozenset({"readonly", "noalias", "nonnull"}), self.types, safe)
        self.assertTrue(any("AL8_FORBIDDEN_READONLY" in e for e in errs))
        self.assertTrue(any("AL8_FORBIDDEN_NOALIAS" in e for e in errs))

    def test_incomplete_reachable_type_graph_rejects_all_inference(self):
        """AL8：缺证据不能推出不含 RawCell 或独占，命中环或 RawCell 后也须核对其余字段。"""
        bad_graphs = (
            (None, "Root"),
            ({}, "Root"),
            ({"Root": AL8.TypeDef("Root", ("Child",)),
              "Child": AL8.TypeDef("Child", ("Root", "Missing"))}, "Missing"),
            ({"Root": AL8.TypeDef("Root", ("Cell", "Missing")),
              "Cell": AL8.TypeDef("Cell", is_raw_cell=True)}, "Missing"),
            ({"Root": AL8.TypeDef("Root", ("Alias",)),
              "Alias": AL8.TypeDef("Other")}, "Alias"),
            ({"Root": AL8.TypeDef("Root", ("Missing",), is_raw_cell=True)}, "Missing"),
            ({"Root": AL8.TypeDef("Root", fields="")}, "Root"),
            ({"Root": AL8.TypeDef("Root", ("",)), "": AL8.TypeDef("")}, "无效类型名"),
            ({"Root": AL8.TypeDef("Root", is_shared_handle=None)}, "Root"),
            ({"Root": AL8.TypeDef("Root", is_raw_cell=None)}, "Root"),
        )
        for graph, bad_type in bad_graphs:
            for mode in ("borrow", "own", "inout"):
                with self.subTest(graph=graph, mode=mode):
                    p = AL8.ParamSpec("v", mode, "Root")
                    with self.assertRaisesRegex(ValueError, f"AL8_INVALID_TYPE.*{bad_type}"):
                        AL8.derive_backend_attrs(p, graph, AL8.BodyEffects())
                    errors = AL8.audit_proposed_attrs(
                        p, frozenset({"readonly", "noalias"}), graph, AL8.BodyEffects()
                    )
                    self.assertEqual(len(errors), 1)
                    self.assertRegex(errors[0], f"AL8_INVALID_TYPE.*{bad_type}")

    def test_mutual_recursion_only_requires_the_reachable_closure(self):
        """无关坏类型不阻止完整闭环，回边之后的 RawCell 仍能撤销 readonly。"""
        self.types.update({
            "A": AL8.TypeDef("A", ("B",)),
            "B": AL8.TypeDef("B", ("A", "Int")),
            "Unrelated": AL8.TypeDef("Unrelated", ("Missing",)),
        })
        p = AL8.ParamSpec("x", "borrow", "A")
        self.assertIn("readonly", AL8.derive_backend_attrs(p, self.types, AL8.BodyEffects()))
        self.types["B"] = AL8.TypeDef("B", ("A", "RawCellInt"))
        self.assertNotIn("readonly", AL8.derive_backend_attrs(p, self.types, AL8.BodyEffects()))

    def test_inout_keeps_noalias_even_with_rawcell(self):
        """AL8：inout 即使所指递归含 RawCell 仍独占访问，允许 noalias，禁止 readonly。"""
        safe = AL8.BodyEffects()
        p_inout = AL8.ParamSpec("m", "inout", "NestedCellBox")
        self.assertEqual(
            frozenset({"noalias", "nonnull", "align", "nocapture"}),
            AL8.derive_backend_attrs(p_inout, self.types, safe),
        )
        errs = AL8.audit_proposed_attrs(p_inout, frozenset({"readonly", "noalias"}), self.types, safe)
        self.assertTrue(any("AL8_FORBIDDEN_ATTR" in e for e in errs))

    def test_own_unique_vs_shared_handle_rc(self):
        """AL8：唯一 owner 的 own 间接指针允许 noalias；Rc/Arc 共享句柄严禁对底层载荷标 noalias。"""
        safe = AL8.BodyEffects()
        p_unique = AL8.ParamSpec("b", "own", "PlainBox", indirect_pointer=True)
        self.assertEqual(
            frozenset({"noalias", "nonnull", "align"}),
            AL8.derive_backend_attrs(p_unique, self.types, safe),
        )
        p_rc = AL8.ParamSpec("r", "own", "RcBox", indirect_pointer=True)
        self.assertEqual(
            frozenset({"nonnull", "align"}),
            AL8.derive_backend_attrs(p_rc, self.types, safe),
        )
        errs = AL8.audit_proposed_attrs(p_rc, frozenset({"noalias", "nonnull"}), self.types, safe)
        self.assertTrue(any("AL8_FORBIDDEN_NOALIAS" in e for e in errs))

    def test_malformed_flags_and_capture_identities_cannot_grant_attributes(self):
        """字符串 false 不能证明间接交付，缺失的来源和逃逸摘要也不能证明 nocapture。"""
        p = AL8.ParamSpec("x", "borrow", "PlainBox")
        safe = AL8.BodyEffects()
        bad_params = (
            None, replace(p, name=""), replace(p, name="  "), replace(p, name=None),
            replace(p, name=" x"), replace(p, mode="unknown"),
            replace(p, mode="own", indirect_pointer="false"),
            replace(p, indirect_pointer=1), replace(p, in_from_or_flows=None),
            replace(p, in_from_or_flows=0),
        )
        bad_effects = (
            None, replace(safe, calls_unverified_callee=None),
            replace(safe, has_unsafe_address_escape=0),
            replace(safe, escaped_params=None), replace(safe, escaped_params="other"),
            replace(safe, escaped_params=set()), replace(safe, escaped_params=frozenset({None})),
            replace(safe, escaped_params=frozenset({"x", ""})),
            replace(safe, escaped_params=frozenset({"x "})),
        )
        cases = [(bad, safe, "AL8_INVALID_PARAM") for bad in bad_params]
        cases.extend((p, bad, "AL8_INVALID_EFFECTS") for bad in bad_effects)
        cases.append((replace(p, ty_name=""), safe, "AL8_INVALID_TYPE"))
        for param, effects, code in cases:
            with self.subTest(param=param, effects=effects):
                with self.assertRaisesRegex(ValueError, code) as error:
                    AL8.derive_backend_attrs(param, self.types, effects)
                with self.assertRaisesRegex(ValueError, code):
                    AL8.is_nocapture_proven(param, effects)
                proposed = frozenset({"nocapture", "noalias"})
                self.assertEqual(
                    AL8.audit_proposed_attrs(param, proposed, self.types, effects),
                    [str(error.exception)],
                )

    def test_direct_owner_and_unrelated_escape_keep_their_roles(self):
        direct = AL8.ParamSpec("x", "own", "PlainBox", indirect_pointer=False)
        effects = AL8.BodyEffects(escaped_params=frozenset({"other"}))
        self.assertEqual(AL8.derive_backend_attrs(direct, self.types, effects), frozenset())
        errors = AL8.audit_proposed_attrs(direct, frozenset({"noalias"}), self.types, effects)
        self.assertRegex(errors[0], "AL8_FORBIDDEN_NOALIAS.*直接传值")
        borrowed = AL8.ParamSpec("x", "borrow", "PlainBox")
        self.assertIn("nocapture", AL8.derive_backend_attrs(borrowed, self.types, effects))

    def test_nocapture_requires_both_no_from_flows_and_capture_proof(self):
        """AL8：缺少 from/flows 单独不足以发 nocapture；from/flows、unsafe 地址逃逸或未证实被调方均禁止 nocapture。"""
        p_from = AL8.ParamSpec("x", "borrow", "PlainBox", in_from_or_flows=True)
        self.assertNotIn("nocapture", AL8.derive_backend_attrs(p_from, self.types, AL8.BodyEffects()))

        p_plain = AL8.ParamSpec("x", "borrow", "PlainBox", in_from_or_flows=False)
        for bad_effects in (
            AL8.BodyEffects(has_unsafe_address_escape=True),
            AL8.BodyEffects(calls_unverified_callee=True),
            AL8.BodyEffects(escaped_params=frozenset({"x"})),
        ):
            with self.subTest(effects=bad_effects):
                self.assertNotIn("nocapture", AL8.derive_backend_attrs(p_plain, self.types, bad_effects))
                errs = AL8.audit_proposed_attrs(
                    p_plain, frozenset({"readonly", "nonnull", "align", "nocapture"}), self.types, bad_effects
                )
                self.assertTrue(any("AL8_FORBIDDEN_NOCAPTURE" in e for e in errs))


if __name__ == "__main__":
    unittest.main()
