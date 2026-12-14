# SPEC-0952：多层成员路径字段赋值的 Refine 支持

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Unit SSA 字段赋值与独占字段借用链时 · **唯一真源**：本实现切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4（Unit → typed SSA Refine） |
| 语言规范 | [Guide 所有权](../../guide/10-ownership-borrowing-drop.md)、[Guide 成员](../../guide/08-class-family-members.md) |
| 前置 Spec | [SPEC-0358](../../archive/specs/0358-refine-assignment-inout.md)、[SPEC-0372](../../archive/specs/0372-refine-generic-class-enum.md)、[SPEC-0378](../../archive/specs/0378-refine-class-fields-rc-and-null-views.md) |
| 语言语义变更 | 否 |

## 问题

`o.inner.v = 5` 这类两层及以上的成员路径赋值能通过 `kovenc check`，`kovenc build` 却报
`native object UnsupportedSource: frontend lowering failed with UnsupportedNode`。根因：Refine
子集的字段赋值只接受“根”（具名局部、Inout 参数、Inout receiver）作为接收者，接收者本身是字段投影
时被拒，回落到只支持名称目标的旧赋值路径；SSA verifier 也只接受精确 Inout 根作为独占字段借用的基。

## 范围

在普通 Unit → Refine 路径复用单层字段替换，不新增 SSA 操作、runtime ABI 或回退路径：

- 子集准入：接收者为“可 Inout 访问的根 + 逐层普通 `class` 直接字段”的投影链时，被赋值字段的
  owner 取链末端类型；根准入沿用单层规则。
- 构建：先求值 RHS；根取既有独占借用（局部经 `RootPlace` 借出，Inout 参数/receiver 用已有 loan），
  其后每层 `ExclusiveHeapFieldLoan`，叶层沿用 `HeapFieldReplace`（MoveOnly 旧值在替换处析构），
  借用逆序结束，再消费 `BeforeReplacement` drop 事实。
- verifier：独占字段借用的基可以是 Inout 根、局部根的独占借用或其上的独占字段借用；
  建立子借用时排除 base 的精确祖先借用；嵌套一层的独占字段借用路径记为 `Unknown`，避免按
  类型的字段路径把父子字段误判为不相交。

覆盖标量、String 叶字段（另以带 `deinit` 的类叶字段观察析构次数），根为具名局部 `var`/`val`、
`inout` 参数、`inout` 方法 receiver（显式 `this` 与隐式 `this`），单文件与 project 双入口。

## 非目标

- 穿过 `Rc`、`Box`、可空中间字段：前端 `check` 已拒绝（L0165 / L0117 / L0132），不到达后端。
- `value class` 中间字段或根、临时调用结果根：仍以结构化 `UnsupportedNode` 拒绝。
- 复合赋值 `o.inner.v += 1`（前端 L0165）与嵌套 `replace(&o.inner.s, v)`（既有 `UnsupportedNode` 边界）。
- 嵌套 String 字段直接作为 `println` 实参（`println(o.inner.s)`）仍报 `UnsupportedNode`，属读取路径，另立切片。

## 验收

| 验收项 | 定向命令（默认配置） | 本地结果 |
|---|---|---|
| 局部/inout 参数/inout receiver 双入口与类叶字段析构顺序 | `cargo test -p lang-cli --test native_cli nested_field_assignment` | macOS：实现前 4/4 失败（UnsupportedNode），实现后 4/4 通过 |
| String 旧值逐指针释放一次、Refine 路由与非目标拒绝、借用链结束顺序变异 | `cargo test -p lang-codegen --lib unit_nested_field_assignment` | macOS 3/3 通过 |
| 主干合并候选的双平台 CI | GitHub Actions | 待跑 |
