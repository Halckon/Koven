# SPEC-0931：安全调用 `?.`（Copyable 结果切片）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：实现或维护 `?.` 定型、所有权与 lowering 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（定型与诊断）、3（所有权）、4（SSA/native） |
| 语言规范 | [Guide v0.76](../../guide/09-nullability-errors.md#安全调用-)，[启用账本](../../archive/migrations/v0.76-enablement.md) |
| 路线图 | N03 |

## 用户决定（2026-12-11）

选择“Kotlin 对齐 + 有界”：

- `r?.m`：r 为 null 时结果为 null，否则同 `r.m`。结果类型为 `T?`，若 T 已可空则不叠加。receiver 只求值一次。
- 每个 `?.` 只短路自身这一环：`a?.b.c` 中若 b 可空即报错，与 Kotlin 一致。
- 具名 receiver 按普通 `.` 的规则借用；临时 receiver 用完即 drop。
- 结果只能是 Copyable 值（`u?.age`），或方法返回的新 owned 值（`u?.greet()`）。
- 读取 MoveOnly 字段（如 `u?.name`）属于条件借用结果，报专用诊断（拟 L0175），不报 L0165。
- inout 或可变 receiver 方法暂不准入。

## 用户补充决定（2026-12-12）

- 不可空 receiver 上的 `?.` 按 Kotlin 准入：不短路，结果类型仍为可空。
- Koven 目前没有发出警告的规则或警告码，本切片不引入“不必要的安全调用”警告。

## 实施前现状（main ce9a21fdd）

- `u?.age`、`u?.greet()` 以及链式 `?.` 都落到兜底 L0165。原因是 `check_member` 中 safe 分支返回 `DeferredReason::MemberAccess`。
- 手写等价形式 `if (u != null) u.age else null` 得到 `Int?`，可以原生运行。
- `if (u != null) u.greet() else null` 得到 `String?`，后端报 UnsupportedNode。因此 owned 结果需要后继切片。

## 接入点（调查结论）

1. **定型**：`type_checking/compilation_unit/bodies/checker/members.rs::check_member`。
   - safe 且 receiver 为 `Nullable(inner)` 时，对 inner 做字段投影或方法选择，结果包成可空。
   - 需要新增 safe 事实（receiver、字段、inner 类型），不能直接复用 `aggregate_projections`：下游假定 receiver 是非空 nominal。
2. **流分析**：`flow_effects` 已把 `CallCalleeShape::SafeMember` 视为 ReceiverOnly，实参可能不求值。
3. **所有权**：`ownership_checking/compilation_unit/dataflow/`。
   - Elvis 的控制节点建模在 `elvis.rs`。
   - `?.` 需要一个两分支控制节点，并提供 BranchExit drop 落点，refine 层据此调用 `drops(UnitDropPoint::BranchExit{..})`。
4. **refine**：
   - 判空分支机制在 `ssa/refine/build/condition.rs`（约 250–400 行）：view slot、`NullBranch`、`NullableTake`、`record_narrowing`、`pending_views`。
   - 字段读取在 `build/value.rs::value_projection`。它对 Loan owner 走 `SharedFieldLoan`/`ReadLoan`，对 owned 值走 `AggregateProject`。
   - Elvis 的 Copyable 汇合写法 `build/expression/elvis.rs::copyable_elvis_join` 可作为模板：NullBranch、present 分支里取值、absent 分支给 null、在 join 处汇合。
   - subset 准入层（`ssa/refine/subset/`）也需要放行。

## 已落地（本分支）

- 定型：`check_member` 对 nominal receiver（可空或不可空）的 `?.` 字段读取走 `checker/safe_member.rs`。
  - 不可空 receiver 以 receiver 类型为 inner，事实中二者相同。
  - Copyable 字段：记录 `UnitSafeMemberDescriptor`，结果为可空，已可空字段不叠加。
  - MoveOnly 字段：报 L0175。
- refine（`build/safe_member.rs`）：
  - 结构：`NullBranch`，加 view 借用读字段（普通类用 `SharedHeapFieldLoan`，值类用 `SharedFieldLoan`），再包成可空，在 join 汇合。
  - receiver 直接取绑定，不移出。
  - receiver 的 `AfterExpression` drop 在 join 处发出。
- 不可空 receiver 不分支：owned 局部经 `RootPlace` + 共享 `BorrowBegin` 读取，借用形参经其共享 loan 读取，再包成可空。
- subset：准入具名 owned 局部 receiver（非形参、非捕获），或共享 Borrow 形参（可空时限普通 class），字段为 Copyable 存储类型。
  - 借用形参只要求已知，不作为值读取；可空时 refine 在其 loan 上 `NullBranch`，与条件判空同形。
  - receiver 的声明类型须与此处所见类型相同：智能窄化过的 receiver（声明 `T?`、此处为 `T`）绑定仍是可空表示，暂拒绝为 UnsupportedNode。
- Copyable Elvis：左侧可为 `?.` 结果，同调用临时值。

## 未覆盖与既有缺口

- 带可空标量字段的类（如 `class U(val nick: Int?)`）在 main 上即无法原生构造（UnsupportedNode）。因此“字段已可空”只有前端测试，没有原生覆盖。
- 临时 receiver（`find()?.age`）尚未准入原生，目前得到明确的 UnsupportedNode。
  - 试过直接放开（求值调用得到临时 owner，在 join 发出 drop），结果报 InvalidModel。
  - 原因：前端所有权检查没有为 `?.` 建立两分支控制节点，临时 owner 的 drop 未被规划。
  - 需先在所有权层补上这一节点。
- 方法调用 `?.`、链式 `?.` 同样未准入原生。
- 智能窄化后的 receiver（如 `if (u != null) u?.age`）前端已定型，原生暂拒绝（见上）。
- L0175 的判定条件是字段非 Copyable：字段类型为未约束泛型参数时同样报 L0175，文案写作 MoveOnly，语义上仍属于非复制读取。
- 既有缺口（与 `?.` 无关）：以借用 MoveOnly 实参的直接调用临时值作 Elvis 左侧（如 `ageOrNull(some) ?: -1`）报 UnsupportedNode；手写 `if (u != null) u.age else null` 版本同样失败。测试改为先绑定到 `val`。
- 旧测试 `safe_field_receiver_keeps_its_existing_final_type_rejection` 已改名为 `safe_field_receiver_is_rejected_by_l0175_before_place_formation`。
  - 它锁定的意图不变：`holder?.node` 不会形成 place。
  - 变化在于拒绝点从最终准入的 L0165 前移到 Phase 2 的 L0175。

## 验收

| 验收项 | 检查 | 结果 |
|---|---|---|
| 先红 | `u?.age`、`u?.name` 在 main 上 | 均报 L0165 |
| 定型 | `type_checking safe_member`（3 项，双入口，含不可空 receiver） | 通过 |
| 不可空先红 | 新增前端与原生测试在准入前 | 均报 L0165 |
| 原生 | `native_cli safe_member`（5 项，双入口：非空/空、Elvis 左侧、Boolean 比较、循环内复用、之后 receiver 仍可用、借用形参的表达式体与块体、不可空 owned 与借用 receiver、值类 receiver、Map 查询结果 receiver） | 通过 |
| 借用形参先红 | 新增借用形参测试在仅准入具名局部时 | UnsupportedNode |
| 窄化 receiver | `if (u != null) u?.age`（owned 局部与借用形参） | 明确 UnsupportedNode，不再 InvalidModel |
| conformance | `z27_safe_call` 由 known_unimplemented（FE:L0165）晋级 run_ok；`conformance_gate.py` | 181/182，regression 0；剩余 known_unimplemented 为 p27_thread |
| 独立审查 | 新上下文只读审查 diff | 无确认缺陷；疑似的 Map 查询结果 receiver 实测正确并补测试 |
| 回归 | fmt、clippy、尺寸、前端/codegen/CLI 全量 | 本地通过：fmt、clippy、尺寸护栏、codegen/frontend 全量无失败；CLI 全量（native 387 通过）；conformance 181/182、regression 0 |

## 计划

1. Guide v0.76：在 Guide 09 新增“安全调用 `?.`”小节、L0175 与启用边界（已完成；含不可空 receiver）。
2. 定型与诊断（先红：`u?.age` 不再报 L0165；`u?.name` 报 L0175）。
3. 所有权控制节点与 drop 落点。
4. refine 与 subset：Copyable 字段 `?.`，覆盖具名与临时 receiver，再到链式。
5. 方法调用 `?.` 的 Copyable 结果；owned 结果留后继切片。
