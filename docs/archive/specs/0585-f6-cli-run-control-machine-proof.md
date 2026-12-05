# SPEC-0585：F6 `lang-cli-kernel/run_control` 取消信号位编码、SIGKILL 升级与 PGID 保护回收门禁双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/run_control` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第三片） |
| 前置 Spec | [SPEC-0584](0584-f6-cli-diagnostic-escape-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0584](0584-f6-cli-diagnostic-escape-machine-proof.md) 推进轨道 C，对 `crates/lang-cli/src/run_control.rs` 的原子取消信号位编码（低 16 位首个信号 + `1 << 16` 重复标志）、`SIGKILL` 升级条件以及防止过早释放 PGID 的子进程回收门禁抽离至 `crates/lang-cli-kernel/src/run_control.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有信号处理或进程组清理语义。

### 1.1 证明对象与源码对应

- `record_signal_state` / `extract_cancelled_signal` / `is_repeated_signal`（`lang-cli-kernel::run_control` ↔ `run_control.rs`）：
  - **定理 1（`recordSignal_first`，`unbounded`）**：初始状态记录首个信号时 `repeated = false`。
  - **定理 2（`recordSignal_preserves_first`，`unbounded`）**：已有首个信号时，后续信号永不覆盖首个信号且将 `repeated` 置为 `true`。
  - **定理 3（`recordSignal_two_preserves_first`，`unbounded`）**：连续记录任意两个信号后仍保留首个信号。
- `should_escalate_sigkill`：
  - **定理 4（`shouldEscalateSigkill_idempotent`，`complete finite domain`）**：已执行 `SIGKILL` 后永不重复触发升级。
- `can_reap_child`：
  - **定理 5（`canReapChild_forwarded_requires_kill`，`complete finite domain`）**：已转发取消信号且尚未 `SIGKILL` 时恒禁止回收 leader（保护 PGID 保留）。
  - **定理 6（`canReapChild_requires_both_pipes`，`complete finite domain`）**：任一 stdout/stderr 管道未读完时恒禁止回收。

### 1.2 Kani 有界验证（零 LLVM 子 crate 直接验证）

在 `crates/lang-cli-kernel/src/run_control_kani.rs` 提供 3 个 harness：
- `verify_cli_run_control_signal_state_preserves_first`
- `verify_cli_run_control_escalate_sigkill_exhaustive`
- `verify_cli_run_control_reap_gate_exhaustive`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_cli_run_control/` 零 Mathlib。
- 不修改任何 POSIX `sigaction` / `kill` / `waitid` 系统调用边界。

## 3. 验收清单

- [x] `formal/parser/f6_cli_run_control/F6CliRunControl.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliRunControl.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：全部 6 条定理零公理依赖
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档
