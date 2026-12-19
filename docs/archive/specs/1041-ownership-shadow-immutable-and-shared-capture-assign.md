# SPEC-1041：不可变或共享捕获槽在 lambda 体内的直接赋值投影

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 lambda 体内对不可变或外层共享捕获槽（`!mutable || root == Root::Shared`）直接整值赋值（`L0134`/`L0135` -> `LOAN_IMMUTABLE`）及其右值错误优先级的影子对照投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1039](1039-ownership-shadow-nested-lambda-assignments.md)、[SPEC-1040](1040-ownership-shadow-mutating-capture-exclusive-uses.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

收口 2000 种子随机差分中最后 1 例 `general: lambda writes outside its body`（1 -> 0，复现为 Seed 859：嵌套 lambda 直接整值赋值外层按 `Binding::Shared` 捕获的移动专属 `var`），并统一 `val`/`inout`/共享捕获等不可变 `Root::Shared` 槽直接赋值的投影，使其按右值优先顺序交给内核在目标处报 `LOAN_IMMUTABLE`（对应前端 `L0134`/`L0135`）。

## 2. 范围

- `crates/lang-frontend/src/ownership_checking/kernel_projection/closure.rs`：
  - `captures()` 在直接赋值目标为已跟踪局部且 `!slot.mutable || slot.root != Root::Owned` 时保持 `Binding::Shared`，不再返回 `general: lambda writes a captured place`。
- `crates/lang-frontend/src/ownership_checking/kernel_projection/lambda_body.rs`：
  - `reject_body_writes()` 放行对 `Binding::Shared` 捕获（移动专属或已跟踪 Copyable）的直接赋值进入体投影。
- `crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_local.rs`：
  - 新增 `copyable_shared_proxy()`，在入口块初始化一个 `TypeClass::Copyable`、`mutable: false`、`Root::Shared` 的不可变代理槽。
- `crates/lang-frontend/src/ownership_checking/kernel_projection/expr.rs`、`write.rs`：
  - 在 `assign()` 遇到 `!mutable && root == Root::Shared` 槽时，拒绝 `branched` 右值，先按右值执行 `Op::Move` / `consume_loan`，再经 `copyable_shared_proxy()` 发出整值 `Op::Write`；同块右值出错时由内核既有 SPEC-1007 规则优先报右值，否则在目标区间报 `LOAN_IMMUTABLE`。
  - `write.rs` 的 `reject_mutating_capture_write` 同步复用 `copyable_shared_proxy()` + `Op::Write`，移除冗余构造。
- 更新回归测试：
  - `scripts/loan_kernel/phase2_replay/tests/general_closure_captures.rs`：新增 `direct_assignment_to_an_immutable_or_shared_capture_is_rejected`（覆盖 `inout`、`val`、嵌套 lambda 的 Copyable/MoveOnly 共享捕获及 MoveOnly 右值优先报 `MOVE_BORROWED`）；
  - `scripts/loan_kernel/phase2_replay/tests/general_inout.rs`：更新 `fun f(p: R) { p = R(1) }` 断言 `Some(("LOAN_IMMUTABLE", 14))`。

## 3. 非目标

- 修改 `crates/lang-frontend-kernel` 判定内核。
- 收口 2000 种子中剩余的 5 例 `general: lambda captures an unproven value`（均对应前端 `L0164` 未证明来源）。

## 4. 验收

- [x] 不可变与共享捕获槽在 lambda 体内的直接赋值（含右值先出错情形）与前端逐例一致。
- [x] 2000 种子随机差分中 `general: lambda writes outside its body` 降至 0（剩余 5 例全为 `general: lambda captures an unproven value`），零分歧、零失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` 全量 `--no-fail-fast` | 全部 0 失败 | 含 `general_closure_captures.rs`、`general_inout.rs` 新增/更新用例 |
| `cargo test -p lang-frontend --lib ownership_checking` | 973 passed, 0 failed | 14 ignored（CI-only） |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 12 passed, 0 failed | CLI 开关验收 |
| `check_ownership_shadow.py --cli target/debug/kovenc --jobs 4` | `files=815 functions=2333 agree=2322 out_of_scope=11 frontend_unsupported=0 divergences_or_errors=0` | 含 SPEC-1042 联合验证，零分歧 |
| `ownership_shadow_fuzz.py --cli target/debug/kovenc --seed 0 --count 2000 --jobs 4` | `compared_f=1863 agree=24279 out_of_scope=5 frontend_unsupported=0 failures=0` | `lambda writes outside its body` 1 -> 0，24,279 函数零分歧 |
| `clippy -D warnings`、`cargo fmt --all --check`、`check_rust_sizes.py --base origin/main`、`check_docs.py` | 全部通过 | 无告警、无超限文件 |
