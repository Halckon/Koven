# SPEC-0819：八种整数的 checked 运算

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护整数可恢复运算时 · **唯一真源**：本切片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、3、4 |
| 基点 | 移植前候选 `a77fea43048505a44377bf8931dbe3806bdaf0db`，定向验收基点 `928cd465c61b1d2bee562b24ef80b524bcd18872`，重放至主干 `447d6439da62600cf7390fe32ea5dbc234145596` |
| 路线图 | [L20](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0817](0817-integer-convert-or-null.md) |
| 语言规范 | [Guide 04 checked 运算变体](../../guide/04-expressions-operators.md#checked-运算变体) |

## 交付范围

使用现行 Guide 的同型签名交付八种内建整数的 `checkedPlus`、`checkedMinus`、
`checkedTimes`、`checkedDiv`、`checkedRem`。Phase 2 记录已选择的调用、接收者和
实际参数。源代码声明的同名方法使用普通分派。所有权检查复用对两个观测表达式的现有
读取与控制转移规划。

执行时先求值并读取接收者，再求值参数。参数更新原接收者绑定时，运算使用接收者的
先前值。任一侧提前返回时沿原控制流退出。Phase 4 复用现有 checked 整数值与失败标志，
按 SPEC-0817 的可空布局合流。零除数返回 null。对有符号最小值和 -1，checked 除法
返回 null，checked 取余得到可表示的 0。普通算术保留已有 Abort 及诊断。

## 验收账本

- 历史候选以 SPEC-0575 为交付编号，现行库存的编号由另一份 Spec 使用。历史公开
  `check` 两入口对五个方法均报 L0080。旧 macOS 原生验收通过五项，覆盖八种整数与
  五个方法的组合、失败值、提前退出、接收者快照、精确诊断、Map 交付布局与默认余数的
  Abort。历史合流另在两入口校验 OrNull 与 checked 成员共享布局，以及结构键和 Result
  提前返回后的清理。
- 旧合流基点为 `e817a3846fc781270ae6ecafef332039192b4033`。macOS arm64 的固定
  `native_cli` 回执记录四项通过：求值顺序和提前退出、普通余数 Abort、与 OrNull 共享
  成功和失败布局、结构键查找与 Result 清理。旧回执 SHA-256 为
  `7c13fac4be5f22961d0e4a05a5f5584ec8bab9fe45ff02b70c5a72ebf87b30cc`。
- 当前候选在固定 Linux x86_64 运行 `native_cli checked_integer`，11 项通过。
  7 项运算和组合用例覆盖八种整数的溢出和零除、四种有符号整数的 MIN/-1 和负余数、
  两端求值与提前退出、具名参数、同型拒绝，以及结构 Map 键与 Result 清理。
  4 项既有转换用例覆盖八种宽度和 64 对转换。普通 `%` 中止回归保持原退出码和诊断。
- 正式双宿主 CI 待验。
