# SPEC-0960：所有权内核迁入 `lang-frontend-kernel` 并以影子模式接入

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：迁移或接入所有权内核、维护影子对照时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查） |
| 语言规范 | 现行 [Guide](../../guide/README.md)；所有权语义见 [Guide 10](../../guide/10-ownership-borrowing-drop.md) |
| 批准依据 | 2026-12-13 用户明确授权：新增 crate、接入 frontend 与 cli，影子模式，命名 `lang-frontend-kernel`，迁移离线内核 |
| 前置 Spec | 无 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 关联 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 无；离线内核剩余分组（第 4–7 组）的 PR 合入顺序见验证记录 |
| 影响范围 | 新增 `lang-frontend-kernel`；`lang-frontend` 所有权模块；`lang-cli` 隐藏开关；`scripts/loan_kernel/phase2_replay`；依赖与文档门禁 |
| 语言语义变更 | 否 |

## 1. Goal

完成后，`kovenc` 在隐藏开关下对每个用户函数同时运行前端所有权检查与 `lang-frontend-kernel`，输出按函数的对照报告。默认行为、诊断、退出码与产物都不变。

## 2. 背景

离线内核与前端在仓库全部语料上可对照的 1620 个函数中没有分歧，但它不在生产管线里，真实项目没有对照证据。ADR-0048 决定把它迁入生产 workspace，先以影子模式运行。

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

- [x] 内核原有测试在新 crate 与离线差分包中全部通过，总数不变；`cargo clippy -p lang-frontend-kernel --all-targets -- -D warnings` 通过。
- [x] `python3 scripts/check_workspace_dependencies.py` 报告 8 个成员、7 条边。
- [x] `phase2_replay` 全部测试经生产投影通过；语料对照的可对照数与不一致数不劣于迁移前（1620 例、0 不一致）。
- [x] 影子入口的 `lang-frontend` 定向测试：一致、三类分歧（以注入的测试内核结果构造）、范围外，以及报告排序的确定性。
- [x] CLI 集成测试：开关关闭时输出与退出码和基线逐字节相同；开启时报告出现在 stderr，退出码不变。
- [x] 用开关对 `conformance/` 全部用例运行 `kovenc check`，分歧数为 0；记录一致数与范围外数。
- [x] 手写 Rust 文件不超过 1000 行软上限，或按尺寸护栏登记例外。
- [x] Architecture 更新为实现后的事实：workspace 页与新页[所有权内核影子对照](../../architecture/ownership-kernel-shadow.md)（所有权入口页已达 200 行上限，不再增长）。
- [x] compile-pass / compile-fail 用例：N/A，本切片不改变语言行为。
- [x] 表面语法增量门禁：N/A。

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
5. [x] 同步 Architecture 与本 Spec 验收记录 → 验证：`python3 scripts/check_docs.py`。

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 0 | ADR-0048 与本 Spec | `docs(spec-0960): 所有权内核影子接入的 ADR 与 Spec (SPEC-0960)` |
| 1 | 内核迁移与门禁 | `feat(frontend-kernel): 离线所有权内核迁入 lang-frontend-kernel (SPEC-0960)` |
| 2–3 | 投影迁入 frontend、影子入口与报告（实际合为一次提交） | `feat(frontend): 所有权内核投影进入生产并提供影子对照 (SPEC-0960)` |
| 4 | CLI 开关、Architecture 与验收 | `feat(cli): 所有权内核影子开关 (SPEC-0960)` |

## 9. 未决问题

- 无。

