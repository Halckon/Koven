# SPEC-1045：所有权内核影子对照与 V2 接管前评估

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：检查 V2 第一批影子对照、离线验证和实测边界时 · **唯一真源**：本批范围与复验结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3 影子对照及离线验证 |
| 批准依据 | 用户要求按最新 main 接续已有工作树并行推进 V2 P0 |
| 前置 Spec | 无 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

在同一份主干语料上复现原始和加强后的影子对照，给出可以复核的接管可行性结论。以
`c073a06954da56174d26c2ce40f44c3f9e2bc463` 为起点，接续 `d69853734`、`1979b234a`。
保留唯一的生产投影和内核，正式诊断仍由前端生成。

## 2. 验收

- [x] A01–A04 核对仓库逐文件基线与范围外清单，检查主区间、码、冲突来源、捕获来源和覆盖回退，补随机差分与项目入口。
- [x] B01–B03 更新修复归因，对照实际 CFG、place、操作、不变量及 E2/E3 消费边界。
- [x] C01–C02 核实 T1–T6 证明与实现的覆盖，补可执行验证，明确有界范围和剩余缺口。
- [x] D01–D02 测量真实投影规模、分阶段成本、进程时间和峰值内存，记录可重复输入。
- [x] E01、F01 核对标准库特判和 ABI 依赖，给出基于证据的阶段路线与决策点。
- [x] 定向测试、直接消费者检查、文档校验与独立复核。

## 3. 非目标

不批准接管 ADR，不改现行 Guide、正式诊断、退出码、lowering facts、SSA 或 ABI。
不启用新语言能力，不用语料一致性替代全程序证明或发布验收。

## 4. 复核记录

### 范围和来源

- 主干窗口为 `b0b372423..c073a0695`。先核对分支和工作树，复用 `1979b234a` 及其父提交的影子对照。旧 E2/E3 工作按已合主干的等价变更和仍在途的差量分别处理。没有合入 `feature/spec-1043@91dd898e3`，接管草案用 ADR-0050 避开该线已使用的编号。
- 基线 `KOVEN_OWNERSHIP_SHADOW=1 kovenc check` 逐文件扫描 817 个已跟踪的用户文件。117 份未进入普通所有权检查，21 份在更早阶段停止。2,342 个顶层函数中，2,332 一致，10 个范围外，前端单独不支持与分歧均为零。这是文件入口和顶层函数口径，包含零槽的平凡接受。
- [A01–A04](../../architecture/ownership-kernel-shadow.md) 在同源、同一条语义诊断上匹配主区间、码和内核提供的次级区间。原 6 个 L0162 中，已跟踪的直接、分支和一层调用形参错源共 5 个可比较。局部 `b.v` 缺少可验证的形参来源。借用结果迭代和 inout 结果来源触及 L0164。最后两处 val 容器涉及元素写入和独占借用，待单独裁决。具体身份见 [KNOWN_EXCLUSIONS](../../../scripts/check_ownership_shadow.py)。
- [B01–B03](../../proposals/ir0-ownership-graph-draft.md) 从 144 个非合并提交中逐笔核对 25 个相关修复。全口径 4/25，排除只改影子的修复后 4/8。候选比例不能推出净收益。复用既有图和重放宿主，不引入第二套生产表示。
- 对 `dc9a27f5afac`、`93fa3526149a` 的[三段 CLI 测试源码](../../proposals/v2-kernel-roadmap.md)分别在主干和合流版运行单文件检查。开关两侧正式输出和退出码相同。两版按声明字节位置对齐 12 行相同的投影统计，另有 12 个成员方法未独立计数。只核对图规模，未据此推断方法体等价或比较两个构建的耗时。
- [C01–C02](../../proposals/offline-kernel-formal-verification.md) 定向构建 6 个 Lean 包的 71 条定理，公理检查通过。隔离副本中 6 个 Rust 与 2 个 Lean 变异均触发预期失败。修正考虑持有槽的队列界，固定操作下枚举 10,539 张 DAG 和 22,223 条返回路径。模型不覆盖全部 Rust 操作和翻译正确性。
- [D01–D02](../../../scripts/loan_kernel/phase2_replay/README.md) 在主干测 679 个 ready 文件，2,283 个完整单图，1,634 个实际判定。release 离线进程与 dev CLI 分开计量，复核 50 份回执。三组 CLI 配对区间重叠，保留基线，不认定净增耗或优化效果。
- [E01 与 E02 候选](../../proposals/v2-stdlib-boundaries.md) 对照容器、文本和视图的现有入口。非空 Int 的内部实验保留，未扩大到可空、移动专属或可变移出。[F01 与 F02 草案](../../proposals/v2-abi-dependencies.md) 核对 ABI、内存模型、布局和跨单元依赖。15 个 Python 模型测试和 4 个纯 Rust ABI 测试通过，缺失类型证据的属性反例仍是接线阻断项。

### 独立复核

