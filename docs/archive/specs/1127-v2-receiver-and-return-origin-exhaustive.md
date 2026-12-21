# SPEC-1127：`receiver` 与 `return_origin` 全组合有界穷举规格验证

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 `lang-frontend-kernel` 中 `receiver`（两阶段接收者 + 立即返回）与 `return_origin`（单/双文件包装返回来源）的判定与诊断优先级时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3（所有权内核影子对照） |
| 前置 Spec | [SPEC-1126](1126-v2-immediate-release-and-return-flags.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

在 `crates/lang-frontend-kernel` 中新增独立有界穷举规格验证套件 `tests/receiver_and_return_origin_exhaustive.rs`，通过独立参考预言机系统验证 `receiver` 与 `return_origin` 两模块的完整组合语义：

- **`receiver::check` / `check_then_return`（96 组全组合）**：遍历 `root_mutability ∈ {false, true}^2`、`receiver.local ∈ {0, 1}`、`operand.local ∈ {0, 1}`、`effect ∈ {Move, Shared(InnerReturn), Shared(CallReturn)}`、`returned.local ∈ {0, 1}`，校验不可变根优先报 `Unsupported`、同根 `Move`/`CallReturn` 分别报 `LOAN_CONFLICT`/`LOAN_ACTIVATION_CONFLICT`、`check_then_return` 在 `check` 通过且 `Move` 消耗返回根时才报 `MOVE_UNAVAILABLE`。
- **`return_origin::check` / `check_units` / `prove_units`（256 组全组合）**：遍历 `leaf.from`、`returned.root`、`wrapper.from`、两出口实参 `arguments ∈ {[0,0],[0,1],[1,0],[1,1]}` 及 `exits` 逆序，校验单双文件判定等价性（`L0162` ↔ `UnitFailure::Mismatch`）、leaf 优先于 wrapper、以及多出口诊断对 `exits` 顺序的不变性（始终选取源码最早出口）。
- **双文件独立字节界（`UnitLengths`）**：验证 `leaf` 与 `wrapper` 各自字节界独立生效，leaf 越界不会被更大的 wrapper 长度掩盖。

## 2. 范围

- 新增 `crates/lang-frontend-kernel/tests/receiver_and_return_origin_exhaustive.rs`（323 行，远低于 1,000 行尺寸门禁）。
- 归档本 Spec 并同步更新 `docs/archive/specs/README.md`、`docs/specs/inventory.md` 与 Spec 依赖图。

## 3. 非目标

- 不修改任何现有 Rust 源码文件，不修改正式 Phase 3 诊断或 codegen，与在途 PR 分支（`feature/spec-1114-v2-integration`、`feature/spec-1120-v2-next`）保持 100% 正交零冲突。
- 不改变 `lang-frontend-kernel` 零外部依赖与 `#![forbid(unsafe_code)]` 约束。

## 4. 验收

- [x] `receiver_and_return_origin_exhaustive` 全部 3 项测试通过（合计 352 组穷举组合 + 双文件边界用例）。
- [x] `rustfmt --edition 2024 --check` 与 `cargo clippy -p lang-frontend-kernel --tests -- -D warnings` 零警告通过。
- [x] `cargo test -p lang-frontend-kernel` 全套单元与集成测试零回归通过。
- [x] `gen_spec_dag.py`、`check_docs.py` 与 `git diff --check` 全部通过。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/receiver_and_return_origin_exhaustive.rs` | 通过 | 323 行，格式零差异 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel --test receiver_and_return_origin_exhaustive -- --nocapture` | 3 passed, 0 failed（0.00s） | 96 组 `receiver` + 256 组 `return_origin` + 双文件字节界 |
| `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings` | 通过（0 warnings） | 无 lint 告警 |
| `cargo test --locked --offline -j1 -p lang-frontend-kernel` | 全部通过 | 完整内核 crate 单元与集成测试零回归 |
| `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py && git diff --check` | 通过 | 依赖图、文档门禁与空白检查全部通过 |
