# SPEC-0923：解构 Nothing 源类型的 L0172 与声明终止性锁定（E1b）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护局部解构源类型检查或声明初始化终止性时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2 |
| 语言规范 | [Guide 11 局部结构化解构](../../guide/11-copyability-layout-construction.md#局部结构化解构)（v0.73） |
| 路线图 | E1b |
| 前置 | [SPEC-0326 §5](../../archive/specs/0326-closed-control-branch-join.md#5-已认领的后继终止性待办)、[SPEC-0392](0392-compiler-layered-review.md) §26 |

## 背景

E1b 跟踪 SPEC-0326 §5 记录的终止性缺口：`fun test(flag: Boolean): Int { val result = if (flag) return 1 else return 2 }`
在旧单文件入口误报 L0088。SPEC-0392 §26 复审时已让旧局部声明透传 initializer 终止标志，该见证在当前主干两入口
均无诊断，但没有专门回归测试锁定。

同时发现相邻缺口：局部解构 `val (a, b) = if (flag) return 1 else return 2` 的源类型为 `Nothing`，解构检查把它与
非 value class 一样记为 `Destructuring` 推迟原因，最终准入报兜底诊断 L0165（“类型检查无法完成”），这不是语言
规则给出的拒绝。

用户裁定（2026-12-11）：解构 `Nothing` 由类型检查以专门诊断拒绝；新码 L0172，Guide 升至 v0.73。

## 设计

- Guide 11 局部结构化解构：源类型为 `Nothing` 时没有可匹配分量，Phase 2 报 L0172，不记录 descriptor、不推迟为
  `componentN()` 选择。诊断表新增 L0172：primary 为解构 pattern，label 指向 initializer。普通 `val x = <Nothing>`
  不受影响，仍合法并使声明不正常完成。
- 实现：compilation-unit 入口 `bodies/checker/destructuring.rs` 与旧单文件入口 `checker/destructuring.rs` 在非
  Nominal 源类型分支先识别内建 `Nothing`，发出 L0172，绑定记为错误类型（抑制连带诊断，不产生推迟原因）。
  `Int` 等其它非 Nominal 类型与非 value class 名义类型保持原推迟行为，不在本片范围。
- 声明终止性：不改实现，只补回归锁定。

## 非目标

- 不定义非 value class 的 `componentN()` 解构，也不改变 `Int` 等不可解构类型的现有诊断（仍为推迟后的 L0165）。
- 不新增 conformance probe；后端与 codegen 无改动。

## 验收

- `crates/lang-frontend/tests/type_checking/destructuring_termination.rs`（compilation-unit 两入口：memory document 与
  rooted）：
  - `local_initializer_returning_on_every_branch_terminates_the_body_in_both_unit_entries`：if、when、类型标注、
    `var`、无 subject when、返回 `Nothing` 的调用、嵌套 block 七种全分支终止 initializer 无诊断（锁定 E1b 原见证）。
  - `local_initializer_with_a_completing_branch_still_reports_missing_return`：一条分支正常完成时仍报 L0088。
  - `destructuring_a_nothing_initializer_reports_l0172_in_both_unit_entries`：if 全分支 return 与返回 `Nothing`
    的调用各报一条 L0172，primary / label 文本精确核对。改动前诊断为空（红）。
- `crates/lang-frontend/src/type_checking/single_flow_parity_tests.rs`：
  `single_entry_rejects_nothing_destructuring_and_accepts_terminating_initializers`，旧入口同样报 L0172、原见证
  无诊断；撤去旧入口改动时以空诊断失败。
- `crates/lang-cli/tests/check_cli.rs`：`destructuring_a_nothing_initializer_reports_l0172_instead_of_l0165`，
  `kovenc check` 以 `error[L0172]` 开头且不含 L0165；原见证文件退出码 0、无输出。
- `crates/lang-frontend/tests/diagnostic_model.rs` 生产错误码目录快照追加 L0172。
- Guide v0.73：v0.72 快照与启用账本见 [v0.73 启用账本](../../archive/migrations/v0.73-enablement.md)。
