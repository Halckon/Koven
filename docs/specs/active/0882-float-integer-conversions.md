# SPEC-0882：浮点与整数的显式转换

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 Float/Double 与整数之间的转换成员 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4 |
| 语言规范 | [Guide 04 整数 Range 与显式整数转换](../../guide/04-expressions-operators.md#整数-range-与显式整数转换) |
| 启用账本 | [v0.59](../../archive/migrations/v0.59-enablement.md) |
| 路线图 | L3b |

用户于 2026-12-06 裁定：浮点→整数沿用 Koven 整数转换的“越界 Abort + `toXxxOrNull`”，采用向零截断；
数值→浮点按 Kotlin 就近偶数舍入。并授权放宽 E3 Refine 子集准入谓词与扩展 LLVM lowering。

## 实现

- 前端：`integer_member` 增加 `toFloat`/`toDouble`；新增 `admits_numeric_operation` 作为两套 checker 的
  receiver 闸门与事实校验共用规则。转换复用 `IntegerOperationKind::CheckedConvert`/`ConvertOrNull` 身份。
- Refine：`subset/scalar_text.rs` 的转换准入接受浮点 receiver/目标；build 与 emit 不变（类型通用）。
- SSA verifier：`checked_conversion_contract` 两端可为 Float32/Float64。
- LLVM：`instruction/numeric_conversion.rs`——整数→浮点 `sitofp`/`uitofp`，浮点间 `fpext`/`fptrunc`，
  浮点→整数 `llvm.trunc` 后在浮点域判界（下界精确、上界严格小于 `2^k`，NaN/无穷有序比较失败），
  成功值取自 `llvm.fpto[su]i.sat`，不产生 poison。浮点目标的 abort 分支不可达，仅为可发射而命名。

## 非目标

Char 码点（`code`、`Char(code)` 与可空构造）另立切片；不提供浮点 `toByte`/`toShort`、位运算或 checked 算术；
不改整数之间的转换语义；常量初始化器中的转换仍为 L0156。

## 验收

- Phase 2：`checked_integer_conversion` 9 项，含 28 组转换身份、8 组浮点 OrNull 与 5 个 L0080 拒例；
  旧测试中把 Float 作为“无转换 receiver”的两处改为 Char。
- Phase 4：`native_cli float_conversion` 3 项双入口，期望由 OpenJDK 25（`BigDecimal` 截断判界与
  `Double.toString`）生成；NaN `toInt()` 退出 134 且 stderr 含 `value out of range for Int`。
- 回归：`native_cli checked_integer_conversion nullable_elvis math::` 21、`project_cli checked_integer_conversion` 2、
  codegen lib `conversion` 19、kovenc 82、frontend `integer_inv`/`numeric_literals` 与 lib `integer`、workspace clippy。
