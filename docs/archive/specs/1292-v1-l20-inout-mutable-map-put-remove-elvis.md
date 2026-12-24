# SPEC-1292：`inout MutableMap.put` 与 `remove ?: ...` Elvis 汇合

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `inout MutableMap` 的 `.put`、`.remove` 及 `remove ?: return / error(...)` lowering 与所有权校验时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `8dcd2b412` |
| 所属 Phase | 3、4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 typed SSA 模型与细化层新增 `Operation::MapPutInout { loan, key, value }` 与 `Operation::MapRemoveInout { loan, key }`（镜像 `ContainerAppendInout`）：更新 `ssa/model/operation.rs`、`ssa/refine/body.rs`、`ssa/refine/body/operands.rs`、`ssa/refine/emit.rs`、`ssa/render.rs` 与 `ssa/verify_types/render_types.rs`。
2. 在 `ssa/refine/subset/map.rs` 放通 `inout` `MutableMap` 绑定（`is_none_or(|symbol| self.parameter_mode(symbol) == Some(ParameterMode::Borrow))`）；在 `ssa/refine/build/map/inout.rs`（自 `build/map.rs` 拆出，137 行）实现 `map_put`、`map_put_inout`、`map_remove_inout` 并调用 `end_views_of`。
3. 在 `ssa/verify_operation.rs`、`ssa/verify_ownership/root_exchange.rs`、`ssa/verify_ownership/operation.rs`、`ssa/verify_ownership/aliases/map_inout.rs`（自 `aliases.rs` 拆出，93 行）与 `provider_lifetime.rs` 校验 `LoanKind::Exclusive` 的 `MutableMap` 贷款有效性及别名失效。
4. 在 `llvm/runtime/requirements.rs`、`llvm/adapter/instruction.rs`、`llvm/adapter/instruction/container.rs` 与 `llvm/adapter/map.rs` 收集依赖并经 `PlaceAccess::Loan(*loan)` 回写更新后的 Map header。
5. 在 `crates/lang-cli/tests/native_cli/structural_map_keys.rs` 新增 `inout_mutable_map_put_and_remove_elvis_work_on_both_entries`，覆盖 `inout MutableMap<Int, Int>` `.put` / `.remove ?: error("missing")` / `.remove ?: return -1` 及 `inout MutableMap<String, Int>` `.put(k.clone(), v)` / `.remove(borrow k) ?: -9`（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli structural_map_keys` | **19/19 通过**（9.53s，含新增 `inout_mutable_map_put_and_remove_elvis_work_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（51.96s）；修复 `subset/map.rs` 两处 `clippy::nonminimal-bool`。 |
| 单文件行数约束 | `wc -l` 核验所有改动/新增 Rust 文件 | 全部 ≤ 1000 行（`build/map.rs` 952、`build/map/inout.rs` 137、`aliases.rs` 987、`aliases/map_inout.rs` 93、`subset/map.rs` 883）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓 `cargo test` 或远端 Linux CI / ASan / LSan。
