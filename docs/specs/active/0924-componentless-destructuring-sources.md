# SPEC-0924：无分量解构源类型统一报 L0172

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护局部解构源类型检查时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2 |
| 语言规范 | [Guide 11 局部结构化解构](../../guide/11-copyability-layout-construction.md#局部结构化解构)（v0.74） |
| 路线图 | E1b（后继） |
| 前置 | [SPEC-0923](0923-destructuring-nothing-source.md) |

## 背景

SPEC-0923（Guide v0.73）只对 `Nothing` 源类型报 L0172。`val (a, b) = 5`、`val (c, d) = s`（`s: String?`）等对
其它没有分量的类型的解构，仍被记为 `Destructuring` 推迟原因，最终准入泄漏兜底诊断 L0165。用户同意推荐方案：
同属“源类型没有可解构分量”，统一使用 L0172。

## 设计

- 范围（Guide 11 v0.74）：`Nothing`、其余内建类型（整数、浮点、`Boolean`、`Char`、`String`、`Unit`、`Any`、整数
  Range）、未定型整数字面量、可空类型（含可空 `value class`）、函数类型。
- 保持推迟：内建泛型容器（`List`/`Map`/`Array`/`Box`/`Rc` 等；Kotlin 的 `List` 有 `componentN`，不提前封死）、
  类型参数、enum case、非 `value class` 名义类型，均依赖尚未实施的一般 `componentN()` 选择。
- 实现：两入口把 SPEC-0923 的单点 `Nothing` 判断换成按类型种类的判断（unit 入口 `componentless_source`，旧入口
  同形 match）；`Nothing` 的 label 为“this initializer never produces a value”，其余为“this value has no
  components to destructure”；诊断消息统一为“destructuring source has no components”。常量更名为
  `DESTRUCTURING_WITHOUT_COMPONENTS`，码值仍为 L0172。

## 非目标

- 不实现任何类型的 `componentN()` 解构，不改变 value class 按名解构与 L0118。

## 验收

- `crates/lang-frontend/tests/type_checking/destructuring_termination.rs`：
  - `destructuring_componentless_sources_reports_l0172_in_both_unit_entries`：Int 形参、字面量 `5`、String、
    Boolean、可空 value class、函数类型六例各报 L0172，primary / label 文本精确核对；改动前诊断为空（红）。
  - `destructuring_containers_and_type_parameters_stays_deferred`：`List<Int>` 与类型参数 `T` 不报 L0172（守护边界）。
- `single_flow_parity_tests.rs::single_entry_rejects_componentless_destructuring_sources`：旧入口对 Int、`String?`、
  函数类型报三条 L0172；改动前为空（红）。
- `crates/lang-cli/tests/check_cli.rs::destructuring_a_componentless_source_reports_l0172_instead_of_l0165`：
  `kovenc check` 报两条 L0172 且不含 L0165。
- 既有推迟断言（`type_checking.rs` 中 class `this` 解构、`multifile_type_checking/destructuring.rs` 中 `Ref` 解构）
  保持不变并通过。
- Guide v0.74：v0.73 快照与[启用账本](../../archive/migrations/v0.74-enablement.md)。
