# SPEC-1114：V2 直接名称根连续下标与独占捕获读取对齐

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对直接名称根顺序容器连续下标、成员投影、内建 `size` 分组接收者与独占捕获读取区间时 · **唯一真源**：本批范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3 所有权影子，复用同轮 Phase 2 事实 |
| 批准依据 | 用户要求接手 V2 内核线并继续推进开发 |
| 前置 Spec | [SPEC-1111](1111-v2-indexed-field-root.md)、SPEC-1054 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

接续 [SPEC-1111](1111-v2-indexed-field-root.md) 留下的直接名称根路径（`xs[...]`）。原实现将直接名称根留在单层 `direct_element` 路径，跳过地址与末级取值分离，导致三类影子分歧：

1. **漏报（`SilentLoss`）**：`xs[0][take(xs)]` 在外层下标交付根后未复核末级元素可用性。
2. **误报（`KernelStricter`）**：`xs[take(xs)].n`、`(xs[take(xs)]).n`、`xs[take(xs)].ys[0]`、同名用户字段 `(xs[take(xs)]).size`、独占捕获下的 `xs[0].n` / `h.xs[0].n` 以及外层下标提前退出（`xs[take(xs)][return]` / `break` / `error("x")`）在内层误触发元素读取。
3. **区间或首错偏移（`SpanDiffers`）**：`xs[take(xs)][0]`、`(xs[take(xs)])[0]`、`xs[take(xs)][take(xs)]`、`xs[xs[take(xs)]]`、内建 `(xs[take(xs)]).size`、以及活跃独占捕获下的 `xs[0][0]`、`(xs[0]).size`、`h.xs[0][0]`、`h.xs[0].size` 与 `xs[take(y)]`（先报已移出下标 `y`）。

## 2. 验收

- [x] 先新增 6 组直接名称根与独占捕获回归测试并确认 6 项全部复现失败（1 项既有测试通过）。
- [x] 统一 `element.rs` 的 `element_address` 与 `read_element`，对直接名称根和字段链根均由内到外求地址与下标，仅在末级取值点 `]` 复核可用性或独占借用冲突。
- [x] 活跃独占捕获在闭包开启时已证明根可用，地址求值阶段不再发出提前冲突的共享读取；`verdict.rs` 在末级 `]` 同步还原 `LOAN_UNAVAILABLE` 与 `LOAN_CONFLICT` 的完整下标或分组 `size` 接收者区间。
- [x] 补充直接名称根 `unique_prior_move` 与原始轨迹 `]` / 最终完整区间的双层断言。
- [x] 7 个定向重放目标、`lang-frontend --lib kernel_projection`、严格 Clippy、格式检查、全仓影子门禁及模糊测试全部通过。

## 3. 非目标

不改动正式前端检查、语言语义、纯内核 `lang-frontend-kernel`、E2/E3 或代码生成。不扩大元素借用、元素写入和移动专属元素移出的准入边界。

## 4. 实施要点

- [元素投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/element.rs)：移除 `read_index` 中重复的单层 `direct_element` 分支和 `field_element_address` 的 `root == base` 排除条件，统一为 `element_address` 与 `read_element`。当根存在活跃独占闭包捕获时，地址求值阶段跳过前置共享读取，改在末级 `]` 统一复核。
- [表达式投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/expr.rs)：简化 `read_index` 调用签名，移除冗余 `span` 实参。
- [合并判定](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/verdict.rs)：将 `field_reads` 的末级 `]` 区间还原从 `LOAN_UNAVAILABLE` 扩展到 `LOAN_UNAVAILABLE | LOAN_CONFLICT`，确保独占捕获冲突同样精准落在完整下标或内建 `size` 分组接收者区间。

## 5. 定向验收

Cargo 命令使用独立 target（`/private/tmp/koven-599c-1111-target`）、`CARGO_PROFILE_TEST_DEBUG=0`、`--locked --offline -j1`。

| 验收项 | 目标或命令 | 实测 |
|---|---|---|
| 复现阶段（修复前） | `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test general_element_access -- direct_root exclusive_capture` | 6 失败、1 通过（30 项未选），准确复现 `SpanDiffers` 与 `KernelStricter` |
| 定向重放（修复后） | `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml` 选取 `general_component_moves`、`general_element_access`、`general_element_borrows`、`general_element_writes`、`general_field_arguments`、`general_lambda_bodies`、`general_value_jumps` | 7、37、6、3、29、15、4 项通过，共 101 项，0 失败 |
| 内核投影单测 | `cargo test -p lang-frontend --lib kernel_projection` | 18/18 通过 |
| 严格 Clippy 与格式 | `-p lang-frontend --lib` 及 `general_element_access`、`general_element_borrows` 的 `cargo clippy -- -D warnings`；`rustfmt --edition 2024 --check`；`git diff --check` | 0 告警，全部通过 |
| 全仓影子门禁 | `python3 scripts/check_ownership_shadow.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc` | `files=833 functions=2398 agree=2396 out_of_scope=2 frontend_unsupported=0 not_compared=109 no_report=21 divergences_or_errors=0 exit_2_with_report=4` |
| 影子模糊测试 | `python3 scripts/ownership_shadow_fuzz.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc --count 40 --seed 20261220` | `programs=40 compared_f=39 agree=507 out_of_scope=0 frontend_unsupported=0 not_compared=1 no_report=0 failures=0` |

本批未运行远端 CI 与全量代码生成测试；文档门禁、DAG 生成与库存随本提交同步核对。
