# v2 内核 M1 净收益复核与 K01 门禁评审包（窗口 3）

> **性质**：非规范评审材料 · **状态**：未启用（仅用于 M1 与 ADR-0050 K01 门禁评审，不修改现行 ADR-0048 边界） · **读取时机**：评估是否批准 ADR-0050 K01 或决定是否维持离线只读影子边界时 · **唯一真源**：现行架构以 [ADR-0048](../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) 为准，生产接管提案以 [ADR-0050](../adr/proposed/0050-lang-frontend-kernel-production-takeover.md) 为准

本文档汇总 `main` 在第二窗口基线 `c073a0695` 之后至 `18935c3de` 的第三窗口实证数据，由 `python3 scripts/v2_m1_k01_audit.py --range c073a0695..18935c3de --markdown` 可复现生成，用于支撑 [v2 实施路线](v2-kernel-roadmap.md) 的 **M1 净收益判据** 与 [ADR-0050](../adr/proposed/0050-lang-frontend-kernel-production-takeover.md) 的 **K01 门禁裁决**。本文档不翻转 ADR-0050 状态，也不启用任何 Phase 3 正式诊断或代码生成接管。

## 1. 三窗口 M1 归因趋势总览

按 [IR0 草案](ir0-ownership-graph-draft.md) §1 口径，仅统计触及 `lang-frontend/src/ownership_checking` 或 `lang-codegen/src/ssa` 的 `fix(...)` 提交，并同时保留全口径分母与剔除纯影子提交口径：

| 窗口 | 提交区间 | 非合并提交数 | 入池 `fix` 数 | 纯影子 `fix` 数 | 自动分拣 C1/C2/C3/C4 | 自动分拣 `(C1+C2+C3)/total` | 人工复核 / 语义备注 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 窗口 1 | `92383a60..e428bc5d` | — | 56 | 0 | 7 / 7 / 22 / 20（人工） | 66.1%（37/56） | 人工 64.3%（36/56），超过 50% 复核线 |
| 窗口 2（B01） | `b0b372423..c073a0695` | 144 | 25 | 17 | 8/25 自动筛中 | 32.0%（8/25） | 人工全口径 16.0%（4/25），剔除影子 50.0%（4/8） |
| 窗口 3（本次） | `c073a0695..18935c3de` | 206 | 31 | 2 | C1=5, C2=0, C3=18, C4=8 | **74.2%**（23/31） | 剔除 2 条影子后 **79.3%**（23/29）；但 18 条 C3 几乎全为 `ssa/refine` 降低路径缺陷 |

复现命令：

```bash
python3 scripts/v2_m1_k01_audit.py --range c073a0695..18935c3de --markdown
```

## 2. 窗口 3 双路径生产维护成本实测（`c073a0695..18935c3de`）

为回答 M1“同一语义修改在旧路径多处分派点 vs 离线内核/影子投影的净维护成本对比”，审计脚本统计窗口 3 全部 206 个非合并提交在生产 `.rs` 文件（排除 `tests/` 与 `_tests`）上的改动分布：

| 层次 | 触及提交数 | 生产 `.rs` 文件触点数 | 增删总行数 |
| --- | --- | --- | --- |
| 旧前端所有权（`ownership_checking`，不含 `kernel_projection`） | 22 | 88 | 3298 |
| 旧后端 SSA（`lang-codegen/src/ssa`） | 83 | 358 | 14835 |
| 同提交双改旧路径（`legacy_fe` + `legacy_be`） | **14** | — | — |
| 内核影子投影（`ownership_checking/kernel_projection`） | — | 109 | 5304 |
| 内核本体（`lang-frontend-kernel/src`） | — | 51 | 1488 |
| 任意内核/影子层（`kernel_proj` 或 `kernel_crate`） | 27 | 160 | 6792 |
| 同提交跨改旧路径与内核/影子层 | **2** | — | — |

关键结构性发现：

1. **旧路径跨层漂移仍然真实存在且集中**：窗口 3 内有 **14** 个提交同时修改旧前端与旧后端生产代码，其中 **5** 个直接归为 C1 修复（`02df40282`、`a800b0528`、`ae3906f00`、`fc5fa4fa5`、`072b7844a`），集中在 `drop_planner` / `receiver` / `liveness` 与 `ssa/refine` 传播退出点清理。
2. **ADR-0048 隔离生效，但投影层自身已具显著改动量**：206 个提交中仅 **2** 个同时触及旧路径与内核/影子层，说明只读边界确实避免了日常 v1 修复被 v2 拖累；但 `kernel_projection` 单独已产生 **5304** 行改动（超过旧前端所有权本体的 3298 行），若长期停留在只读镜像而不明确是否推进接管，投影适配成本会持续累积。
3. **窗口 3 的高 C3 占比主要落在 `ssa/refine`，而非 K02 覆盖面**：18 条 C3 修复大多针对 `ssa/refine/subset/*` 与 `ssa/refine/build/*` 中的下标/Elvis/`Result` 传播提前退出、可空值类字段和 `Box` 载荷借用；它们属于未来 K04/K05（清理计划与降低事实消费）的收益区，而不是 K02（直线型局部与整值移动诊断）能直接消除的缺陷。