- 影子首轮复现只读捕获替换、字段权限、嵌套捕获首错、字段与下标区间以及整文件未对照被总数抵消。逐项修复并复测。借用来源复核另发现循环体内错误被回边移出覆盖，加同一控制流两种返回来源的正反例。
- 图校验复核发现一次性后继序列可令第二次遍历漏掉清理。测量复核发现同样的函数数可能覆盖不同的判定。补结构与身份校验，旧 FatalAbort 多错报告保留。独立复算 T2 的 50 次转移和 T6 的路径及覆盖次数。
- 路线复核补明 R01 与 R02 的先后、U2 整体替换前置、FF1–FF3 开放层级以及 V1 在 abort 时的清理边界。
- 另将 `91dd898e3` 的 crates 与本批做隔离三方合流。四个投影文件均能自动合并，但 `cargo check -p lang-frontend --lib` 报 E0004。按[合流说明](../../proposals/v2-kernel-roadmap.md)在副本里排除 Map 直传的捕获根后编译通过，`ownership_map_require` 的 `direct_argument` 三项通过。在内存与项目根两种 Unit 入口分别检查闭包捕获局部 Map 和共享 Map 形参再直传 `println(m.requireValue("a"))`，均保留 L0164、无调用交接且影子报告范围外。V1 新增四个文件的 15 个顶层函数在两种入口各自一致。这项演练只验证了组合后的前端，修补行需在两分支相遇时应用。

### 本地验证

- 运行 `scripts/ownership_shadow_fuzz.py` 的种子 0–499 和 500–999 两批，前一批在种子 266 发现不可写的实参被误报为借用冲突。以正式诊断作红测，补不可写和可写两侧。后一批在修复后无分歧。两批使用不同构建，不合计为最终版本的一次通过率。
- `python3 -B scripts/check_ownership_shadow.py --cli <kovenc> --jobs 5` 在合流版对照 817 个文件和 2,342 个函数，2,337 一致，5 个范围外，前端单独不支持与分歧均为零。未进入普通检查和无报告仍分别为 117、21。修正循环回边优先级后在最终 CLI 重跑同一门禁（4 个并发进程），计数相同。
- 最终 CLI 重跑种子 251–282，32 个程序中 31 个被测函数进入对照、1 个未进入，0 失败。在原 10 个范围外文件复跑 29 个函数，24 个一致、5 个范围外、0 分歧。另在闭包、字段、元素、借用返回及循环的定向样例中核对双开关，正式 stdout、stderr 及退出码保持不变。
- 逐一检查 `kovenc-test`、本地工作区 audit、report、textkit、`log-stats`、`map-word-frequency-0295/known-boundary`、`wrapper-origin-project` 七份项目清单。19 次顶层函数记录中 18 次一致，依赖重用按每次调用计数。唯一范围外是 `log-stats` 的 `aggregate(input.success)` 分量移出。工作区外部样例 `koven-demo` 含常量，未进行普通所有权对照。各项目双开关退出成功且正式输出相同。
- `cargo test --locked -p lang-frontend-kernel` 选取图、来源、循环、持有、字段和清理 146 项。[Phase 2 离线工程](../../../scripts/loan_kernel/phase2_replay/README.md) 复跑 30 个相关集成目标 165 项。此前 `general_borrow_for` 将 L0134 当作冲突，已用原前端确认并调整。预期依据是用户可见的诊断及其完整区间。
- `python3 -B -m unittest` 定向运行图及其消费者 85 项、影子门禁与生成器 21 项、性能回执 2 项、文档库存 2 项。工作区 `cargo fmt --all -- --check` 与全部 43 个变化的 Rust 文件定向格式检查通过。单独离线工程的整体格式检查仍在 `general_control_results.rs`、`general_destructure.rs`、`general_element_borrows.rs` 失败，三者与基线逐字节相同。
- 未运行全工作区测试、Kani、V2 全部 Lean 包、跨宿主 CI 或发布验收。未将基线测量外推至合流版，主机高负载时停止了已被后续循环修复取代的额外 release 构建。
- 前端 `kernel_projection::shadow` 的 13 项、`ownership_shadow_cli` 的 19 项通过。另重放 IR1/IR2 的 6 个定向用例，测量样例的 5 项通过。工作区受影响的 3 个 crate 及测量样例的 Clippy 以 `-D warnings` 通过，`cargo check --locked --workspace --all-targets` 与离线 Rust 宿主 all-targets 检查通过。
- 尺寸门禁 `python3 scripts/check_rust_sizes.py --base origin/main` 通过，保留 5 个既存超限文件。修改的最大 Rust 文件为 973 行。

### 可行性判断

[实施路线](../../proposals/v2-kernel-roadmap.md)将后续工作限定为建议。可继续离线验证，M1 所需的整体迁移收益证据不足。本批不确认生产接管、Refine 切换或旧检查器退役。ADR-0050 保持 proposed。
