# SPEC-1123：`lang-frontend-kernel` 解构与字段重借/字段移交有界穷举验证

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 `lang-frontend-kernel` 中 `destructure`、`field_reborrow`、`field_values` 三模块代数与安全不变量时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-0960](0960-ownership-kernel-shadow.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

在 `crates/lang-frontend-kernel` 中新增独立的有界穷举规格验证套件 `tests/destructure_and_field_exhaustive.rs`，通过独立参考预言机（reference oracle）在全组合空间内系统验证三个基础判定模块的核心代数与安全不变量：

- **`destructure`**（27,540 个合法输入 + 54 个 `copy` 标记一致性输入）：
  - 覆盖全部 $3^3 = 27$ 种已解析 `TypeClass` 三元组（`Copyable` / `PureMoveOnly` / `LexicalResource`）、全部 $3! = 6$ 种绑定排列、`prior_handoff ∈ {None, Some}` 与长度 `0..=3` 的全部 85 条使用序列；
  - 验证资源守恒（`handoffs` 与 `drops` 构成全部 `LexicalResource` 字段的不交精确划分）、`handoffs` 严格按源码序、`drops` 严格按逆声明序、`copy == true` 恒接受且零析构/移交、以及 `copy` 标记与全 `Copyable` 字段的双向一致性。
- **`field_reborrow`**（$N = 2$ 共 384 例 + $N = 3$ 共 4,608 例 = 4,992 例）：
  - 覆盖 3 种根能力（`ParentLoan(Shared)` / `ParentLoan(Inout)` / `LocalOwner`）、$2^2$ 种字段可变性、$2^N$ 种形参模式、全部 $N!$ 种实参绑定排列与 $2^N$ 种字段选择；
  - 验证 `diagnostics` 全列表与独立预言机逐项一致、`check_with_bindings` 与 `diagnostics` 首项一致、恒等排列下 `check == check_with_bindings`、写权限检查（`L0134`）优先于别名冲突（`L0135`）、且被拒绝的访问不会记录借用授出。
- **`field_values`**（2 × 9 × 121 = 2,178 例）：
  - 覆盖 2 种非可复制 owner 类别（`PureMoveOnly` / `LexicalResource`）、$3^2 = 9$ 种字段类别组合与长度 `0..=4` 的全部 121 条使用序列；
  - 验证 `diagnostics` 与 `check` 同独立预言机逐案一致、非法部分移交（`L0132`）不消耗根、整根移交后的所有后续访问均准确归因于首次整根移交（`L0131`）。

## 2. 范围

- 新增 `crates/lang-frontend-kernel/tests/destructure_and_field_exhaustive.rs`（559 行，远低于 1,000 行尺寸门禁）。
- 归档本 Spec 并同步更新 `docs/archive/specs/README.md`、`docs/specs/inventory.md` 与 Spec 依赖图。

## 3. 非目标

- 不修改任何现有 Rust 源码文件，不修改正式 Phase 3 诊断或 codegen，与在途 PR 分支（`feature/spec-1114-v2-integration`、`feature/spec-1120-v2-next`）保持 100% 正交零冲突。
- 不改变 `lang-frontend-kernel` 零外部依赖与 `#![forbid(unsafe_code)]` 约束。

## 4. 验收

- [x] `destructure_and_field_exhaustive` 4 项有界穷举测试（合计 34,764 个组合用例）全部通过。
- [x] `rustfmt --edition 2024 --check` 与 `cargo clippy -p lang-frontend-kernel --tests -- -D warnings` 零警告通过。
- [x] `cargo test -p lang-frontend-kernel` 全套单元与集成测试零回归通过。
- [x] `gen_spec_dag.py`、`check_docs.py` 与 `git diff --check` 全部通过。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/destructure_and_field_exhaustive.rs` | 通过 | 559 行，格式零差异 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel --test destructure_and_field_exhaustive` | 4 passed, 0 failed（0.01s） | 覆盖 34,764 组穷举用例 |
| `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings` | 通过（0 warnings） | 无 lint 告警 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel` | 全部通过 | 完整内核 crate 单元与集成测试零回归 |
| `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py && git diff --check` | 通过 | 依赖图、文档门禁与空白检查全部通过 |
