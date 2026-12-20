# SPEC-1118：V2 借用局部元素冲突码对齐与字段链根元素赋值

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对借用局部元素修改（`b[0] = ...`、`&b[0]`）冲突码与字段链根元素赋值（`h.xs[i] = v`、`o.inner.xs[i] = v`、`h.xs[i][j] = v`）的根可独占性、兄弟字段借用隔离及不可用区间时 · **唯一真源**：本批范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3 所有权影子，复用同轮 Phase 2 事实 |
| 批准依据 | 用户要求一起修复借用局部元素冲突码分歧与字段链根元素赋值并整理提 PR |
| 前置 Spec | [SPEC-1115](1115-v2-element-assign-revisit-root.md)、[SPEC-1114](1114-v2-direct-indexed-root.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

一次性收口两项相邻的元素写入对齐问题：

1. **借用局部元素修改冲突码分歧**：`borrow val b = xs`（或 `borrow val b = h.xs`）后执行 `b[0] = ...` 或 `mut_i(&b[0])` 时，原 `direct_element` 将 `Val::Loan(..)` 与未跟踪的 `Val::Borrowed`（如 `for` 循环元素）同样路由至只读 `Root::Shared` 代理，导致内核报 `LOAN_IMMUTABLE`（`L0134`），而正式前端报 `L0135`（`LOAN_CONFLICT`，冲突来源指向 `borrow`）。
2. **字段链根元素赋值**：支持 `h.xs[i] = v`、`o.inner.xs[i] = v` 及嵌套下标 `h.xs[i][j] = v`（涵盖 `own`/`inout` `class`、`value class`、只读 `val` 字段中的可变顺序容器、`Shared` 根拒入、兄弟字段借用隔离、同字段/迭代/闭包捕获冲突、以及移出根或下标/右值重访消费根的精确区间）。

## 2. 验收

- [x] 先在 `general_element_access.rs` 新增 `borrow_local_element_mutations_align_with_formal_conflict_code` 与 `field_chain_element_assignments_match_formal_verdicts_and_spans` 两组红灯测试并确认复现 `CodeDiffers` 与 `OutOfScope`。
- [x] `element.rs::direct_element` 将 `Val::Loan(loan, name)` 的 `Mode::Inout` 路径与 `Val::Borrowed` 分离：底层根非 `Root::Shared` 时发出 `Op::BorrowUse(loan)` 并直接以原根参与写入/调用，使内核原生命中活跃 `loan` 并报 `LOAN_CONFLICT`（含准确冲突标签）；底层根自身为 `Root::Shared` 形参时保守退回 `OutOfScope`；`Val::Borrowed` 继续报 `LOAN_IMMUTABLE`（`L0134`）。
- [x] 纯内核 `graph.rs`（`validate_write` / `validate_element`）与 `ownership/loan.rs`（`write_error`）允许元素 `Op::Write` 携带一级字段身份 `FieldPlace`：校验 `field.owner == local.ty`，元素写入自身不要求外层绑定或字段为 `var`，仅要求根可独占（非 `Shared`/`Captured`），并复用字段级借用冲突判定以隔离兄弟字段借用。
- [x] `element.rs` 新增 `field_element_write`，支持字段链根与多层内层下标的有序求值、末级字段名前置不可用检查（如 `val g = o; o.inner.xs[0] = r` 精准落于 `xs`）、重访目标根时的前置读取与目标区间复核，并在深层兄弟借用下保守退回 `OutOfScope`。
- [x] 补充纯内核单测 `a_field_chain_element_write_checks_root_exclusivity_and_field_borrows`，并将 `general_element_writes.rs` 中两项字段链用例提升为已证明用例。
- [x] 纯内核全部测试、7 个定向重放目标、`kernel_projection` 单测、严格 Clippy、格式检查、全仓影子门禁及模糊测试全部通过。

## 3. 非目标

不改动正式前端检查、语言语义、E2/E3 或代码生成。不改变共享形参派生的 `borrow val b = xs; b[0] = ...`、深层字段链下的深层兄弟借用（`o.inner.n` 与 `o.inner.xs[0] = 1`）或分支右值重访目标根的保守 `OutOfScope` 边界。

## 4. 实施要点

- [纯内核图校验](../../../crates/lang-frontend-kernel/src/graph.rs)与[写入规则](../../../crates/lang-frontend-kernel/src/ownership/loan.rs)：`validate_element` 增加 `allow_field` 开关，调用实参仍禁止同时携带 `field` 与 `element`，写入路径允许并校验 `field.owner == local.ty`；`write_error` 对 `argument.element.is_some()` 统一视为外层可写，由根能力与活跃借用决定结果。
- [元素投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/element.rs)：`direct_element` 分离 `Val::Loan` 与 `Val::Borrowed`；新增 `field_element_write` 并在 `element_assign` 中统一处理内层下标求值、重访检测、跨块守卫与字段元素写入。
- [测试套件](../../../crates/lang-frontend-kernel/tests/element_access.rs)：新增内核字段链元素写入单测，[general_element_access.rs](../../../scripts/loan_kernel/phase2_replay/tests/general_element_access.rs) 与 [general_element_writes.rs](../../../scripts/loan_kernel/phase2_replay/tests/general_element_writes.rs) 覆盖全部对照与边界。

## 5. 定向验收

Cargo 命令使用独立 target（`/private/tmp/koven-599c-1111-target`）、`CARGO_PROFILE_TEST_DEBUG=0`、`--locked --offline -j1`。

| 验收项 | 目标或命令 | 实测 |
|---|---|---|
| 复现阶段（修复前） | `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test general_element_access -- borrow_local_element_mutations field_chain_element_assignments` | 2 失败，准确复现 `CodeDiffers (LOAN_IMMUTABLE vs L0135)` 与 `OutOfScope` |
| 纯内核测试 | `cargo test -p lang-frontend-kernel --lib --tests` | 81 项库单测 + 25 个集成测试目标（含 `element_access` 19/19）全部通过 |
| 定向重放（修复后） | `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml` 选取 `general_component_moves`、`general_element_access`、`general_element_borrows`、`general_element_writes`、`general_field_arguments`、`general_lambda_bodies`、`general_value_jumps` | 7、40、6、3、29、15、4 项通过，共 104 项，0 失败 |
| 内核投影单测 | `cargo test -p lang-frontend --lib kernel_projection` | 18/18 通过 |
| 严格 Clippy 与格式 | `-p lang-frontend-kernel --lib --tests`、`-p lang-frontend --lib` 及 `general_element_access`、`general_element_writes` 的 `cargo clippy -- -D warnings`；`rustfmt --edition 2024 --check`；`git diff --check` | 0 告警，全部通过 |
| 全仓影子门禁 | `python3 scripts/check_ownership_shadow.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc` | `files=833 functions=2398 agree=2396 out_of_scope=2 frontend_unsupported=0 not_compared=109 no_report=21 divergences_or_errors=0 exit_2_with_report=4` |
| 影子模糊测试 | `python3 scripts/ownership_shadow_fuzz.py --cli /private/tmp/koven-599c-1111-target/debug/kovenc --count 40 --seed 20261220` | `programs=40 compared_f=39 agree=507 out_of_scope=0 frontend_unsupported=0 not_compared=1 no_report=0 failures=0` |

本批未运行远端 CI 与全量代码生成测试；文档门禁、DAG 生成与库存随本提交同步核对。
