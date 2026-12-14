# SPEC-0961：字段投影 receiver 与元素字段实参的内部错误

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护字段投影 receiver 或元素字段调用实参 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 3、4 |
| 基点 | `459e1e4b7` 的 main |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0932](0932-refine-result-class-and-field-reborrow.md)、[SPEC-0940](0940-ordinary-receiver-and-result-cleanup-refine.md) |
| 语言规范 | [Guide 10 调用期借用](../../guide/10-ownership-borrowing-drop.md#调用期借用与-asap-析构)、[Guide 12 索引是 place](../../guide/12-collections-destructuring.md#索引是-place不是隐式-owned-返回) |
| 语言语义变更 | 否 |

## 背景

五个复现都通过前端类型检查，但原生编译时报内部错误，而不是结构化诊断或正确输出：

| 复现 | 形状 | 原报错 |
|---|---|---|
| w_a | `when` 分支内 `r.error.toString()` | `native object InvalidModel` |
| q1、q9 | `println(entries[1].name)` | `invalid compilation-unit argument place` |
| p4c | 同 q1；Array 构造 lambda 捕获另一个 Array 不是根因 | 同上 |
| q2 | `val s = entries[1].size`（`Long?` 字段） | `ownership analysis contains deferred codegen facts` |

## 根因与归属

- **w_a（本线修复）**：Borrow 方法 receiver 写成字段投影（`h.tag.show()`、`r.error.describe()`）时，
  Refine 只给 display 专用事实走就地字段借用；其余情况把 receiver 当值求出，
  对 MoveOnly 字段生成 `HeapFieldRead` 后再借用，verifier 以操作合同拒绝。
  实参位置早已用 `field_projection_loan` 就地借出，问题只在 receiver 路由，不改所有权事实或共享机制。
- **q1、q9、p4c（归 E3）**：所有权 place 模型在索引之后不能再接字段步
  （`place_overlap_kernel::can_push_field`），元素字段作 Borrow 实参时没有可登记的 loan 目标。
  要支持它，必须扩展 place/loan 模型或元素字段的活性证明，这属于 E3 的共享借用机制。
  p4c 去掉末行 `println(entries[2].name)` 后可以原生运行，可见闭包捕获不是根因。
- **q2（归 E3）**：同一模型缺口。liveness 对索引后的字段读取发布 `IndexPlace` deferred 事实
  （`MemberPlaceRoute::IndexedFieldNeedsProof`），现有准入只接受有界的 Int 字段读取函数形状。
  本片不改 deferred 准入，CLI 仍报 `ownership analysis contains deferred codegen facts`。

## 交付

1. Refine 的 Borrow receiver 路由在 receiver 类型为 MoveOnly、且表达式是同类型的字段投影时，
   复用既有 `borrowed_string_field_loan` 就地借出字段（含 Result 活动载荷字段），
   不再按值读出。
2. 所有权检查在准入边界把元素字段调用实参改成结构化诊断，复用已有诊断码：
   - Borrow 或 Inout 实参报 L0164 `borrowing a field of a container element is not yet supported`；
   - `own` 实参的 MoveOnly 字段按 Guide 12 报 L0136
     `cannot move a non-Copyable field out of a sequential container element`；
   - `own` 实参的 Copyable 字段报 L0164 `passing a field of a container element by value is not yet supported`。

3. 复审补充：Borrow 或 Inout 方法 receiver 是元素字段（`hs[0].tag.show()`、`hs[0].tag.bump()`）或调用临时值
   字段（`mk().tag.show()`）时，receiver 准入原先同样报 `invalid compilation-unit argument place`，
   现报 L0164（`a field of a container element / a temporary value cannot yet be used as a method receiver`）。

非目标：元素字段的原生借用与读取（E3）；q2 的 deferred 报错文本；
`this.e.text()` 这类方法体内 `this` 字段 receiver 的 `UnsupportedNode`；
临时值字段 receiver（`mk().e.text()`）与元素字段 receiver 的原生支持（交付 3 只把它们的内部错误改为诊断）；Guide 变更。

## 验收

- 实现前，新增的 4 个 `native_cli` 回归用例全部失败。
- 原生回归 `element_place_internal_errors` 覆盖单文件和 `package app` 项目两个入口：
  - 一层与两层字段 receiver 的方法调用输出正确，带 `deinit` 的 owner 各析构一次；
  - `when` 分支内 `bad.error.describe()` 和 `good.success.describe()` 输出正确；
  - `check` 对 Array 与 List 元素字段（含嵌套字段）的 Borrow 实参报 L0164；
  - `own` 实参报 L0136 或 L0164，且 stderr 中不再出现 `argument place`。
- 前端用例 `element_field_call_arguments_report_structured_diagnostics` 核对三种交付依次报
  L0164、L0164、L0136，且不发布 loan 或 value delivery。
- SSA 用例 `result_error_method_receiver_borrows_the_active_payload_field` 核对 receiver 借出
  `TaggedPayloadPlace` 的字段 place，函数中没有 `HeapFieldRead`，verifier 与 LLVM 渲染通过。
- w_a 原样复现经本分支 `kovenc run` 输出 `File.readBytes: file or parent directory not found`，
  与 `"${r.error}"` 写法一致。
- 本地 macOS arm64 的定向测试、fmt、clippy、受影响 crate 测试、conformance 门禁与文档门禁结果记录在 PR 中。
  正式双宿主 CI 待验。
- 复审边界对照（`element_place_internal_errors`，双入口）：元素根 Borrow/Inout receiver 与临时根 receiver
  在 `check` 报 L0164；具名 owner 字段作 Inout receiver 不走本片 Borrow 路由，`check` 通过、`run` 报结构化
  UnsupportedNode（既有边界），均不出现 `argument place` 或 `InvalidModel`。
