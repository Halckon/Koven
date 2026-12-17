# SPEC-1019：所有权影子中 lambda 体内对共享捕获元素的独占借用

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 lambda 体内写入与独占借用的投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改影子投影，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 用户目标“继续推进 v2 内核开发” |
| 前置 Spec | [SPEC-1013](1013-ownership-shadow-captured-exclusive-borrows.md)、[SPEC-1014](1014-ownership-shadow-captured-element-writes.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

SPEC-1013 让 lambda 体内以移动专属共享捕获为根的 `&` 实参（名称或字段链）在体内按不可变的 Shared 根投影，由内核拒绝。直接下标 `bump(&xs[0])` 不在其内，整个函数报告范围外（`general: lambda writes outside its body`）。前端对它同样在 `&` 处报 L0135（借用形参为 L0134）。

## 2. 范围

- `lambda_body.rs::reject_body_writes`：`&` 实参的根由 `field_chain_root` 改为 `written_root`（SPEC-1014 引入，名称直接取下标时为该名称）。
- 前端在 `&` 处报告，下标表达式的求值次序不影响首条诊断，所以不沿用 SPEC-1014 对下标“不提到局部”的限制。

## 3. 非目标

- 容器元素的字段（`&bs[0].r`，前端 L0164）、多级下标（`&xss[0][0]`）、move lambda 的捕获、Copyable 捕获仍报告范围外；下标提到被跟踪值、同一调用中再次使用该根的形状沿用原有闸门。

## 4. 验收

- [x] 回放测试 `an_element_borrow_of_a_shared_capture_is_rejected_in_the_body` 在撤掉改动时失败。
- [x] 全仓门禁零分歧；随机差分不新增失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 558 passed | 新增 1 个测试；原 1013 测试中的下标范围外断言移入新测试 |
| `cargo test -p lang-frontend --lib ownership_checking` | 967 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 12 passed | — |
| clippy `-D warnings`、`cargo fmt --check`、`check_rust_sizes.py --base origin/main` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2320、agree=2308、out_of_scope=12、divergences=0 | — |
| 随机差分种子 0–5999 | failures=0；compared_f=4748、out_of_scope=726 | 1018 基线为 compared_f=4562、out_of_scope=918；`lambda writes outside its body` 由 209 降为 0 |
| 复审探测 18 例（下标含调用、同调用双借用、先移出、循环内、括号、多级下标、别名等） | 无分歧 | 12 例一致，6 例落在原有闸门为范围外 |
