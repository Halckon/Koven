# SPEC-1042：Copyable 跟踪槽只读下标与 Copy 模式结构解构投影

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护容器下标表达式中读取未独占保留的 `Copyable` 跟踪槽以及 `DestructuringMode::Copy` 结构解构读取跟踪槽初值的影子对照投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1041](1041-ownership-shadow-immutable-and-shared-capture-assign.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

收口全仓影子对照中的 `conformance/programs/text_pipeline_v2/main.ko:24:1 formatSummary`（全仓 `out_of_scope` 12 -> 11，`agree` 2321 -> 2322）。该函数中循环下标 `lines[i].trim()` 读取了作为 Copyable 跟踪槽的 `var i = 0`，随后 `val (sum, count) = Metric(totalCount, totalSum)` 通过 `DestructuringMode::Copy` 解构读取了 Copyable 跟踪槽 `totalCount` / `totalSum`；两者均不移出也不形成独占冲突，放行投影后与前端完全一致。

## 2. 范围

- `crates/lang-frontend/src/ownership_checking/kernel_projection/element.rs`、`expr.rs`：
  - 新增 `copyable_unreserved_index()`：当 `Expression::Index` 的下标在去括号后是 `TypeClass::Copyable` 的跟踪槽名称、且未被任何活跃 `pending` 调用以 `Mode::Inout` 独占保留时，放行 `member_root()` 投影，不再返回 `general: index touches a tracked value`。
- `crates/lang-frontend/src/ownership_checking/kernel_projection/mod.rs`：
  - 在 `Statement::LocalDestructuring` 明确匹配 `Some(DestructuringMode::Copy)`：直接调用 `self.effects(initializer)?` 投影初值读取，并对属于 `tracked_copyable` 的不可变解构绑定建槽初始化（保证后续非法写入报 `LOAN_IMMUTABLE`）。
- 回归测试：
  - `scripts/loan_kernel/phase2_replay/tests/general_element_borrows.rs`：新增 `copyable_tracked_index_is_projected_unless_exclusively_reserved`（验证 `while` 循环中 `xs[i]` / `&xs[i]` 投影通过，同调用 `&i` 独占保留中的 `mutni(&i, xs[i])` 保持范围外）；
  - `scripts/loan_kernel/phase2_replay/tests/general_destructure.rs`：新增 `copy_destructuring_reads_tracked_initializer_and_tracks_immutable_bindings`（验证 Copy 解构读取 `var` 初值通过，且写入不可变解构绑定报 `LOAN_IMMUTABLE`）。

## 3. 非目标

- 修改 `crates/lang-frontend-kernel` 判定内核。
- 放开全仓其余 11 例有意保留边界（7 例借用返回来源证明、2 例非返回位置借用调用结果、2 例 Guide 10 不可变容器 `val` 元素写/借用）。

## 4. 验收

- [x] `conformance/programs/text_pipeline_v2/main.ko` 4/4 函数全部一致（`out_of_scope=0`）。
- [x] 全仓影子对照 `out_of_scope` 由 12 降至 11（`agree=2322`），零分歧。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `phase2_replay` 全量 `--no-fail-fast` | 全部 0 失败 | 含 `general_element_borrows.rs`、`general_destructure.rs` 新增用例 |
| `cargo test -p lang-frontend --lib ownership_checking` | 973 passed, 0 failed | 14 ignored（CI-only） |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 12 passed, 0 failed | CLI 开关验收 |
| `check_ownership_shadow.py --cli target/debug/kovenc --jobs 4` | `files=815 functions=2333 agree=2322 out_of_scope=11 frontend_unsupported=0 divergences_or_errors=0` | 全仓 `out_of_scope` 12 -> 11，零分歧 |
| `ownership_shadow_fuzz.py --cli target/debug/kovenc --seed 0 --count 2000 --jobs 4` | `compared_f=1863 agree=24279 out_of_scope=5 frontend_unsupported=0 failures=0` | 24,279 函数零分歧 |
| `clippy -D warnings`、`cargo fmt --all --check`、`check_rust_sizes.py --base origin/main`、`check_docs.py` | 全部通过 | 无告警、无超限文件 |
