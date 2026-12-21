# SPEC-1147：普通类与值类字段的数值复合赋值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查类字段、值类字段、`this` 字段与多层成员路径字段的复合赋值 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1126-1128`，接续 SPEC-1146，提交 `8c1d9d600` |
| 所属 Phase | 2、4，原生验证覆盖 5 |
| 路线图 | [N01](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 08](../../guide/08-class-family-members.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

将数值复合赋值（`+=`, `-=`, `*=`, `/=`, `%=`）扩展到普通 `class` 与 `value class` 的可变数值字段（全部整数类型与 `Float`/`Double`），覆盖：
1. 局部所有者、`inout` 形参、显式 `this.f` 与 `inout fun` 内隐式 `f` 字段；
2. 沿用 SPEC-0952 规则的多层普通类成员路径（如 `h.inner.n += 4`、`h.inner.rate /= 2.0`）；
3. `value class` 的 `inout fun` 成员方法内对 `this.x` / `x` 的内联字段更新。

RHS 求值前先读取并快照旧字段值，RHS 求值后再获取独占借用写回；所有权与不可变性约束（`val` 字段、`borrow` 接收者拒绝）继续由前端所有权数据流检查执行。

## 路径与约束

- 前端 [`assignment.rs`](../../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/assignment.rs) 新增 `field_compound_target`，在语句位置复合赋值中放开类型为数值的 `UnitAggregateProjectionKind::Field` 投影目标并发布 `UnitAssignmentDescriptor`。
- 细化层准入在 [`subset/expression.rs`](../../../crates/lang-codegen/src/ssa/refine/subset/expression.rs) 分发 `is_field_target(target)` 到 [`subset/compound.rs`](../../../crates/lang-codegen/src/ssa/refine/subset/compound.rs) 的 `field_compound_assignment`，复用 `nested_receiver_owner`（[`subset/field/nested_owner.rs`](../../../crates/lang-codegen/src/ssa/refine/subset/field/nested_owner.rs) 调整可见性为 `pub(in crate::ssa::refine::subset)`）与 `owner_type(.., ParameterMode::Inout)`。
- 细化层构建在 [`build/value/compound.rs`](../../../crates/lang-codegen/src/ssa/refine/build/value/compound.rs) 分发到 [`build/field_assignment.rs`](../../../crates/lang-codegen/src/ssa/refine/build/field_assignment.rs) 的 `field_compound_assignment`：先读取并释放旧字段借用（普通类经 `HeapFieldRead`、值类经 `SharedFieldLoan` + `ReadLoan`、嵌套路径经 `nested_owner_loans` + `HeapFieldRead`），RHS 求值与 `scalar_compound_arithmetic` 之后再经 `HeapFieldReplace` / `InlineFieldReplace` 写回。

## 验收

| 验收项 | 命令或过滤器 | 结果 |
|---|---|---|
| [Refine 路由与验证](../../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/local_compound.rs) | `cargo test -p lang-codegen --lib local_compound` | 4/4 通过（覆盖 `class` `inout fun`、`inout` 嵌套类路径与 `value class` `inout fun` 的 `Int`/`Double` 字段） |
| [原生双入口](../../../crates/lang-cli/tests/project_cli/compound_assignment.rs) | `cargo test -p lang-cli --test project_cli compound_assignment` | 3/3 通过（单文件与 `--project` 双入口：类方法、形参、嵌套字段、`value class` 内联字段与 RHS 修改同字段的预快照验证） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | 0 警告通过 |

本片仅执行 macOS arm64 定向验收，未运行全仓测试或双宿主远端 CI。
