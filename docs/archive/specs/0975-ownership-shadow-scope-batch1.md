# SPEC-0975：所有权影子对照范围外收敛（第一批）

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 `kernel_projection` 的分量移出或内建调用投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影，不改前端判定 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次分类并收敛范围外函数 |
| 前置 Spec | [SPEC-0960](0960-ownership-kernel-shadow.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

全仓影子对照的 18 个范围外函数中，有 8 个属于前端接受的合法程序。本批收敛其中三类（枚举无参变体、`Thread.join()`、`Map.withValue`），使这些函数交给内核判定，并保持零分歧。

## 2. 分类（基于 `87145f286`，全仓 789 个文件）

| 类别 | 函数数 | 处理 |
|---|---|---|
| 负例：前端拒绝（L0162 借用结果来源错误 6、L0164 借用调用结果 3、L0132/L0133 循环内分量移出 1），投影无法表达非法来源 | 10 | 保留范围外：内核只能复核合法来源 |
| 非 Copyable 枚举的无参变体（`Cons.Nil`）被误判为分量移出 | 1 | **本批修复** |
| `Thread.join()` 没有投影 | 1 | **本批修复** |
| `Map.withValue(key, action)` 没有投影 | 2 | **本批修复** |
| 枚举分支载荷的 Copyable 字段作为 Borrow 实参被折算为整根保留，同一调用的后续操作数触及该根 | 2 | 后续：需证明后续操作数对兄弟字段无独占访问或移出 |
| `val` 局部上的元素赋值与元素独占借用：前端接受，Guide 10 的 mutable place 只含 `var` 与 Inout 根，规范未规定 | 2 | 待用户裁定语义，不在投影侧猜测 |

## 3. 范围

1. `kernel_projection/component.rs`：成员名唯一解析到 `SymbolKind::EnumVariant` 时不是分量；成员语法引用的是一个新值。
2. `kernel_projection/intrinsic.rs`：`Map.withValue(key, action)`（`map_with_value` 事实）投影为 receiver 与 key 按 Borrow、action 按 Borrow 交给既有的立即执行 lambda 投影，其捕获在调用期间与 receiver 借用同时生效（Guide 12）；体内写捕获 place 沿用既有闸门报告范围外。
3. `kernel_projection/intrinsic.rs`：`Thread.join()`（`thread_join_receiver` 事实）投影为按值消费 receiver、无实参（Guide 13 / Guide 07 内建表：`join` 为 `own` receiver）。

## 4. 非目标

- 不改变前端判定、影子报告格式或门禁。
- 不处理第 2 节标为“后续”或“待裁定”的类别。

## 5. 验收

- [x] 失败测试先行：`general_component_moves::enum_variants_are_values_not_components`（修复前报 “moves a component of a value”），`general_standard::thread_join_consumes_its_receiver`（修复前报 “call without a selected target member”）；两项都含一条前端拒绝的例子，核对内核给出同码同位置。
- [x] `general_other_borrow_calls::with_value_borrows_the_map_while_its_action_runs`：修复前报 “call without a selected target member”；6 例与前端同位置（接受、捕获不可变 L0135、捕获已移出 L0131、consume 后 L0131、条目与捕获移出 L0133），写捕获 `var` 保持范围外。
- [x] 全仓影子对照零分歧，范围外 18 → 14。

## 6. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 535 passed | 新增三项先在未修复时失败；`withValue` 期望的内核码按前端同位置核对（`LOAN_IMMUTABLE`、`LOAN_UNAVAILABLE`、`MOVE_BORROWED`） |
| `cargo test -p lang-frontend kernel_projection` | 11 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -D warnings` | 通过 | — |
| 变异：`enum_variant` 恒假 | 被捕获 | 即修复前状态 |
| 变异：`withValue` receiver 改 Inout、action 改 Value | 均被捕获 | — |
| 变异：去掉 `EnumVariant` 种类判断（任何唯一符号引用都视为非分量） | 存活，等价变异 | 插桩统计全部回放测试：被消费成员名上的唯一符号引用只有 `EnumVariant`；字段成员名不经名称解析。种类判断作为防御保留 |
| 全仓门禁（SPEC-0977 脚本，本分支 kovenc） | files=789、functions=2273、agree=2259、out_of_scope=14、not_compared=116、no_report=21、分歧 0 | 基线 agree=2255、out_of_scope=18 |
| 新上下文复审 | 无正确性问题 | 26 个 shadow 探针（枚举变体 13、join 14，2 个写错的探针在语法阶段失败），能进入所有权检查的全部一致；采纳建议，把“字段名与变体同名仍是分量”（`h.A`，L0132）和“字段 receiver 的 join 是分量移出”（`h.t.join()`，L0132）固化为测试 |