## 10. 验证记录

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test -p lang-frontend-kernel`；`cargo clippy -p lang-frontend-kernel --all-targets -D warnings` | 224 passed；clippy 通过 | — |
| `scripts/loan_kernel/rust` 离线差分包 `cargo test` | 124 passed（224 + 124 = 348，与迁移前总数相同） | — |
| `python3 scripts/check_workspace_dependencies.py` | 8 个成员、7 条边 | — |
| `phase2_replay` 宿主测试（经生产投影） | 532 passed | — |
| 语料对照 `projection_coverage`（crates、conformance、scripts、docs、editors） | with_slots 1622、both_accept 1579、both_reject 43、不一致 0、panics 0（迁移前 1620、0） | 1622 含 g10 合并后的覆盖 |
| Python 差分 unittest（caller_rust_transport、field_reborrow_matrix、phase2_baseline_replay、kernel_differential、field_matrix_host） | 52 passed | — |
| `cargo test -p lang-frontend` | 4558 passed，其中 `kernel_projection` 定向 11 项（一致、静默丢失、内核更严、区间不同、内核失败、范围外、前端不支持；compare 的 source、半开区间、severity、不支持码过滤） | 排序确定性由 CLI 测试覆盖 |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed（接受、拒绝同点一致、类型错误未对照、仅 `1` 开启、范围外按源码顺序且重复运行一致、`koven-std/` 路径的用户文件仍对照、`kovenc test` 测试模式排除断言库、非测试模式下用户 root 中逐字复制的断言库仍对照，含源码根名为 `koven-std` 的情形） | 断言库一项先在去掉排除时失败（`functions=16`，断言库 14 个函数混入）|
| 变异：CLI 3 项、排序 1 项、compare 过滤与内核失败 5 项 | 全部被测试捕获 | — |
| 开关关闭 vs 影子改动前基线（1488755cc）对全仓 778 个 `.ko` 运行 `kovenc check` | 退出码、stdout、stderr 778/778 逐字节相同 | — |
| 开关开启 vs 关闭，同 778 个文件 | 退出码与 stdout 相同；stderr 去掉报告行后逐字节相同；2262 函数：一致 2244、分歧 0、范围外 18 | — |
| `conformance/` 192 个文件开启开关 | 258 函数：一致 252、分歧 0、范围外 6；20 个文件未对照（名称/类型阶段报错的负例与常量单元） | — |
| 新上下文复审（两轮） | 第一轮 7 项（内核失败口径、标准源码按显示名识别等）已修复；复核通过，剩余 2 项轻微问题已修复 | — |
| 手写 Rust 文件行数 | 最大 `unit_build.rs` 913 行、`kernel_projection/mod.rs` 899 行，未超 1000 | — |
| `cargo test -p lang-cli` 全量（`--no-fail-fast`） | 704 项：首轮 688 passed、16 项原生执行超过 10 秒被杀；这 16 项以 `--test-threads=2` 重跑 16 passed | 超时发生于本机高负载与 macOS 首次启动扫描期间（新二进制首启约 6–18 秒，程序本身 0.00s）；超时的是被测原生程序，开关关闭时不运行内核，且全仓 `check` 输出与基线逐字节相同 |
| `python3 scripts/check_docs.py` | 通过；投影迁移导致的 4 处开发计划链接已改指新位置 | — |
| 编号调整 | 合入 main 时 SPEC-0944 已被“已知限制页”占用、ADR-0046 已被开放中的 SPEC-0927 占用，本交付改为 SPEC-0960 与 ADR-0048；分支早期提交信息中的 SPEC-0944 即本 Spec | — |
| 合入 main（含离线分组 g10 最终头 `216494ef4` 与测试模式断言库） | g10 的 lambda 结果修复经重命名检测落入 `kernel_projection`，调用处同步；main 新增的 process display 跨文件重检传 `None`，不参与对照 | — |
| 合入 main 后复验：`cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --all --check` | 通过（fmt 先报 2 处由合并解决冲突引入的格式差异，已修） | — |
| 合入 main 后复验：`lang-frontend-kernel`、`lang-frontend`、`phase2_replay` | 224、4562、532 passed | — |
| 合入 main 后复验：`cargo test -p lang-cli --no-fail-fast -- --test-threads=3` | 743 项：741 passed；`d10_project_cli` 2 项原生程序到 deadline 被杀，单线程重跑该文件 3 passed | 前一轮 `--test-threads=4` 另有 10 项原生执行超 10 秒被杀（stdout 为空），以 `--test-threads=2` 重跑全部通过；同属本机负载下首启超时 |
| 合并 main 后的新上下文复审 | 3 项轻微：proposal 中 SPEC-0927 的 ADR-0046 被误改（已还原）；非测试模式下用户逐字复制的断言库被排除（改为须与常驻标准源码同 root，先写失败测试 `functions=1`，两项变异均被捕获）；`kovenc test` 报告重复 N+1 次（记入 Architecture，不改行为） | — |
| 复审复核 | F1、F3 确认；F2 在源码根名恰为 `koven-std` 时仍误排除（非测试模式不避让该 root）。改为宿主追加的 display 与断言库还须不来自磁盘文件（用户文件以规范化绝对路径登记）；先写失败用例（`koven-std: functions=1`），去掉该条件的变异被捕获 | — |
