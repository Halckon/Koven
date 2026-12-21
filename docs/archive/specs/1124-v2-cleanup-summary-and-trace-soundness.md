# SPEC-1124：`lang-frontend-kernel` cleanup 返回汇总与 trace 实例守恒可靠性验证

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 `lang-frontend-kernel` 中 `cleanup`（`uniform_returns` / `conditional_returns` / `plan` / `verify`）与 `cleanup::trace`（`Replay` / `all_returns` / `replay` / `verify`）可靠性与实例守恒不变量时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1123](1123-v2-destructure-and-field-bounded-exhaustive.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

在 `crates/lang-frontend-kernel` 中新增独立的可靠性与代数一致性验证套件 `tests/cleanup_summary_and_trace_soundness.rs`，覆盖以下核心不变量：

- **菱形与共享入口合流的汇总等价性**：在两臂 `Empty` / `InitOnly` / `InitThenMove` / `InitTransferTo1` 全部 4×4=16 种组合及共享入口 `Init` 条件移出/转移 5 组用例上，验证 `plan`、`plan_path` 与 `all_returns` 逐路径一致；`conditional_returns` 与独立逐路径预言机（`Always` / `IfOwned` / `Multiple`）完全一致；`uniform_returns` 仅在所有路径对同一 `owner` 持有相同 `ResourceId` 时接受，其余均报 `Unsupported("return cleanup depends on the path")`。
- **复合操作的实例守恒与变异拒绝**：在包含 `Init`、`ReplaceFresh`、`ReplaceFrom`（含自赋值）、`Transfer` 与 `CallUnit(Own)` 的路径上，验证每个 `LexicalResource` 实例恰好处置一次且自赋值不产生额外析构；`Replay::verify` 拒绝全部单事件截断、重复、相邻交换、`owner` 翻转、`occurrence` 偏移与尾部多余事件。
- **循环 `occurrence` 越过前缀扫描阈值**：覆盖 `0..=10` 轮循环（当轮次 ≥ 8 时路径长度 ≥ 10，越过 `trace.rs` 的 `steps <= 8` 快路径阈值），验证每轮实例编号精确、守恒成立且 `verify` 拒绝末轮 `occurrence` 偏差。
- **校验优先级**：验证 `Replay::verify` 在候选完全不匹配时仍优先返回路径结构错误（起点非入口、终点非 Return、非法 CFG 边）。

## 2. 范围

- 新增 `crates/lang-frontend-kernel/tests/cleanup_summary_and_trace_soundness.rs`（496 行，远低于 1,000 行尺寸门禁）。
- 归档本 Spec 并同步更新 `docs/archive/specs/README.md`、`docs/specs/inventory.md` 与 Spec 依赖图。

## 3. 非目标

- 不修改任何现有 Rust 源码文件，不修改正式 Phase 3 诊断或 codegen，与在途 PR 分支（`feature/spec-1114-v2-integration`、`feature/spec-1120-v2-next`）保持 100% 正交零冲突。
- 不改变 `lang-frontend-kernel` 零外部依赖与 `#![forbid(unsafe_code)]` 约束。

## 4. 验收

- [x] `cleanup_summary_and_trace_soundness` 全部 4 项测试通过。
- [x] `rustfmt --edition 2024 --check` 与 `cargo clippy -p lang-frontend-kernel --tests -- -D warnings` 零警告通过。
- [x] `cargo test -p lang-frontend-kernel` 全套单元与集成测试零回归通过。
- [x] `gen_spec_dag.py`、`check_docs.py` 与 `git diff --check` 全部通过。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/cleanup_summary_and_trace_soundness.rs` | 通过 | 496 行，格式零差异 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel --test cleanup_summary_and_trace_soundness` | 4 passed, 0 failed（0.00s） | 覆盖菱形合流汇总等价、实例守恒与变异拒绝、循环 `occurrence` 与校验优先级 |
| `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings` | 通过（0 warnings） | 无 lint 告警 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel` | 全部通过 | 完整内核 crate 单元与集成测试零回归 |
| `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py && git diff --check` | 通过 | 依赖图、文档门禁与空白检查全部通过 |
