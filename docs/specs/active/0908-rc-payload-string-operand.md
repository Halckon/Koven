# SPEC-0908：Rc 载荷 String 字段作为拼接操作数

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `rc.value.field` 拼接 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 3、4 |
| 语言规范 | [Guide 10 所有权与借用](../../guide/10-ownership-borrowing-drop.md)、[Guide 11 Rc](../../guide/11-copyability-layout-construction.md) |
| 路线图 | N07、V1 |
| 前置 Spec | 无 |

V1 验收程序 `dag_refcount` 在 `this.tag + " -> " + this.target.value.res.name` 处降级失败（`UnsupportedNode`）。
语义已由 Guide 规定（`Rc.value` 为共享只读读取），本切片只补实现，不改 Guide。

## 根因

所有权检查只为可解析为 owned place 的 String 字段操作数发布 `+` 的共享字段借用。`Rc.value` 载荷是共享托管，
`place()` 不返回位置，于是不发布任何借用；Refine 找不到操作数借用事实而拒绝。同时 `kovenc check` 会接受
“左操作数读取未完成时移动/替换 Rc 句柄”的程序，只在原生构建时失败。

## 实现

- 前端 `string_binary_field_target`：操作数经 `rc_value_receiver` 归到命名 Rc 句柄且该句柄为根位置时，返回
  `UnitLoanTarget::Place(句柄)`，与 Borrow 实参的 `BorrowedProjection` 归属一致。借用跨越右操作数求值，
  期间移动、`inout` 替换或闭包内重赋值句柄均为 L0135。
- Refine 与后端无需改动：已有 `shared_field_read_type` 的 Rc 父级分支消费该事实。

## 非目标

`"${rc.value.field}"` 插值读取；临时 Rc 接收者（如 `make().value.name`）；Weak 与 RefCell。

## 验收

- Phase 3/4：`native_cli rc_string_operand` 2 项。正例在单文件与 project 双入口运行，覆盖方法内
  `this.target.value.res.name` 与参数 `item.value.res.name`，析构恰好一次；反例三种（移动、`inout` 替换、
  闭包重赋值）`check` 均报 L0135。撤下修复时两项均失败（反例 `check` 原先退出 0）。
- conformance：`dag_refcount` 两入口输出与 `expected.txt` 逐字节一致，晋升为 `run_ok`。
