# SPEC-1037：借用局部消费与显式 `&` 独占借用投影

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护借用局部消费（`L0133`）或借用局部/`for` 元素显式 `&` 独占借用（`L0134`）的影子对照投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1008](1008-ownership-shadow-borrow-local-element-move.md)、[SPEC-1021](1021-loop-borrow-locals-r-loop.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

收口 500 种子随机差分中排名前两位的剩余范围外原因：

1. `general: exclusive borrow of an untracked place`（11/28）：对借用局部（移动专属或 Copyable）以及 `for` 循环借用元素施加显式 `&` 独占借用（前端在 `&` 处报 `L0134`）。
2. `general: consumes a borrow local`（9/28）：消费移动专属借用局部，包括按值传参、初始化 `val`、赋值右值、`return`、控制表达式尾值、`!!` 提取与消费式解构（前端在名称处报 `L0133`）。

## 2. 范围

- `crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_local.rs`：
  - 新增 `shared_proxy`，为借用局部或未跟踪借用绑定建立不可变 `Root::Shared` 代理槽并在入口块首部插入 `Op::Init`；
  - 新增 `consume_loan`，先发出 `Op::BorrowUse(loan)` 维持底层借用活跃（确保早先来源不可用 `L0131` 与来源冲突 `L0135` 仍先报告），移动专属时再经代理槽发出 `Op::Move`，由内核在名称处报 `MOVE_BORROWED`（`L0133`）；
  - 新增 `inout_borrowed_place`，处理带显式 `&` 的 `Val::Loan`、`Val::Borrowed` 与 `copyable_borrows`，经不可变 `Root::Shared` 代理槽作为 `Mode::Inout` 实参提交内核，在 `&` 处报 `LOAN_IMMUTABLE`（`L0134`）。
- `crates/lang-frontend/src/ownership_checking/kernel_projection/mod.rs`、`expr.rs`：在 `declare`、`consume`、`assign` 及 `call_operands_in_frame` 的 `Inout`/`Value` 路径接入上述投影。
- 更新 `scripts/loan_kernel/phase2_replay/tests/` 中 7 个回归测试（`general_borrow_locals.rs`、`general_borrow_for.rs`、`general_control_results.rs`、`general_copyable_borrows.rs`、`general_destructure.rs`、`general_field_writes.rs`、`general_other_borrow_calls.rs`），将原范围外断言升级为内核精确诊断对照并补充优先级用例。

## 3. 非目标

- 修改 `crates/lang-frontend-kernel` 判定内核。
- 放开借用局部字段的 `&l0.f` 独占借用或修改前端所有权诊断。

## 4. 验收

- [x] 移动专属借用局部的消费（传参、绑定、赋值、`return`、尾值、`!!`、解构）与前端逐例对照（`MOVE_BORROWED`），且早先 `L0131`/`L0135` 优先级保持一致。
- [x] 借用局部（含 Copyable）与 `for` 借用元素的显式 `&` 实参与前端逐例对照（`LOAN_IMMUTABLE`）。
- [x] 全仓门禁与 500/2000 种子随机差分零分歧、零失败；两项原因在随机差分中均降为 0。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` 全量 `--no-fail-fast` | 全部 0 失败 | 含 7 个更新后的借用局部/元素/控制/解构/写入/调用测试 |
| `cargo test -p lang-frontend --lib ownership_checking` | 973 passed, 0 failed | 14 ignored（CI-only） |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 12 passed, 0 failed | CLI 开关验收 |
| `check_ownership_shadow.py --cli target/debug/kovenc --jobs 4` | `files=815 functions=2333 agree=2321 out_of_scope=12 frontend_unsupported=0 divergences_or_errors=0` | 零分歧 |
| `ownership_shadow_fuzz.py --cli target/debug/kovenc --seed 0 --count 500 --jobs 4` | `compared_f=458 agree=6062 out_of_scope=9 frontend_unsupported=0 failures=0` | 范围外由 28 降至 9，两项原因均降为 0 |
| `ownership_shadow_fuzz.py --cli target/debug/kovenc --seed 0 --count 2000 --jobs 4` | `compared_f=1837 agree=24253 out_of_scope=31 frontend_unsupported=0 failures=0` | 24,253 函数零分歧 |
| `clippy -D warnings`、`cargo fmt --all --check`、`check_rust_sizes.py --base origin/main`、`check_docs.py` | 全部通过 | 无告警、无超限文件 |
