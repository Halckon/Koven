# SPEC-1121：Copyable Elvis 两侧按读取与复制投影借用操作数

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护影子对照投影中结果 `Copyable` 的 Elvis 表达式（`left ?: right`）对借用局部、派生借用形参与控制流右臂的投影规则时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1120](1120-v2-copyable-exclusive-place-roots.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

补齐 `kernel_projection/elvis.rs` 在结果类型为 `Copyable` 时的投影缺口：此前 `elvis()` 未将 `Copyable` 结果路径与移动专属提取路径分离，导致：

- 左侧为 `Copyable` 借用局部（如 `borrow val p = h.opt; val k = p ?: 0`）时，走入 `Val::Loan(..) => Err("general: consumes a borrow local")`，误退回范围外并错失对 `takeoh(h); val k = p ?: 0` 的 `LOAN_CONFLICT` 判定；
- 左侧或右侧为派生自移动专属 `Borrow` 形参的 `Copyable` 借用局部（如 `fun f(h: OptHolder) { borrow val p = h.opt; val k = p ?: 0 }`、`val k = nn() ?: p`）时，分别在 `elvis()` 左侧分支与 `result_value()` -> `consume()` 右侧分支走入 `Val::Borrowed => Err("general: consumes a borrowed parameter")`，误退回范围外。

本次将 `Copyable` 结果的 Elvis 显式按“判空读取左侧 + `null` 边按语句/读取求值右侧”投影，不消费借用局部或借用形参；移动专属结果路径保持既有 `selected_move_only_elvis()` 与范围外边界不变。

## 2. 范围

- `crates/lang-frontend/src/ownership_checking/kernel_projection/elvis.rs`：
  - `elvis()` 先检查结果表达式类型是否为 `Copyability::Copyable`：若是，则先 `self.read_expr(left)?`，再建立 `(non_null, null, join)` 分支，`non_null` 直接汇合，`null` 边调用 `self.expression_statement(right)?`（覆盖控制流/跳转/发散调用与普通读取），不再进入 `Op::Move` 或 `consume()`；
  - 原 `selected_elvis()` 收敛为 `selected_move_only_elvis()`，保持移动专属结果下前端 `elvis_selection` 选择与范围外规则不变。
- `scripts/loan_kernel/phase2_replay/tests/general_nullable_extraction.rs`：
  - `PRE` 补充 `class OptHolder(val opt: Int?, val n: Int)` 与 `fun takeoh(own h: OptHolder): Unit {}`；
  - 新增 `copyable_elvis_reads_borrowed_locals_and_parameters`，覆盖 10 组正反用例（借用局部位于左侧/右侧、`takeoh(h)` 引发的 `LOAN_CONFLICT`、派生自 `Borrow` 形参的 `Copyable` 借用局部、带括号操作数、含 `if (c) return 1 else q` 的控制流右臂、以及 `Copyable var` 左侧配移动专属字段读取的 `LOAN_UNAVAILABLE`），均与 `kovenc check` 前端诊断逐例一致。

## 3. 非目标

- 不修改 `crates/lang-frontend-kernel` 判定内核，不触及正式 Phase 3 诊断与 codegen（遵循 ADR-0048 影子对照边界）。
- 不修改 `expr.rs`（保持与在途 PR 分支正交），不改变移动专属 Elvis 与 `!!` 对借用形参的范围外边界。

## 4. 验收

- [x] `Copyable` Elvis 的左右两侧借用局部与派生借用形参均正确投影，接受合法复制并在来源冲突/不可用时精准报 `LOAN_CONFLICT` / `LOAN_UNAVAILABLE`。
- [x] `general_nullable_extraction` 及 5 个相关 `phase2_replay` 目标、`kernel_projection` 单测、全仓影子门禁与随机差分全部通过且零分歧。
- [x] `rustfmt --edition 2024 --check`、严格 Clippy（`-D warnings`）、`gen_spec_dag.py` 与 `check_docs.py` 全部通过。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` 6 个相关目标（`general_nullable_extraction` 8、`general_arm_propagation` 1、`general_borrow_locals` 7、`general_short_circuit` 5、`general_value_jumps` 4、`general_copyable_locals` 7） | 32 passed, 0 failed | 含红测复现与转绿验收 |
| `kovenc check` 逐例前端对照（10 个新增函数） | 全部一致 | `c2`/`c4` 报 `L0135`、`c10` 报 `L0131`，其余 7 例接受 |
| `cargo test --locked --offline -j1 -p lang-frontend --lib kernel_projection` | 11 passed, 0 failed | 投影与影子比较单测全绿 |
| `rustfmt --edition 2024 --check`（变更 Rust 文件） | 通过 | 无格式差异 |
| `cargo clippy --locked --offline -j1 -p lang-frontend --lib -- -D warnings` 与 `phase2_replay --test general_nullable_extraction -- -D warnings` | 通过 | 零告警 |
| `python3 scripts/check_ownership_shadow.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc` | `files=821 functions=2372 agree=2362 out_of_scope=10 frontend_unsupported=0 not_compared=108 no_report=21 divergences_or_errors=0` | 全仓零分歧 |
| `python3 scripts/ownership_shadow_fuzz.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc --count 40 --seed 20261221` | `programs=40 compared_f=39 agree=507 out_of_scope=0 frontend_unsupported=0 not_compared=1 no_report=0 failures=0` | 随机差分零失败 |
| `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py` | 通过 | 依赖图与文档门禁同步通过 |
