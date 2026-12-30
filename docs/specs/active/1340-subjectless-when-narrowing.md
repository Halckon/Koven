# SPEC-1340：无主体 `when` 条件分支与续流智能窄化

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收无主体 `when` 的流敏感窄化时 · **唯一真源**：本实施范围与验收，Guide 文本同步在 E5 Round 3 合入后统一推进

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1340` |
| 所属 Phase | Phase 2 / Phase 4（前端流敏感窄化与后端 Refine 视图/证明传播） |
| 语言规范 | 基线 `origin/main` `a7bb50f6a`、Guide v0.103；按 2026-12-28 E5 Round 4 用户裁决为无主体 `when { ... }` 补齐与 `if / else if` 一致的条件窄化（本分支不递增 Guide 版本号，避免与 E5 Round 3 PR 的 v0.104 冲突） |
| 批准依据 | 2026-12-28 用户批准 E5 Round 4 待裁项建议（无主体 `when` 条件支持智能窄化） |
| 前置 Spec | [SPEC-0356](../../archive/specs/0356-refine-when-family.md)（`when` 细化层迁移）；[SPEC-0341](0341-shared-lowering-core.md)（统一管线） |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend` `when` 类型检查、`lang-codegen` Refine subset/build、`lang-frontend` 与 `lang-cli` 测试 |
| 语言语义变更 | 是（无主体 `when` 条件向命中分支传播正事实、向后续分支/`else`/续流传播反事实） |

## Goal

使无主体 `when { cond1 -> ...; cond2 -> ...; else -> ... }` 在前端流事实与后端 Refine 证明视图上与等价的 `if / else if / else` 链保持一致：单个布尔条件求值后，将 `true_facts` 传播至命中分支体，将 `false_facts` 传播至同一分支后续备选条件、后续分支、`else` 分支以及早退后的续流。

## 1. 实施范围

1. **前端（`lang-frontend`）**：
   - 在编译单元检查器（`type_checking/compilation_unit/bodies/checker/when.rs`）与单文件检查器（`type_checking/checker/when.rs`）中，对无主体 `when` 的有效正常退出布尔条件调用 `condition_facts`；
   - 命中边将 `true_facts` 合并进 `matched_facts`（位于 `restore_bypassed_writes` 之前）；未命中边将 `false_facts` 合并进 `self.flow_facts`，继续流向后续备选、后续分支、`else` 与无 `else` 时的续流。
2. **后端 Refine（`lang-codegen`）**：
   - `subset/when_control.rs`：对无主体 `when` 条件复用 `condition_proofs(*condition, [true, true])` 与 `negated_rc_null_test`，追踪 `ProofOrigins` 并在条件求值期间同步更新或失效视图，注册 `borrowed_if_cases` 与 `owner_tails`，在所有权来源匹配时保留延续的 owned 证明；
   - `build/condition.rs`：新增 `condition_for_subjectless_when`，在 `ConditionViews { ordinary: ProofEdges::Both, borrowed: ProofEdges::Both }` 下保留逐选择器 span 与字面量折叠；
   - `build/when.rs`：按 `matched` / `next` 边拆分无主体 `when` 的 `pending_views`，为单选择器分支注册 `borrowed_if_guards`，在离开延续分支时以 `keep_owned: true` 保留可延续证明，并在汇合点对齐借用视图。

## 2. 验收标准

1. `lang-frontend` 单元测试 `while_flow_facts::subjectless_when` 通过（覆盖正/反窄化、早退续流与分支内重赋值失效）。
2. `lang-cli` 原生双入口测试 `subjectless_when_narrowing` 通过（覆盖 Copyable `Int?`、借用 `String?`、自有 `own String?`、`Boxed?` 与 MoveOnly `enum class` `is` 窄化）。
3. `lang-codegen --lib -- when` 全量回归通过。
4. 格式、Clippy、文件行数与文档门禁通过。
