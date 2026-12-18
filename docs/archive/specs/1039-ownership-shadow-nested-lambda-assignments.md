# SPEC-1039：放开嵌套 lambda 内的赋值投影

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护嵌套 lambda 捕获分析与体内赋值（局部写入或共享捕获字段/下标写入）的影子对照投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1010](1010-ownership-shadow-nested-lambdas.md)、[SPEC-1016](1016-ownership-shadow-body-rooted-lambda-writes.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

收口 2000 种子随机差分中占比最高的剩余范围外原因 `general: assignment in a nested lambda`（16/31）。外层 lambda 扫描嵌套体以收集捕获时，不再因为嵌套 lambda 内出现 `Expression::Assignment` 而直接判定范围外；内层 lambda 在自身投影时独立运行 `captures()`、`reject_body_writes()` 与内核检查。

## 2. 范围

- `crates/lang-frontend/src/ownership_checking/kernel_projection/closure.rs`：
  - 在 `captures()` 遍历表达式时，若 `nested == true` 且遇到 `Expression::Assignment`，跳过将其记为外层直接赋值（不再返回 `Err("general: assignment in a nested lambda")`），继续递归收集目标与右值中的外层自由变量捕获。
  - 内层 lambda 体内对局部变量的写入（SPEC-1016）正常通过，对共享捕获的字段/下标写入由内层自身投影交内核报 `LOAN_IMMUTABLE` / `MOVE_BORROWED`。
- 更新回归测试：
  - `scripts/loan_kernel/phase2_replay/tests/general_closure_captures.rs`：在 `a_nested_lambda_is_projected_with_its_enclosing_body` 中补充嵌套 lambda 局部赋值与字段写入用例。

## 3. 非目标

- 修改 `crates/lang-frontend-kernel` 判定内核。
- 改变外层 lambda 对嵌套 lambda 共享捕获的合并规则（SPEC-1010）。

## 4. 验收

- [x] 嵌套 lambda 内的局部赋值与共享捕获字段/下标写入均参与影子对照且与前端判定一致。
- [x] 2000 种子随机差分中 `general: assignment in a nested lambda` 由 16 降至 0，零分歧、零失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` 全量 `--no-fail-fast` | 全部 0 失败 | 含 `general_closure_captures.rs` 嵌套 lambda 赋值用例 |
| `cargo test -p lang-frontend --lib ownership_checking` | 973 passed, 0 failed | 14 ignored（CI-only） |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 12 passed, 0 failed | CLI 开关验收 |
| `check_ownership_shadow.py --cli target/debug/kovenc --jobs 4` | `files=815 functions=2333 agree=2321 out_of_scope=12 frontend_unsupported=0 divergences_or_errors=0` | 零分歧 |
| `ownership_shadow_fuzz.py --cli target/debug/kovenc --seed 0 --count 2000 --jobs 4` | `compared_f=1862 agree=24278 out_of_scope=6 frontend_unsupported=0 failures=0` | 本项原因 16 -> 0，24,278 函数零分歧 |
| `clippy -D warnings`、`cargo fmt --all --check`、`check_rust_sizes.py --base origin/main`、`check_docs.py` | 全部通过 | 无告警、无超限文件 |
