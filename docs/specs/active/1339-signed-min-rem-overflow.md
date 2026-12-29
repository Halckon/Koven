# SPEC-1339：有符号整数 `MIN_VALUE.checkedRem(-1)` 与 `%` 溢出语义对齐

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收有符号整数取余溢出语义统一时 · **唯一真源**：本实施范围与验收，Guide 文本同步在 E5 Round 3 合入后统一推进

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1339` |
| 所属 Phase | Phase 4（SSA / Refine / LLVM 代码生成与原生验收） |
| 语言规范 | 基线 `origin/main` `a7bb50f6a`、Guide v0.103；按 2026-12-28 E5 Round 4 用户裁决统一有符号 `MIN_VALUE % -1` 与 `MIN_VALUE.checkedRem(-1)` 为溢出语义（本分支不递增 Guide 版本号，避免与 E5 Round 3 PR 的 v0.104 冲突） |
| 批准依据 | 2026-12-28 用户批准 E5 Round 4 待裁项建议（`MIN % -1` 与 `checkedRem(-1)` 统一按溢出处理） |
| 前置 Spec | [SPEC-0819](../../archive/specs/0819-checked-integer-arithmetic.md)（五个 checked 整数运算）；[SPEC-0341](0341-shared-lowering-core.md)（统一管线） |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 无 |
| 影响范围 | `lang-codegen` SSA / Refine / LLVM `CheckedArithmeticOperator` 与 `lang-cli` 原生测试 |
| 语言语义变更 | 是（有符号整数 `MIN_VALUE.checkedRem(-1)` 由返回 `0` 统一为返回 `null`，与 `%` 溢出 abort 对齐） |

## Goal

将有符号整数（`Byte`、`Short`、`Int`、`Long`）的 `MIN_VALUE.checkedRem(-1)` 与普通取余 `MIN_VALUE % -1` 统一为溢出语义：普通 `%` 继续触发溢出中止，`checkedRem(-1)` 返回 `null`，移除不再使用的 `CheckedArithmeticOperator::RemainderOrNull` 变体。

## 1. 背景与决策

此前 `checkedRem` 对有符号 `MIN_VALUE.checkedRem(-1)` 特殊返回 `0`，而普通 `%` 对 `MIN_VALUE % -1` 视为溢出中止，两者对同一输入给出不一致的溢出判定。2026-12-28 用户裁定统一为溢出语义：

- 有符号 `MIN_VALUE % -1` 保持溢出 abort；
- 有符号 `MIN_VALUE.checkedRem(-1)` 返回 `null`（与 `MIN_VALUE.checkedDiv(-1)` 一致）；
- 其余非零除数（包括所有无符号类型与非 `MIN_VALUE` 有符号输入）保持原有精确余数。

## 2. 实施范围

1. `lang-codegen`：移除 `CheckedArithmeticOperator::RemainderOrNull`，使 `checkedRem` 在 Refine、SSA 模型、校验器、LLVM 降级与文本格式化中统一复用 `CheckedArithmeticOperator::Remainder`（在 `divisor == 0 || (signed && dividend == MIN && divisor == -1)` 时返回 `null`）。
2. `lang-cli`：更新 `checked_integer_arithmetic.rs` 与 `nullable_elvis.rs` 中对有符号 `MIN_VALUE.checkedRem(-1)` 的断言为 `null` / 触发 Elvis 回退。

## 3. 验收标准

1. `lang-codegen` 单元测试（`checked` 相关）全部通过。
2. `lang-cli` 原生双入口（single / project）测试 `checked_integer_arithmetic` 与 `copyable_integer_elvis` 全部通过。
3. 格式、Clippy、文件行数与文档门禁通过。
