# SPEC-0944：所有权内核迁入 `lang-frontend-kernel` 并以影子模式接入

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：迁移或接入所有权内核、维护影子对照时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 2（所有权检查） |
| 语言规范 | 现行 [Guide](../../guide/README.md)；所有权语义见 [Guide 10](../../guide/10-ownership-borrowing-drop.md) |
| 批准依据 | 2026-12-13 用户明确授权：新增 crate、接入 frontend 与 cli，影子模式，命名 `lang-frontend-kernel`，迁移离线内核 |
| 前置 Spec | 无 |
| 前置 ADR | [ADR-0046](../../adr/accepted/0046-lang-frontend-kernel-ownership-shadow.md) |
| 关联 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 步骤 1 等离线内核剩余分组的 PR（第 4–7 组）合入 `main` 后再迁移，避免与进行中的离线改动冲突 |
| 影响范围 | 新增 `lang-frontend-kernel`；`lang-frontend` 所有权模块；`lang-cli` 隐藏开关；`scripts/loan_kernel/phase2_replay`；依赖与文档门禁 |
| 语言语义变更 | 否 |

## 1. Goal

完成后，`kovenc` 在隐藏开关下对每个用户函数同时运行前端所有权检查与 `lang-frontend-kernel`，输出按函数的对照报告。默认行为、诊断、退出码与产物都不变。

## 2. 背景

离线内核与前端在仓库全部语料上可对照的 1620 个函数中没有分歧，但它不在生产管线里，真实项目没有对照证据。ADR-0046 决定把它迁入生产 workspace，先以影子模式运行。

## 3. 范围与需求

1. **新 crate**：
   - `crates/lang-frontend-kernel` 承载 `scripts/loan_kernel/rust` 的算法源码与不依赖外部语料的测试，算法源码只保留一份；
   - 依赖差分语料或 Python 参考演算的测试与 example 留在 `scripts/loan_kernel/rust`，改为离线差分包 `koven-offline-kernel-replay`，经路径依赖新 crate；
   - 包名改为 `lang-frontend-kernel`，crate 级 `#![forbid(unsafe_code)]`，无任何依赖；
   - `lang-frontend` 新增唯一依赖边。
2. **投影适配层**：
   - `phase2_replay` 测试宿主中的投影（`general_input` 及其所需的宿主辅助）迁入 `lang-frontend` 所有权模块，成为唯一实现；
   - 输入是已通过名称与类型检查的单元：`SyntaxAst`、`CompilationUnitNames`、`CompilationUnitTypes`；
   - 无法证明的形态返回范围外原因，非法输入不得 panic。
3. **对照报告**：
   - `lang-frontend` 公开一个按函数的影子入口，输出确定性排序的报告；
   - 每个函数的结果为以下之一：
     - 一致（同为接受，或同为拒绝且主区间起点相同）；
     - 分歧，按严重度分为静默丢失、内核更严、区间不同；
     - 范围外（附原因）；
   - 前端侧只取它已产出的所有权诊断，不重新判定。
4. **CLI**：
   - `kovenc check` 与 `build` 增加隐藏开关（环境变量 `KOVEN_OWNERSHIP_SHADOW=1`，不进入命令行帮助），开启时在 stderr 渲染报告摘要与每条分歧；
   - 不改变退出码与其他输出；
   - 默认关闭时不运行内核。
5. **离线宿主**：
   - `phase2_replay` 改为依赖新 crate 与生产投影；
   - 语料对照 `projection_coverage` 继续可用，结果不退化。

## 4. 非目标

- 内核附加诊断、范围内接管或取代前端检查器（需另立 ADR 或 Spec）。
- LSP 接入。
- 扩大内核或投影的覆盖范围；新增范围外原因的判定。
- 改变 Python 参考演算、细化层或 SSA。

## 5. 验收标准

- [ ] 内核原有测试在新 crate 与离线差分包中全部通过，总数不变；`cargo clippy -p lang-frontend-kernel --all-targets -- -D warnings` 通过。
- [ ] `python3 scripts/check_workspace_dependencies.py` 报告 8 个成员、7 条边。
- [ ] `phase2_replay` 全部测试经生产投影通过；语料对照的可对照数与不一致数不劣于迁移前（1620 例、0 不一致）。
- [ ] 影子入口的 `lang-frontend` 定向测试：一致、三类分歧（以注入的测试内核结果构造）、范围外，以及报告排序的确定性。
- [ ] CLI 集成测试：开关关闭时输出与退出码和基线逐字节相同；开启时报告出现在 stderr，退出码不变。
- [ ] 用开关对 `conformance/` 全部用例运行 `kovenc check`，分歧数为 0；记录一致数与范围外数。
- [ ] 手写 Rust 文件不超过 1000 行软上限，或按尺寸护栏登记例外。
- [ ] Architecture 所有权与 workspace 页更新为实现后的事实。
- [ ] compile-pass / compile-fail 用例：N/A，本切片不改变语言行为。
- [ ] 表面语法增量门禁：N/A。

## 6. 技术方案与边界

数据流：

```text
analyze_final_basic_unit_ownership 的输入（ast、names、typed，validate 之前借用）
  → 投影（lang-frontend 所有权模块）：每个函数得到 Input 或范围外原因
  → lang-frontend-kernel::check_flow
  → 与前端已产出的 ownership 诊断对照
  → 影子报告（仅当调用方请求时构造）
```

- 影子入口独立于现有分析函数，由 CLI 在开关开启时额外调用，不改变现有入口的签名与行为。
- 投影代码迁入时，测试专用的标准源码装载与语料遍历留在 `phase2_replay`。
- 范围外原因保持字符串，作为报告数据，不作为用户诊断。

## 7. 实施计划

1. [x] 迁移内核为 `crates/lang-frontend-kernel`，更新门禁，`phase2_replay` 改依赖 → 验证：内核测试、宿主测试、依赖门禁、语料对照不退化。
2. [x] 投影迁入 `lang-frontend`，宿主改用生产投影 → 验证：宿主测试与语料对照不退化；新模块定向测试。
3. [x] 影子入口与对照报告 → 验证：`lang-frontend` 定向测试。
4. [x] CLI 隐藏开关 → 验证：CLI 集成测试；`conformance/` 全量影子运行。
5. [ ] 同步 Architecture 与本 Spec 验收记录 → 验证：`python3 scripts/check_docs.py`。

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 0 | ADR-0046 与本 Spec | `docs(spec-0944): 所有权内核影子接入的 ADR 与 Spec (SPEC-0944)` |
| 1 | 内核迁移与门禁 | `feat(frontend-kernel): 离线所有权内核迁入 lang-frontend-kernel (SPEC-0944)` |
| 2–3 | 投影迁入 frontend、影子入口与报告（实际合为一次提交） | `feat(frontend): 所有权内核投影进入生产并提供影子对照 (SPEC-0944)` |
| 4 | CLI 开关、Architecture 与验收 | `feat(cli): 所有权内核影子开关 (SPEC-0944)` |

## 9. 未决问题

- 无。

## 10. 验证记录

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| 〈待填写〉 | 未执行 |  |
