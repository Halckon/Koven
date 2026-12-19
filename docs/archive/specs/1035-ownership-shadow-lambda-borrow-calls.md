# SPEC-1035：放开 lambda 体内的借用调用投影

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 lambda 体内的 `borrow val` 或借用调用实参的影子对照投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1020](1020-ownership-shadow-move-only-var-capture-replacement.md)、[SPEC-1021](1021-loop-borrow-locals-r-loop.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

闭包捕获 L3a/L3b 落地后，lambda 体已由 `project_lambda_body` 作为独立 callable 逐项投影；但 `closure.rs` 的 `check_lambda_body` 与 `expr.rs` 的无捕获 `Expression::Lambda` 分支在调用 `project_lambda_body` 之前仍保留着 `reject_hidden_borrow_calls`，导致体内包含合法 `borrow val l0 = view(...)` 或借用调用实参的 lambda 均被提前挡在范围外（200 种子随机差分中占 15/40）。

## 2. 范围

- 移除 `crates/lang-frontend/src/ownership_checking/kernel_projection/closure.rs`（`check_lambda_body`）与 `expr.rs`（无捕获 `Expression::Lambda`）中在 `project_lambda_body` 之前调用的 `reject_hidden_borrow_calls` 闸门。
- 更新 `borrow_return.rs` 中 `reject_hidden_borrow_calls` 的注释，保留其余 3 处用于真正跳过子树的调用点（`expr.rs` 表达式 `if`/`when` 与成员/下标链）。
- 未经证明的借用调用（如体内 `val x = view(a)`，前端报 `L0163`）仍由 `project_lambda_body` 内的 `call` / `expr` 规则拒绝为范围外，不静默放行。
- 在 `scripts/loan_kernel/phase2_replay/tests/general_lambda_bodies.rs` 新增 `borrow_calls_inside_lambda_bodies_are_judged`。

## 3. 非目标

- 改变 lambda 捕获表、闭包局部或借用调用来源证明规则本身。
- 放开 `expr.rs` 中真正跳过子树的 `reject_hidden_borrow_calls`。

## 4. 验收

- [x] 捕获与无捕获 lambda、闭包局部、move lambda、mutating 捕获、嵌套及循环内 lambda 中的借用调用均由体投影对照，非法借用调用仍报范围外。
- [x] 全仓门禁与随机差分零分歧、零失败；`general: borrowed call result outside a proven return` 在 500 种子差分中降为 0。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` `general_lambda_bodies` | 15/15 通过 | 新增 `borrow_calls_inside_lambda_bodies_are_judged`（含活跃借用下移出捕获报 `LOAN_CONFLICT`、借用结束后报 `MOVE_BORROWED`、非法 `val x = view(...)` 保持范围外） |
| `phase2_replay` 全量 `--no-fail-fast` | 全部 0 失败 | 与 SPEC-1036 共同验证 |
| `check_ownership_shadow.py --cli target/debug/kovenc --jobs 4` | `files=815 functions=2333 agree=2321 out_of_scope=12 frontend_unsupported=0 divergences_or_errors=0` | 零分歧 |
| `ownership_shadow_fuzz.py --cli target/debug/kovenc --seed 0 --count 500 --jobs 4` | `compared_f=439 agree=6043 out_of_scope=28 frontend_unsupported=0 failures=0` | `borrowed call result outside a proven return` 由 200 种子 15 次降为 0 |
| `cargo fmt --all --check`、`check_rust_sizes.py --base origin/main` | 通过 | 无超限文件 |
