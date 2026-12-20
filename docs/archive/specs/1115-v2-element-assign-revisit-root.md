# SPEC-1115：V2 直接名称根元素赋值重访目标根对齐

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对直接名称根元素赋值 `xs[index] = value` 在下标或右值中再次使用根 `xs` 的求值顺序、首错区间与分支边界时 · **唯一真源**：本批范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3 所有权影子，复用同轮 Phase 2 事实 |
| 批准依据 | 用户要求推进 V2 内核线下一批开发 |
| 前置 Spec | [SPEC-1114](1114-v2-direct-indexed-root.md)、SPEC-1054 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

收口路线图“元素访问与根能力”中的缺口项“替换中再次使用目标根”。原实现中 `element.rs::element_assign` 对下标或右值重访目标根 `xs` 的直接元素赋值（`xs[index] = value`）一律返回 `OutOfScope { reason: "general: element assignment revisits its root" }`，导致合法重访（如 `xs[lkl(xs)] = r`、`xs[0] = xs[1]`）和多种非法重访（下标消费/借用冲突、右值消费/借用冲突、不可变容器、活跃借用/独占捕获冲突、移动专属元素移出）均未进入影子对照。

## 2. 验收

- [x] 先在 `general_element_access.rs` 新增 `element_assignment_revisiting_its_root_matches_formal_order_and_spans`（24 组子用例：5 组接受、18 组拒绝及首错码/区间对齐、1 组分支重访 `OutOfScope` 边界），确认修复前因 `OutOfScope` 复现失败。
- [x] `element.rs::element_assign` 移除对重访根的一刀切拒入：直线路径且无活跃独占闭包捕获持有目标根时先发出前置共享读取 `self.read(write.local, name)`，求值下标与右值后，以 `Op::Write(Argument { name: None, ..write })` 发出元素写入；分支/含闭包 rhs（`before != (self.current, self.lambdas.len())`）在重访时继续保守退出 `OutOfScope`。
- [x] `lang-frontend-kernel` 的 `graph.rs::validate_write` 允许元素 `Op::Write` 省略 `place.name`（仍由 `validate_element` 严格校验 `element`、`field.is_none()`、`!receiver`、`MoveOnly` 容器与 `span`，并在 `name == Some(_)` 时校验根名），并补充 `element_access.rs` 单元测试。
- [x] `general_element_writes.rs` 将 `xs[lkl(xs)] = r` 从 `unproven_element_assignments_stay_out_of_scope` 提升为已证明用例，并补充 `xs[0] = if (c) { eatl(xs); r } else r` 作为分支重访边界。
- [x] `lang-frontend-kernel` 全部测试、7 个定向重放目标、严格 Clippy、格式检查、全仓影子门禁及模糊测试全部通过。

## 3. 非目标

不改动正式前端检查、语言语义、E2/E3 或代码生成。不改变 `borrow val b = xs; b[0] = b[1]` 的既有码分歧（内核 `LOAN_IMMUTABLE` vs 正式前端 `L0135`），不扩展字段链根元素赋值（`h.xs[0] = v`）或分支重访右值的准入边界。

## 4. 实施要点

- [元素投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/element.rs)：`element_assign` 解除 `revisits` 一刀切拒入；当 `revisits` 为真且目标根未被活跃独占闭包捕获持有时，在下标/右值求值前发出 `self.read(write.local, name)`；将 `before != (self.current, self.lambdas.len())` 守卫与 `revisits` 组合，使分支重访继续保持 `OutOfScope`；末级写入以 `Argument { name: None, ..write }` 发出，使同块更早拒绝压制后续写入，并在求值后的 `LOAN_IMMUTABLE`/`LOAN_CONFLICT`/`LOAN_UNAVAILABLE` 精确落在目标区间 `place.span`。
- [图校验](../../../crates/lang-frontend-kernel/src/graph.rs)与[所有权说明](../../../crates/lang-frontend-kernel/src/ownership.rs)：`validate_write` 允许元素写入携带 `name: None`（非重访路径仍携带 `Some(name)` 校验），`ownership.rs` 同步更新 `Op::Write` 注释。
- [内核单测与重放测试](../../../crates/lang-frontend-kernel/tests/element_access.rs)：更新 `an_element_write_requires_a_container_and_an_unambiguous_target_with_its_root_name` 并新增 `a_revisiting_element_write_without_root_name_checks_availability_at_the_target_span`；在 [general_element_access.rs](../../../scripts/loan_kernel/phase2_replay/tests/general_element_access.rs) 与 [general_element_writes.rs](../../../scripts/loan_kernel/phase2_replay/tests/general_element_writes.rs) 补齐对照与边界回归。

## 5. 定向验收

Cargo 命令使用独立 target（`/private/tmp/koven-599c-1111-target`）、`CARGO_PROFILE_TEST_DEBUG=0`、`--locked --offline -j1`。

| 验收项 | 目标或命令 | 实测 |
|---|---|---|
| 复现阶段（修复前） | `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test general_element_access -- element_assignment_revisiting_its_root` | 1 失败，准确复现 `OutOfScope { reason: "general: element assignment revisits its root" }` |
| 纯内核测试 | `cargo test -p lang-frontend-kernel --lib --tests` | 81 项库单测 + 25 个集成测试目标（含 `element_access` 18/18）全部通过 |
| 定向重放（修复后） | `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml` 选取 `general_component_moves`、`general_element_access`、`general_element_borrows`、`general_element_writes`、`general_field_arguments`、`general_lambda_bodies`、`general_value_jumps` | 7、38、6、3、29、15、4 项通过，共 102 项，0 失败 |
| 内核投影单测 | `cargo test -p lang-frontend --lib kernel_projection` | 18/18 通过 |
| 严格 Clippy 与格式 | `-p lang-frontend-kernel --lib --tests`、`-p lang-frontend --lib` 及 `general_element_access`、`general_element_writes` 的 `cargo clippy -- -D warnings`；`rustfmt --edition 2024 --check`；`git diff --check` | 0 告警，全部通过 |
| 全仓影子门禁 | `python3 scripts/check_ownership_shadow.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc` | `files=833 functions=2398 agree=2396 out_of_scope=2 frontend_unsupported=0 not_compared=109 no_report=21 divergences_or_errors=0 exit_2_with_report=4` |
| 影子模糊测试 | `python3 scripts/ownership_shadow_fuzz.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc --count 40 --seed 20261220` | `programs=40 compared_f=39 agree=507 out_of_scope=0 frontend_unsupported=0 not_compared=1 no_report=0 failures=0` |

本批未运行远端 CI 与全量代码生成测试；文档门禁、DAG 生成与库存随本提交同步核对。
