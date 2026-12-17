# SPEC-1013：所有权影子中 lambda 体内对共享捕获的独占借用

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护闭包捕获投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影的体内写入闸门，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1011](1011-ownership-shadow-captured-field-writes.md)、[SPEC-1012](1012-ownership-shadow-loop-lambda-unavailable-capture.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

lambda 体内把捕获作 `&` 实参（`run({ bump(&h) })`、`bump(&h.a)`）时，体内写入闸门报告范围外（`general: lambda writes outside its body`）。SPEC-1012 之后，随机差分种子 0–5999 的 2451 个范围外中有 547 个属于这一原因，是第二多的原因。

前端在 `&` 上报 L0135（捕获在 v1 闭包内不可变），`val` 来源与借用形参的捕获报 L0134。体内先移出时只报移出。体投影把共享捕获建为不可变的 `Root::Shared`，内核对 Shared 根上的 Inout 实参在 `&` 处拒绝，与借用形参的 `bump(&r)` 相同，主区间一致。

## 2. 范围

- `reject_body_writes`：`&` 实参的根（名称本身或字段链的根）是 `Binding::Shared` 捕获、且为移动专属类型时放行，由体投影交给内核。新增 `inout_arguments`。
- 维持原状：Copyable 捕获（体内不跟踪只读的 Copyable 捕获）、move lambda 的捕获、下标目标、用户方法的 Inout receiver。
- 测试：`general_closure_captures::an_exclusive_borrow_of_a_shared_capture_is_rejected_in_the_body`（6 例判定，3 例范围外）。`unproven_captures_stay_out_of_scope` 去掉 `run({ bump(&h) })` 一例。

## 3. 非目标

- 不改内核与前端。

## 4. 验收

- [x] 判定测试期望值逐例用 `kovenc check` 的前端诊断核对。撤掉投影改动后，这个测试失败。
- [x] 全仓门禁零分歧；随机差分不新增失败，范围外减少。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 553 passed | 撤掉投影改动后新测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check`、`check_rust_sizes.py --base origin/main` | 通过 | 内核未改，未重跑内核测试 |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2274、agree=2263、out_of_scope=11、divergences=0 | — |
| 随机差分种子 0–5999 | failures=0；范围外 2451→2155，对照函数 3190→3486 | `lambda writes outside its body` 547→155 |
| 新上下文复审 | 38 个探针全部一致或范围外 | 同调用多个 `&`、与字段写混用、各类捕获来源、控制流、闭包局部、嵌套 lambda、先移出 |
