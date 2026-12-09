# SPEC-0885：二元运算中整数字面量随对侧定型

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护二元运算的整数字面量定型 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2 |
| 语言规范 | [Guide 03 相容、字面量与运算符](../../guide/03-types-generics.md#相容字面量与运算符) |
| 启用账本 | [v0.61](../../archive/migrations/v0.61-enablement.md) |
| 路线图 | S4 |

用户于 2026-12-06 裁定“对称采用对侧类型”：算术、比较与相等运算中，单侧整数字面量采用对侧
已定型的同族整数类型；`Byte + 1` 得 `Byte`（Koven 无混合算术，偏离 Kotlin 的 `Int`）。

## 实现

`checker/operators.rs::check_value_binary` 在运算符属于 `+ - * / % < > <= >= == !=` 且恰有一侧可适配整数
字面量（`contextual_integer_types` 非空，含负号与括号）时，先检查非字面量一侧，再以
`literals.rs::literal_operand_expected` 给出的同族整数作为字面量 expected type。字面量没有写入或
提前退出，改变检查次序不影响流事实；值域不足沿既有 L0090。后端不变：字面量已带对侧类型。

## 非目标

二元表达式整体的 expected type 传播（如 `val x: Long = 1 + 2`）；浮点与整数字面量混合；
位运算、移位与 Range；已定型变量之间的任何隐式转换；旧单文件 checker（E2 合并对象）。

## 验收

- Phase 4：`native_cli literal_operand` 2 项——Long/Short/UByte 左右对称的算术与比较双入口运行，
  `Byte + 300` 的 L0090、`UInt + 1` 与 `Double + 1` 的 L0085。实现前这些正例均为 L0085。
- 回归：frontend 全量（`--no-fail-fast`）0 失败；native_cli 313、project_cli 43、check_cli 15、kovenc 82、
  lang-lsp 全量通过；依赖 L0085 的 codegen `range_short_circuit_frontend_nothing_and_borrow_result_diagnostics`
  通过；workspace clippy/fmt、尺寸门禁、check_docs 通过。codegen lib 全量未重跑（本切片不改 codegen）。
