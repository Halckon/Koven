# SPEC-1011：所有权影子中 lambda 体内经共享捕获的字段写入

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护闭包捕获投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影的捕获收集与体内写入闸门，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1010](1010-ownership-shadow-nested-lambdas.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

lambda 体内给捕获的字段赋值（`run({ b.n = 3 })`）时，捕获收集报告范围外（`general: lambda writes a captured place`）。SPEC-1010 之后，随机差分种子 0–5999 的 2558 个范围外中有 598 个属于这一原因，随机差分生成的 `h.a = ...` 落在其中。

前端在赋值目标上报 L0135（捕获在 v1 闭包内不可变），借用形参的捕获报 L0134。右值先出错时只报右值（SPEC-1007 的同一规则）。体投影已经把共享捕获建为不可变的 `Root::Shared`，内核对 Shared 根上的字段写入在目标处拒绝（与借用形参的字段写入相同），主区间与前端一致。

## 2. 范围

- `captures`：赋值目标是字段链（至少一级字段）、根名称解析到跟踪槽捕获（`Val::Place`）时，捕获保持共享，不再报告范围外。新增 `field_chain_root`。
- `reject_body_writes`：以 `Binding::Shared` 捕获为根的字段链赋值目标，以及 `exclusive_places` 一并列出的直接 receiver，都放行。写入由体投影交给内核。
- 维持原状：move lambda 的捕获、多级字段链中的未跟踪位置、体内自身局部的字段写、下标目标、独占借用（`bump(&h.a)`）与内建 Inout receiver。

## 3. 非目标

- 不改内核与前端。下标目标与体内独占借用留待以后处理。

## 4. 验收

- [x] 先写判定测试 `general_closure_captures::a_field_write_through_a_shared_capture_is_rejected_in_the_body`（8 例判定，3 例范围外），期望值逐例用 `kovenc check` 的前端诊断核对。撤掉投影改动后，这个测试失败。
- [x] 全仓门禁零分歧；随机差分不新增失败，范围外减少。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 552 passed | 撤掉投影改动后新测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | 内核未改，未重跑内核测试 |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2274、agree=2263、out_of_scope=11、divergences=0 | — |
| 随机差分种子 0–5999 | **1 个失败**（s3183 span-differs）；`lambda writes a captured place` 598→329（汇总行被截断，总数见 SPEC-1012 的复跑） | 失败是原有问题：循环内形成的 lambda 的捕获在首轮已不可用时，前端不查体，投影仍合并体的拒绝（不含字段写的 `while (c) { run({ xs.add(x) }) }` 同样复现）。本切片只让这个函数进入对照，由 [SPEC-1012](1012-ownership-shadow-loop-lambda-unavailable-capture.md) 修复 |
| 新上下文复审 | 47 个探针全部一致或范围外 | 同一捕获多处写、读写次序、外层其他捕获、闭包局部、各类捕获来源、可空字段、循环内、右值形态、`this` 字段 |
