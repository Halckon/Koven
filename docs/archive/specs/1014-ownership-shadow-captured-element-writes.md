# SPEC-1014：所有权影子中 lambda 体内对共享捕获的元素赋值

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护闭包捕获投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影的捕获收集与体内写入闸门，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1013](1013-ownership-shadow-captured-exclusive-borrows.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

lambda 体内给捕获的元素赋值（`run({ xs[0] = Res(2) })`）时，捕获收集报告范围外（`general: lambda writes a captured place`）。随机差分生成的 `xs[0] = Res(k)` 落在这一原因中（SPEC-1013 之后为 351 个）。

前端在整个下标目标上报 L0135，借用形参报 L0134。元素赋值在普通函数中投影为一次调用（receiver Inout、下标与右值按值），由内核在 Shared 根上拒绝。但对于捕获，前端先求右值，右值出错时（如 `xs[0] = v`，移出共享捕获 `v`，L0133）不再报目标，而投影先检查 receiver，两者次序不同，实测为 span-differs。

## 2. 范围

- `captures`：新增 `written_root`，名称直接取下标的 `name[..]` 取该名称的符号，其余仍为字段链的根。以跟踪槽捕获为根的下标目标保持共享捕获。
- `reject_body_writes`：下标目标只在下标与右值都不提到局部或形参时放行（新增 `mentions_local`），此时两者都不可能被拒绝，次序无关。字段链目标的处理不变。
- 测试：`general_closure_captures::an_element_write_through_a_shared_capture_is_rejected_in_the_body`（5 例判定、2 例范围外）。SPEC-1011 测试中的下标范围外一例移除。

## 3. 非目标

- 不改内核与前端。右值或下标提到局部的下标赋值仍为范围外。

## 4. 验收

- [x] 判定测试期望值逐例用 `kovenc check` 的前端诊断核对。撤掉投影改动后，这个测试失败。
- [x] 全仓门禁零分歧；随机差分不新增失败，范围外减少。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 554 passed | 撤掉投影改动后新测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 966 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 11 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check`、`check_rust_sizes.py --base origin/main` | 通过 | 内核未改，未重跑内核测试 |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2320、agree=2305、out_of_scope=15、divergences=0 | 比 SPEC-1013 多出的 4 个范围外全部来自 main 新增的语料（c444d5ecb） |
| 随机差分种子 0–5999 | failures=0；范围外 2155→2036，对照函数 3486→3605 | — |
| 新上下文复审 | 35 个探针：19 个一致、15 个范围外、1 个前端类型错误未对照 | — |