## 3. 典型提交并排案例核查

以下三条窗口 3 真实提交（经 `git show --stat` 核实）直观展示了旧路径跨层维护成本与影子层维护成本的差异：

| 提交 | 归因 | 生产代码触点 | 改动规模 | 维护成本解读 |
| --- | --- | --- | --- | --- |
| `02df40282`（SPEC-1074/1081） | C1 | 旧前端 6 文件（`drop_planner/*`, `product.rs`, `receiver.rs`）+ 旧后端 9 文件（`ssa/refine/build/*`, `subset/*`, `single_receiver_facts.rs`） | 18 文件，+862 / -149 | 典型的双实现同步修复：传播退出点清理须同时改前端 `drop_planner` 与后端 `refine` 多个分派点 |
| `ae3906f00`（SPEC-1065） | C1 | 旧前端 3 文件（`receiver_loan_end.rs`, `product.rs`, `receiver.rs`）+ 旧后端 2 文件（`single_receiver_facts.rs`, `direct_unwind.rs`） | 20 文件（含测试与文档），+590 / -149 | 方法实参传播退出点的接收者借用归还，再次需要前端与 `refine` 双侧手工对齐 |
| `138a2b683`（SPEC-1067） | C4（纯影子） | `lang-frontend-kernel/src` 7 文件 + `kernel_projection` 7 文件 | 29 文件（含 CLI 测试与回放），+727 / -238 | 纯影子对齐修复：不改旧前端/旧后端，但为追平跨线程移动捕获与闭包失败顺序，内核与投影层共触及 14 个生产文件 |

## 4. K01 门禁 Go / No-Go 决策矩阵

基于上述实证，K01 的选择不是“盲目全量接管”，而是在两条明确路径间取舍：

| 维度 | 方案 A：批准 K01，启动窄范围 K02 生产试点 | 方案 B：暂缓 K01，继续维持 ADR-0048 只读影子边界 |
| --- | --- | --- |
| 适用前提 | 将 K02 定位为**生产接管管线演练场**（验证 CLI+LSP 共享入口、fail-closed 回退与一键回滚），为后续是否投入 K04/K05 降低事实接管铺路 | 认为仅接管 K02 诊断无法直接减少 14 次旧路径双改，希望先在离线影子完成更深覆盖或直接将内核定位于参考检查器 |
| 直接收益 | 跑通真实生产切换与回滚机制；验证双入口（CLI/LSP）无诊断漂移 | 保持零生产面风险；v1 收尾与 `ssa/refine` 迭代完全不受影响 |
| 主要风险 | K02 覆盖面较窄（仅直线型局部与整值移动），短期内不会降低 `ssa/refine` 的 C1/C3 修复量；同时保留旧回退路径与影子投影 | `kernel_projection`（本窗口 5304 行）继续作为只读镜像累积维护税，缺乏真实生产接管闭环验证 |
| 建议触发动作 | 用户明确批准后，将 ADR-0050 从 `proposed` 推进到 `accepted`，仅开放 K02 白名单并锁定 K02 回滚演练 | 保持 ADR-0050 为 `proposed`，不进入 Phase 3，将 v2 投入收敛到低成本参考检查器与形式化回归护栏 |

## 5. K02 切流前与 CLI/LSP 回滚核查清单（仅在 K01 获批后执行）

若用户裁定采用方案 A，进入 K02 正式代码改动前须逐项确认：

1. **治理与边界**：显式更新 [ADR-0050](../adr/proposed/0050-lang-frontend-kernel-production-takeover.md) 状态并在 `scripts/check_docs.py` 登记，未获批准前不改生产诊断默认路径。
2. **准入白名单锁定**：仅允许无控制流分支、无字段路径、无持久化借用、无闭包的直线型局部与整值移动函数进入 K02 接管路径；任何 `Unsupported` / `Invalid` 必须 fail-closed 回退到旧路径并保持诊断零丢失。
3. **双入口同源**：`crates/lang-cli` 与 `crates/lang-lsp` 必须共用同一前端判定入口与准入过滤器，禁止仅在 CLI 启用或两端分别维护白名单。
4. **可观测与回滚开关**：提供显式回滚开关（默认可一键切回旧路径），并在发布前完成一次“开启 -> 触发回退样本 -> 一键回滚 -> 验证 CLI/LSP 诊断完全一致”的演练记录。
5. **非回归门禁**：全量 `lang-frontend`、`lang-cli`、`lang-lsp` 与 `scripts/check_ownership_shadow.py` / `scripts/check_ownership_k02_shadow.py` 零分歧通过。
