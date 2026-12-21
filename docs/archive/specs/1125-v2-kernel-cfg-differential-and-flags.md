# SPEC-1125：`lang-frontend-kernel` 确定性 CFG 差分与运行时标志机模拟验证

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 `lang-frontend-kernel` 中 `ownership::check_flow`、`cleanup::dag_flags` / `flow_flags` 与 `cleanup::trace` 运行时布尔标志机语义一致性时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1124](1124-v2-cleanup-summary-and-trace-soundness.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

在 `crates/lang-frontend-kernel` 中新增零外部依赖、确定性种子的 CFG 差分与运行时标志机模拟验证套件 `tests/kernel_cfg_differential_invariants.rs`，跨大量随机多块 DAG 与带环 CFG 端到端验证以下不变量：

- **DAG 差分一致性**（800 个种子多块 DAG，一半纯 `LexicalResource`，一半混合 `PureMoveOnly` + `LexicalResource`，包含 `Init`、`Move`、`Transfer`、`ReplaceFresh`、`ReplaceFrom`、`CallUnit(Own)`、`CallUnit(Shared)`）：
  - `ownership::check_flow` 与 `cleanup::dag_flags` 接受/拒绝完全一致；
  - `cleanup::dag_flags` 与 `cleanup::flow_flags` 完整 `FlowFlagPlan` 逐字段相等；
  - 纯 `LexicalResource` DAG 上，`graph::validate` + `ownership::analyze` 与 `check_flow` 接受/拒绝一致，且 `cleanup::return_resources` 与 `dag_flags.returns` 完全相等。
- **运行时布尔标志机模拟 vs `trace::all_returns`**：
  - 沿每条完整返回路径执行 `FlowFlagPlan`（`flags`、`writes`、`overwrites`、`storage_ends`、`returns`），触发的 `Overwrite` / `StorageDead` / `Return` 词法析构序列与 `trace::all_returns` 逐事件一致，且每个触发点的 `OwnerResources.origins` 均包含实际观察到的 `ResourceId`。
- **带环 CFG 多轮模拟**（200 个种子循环图，含 `scoped` 槽与跨循环条件持有槽）：
  - 接受的循环上，`flow_flags` 与 `trace::Replay` 在 `0, 1, 2, 3, 9` 轮下逐事件一致且每个资源实例恰好处置一次。

## 2. 范围

- 新增 `crates/lang-frontend-kernel/tests/kernel_cfg_differential_invariants.rs`（391 行，远低于 1,000 行尺寸门禁）。
- 归档本 Spec 并同步更新 `docs/archive/specs/README.md`、`docs/specs/inventory.md` 与 Spec 依赖图。

## 3. 非目标

- 不修改任何现有 Rust 源码文件，不修改正式 Phase 3 诊断或 codegen，与在途 PR 分支（`feature/spec-1114-v2-integration`、`feature/spec-1120-v2-next`）保持 100% 正交零冲突。
- 不引入任何外部 crate 依赖，保持 `#![forbid(unsafe_code)]`。

## 4. 验收

- [x] `kernel_cfg_differential_invariants` 全部 2 项测试通过（覆盖 800 个随机 DAG + 200 个随机带环 CFG）。
- [x] `rustfmt --edition 2024 --check` 与 `cargo clippy -p lang-frontend-kernel --tests -- -D warnings` 零警告通过。
- [x] `cargo test -p lang-frontend-kernel` 全套单元与集成测试零回归通过。
- [x] `gen_spec_dag.py`、`check_docs.py` 与 `git diff --check` 全部通过。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/kernel_cfg_differential_invariants.rs` | 通过 | 391 行，格式零差异 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel --test kernel_cfg_differential_invariants -- --nocapture` | 2 passed, 0 failed（0.02s） | 800 个 DAG + 200 个带环 CFG 差分与标志机模拟通过 |
| `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings` | 通过（0 warnings） | 无 lint 告警 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel` | 全部通过 | 完整内核 crate 单元与集成测试零回归 |
| `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py && git diff --check` | 通过 | 依赖图、文档门禁与空白检查全部通过 |
