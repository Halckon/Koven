# SPEC-0883：Char 码点

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `c.code`、`Char(code)` 与 `toCharOrNull` · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4 |
| 语言规范 | [Guide 04 整数 Range 与显式整数转换](../../guide/04-expressions-operators.md#整数-range-与显式整数转换) |
| 启用账本 | [v0.60](../../archive/migrations/v0.60-enablement.md) |
| 路线图 | L3b |

用户于 2026-12-06 裁定：拼写对齐 Kotlin（`c.code`、`Char(code)`），`Char(code)` 对代理区与越界 Abort，
可空版本为 `code.toCharOrNull()`；E3 Refine 子集准入与 LLVM lowering 的扩展沿用 SPEC-0882 的授权。

## 实现

- 前端：新增 `checker/char_code.rs`，`c.code`（成员访问钩子）与 `Char(code)`（构造目标为 builtin `Char`
  时的专用入口）发布 `CheckedConvert` 事实；`toCharOrNull` 经 `integer_member` 进入，`toChar`/`toInt`
  由 `admits_numeric_operation` 统一给出 L0080。事实校验以 `admits_code_point_form` 复核两种专用拼写；
  带转换事实的表达式类别固定为 Temporary（`c.code` 语法上是成员访问）。
- Refine：转换准入接受 Char 两端与 `Char?` OrNull 结果，并以 `code_point_matches` 核对两种语法形状。
- SSA verifier：`checked_conversion_contract` 接受 Char。
- LLVM：Char 与 Int 同为 i32；`code` 恒等不失败，`Char(code)` 以 `code >u 0x10FFFF` 或
  `code - 0xD800 <u 0x800` 判失败。

## 非目标

`Char` 的算术、比较以外的成员、`digitToInt` 等字符分类 API；其他整数宽度与 Char 的转换。

## 验收

- Phase 2：`char_code_points` 2 项——三种拼写的转换身份，`toInt`/`toChar`/`Long.toCharOrNull`/
  `toIntOrNull` 的 L0080、非 Int 实参的 L0084、常量初始化器 L0156 与多实参 L0143。
- Phase 4：`native_cli char_code` 2 项双入口——码点往返、`0`/`0x10FFFF`/代理区两端/越界/负数，
  代理区 `Char(code)` 退出 134 且 stderr 含 `value out of range for Char`。期望按 OpenJDK 25
  `Character.isValidCodePoint` 与代理区定义核对。
- 回归：frontend 全量（`--no-fail-fast`，0 失败）；native `char_code float_conversion checked_integer_conversion
  nullable_elvis math::` 23；kovenc 82；codegen lib（含 `loan-observation-test-support`）4172 通过，唯一失败
  `fresh_publication_tests::ordinary_fresh_unit_later_lowering_failure_rolls_back_then_recovers` 为 SPEC-0877
  遗留的过时见证，与本切片无关；verifier 合同测试中“拒绝 Char 目标”改为“接受码点两端 + 拒绝 Unit 目标”。
