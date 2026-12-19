# SPEC-1040：可变捕获在 lambda 体内的独占借用与字段/下标写入投影

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 lambda 体内对可变捕获（`Binding::Mutating`）施加显式 `&` 实参、字段链写入或直接下标写入（`L0135` -> `LOAN_IMMUTABLE`）的影子对照投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1020](1020-ownership-shadow-move-only-var-capture-replacement.md)、[SPEC-1037](1037-ownership-shadow-borrow-local-consume-and-inout.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

收口 2000 种子随机差分中的 `general: lambda writes outside its body`（4 -> 1）。当 lambda 体内既对捕获的 `var` 变量做整值替换（因而按 `Binding::Mutating` 独占捕获），又对同一捕获或其字段/直接下标做显式 `&` 独占借用、字段链写入或下标写入时，前端在 `&`、字段或下标处报 `L0135`；影子投影将其经不可变 `Root::Shared` 代理槽提交内核报 `LOAN_IMMUTABLE`，与前端逐例对齐。

## 2. 范围

- `crates/lang-frontend/src/ownership_checking/kernel_projection/mod.rs`、`lambda_body.rs`：
  - 新增 `mutating_captures: Vec<LocalId>` 并在 `bind_capture` 遇到 `Binding::Mutating` 时登记；
  - 更新 `reject_body_writes`，放行以 `Binding::Mutating` 捕获为根的显式 `&` 实参、字段链写入与直接下标写入进入投影。
- `crates/lang-frontend/src/ownership_checking/kernel_projection/expr.rs`：
  - 在 `call_operands_in_frame` 中将非 receiver 的 `Mode::Inout` 实参（`&x`、`&h.a`、`&xs[0]` 及 `xs[0] = v` 对应的 `set` 写入）若根属于 `mutating_captures`，改经 `self.shared_proxy(...)` 投影，由内核在对应 span 报 `LOAN_IMMUTABLE`。
- `crates/lang-frontend/src/ownership_checking/kernel_projection/write.rs`：
  - 新增 `reject_mutating_capture_write`，在 `write_field` 与 `write_nested_field` 遇到根属于 `mutating_captures` 的字段写入时，经 `self.shared_proxy(target)` 发出 1 参数 `Mode::Inout` 的 `Op::CallUnit`（兼容 `Copyable` 与 `MoveOnly` 字段，避免对 `Copyable` 代理根发出整值 `Op::Write`），由内核在 `target` 处报 `LOAN_IMMUTABLE`。
- 更新回归测试：
  - `scripts/loan_kernel/phase2_replay/tests/general_closure_captures.rs`：在 `a_move_only_var_capture_is_replaced_in_the_body` 中断言 `eat(x)` 报 `MOVE_BORROWED`、`bump(&x)` 与 `b.a = Res(4)` 报 `LOAN_IMMUTABLE`；
  - `scripts/loan_kernel/phase2_replay/tests/general_lambda_bodies.rs`：将 `run({ x = 1; bumpi(&x) })` 更新为断言 `Some(("LOAN_IMMUTABLE", 40))`。

## 3. 非目标

- 修改 `crates/lang-frontend-kernel` 判定内核。
- 放开其余极少数非常规体表写入形态（2000 种子中仅余 1 例 `general: lambda writes outside its body`）。

## 4. 验收

- [x] 可变捕获在 lambda 体内的 `&` 实参、字段链写入（含 MoveOnly 字段）与直接下标写入与前端逐例一致（`LOAN_IMMUTABLE`）。
- [x] 2000 种子随机差分中 `general: lambda writes outside its body` 由 4 降至 1，零分歧、零失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` 全量 `--no-fail-fast` | 全部 0 失败 | 含 `general_closure_captures.rs`、`general_lambda_bodies.rs` 更新用例 |
| `cargo test -p lang-frontend --lib ownership_checking` | 973 passed, 0 failed | 14 ignored（CI-only） |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 12 passed, 0 failed | CLI 开关验收 |
| `check_ownership_shadow.py --cli target/debug/kovenc --jobs 4` | `files=815 functions=2333 agree=2321 out_of_scope=12 frontend_unsupported=0 divergences_or_errors=0` | 零分歧 |
| `ownership_shadow_fuzz.py --cli target/debug/kovenc --seed 0 --count 2000 --jobs 4` | `compared_f=1862 agree=24278 out_of_scope=6 frontend_unsupported=0 failures=0` | 本项原因 4 -> 1，24,278 函数零分歧 |
| `clippy -D warnings`、`cargo fmt --all --check`、`check_rust_sizes.py --base origin/main`、`check_docs.py` | 全部通过 | 无告警、无超限文件 |
