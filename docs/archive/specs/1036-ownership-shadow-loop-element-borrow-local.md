# SPEC-1036：放开循环体内移动专属元素下标 `borrow val` 投影

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护循环体内 `borrow val` 元素下标的影子对照投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1008](1008-ownership-shadow-borrow-local-element-move.md)、[SPEC-1021](1021-loop-borrow-locals-r-loop.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

[SPEC-1008](1008-ownership-shadow-borrow-local-element-move.md) 在 `borrows_a_move_only_element` 中保留了 `!self.within_loop()`，因为 Guide v0.93 对循环内借用局部一律报 `L0164`。[SPEC-1021](1021-loop-borrow-locals-r-loop.md) 启用 Guide v0.95 R-loop 后，循环体内 `borrow val l = xs[0]`（移动专属元素）不再报 `L0164`，而是与循环外一致报 `L0136`（根不可用时报 `L0131`），该限制因此成为 200 种子随机差分中并列第一的范围外原因（15/40）。

## 2. 范围

- 从 `crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_local.rs` 的 `borrows_a_move_only_element` 移除 `!self.within_loop()`，并同步更新注释。
- 维持 Copyable 元素与元素的字段链（前端报 `L0162`）为范围外。
- 更新 `scripts/loan_kernel/phase2_replay/tests/general_borrow_locals.rs` 的 `a_borrow_local_of_a_move_only_element_is_an_element_move`，纳入 `while`、`loop`、`for`、`while + if` 及循环前已移出用例，并补充循环内 Copyable 元素与字段链保持范围外的对照用例。

## 3. 非目标

- 改变前端对 `borrow val` 元素下标的语义或错误码。
- 扩展 Copyable 元素或元素字段链的 `borrow val` 投影。

## 4. 验收

- [x] 循环体内移动专属元素下标 `borrow val` 与前端逐例对照（`MOVE_ELEMENT` / `MOVE_UNAVAILABLE`）。
- [x] 循环体内 Copyable 元素与元素字段链继续保持 `general: borrow local initializer`。
- [x] 全仓门禁与随机差分零分歧、零失败；`general: borrow local initializer` 在 500 种子差分中降为 0。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` `general_borrow_locals` | 6/6 通过 | 新增循环内 `while`、`loop`、`for`、`while + if` 与已移出根用例 |
| `phase2_replay` 全量 `--no-fail-fast` | 全部 0 失败 | 与 SPEC-1035 共同验证 |
| `check_ownership_shadow.py --cli target/debug/kovenc --jobs 4` | `files=815 functions=2333 agree=2321 out_of_scope=12 frontend_unsupported=0 divergences_or_errors=0` | 零分歧 |
| `ownership_shadow_fuzz.py --cli target/debug/kovenc --seed 0 --count 500 --jobs 4` | `compared_f=439 agree=6043 out_of_scope=28 frontend_unsupported=0 failures=0` | `borrow local initializer` 由 200 种子 15 次降为 0 |
| `cargo fmt --all --check`、`check_rust_sizes.py --base origin/main` | 通过 | 无超限文件 |
