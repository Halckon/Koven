# SPEC-0954：可空标量主体的 when 与调用临时值的 `?.` 接收者

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 refine 层可空 Copyable 标量 when 主体，或调用临时值作安全成员 receiver 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 3（所有权 drop 规划）、4（refine/native） |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 06 when](../../guide/06-blocks-control-flow.md) |
| 路线图 | N02、N03 |
| 前置 Spec | SPEC-0931（具名 receiver 的 `?.`）、SPEC-0921（调用临时值 Elvis）、SPEC-0893（非空 Char 主体 when） |

## 目标

两个形态 `kovenc check` 已通过，`kovenc build` 却报 `UnsupportedNode`：

```koven
fun f(x: Int?): String = when (x) { null -> "none"; 1 -> "one"; else -> "other" }
```

```koven
class N(val v: Int)
fun make(k: Int): N? { if (k == 0) { return null }; return N(k) }
fun main(): Unit { val a = make(3)?.v; if (a == 3) { println("ok") } }
```

两者都是“对可空值（含调用临时值）按存在位分支，再在两条边上汇合”。本切片复用同一套
`NullBranch`、view 借用与临时值 drop，不新增 SSA 操作，也不走 Compatibility。

## 拒绝点与根因（main 8c7993330）

1. **可空标量主体的多分支 when**：前端只为恰好 `null -> / else ->` 两分支的 when 发布可空 when 描述符；
   其它形状走普通 `subject_when` 准入，后者只接受非空标量、Char、enum 与 `Boolean?`。`Int?` 主体被拒绝。
   构建侧已有 `WhenSubject::CopyableNullable`，但 selector 只能是 `null` 或 Boolean 字面量。
2. **两分支 `null -> / else ->` 的 Copyable 标量主体**：走描述符路径，subset 要求 when 结果为 Copyable，
   String 结果被拒绝（局部主体、Unit 结果此前已可运行）。
3. **调用临时值作 `?.` receiver**：
   - subset 只准入具名 receiver；
   - 前端 drop 规划只为非安全字段读取（`aggregate_projection`）的临时 class 父对象发布 `AfterExpression(receiver)` drop，
     安全成员读取没有对应事实，临时值无人析构（SPEC-0931 记录的 InvalidModel 原因）；
   - 构建侧用 `required` 求值会在分支前立刻发出 receiver 的 `AfterExpression` drop。

## 设计

- **when（Phase 4）**：
  - `nullable_scalar_inner` 取代 `nullable_boolean_inner`，接受 `Boolean?`、`Char?` 与整数可空主体。
  - `CopyableWhenSelector` 增加 `Value(expr)`：非空边上取出载荷，与 selector 值 `Compare Equal`；null 边直接到下一个 selector。
  - 准入要求非字面量 selector 的类型等于 inner；Range 条件对可空主体仍拒绝。
  - 描述符路径：Copyable 标量主体不产生 owned 视图，结果放宽为任意存储类型。
- **`?.`（Phase 3 + 4）**：
  - 前端 `drop_copied_field_owner` 对可空 receiver 的安全成员读取同样发布 `AfterExpression(receiver)` 处的
    `Temporary(call)` drop。仅限：直接声明调用、无 receiver、owned 结果、可空普通 class、Copyable 字段。
  - subset：可空、类别为 Temporary 的调用 receiver，inner 为普通 class，即可准入。
  - build：用 `expression_inner` 求值并登记临时值，分支后在 join 处由既有 `receiver_drops` 发出析构。
    null 边上包装为空，析构不触及载荷，因此两条边都不泄漏，也不重复释放。

## 非目标

- 可空 String、普通 class 主体的多分支 when：仍以结构化 UnsupportedNode 拒绝（有测试锁定）。
- 不可空调用临时值作 `?.` receiver（`mk()?.n`）：仍为 UnsupportedNode（有测试锁定）。
- 方法调用 `n?.twice()`（前端 L0165）、链式 `?.`（L0175）、MoveOnly 字段读取。
- 浮点可空主体的等值 when。

## 验收

| 验收项 | 检查 | 结果 |
|---|---|---|
| 先红 | `native_cli nullable_subject_join` 首批 5 项在实现前 | 4 项失败（UnsupportedNode），String 拒绝守卫通过 |
| 原生 | `native_cli nullable_subject_join`（9 项，单文件与 `package app` 项目双入口；含 3 项结构化拒绝守卫：可空 String 多分支 when、不可空临时 receiver、方法调用临时 receiver） | 通过 |
| 析构次数 | `class R(...) { deinit() { println(...) } }`：非空临时值各打印一次，null 边不打印；表达式体、return + Elvis、循环体内同样 | 通过 |
| 格式与静态检查 | `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| 尺寸护栏 | `python3 scripts/check_rust_sizes.py --base origin/main` | 通过，改动文件均不超过 1000 行 |
| 前端回归 | `cargo test -p lang-frontend` | 4549 通过，0 失败 |
| codegen 回归 | `cargo test -p lang-codegen --lib -- when nullable safe_member elvis` | 514 通过 |
| CLI 回归 | `native_cli -- nullable safe_member when null_only elvis` | 116 项中 114 项首轮通过；`resource_scope_drop` 的 2 项因本机首次启动扫描超时（10 秒、输出为空），单独重跑两次均通过 |
| conformance | `conformance_gate.py` | 181/182，regression 0 |
| 文档 | `gen_spec_dag.py`、`gen_roadmap.py`、`check_docs.py` | 通过 |
