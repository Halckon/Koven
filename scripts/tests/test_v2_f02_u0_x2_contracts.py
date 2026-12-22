"""V2 F02 / U0 / U1 / X2 离线原型对抗边界与反例回归套件。

覆盖：
1. U0 AL8 后端属性映射（`u0_al8_backend_attrs`）：深层互递归藏匿 RawCell、共享句柄 own、
   直接传值 own、双重 nocapture 前置、残缺/畸形证据 fail-closed 拒绝；
2. U1 布局填充字节（MM7）、AL6 分配来历与配对释放（UB2/UB4/UB10/UB11）、FFI1/FFI3 C ABI 回调边界；
3. U0 内存模型（MM1–MM6）：Release-Acquire 同步 vs Relaxed/Volatile 无跨线程 happens-before 反例；
4. 路线 X（X1–X4 存在类型）与 E2/E3 显式错误转换：动态兼容、零堆分配、不可逃逸、载荷不可替换、
   容器不协变及 Cancelled 禁止转 Error。
"""
from __future__ import annotations

import unittest

from scripts.loan_kernel.existential_route_x_model import (
    ConcreteType,
    InterfaceDecl,
    MethodSig,
    check_container_coercion,
    check_dynamic_compatible,
    check_e2_error_conversion,
    check_escape_existential,
    check_overwrite_existential,
    pack_borrowed,
    pack_owned,
)
from scripts.loan_kernel.u0_al8_backend_attrs import (
    BodyEffects,
    InvalidAttributeEvidence,
    InvalidTypeEvidence,
    ParamSpec,
    TypeDef,
    audit_proposed_attrs,
    derive_backend_attrs,
)
from scripts.loan_kernel.u0_memory_model import (
    ExecutionGraph,
    MemEvent,
    check_volatile_reorder_allowed,
    detect_data_races,
)
from scripts.loan_kernel.u1_layout_ffi_model import (
    CAbiSig,
    CallbackSpec,
    FieldLayoutSpec,
    U1MemoryTable,
    check_ffi1_signature,
    check_ffi3_callback,
    check_mm7_read_range,
    compute_struct_layout,
)


