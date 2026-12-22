# SPEC-1220：`Unit` 直接与泛型 `<T : Equatable>` 等值比较降级

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `ValueEquality::nominal` 与 `Unit` 的 `==` / `!=` 降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n04-batch10`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 的 `ValueEquality::nominal` 中放行 `UnitTypeKind::Builtin(BuiltinType::Unit)`，复用既有 `ValueEquality::Always` 计划。
2. 在 `crates/lang-codegen/src/ssa/refine/build/value.rs` 的 `nominal_equality` 开头显式处理 `ValueEquality::Always`：按左到右顺序用 `self.expression(left)?` 与 `self.expression(right)?` 求值两侧（保留副作用与发散），发射 `ROp::Constant(ScalarConstant::Boolean(operator == BinaryOperator::Equal))` 并执行 `AfterBinaryOperands` 丢弃点。
3. 在 `crates/lang-cli/tests/native_cli/equality_capability.rs` 新增 `equatable_unit_equality_and_generic_bound_work`，经 `super::assert_both_native_entries` 校验 `<T : Equatable>` 与直接 `Unit` 的 `==` / `!=` 结果及求值顺序。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability::` | **4/4 通过**（3.39s），含新增 `equatable_unit_equality_and_generic_bound_work`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（31.37s）；改动文件 `value_equality.rs` 218 行、`value.rs` 765 行、`equality_capability.rs` 113 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
