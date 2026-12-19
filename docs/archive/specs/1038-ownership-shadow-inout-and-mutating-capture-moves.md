# SPEC-1038：放开 `inout` 形参移出投影

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 `inout` 形参按值消费（`L0133`）或 `move` 捕获移出（`L0138`）的影子对照投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1020](1020-ownership-shadow-move-only-var-capture-replacement.md)、[SPEC-1037](1037-ownership-shadow-borrow-local-consume-and-inout.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

收口 2000 种子随机差分中的 `general: moves out of an inout parameter`（6/31）。`lang-frontend-kernel` 已原生支持对非 `Copyable` 的 `Root::Exclusive` 根发出 `Op::Move` 并报 `MOVE_BORROWED`（对应前端 `L0133`，以及 `move { eat(p) }` 场景的 `L0138`），投影层无需在入口前拦截为范围外。

## 2. 范围

- `crates/lang-frontend/src/ownership_checking/kernel_projection/mod.rs`、`lambda_body.rs`：
  - 移除过时的 `self.exclusive: Vec<LocalId>` 守卫与 `general: moves out of an inout parameter` 范围外分支；
  - `inout` 形参与可变捕获的独占槽仍声明为 `Root::Exclusive`，消费路径直接发出 `Op::Move` 交由内核判定。
- 更新回归测试：
  - `scripts/loan_kernel/phase2_replay/tests/general_inout.rs`：将 `moving_out_of_an_inout_parameter_is_rejected_by_the_kernel` 更新为断言 `MOVE_BORROWED`；
  - `scripts/loan_kernel/phase2_replay/tests/general_destructure.rs`：将 `inout p: Packet` 解构用例更新为断言 `Some(("MOVE_BORROWED", 42))`。

## 3. 非目标

- 修改 `crates/lang-frontend-kernel` 判定内核。
- 修改前端所有权诊断或放宽 `inout` 形参消费语义。

## 4. 验收

- [x] `inout` 形参的按值传参、绑定、解构与 `move` 闭包移出均交由内核判定并与前端一致（`MOVE_BORROWED`）。
- [x] 2000 种子随机差分中 `general: moves out of an inout parameter` 由 6 降至 0，零分歧、零失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` 全量 `--no-fail-fast` | 全部 0 失败 | 含 `general_inout.rs`、`general_destructure.rs` 更新用例 |
| `cargo test -p lang-frontend --lib ownership_checking` | 973 passed, 0 failed | 14 ignored（CI-only） |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 12 passed, 0 failed | CLI 开关验收 |
| `check_ownership_shadow.py --cli target/debug/kovenc --jobs 4` | `files=815 functions=2333 agree=2321 out_of_scope=12 frontend_unsupported=0 divergences_or_errors=0` | 零分歧 |
| `ownership_shadow_fuzz.py --cli target/debug/kovenc --seed 0 --count 2000 --jobs 4` | `compared_f=1862 agree=24278 out_of_scope=6 frontend_unsupported=0 failures=0` | 本项原因 6 -> 0，24,278 函数零分歧 |
| `clippy -D warnings`、`cargo fmt --all --check`、`check_rust_sizes.py --base origin/main`、`check_docs.py` | 全部通过 | 无告警、无超限文件 |