class V2F02U0X2ContractsTest(unittest.TestCase):
    # ---- 1. U0 AL8 后端属性映射与残缺证据 fail-closed ----

    def test_al8_mutual_recursion_with_buried_raw_cell_forbids_readonly(self) -> None:
        types = {
            "NodeA": TypeDef("NodeA", fields=("NodeB",)),
            "NodeB": TypeDef("NodeB", fields=("NodeA", "CellLeaf")),
            "CellLeaf": TypeDef("CellLeaf", is_raw_cell=True),
        }
        p_borrow = ParamSpec("x", "borrow", "NodeA")
        attrs = derive_backend_attrs(p_borrow, types, BodyEffects())
        self.assertEqual(attrs, frozenset({"nonnull", "align", "nocapture"}))
        violations = audit_proposed_attrs(
            p_borrow, frozenset({"readonly", "noalias"}), types, BodyEffects()
        )
        self.assertTrue(any("AL8_FORBIDDEN_READONLY" in v for v in violations))
        self.assertTrue(any("AL8_FORBIDDEN_NOALIAS" in v for v in violations))

        # 同一类型作为 inout 参数仍可标 noalias，但不可标 readonly
        p_inout = ParamSpec("y", "inout", "NodeA")
        self.assertEqual(
            derive_backend_attrs(p_inout, types, BodyEffects()),
            frozenset({"noalias", "nonnull", "align", "nocapture"}),
        )

    def test_al8_shared_handle_and_direct_own_forbid_noalias(self) -> None:
        types = {
            "RcBox": TypeDef("RcBox", is_shared_handle=True),
            "UniqueBox": TypeDef("UniqueBox", is_shared_handle=False),
        }
        p_rc = ParamSpec("rc", "own", "RcBox", indirect_pointer=True)
        self.assertEqual(derive_backend_attrs(p_rc, types, BodyEffects()), frozenset({"nonnull", "align"}))
        self.assertTrue(
            any("AL8_FORBIDDEN_NOALIAS" in v for v in audit_proposed_attrs(p_rc, frozenset({"noalias"}), types, BodyEffects()))
        )

        p_direct = ParamSpec("v", "own", "UniqueBox", indirect_pointer=False)
        self.assertEqual(derive_backend_attrs(p_direct, types, BodyEffects()), frozenset())
        self.assertTrue(
            any("AL8_FORBIDDEN_NOALIAS" in v for v in audit_proposed_attrs(p_direct, frozenset({"noalias"}), types, BodyEffects()))
        )

        p_unique = ParamSpec("u", "own", "UniqueBox", indirect_pointer=True)
        self.assertEqual(
            derive_backend_attrs(p_unique, types, BodyEffects()),
            frozenset({"noalias", "nonnull", "align"}),
        )

    def test_al8_nocapture_requires_both_no_from_flows_and_clean_effects(self) -> None:
        types = {"Plain": TypeDef("Plain")}
        p_plain = ParamSpec("p", "borrow", "Plain", in_from_or_flows=False)
        for bad_eff in (
            BodyEffects(has_unsafe_address_escape=True),
            BodyEffects(calls_unverified_callee=True),
            BodyEffects(escaped_params=frozenset({"p"})),
        ):
            attrs = derive_backend_attrs(p_plain, types, bad_eff)
            self.assertNotIn("nocapture", attrs)
            self.assertTrue(
                any(
                    "AL8_FORBIDDEN_NOCAPTURE" in v
                    for v in audit_proposed_attrs(p_plain, frozenset({"nocapture"}), types, bad_eff)
                )
            )

        p_flows = ParamSpec("p", "borrow", "Plain", in_from_or_flows=True)
        self.assertNotIn("nocapture", derive_backend_attrs(p_flows, types, BodyEffects()))

    def test_al8_incomplete_or_malformed_evidence_fails_closed(self) -> None:
        # 即使前一个字段已经是 RawCell，后续缺失类型仍必须报 AL8_INVALID_TYPE
        types_broken = {
            "Mix": TypeDef("Mix", fields=("Cell", "Missing")),
            "Cell": TypeDef("Cell", is_raw_cell=True),
        }
        with self.assertRaises(InvalidTypeEvidence):
            derive_backend_attrs(ParamSpec("x", "borrow", "Mix"), types_broken, BodyEffects())

        # 留白参数名、非法模式、非 frozenset escaped_params 必须拒绝
        types_ok = {"Plain": TypeDef("Plain")}
        for bad_param in (
            ParamSpec(" x", "borrow", "Plain"),
            ParamSpec("x", "unknown_mode", "Plain"),
            ParamSpec("x", "borrow", "Plain", in_from_or_flows="false"),  # type: ignore[arg-type]
        ):
            with self.assertRaises(InvalidAttributeEvidence):
                derive_backend_attrs(bad_param, types_ok, BodyEffects())

        bad_effects = BodyEffects(escaped_params={"x"})  # type: ignore[arg-type]
        violations = audit_proposed_attrs(
            ParamSpec("x", "borrow", "Plain"), frozenset({"readonly"}), types_ok, bad_effects
        )
        self.assertEqual(len(violations), 1)
        self.assertIn("AL8_INVALID_EFFECTS", violations[0])

    # ---- 2. U1 布局填充（MM7）、AL6 分配来历与 FFI1/FFI3 边界 ----

    def test_u1_layout_padding_and_mm7_read_boundaries(self) -> None:
        # { u8@0, pad[1..4), u32@4, u8@8, pad[9..12) } -> size=12, align=4
        layout = compute_struct_layout(
            (
                FieldLayoutSpec("a", 1, 1),
                FieldLayoutSpec("b", 4, 4),
                FieldLayoutSpec("c", 1, 1),
            )
        )
        self.assertEqual(layout.size, 12)
        self.assertEqual(layout.align, 4)
        self.assertEqual(layout.padding_ranges, ((1, 4), (9, 12)))
        # 合法字段读取通过
        self.assertIsNone(check_mm7_read_range(layout, 0, 1))
        self.assertIsNone(check_mm7_read_range(layout, 4, 4))
        self.assertIsNone(check_mm7_read_range(layout, 8, 1))
        # 触碰内部/尾部填充字节报 UB5_PADDING_READ，越界报 UB10_OOB
        self.assertIn("UB5_PADDING_READ", check_mm7_read_range(layout, 0, 4) or "")
        self.assertIn("UB5_PADDING_READ", check_mm7_read_range(layout, 8, 4) or "")
        self.assertIn("UB10_OOB", check_mm7_read_range(layout, 12, 1) or "")

    def test_u1_alloc_provenance_dealloc_and_ffi_callbacks(self) -> None:
        mem = U1MemoryTable()
        p = mem.alloc(16, 8)
        self.assertIsNone(mem.check_deref(p.offset_by(8), 8, 8))
        self.assertIn("UB10_MISALIGNED", mem.check_deref(p.offset_by(4), 8, 8) or "")
        self.assertIn("UB10_OOB", mem.check_deref(p.offset_by(12), 8, 4) or "")
        self.assertIn("UB11_INTERIOR_DEALLOC", mem.dealloc(p.offset_by(8), 16, 8) or "")
        self.assertIn("UB11_LAYOUT_MISMATCH", mem.dealloc(p, 16, 4) or "")
        self.assertIsNone(mem.dealloc(p, 16, 8))
        self.assertIn("UB2_UAF", mem.check_deref(p, 8, 8) or "")
        self.assertIn("UB4_DOUBLE_FREE", mem.dealloc(p, 16, 8) or "")

        # FFI1 / FFI3
        sig_koven = CAbiSig("cb", ("ptr", "u64"), "i32", "C")
        sig_c_bad = CAbiSig("cb", ("ptr", "i64"), "i32", "C")
        self.assertIsNone(check_ffi1_signature(sig_koven, sig_koven))
        self.assertIn("UB9_FFI1_ABI_MISMATCH", check_ffi1_signature(sig_koven, sig_c_bad) or "")

        errs = check_ffi3_callback(CallbackSpec("on_event", "KovenNative", captures=("ctx",)))
        self.assertTrue(any("UB9_FFI3_CAPTURING_CLOSURE" in e for e in errs))
        self.assertTrue(any("UB9_FFI3_NON_C_ABI" in e for e in errs))
        self.assertEqual(check_ffi3_callback(CallbackSpec("on_event", "C")), [])

    # ---- 3. U0 内存模型（MM1–MM6）----

    def test_u0_memory_model_release_acquire_vs_relaxed_and_volatile(self) -> None:
        # Release -> Acquire 传递闭包保护普通非原子 payload：零竞争
        g_sync = ExecutionGraph(
            "rel_acq_ok",
            (
                MemEvent("w_data", "T1", 1, "write", "data"),
                MemEvent("w_flag", "T1", 2, "atomic_write", "flag", order="Release", value=1),
                MemEvent(
                    "r_flag",
                    "T2",
                    1,
                    "atomic_read",
                    "flag",
                    order="Acquire",
                    value=1,
                    reads_from="w_flag",
                ),
                MemEvent("r_data", "T2", 2, "read", "data"),
            ),
        )
        self.assertEqual(detect_data_races(g_sync), [])

        # Relaxed 不建立跨线程 happens-before：payload 构成 UB6 数据竞争
        g_relaxed = ExecutionGraph(
            "relaxed_race",
            (
                MemEvent("w_data", "T1", 1, "write", "data"),
                MemEvent("w_flag", "T1", 2, "atomic_write", "flag", order="Relaxed", value=1),
                MemEvent(
                    "r_flag",
                    "T2",
                    1,
                    "atomic_read",
                    "flag",
                    order="Relaxed",
                    value=1,
                    reads_from="w_flag",
                ),
                MemEvent("r_data", "T2", 2, "read", "data"),
            ),
        )
        self.assertEqual(detect_data_races(g_relaxed), [("r_data", "w_data")])

        # Volatile 同样不建立跨线程同步，且允许与普通访问重排，但两个 volatile 间禁止重排
        v1 = MemEvent("v1", "T1", 1, "volatile_write", "mmio", order="Volatile")
        v2 = MemEvent("v2", "T1", 2, "volatile_read", "mmio", order="Volatile")
        plain = MemEvent("p1", "T1", 3, "write", "buf")
        self.assertFalse(check_volatile_reorder_allowed(v1, v2))
        self.assertTrue(check_volatile_reorder_allowed(v1, plain))

    # ---- 4. 路线 X（X1–X4 存在类型）与 E2/E3 显式错误转换 ----

    def test_existential_x1_x2_x3_and_e2_error_conversion_contracts(self) -> None:
        bad_iface = InterfaceDecl(
            "Bad",
            (
                MethodSig("create", has_receiver=False),
                MethodSig("map", type_params=("U",)),
                MethodSig("eq", param_types=("Self",)),
                MethodSig("clone", return_type="Self"),
            ),
        )
        errs = check_dynamic_compatible(bad_iface)
        self.assertEqual(len(errs), 4)

        good_iface = InterfaceDecl("Logger", (MethodSig("log", receiver_mode="inout"),))
        inline_t = ConcreteType("StackLogger", "value_class", implements=frozenset({"Logger"}))
        class_t = ConcreteType("HeapLogger", "class", implements=frozenset({"Logger"}))

        # X2：栈上 value_class 借用打包零堆分配、不可逃逸、不可整体替换
        ex_borrow, errs_b = pack_borrowed(inline_t, good_iface, mode="inout")
        self.assertEqual(errs_b, [])
        assert ex_borrow is not None
        self.assertEqual(ex_borrow.extra_allocations, 0)
        self.assertIn("X2_BORROW_EXISTENTIAL_ESCAPE", check_escape_existential(ex_borrow) or "")
        self.assertIsNone(check_escape_existential(ex_borrow, has_from_contract=True))
        self.assertIn(
            "X2_PAYLOAD_OVERWRITE_FORBIDDEN",
            check_overwrite_existential(ex_borrow, ex_borrow) or "",
        )

        # X3：内联类型须显式 Box；普通 class 零额外分配且允许同接口替换
        ex_inline_x3, errs_x3 = pack_owned(inline_t, good_iface, stage="X3")
        self.assertIsNone(ex_inline_x3)
        self.assertTrue(any("X3_INLINE_REQUIRES_BOX" in e for e in errs_x3))

        ex_class_x3, errs_c = pack_owned(class_t, good_iface, stage="X3")
        self.assertEqual(errs_c, [])
        assert ex_class_x3 is not None
        self.assertEqual(ex_class_x3.extra_allocations, 0)
        self.assertIsNone(check_overwrite_existential(ex_class_x3, ex_class_x3))
        self.assertIn("X3_CONTAINER_INVARIANT", check_container_coercion("HeapLogger", "Logger") or "")

        # E2/E3：显式 Into 放行、隐式接口不放行、Cancelled 严禁转 Error
        cancel = ConcreteType("Cancelled", "enum_class", into_targets=frozenset({"AppError"}))
        self.assertIn("E2_FORBIDDEN_CANCEL_TO_ERR", check_e2_error_conversion(cancel, "AppError") or "")
        io_err = ConcreteType("IoError", "class", implements=frozenset({"Error"}), into_targets=frozenset({"AppError"}))
        self.assertIsNone(check_e2_error_conversion(io_err, "AppError"))
        self.assertIn("E2_MISSING_EXPLICIT_INTO", check_e2_error_conversion(io_err, "Error") or "")


if __name__ == "__main__":
    unittest.main()
