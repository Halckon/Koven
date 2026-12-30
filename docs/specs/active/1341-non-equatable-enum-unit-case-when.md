# SPEC-1341：非 `Equatable` 枚举在 `when` 中允许单元 case 值条件

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收非 `Equatable` 枚举的单元 case `when` 匹配时 · **唯一真源**：本实施范围与验收，Guide 文本同步在 E5 Round 3 合入后统一推进

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1341` |
| 所属 Phase | Phase 2 / Phase 3 / Phase 4（前端类型检查、drop 规划与后端 Refine 判别式比较） |
| 语言规范 | 基线 `origin/main` `a7bb50f6a`、Guide v0.103；按 2026-12-28 E5 Round 4 用户裁决允许非 `Equatable` 枚举在有主体 `when` 中直接使用无载荷（单元）case `E.N ->`（本分支不递增 Guide 版本号，避免与 E5 Round 3 PR 的 v0.104 冲突） |
| 批准依据 | 2026-12-28 用户批准 E5 Round 4 待裁项建议（允许非 `Equatable` 枚举在 `when` 中直接写单元 case `E.N ->`） |
| 前置 Spec | [SPEC-0356](../../archive/specs/0356-refine-when-family.md)（`when` 细化层迁移）；[SPEC-0379](../../archive/specs/0379-refine-reassignment-and-move-enum-when.md)（MoveOnly 枚举 `when`）；[SPEC-0341](0341-shared-lowering-core.md)（统一管线） |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend` `when` 选择器检查与 drop planner、`lang-codegen` Refine subset/build、`lang-cli` 原生测试 |
| 语言语义变更 | 是（有主体 `when` 中无载荷枚举 case 选择器按判别式匹配，不再要求整枚举实现 `Equatable`；非单元 case 与一般值比较仍受 `Equatable` 约束） |

## Goal

允许非 `Equatable` 枚举（包括含 MoveOnly / 普通 `class` 载荷的非泛型与泛型 `enum class`）在有主体 `when (e)` 中直接以无载荷（单元）case 值条件 `E.Empty ->` / `Opt.None ->` 匹配判别式，无需为整枚举要求 `Equatable`，同时保持普通变量选择器（如 `other ->`）与 `==` 运算的 `Equatable` 拒绝规则不变。

## 1. 实施范围

1. **前端类型检查（`lang-frontend`）**：
   - `type_checking/compilation_unit/bodies/checker/when/selector.rs`：通过 `coverage_for_expression` 识别无载荷枚举 case 选择器，在有主体时向其传递主体对应的枚举根类型作为期望类型（支持泛型枚举 `Opt.None` 从主体 `Opt<Boxed>` 推断类型实参），并在相等性校验中对无载荷枚举 case 放行而不要求 `Equatable`；普通变量与带载荷表达式仍走 `rejects_equality`（`L0107`）。
2. **前端析构规划（`lang-frontend`）**：
   - `ownership_checking/compilation_unit/dataflow/drop_planner/control.rs`：有主体 `when` 中的无载荷枚举 case 选择器仅比较判别式而不构造临时 MoveOnly 枚举值，因此在 drop planner 中跳过该选择器的临时值构造与 `AfterExpression` 析构规划，避免生成未消费的临时 drop 事实。
3. **后端 Refine（`lang-codegen`）**：
   - `ssa/refine/subset/named_route/when.rs`：在 `subject_when` 与 `move_enum_when_subject`（含 `snapshot_tag` 路径）中同时对 Copyable 与 MoveOnly 枚举放行 `case_value_condition`；
   - `ssa/refine/build/tagged.rs` 与 `build/when.rs`：提取 `case_value_variant`，使 `WhenSubject::Value`、`WhenSubject::Tag` 与 `WhenSubject::BorrowedTag` 均可通过判别式比较降级单元枚举 case 选择器。

## 2. 验收标准

1. `lang-cli` 原生双入口测试 `enum_unit_case_when::non_equatable_enum_unit_case_when_runs_end_to_end` 通过（覆盖自有主体、snapshot-tag 提前释放主体、借用主体、临时值主体、逗号多单元 case、泛型非 `Equatable` 枚举自有与借用主体）。
2. 负例测试 `enum_unit_case_when::non_equatable_enum_variable_selector_still_rejected` 通过，确认非 `Equatable` 枚举使用变量选择器仍报 `L0107`。
3. `lang-frontend --tests` 与 `lang-codegen --lib -- when` 回归通过。
4. 格式、Clippy、文件行数与文档门禁通过。
