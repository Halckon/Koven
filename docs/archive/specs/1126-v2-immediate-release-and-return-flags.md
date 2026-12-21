# SPEC-1126：`PureMoveOnly` 立即释放与 `return_flags` 投影不变量验证

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 `lang-frontend-kernel` 中 `FlowFlagPlan::immediate`、`cleanup::return_flags` 与 `FlagWrite` 结构不变量时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1125](1125-v2-kernel-cfg-differential-and-flags.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

补齐 `SPEC-1125` 未覆盖的 `FlowFlagPlan::immediate`（`PureMoveOnly` 立即释放）、`cleanup::return_flags` 投影一致性及 `FlagWrite` 表隔离/顺序不变量，在 `crates/lang-frontend-kernel` 中新增独立验证套件 `tests/immediate_release_and_return_flags_invariants.rs`：

- **混合类型多块 DAG（600 个确定性种子）**：包含 `LexicalResource` 与 `PureMoveOnly` 槽，用独立参考解释器逐语句追踪全部可达路径，核验 `plan.immediate.{overwrites, storage_ends, returns}` 与 `plan.{overwrites, storage_ends, returns}` 均与参考解释器逐点一致；核验纯移动槽与词法槽互不串表，且每条 `FlagWrite` 仅写入 `plan.flags` 内的槽、在块内按语句下标非递减排列。
- **`cleanup::return_flags` 投影一致性**：在纯 `LexicalResource` 非 `scoped` DAG（条件 Init + 覆写、自赋值与跨槽替换、分支内条件转移）上，校验 `return_flags(&checked)` 与 `dag_flags(&input)` 的 `returns` / `overwrites` / `flags` / `writes` 完全相等，且 `storage_ends` 与 `immediate` 全为空。
- **混合 `scoped` 带环 CFG**：4 组组合在 `0, 1, 2, 3, 9` 轮循环下同时模拟词法槽与纯移动槽标志机，均与独立参考解释器一致。

## 2. 范围

- 新增 `crates/lang-frontend-kernel/tests/immediate_release_and_return_flags_invariants.rs`（575 行，远低于 1,000 行尺寸门禁）。
- 归档本 Spec 并同步更新 `docs/archive/specs/README.md`、`docs/specs/inventory.md` 与 Spec 依赖图。

## 3. 非目标

- 不修改任何现有 Rust 源码文件，不修改正式 Phase 3 诊断或 codegen，与在途 PR 分支（`feature/spec-1114-v2-integration`、`feature/spec-1120-v2-next`）保持 100% 正交零冲突。
- 不引入任何外部 crate 依赖，保持 `#![forbid(unsafe_code)]`。

## 4. 验收

- [x] `immediate_release_and_return_flags_invariants` 全部 3 项测试通过。
- [x] `rustfmt --edition 2024 --check` 与 `cargo clippy -p lang-frontend-kernel --tests -- -D warnings` 零警告通过。
- [x] `cargo test -p lang-frontend-kernel` 全套单元与集成测试零回归通过。
- [x] `gen_spec_dag.py`、`check_docs.py` 与 `git diff --check` 全部通过。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/immediate_release_and_return_flags_invariants.rs` | 通过 | 575 行，格式零差异 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel --test immediate_release_and_return_flags_invariants -- --nocapture` | 3 passed, 0 failed（0.01s） | 600 混合 DAG + `return_flags` 投影 + 4 组混合循环 |
| `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings` | 通过（0 warnings） | 无 lint 告警 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel` | 全部通过 | 完整内核 crate 单元与集成测试零回归 |
| `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py && git diff --check` | 通过 | 依赖图、文档门禁与空白检查全部通过 |
