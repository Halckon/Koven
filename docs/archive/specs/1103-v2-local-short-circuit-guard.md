# SPEC-1103：V2 不可变局部保存短路条件后控制 if

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对短路布尔局部的声明、条件读取和双根资源去向 · **唯一真源**：本批范围及验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2 求值图与 Phase 3 离线交付、清理对照 |
| 批准依据 | 用户要求沿 V2 路线持续开发并本地合流 |
| 前置 Spec | SPEC-1086、SPEC-1094 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

沿 [V2 路线](../../proposals/v2-kernel-roadmap.md) 的 M2 验证局部保存条件结果的双根样例。右侧调用按值接收一个新建根，随后由不可变布尔局部直接控制 if，真臂按值交付另一根。在同轮名称与类型事实中证明条件读回的正是该次初始化的值，再核对实际路径、逆序清理及正式前端发布的事实。

## 2. 验收

- [x] 先用既有拒绝样例复现缺口，再验证推断及显式 Boolean、两个短路运算符和两种已知谓词返回值。保留直接控制、独立短路及只初始化局部的对照。
- [x] 核对初始化、局部声明身份、条件读取和被调声明。拒绝同型形参或另一局部替代、可变覆盖、未知结果和伪造的来源。
- [x] 保留 B04 验图、B05 调用顺序、B06 可达路径、A06 逐实例交付和 C03 结构路径清理核销。等价重编号不改结论，换边、漏动作或调换清理顺序均须失败。
- [x] 记录同轮普通移动、延后和清理边界，运行定向回归及严格 Clippy。
- [x] 独立复审、文档门禁与本地合流。

## 3. 非目标

只验证同一函数块中紧邻的不可变局部声明和 if。沿用两个不可变词法资源、一个布尔形参、直接一元谓词返回布尔字面量、没有 else 的真臂直接交付及单一出口。一般布尔计算、别名传递、可变局部和嵌套控制流继续保守拒绝。本批只改离线回放，不变更 Guide、生产逻辑、诊断、Refine 或代码生成。

## 4. 声明与可达路径

以 `f019bbf5c` 为基线。原无花括号样例 `val result = flag && take(unrelated)` 后接 `if (result) consume(original)`，以及显式标注 Boolean 的逻辑或样例，B04 均验图通过，B05 和 B06 初次均报 `expected a direct short-circuit condition`。

[条件核对](../../../scripts/loan_kernel/phase2_replay/tests/call_graph/guarded.rs)从 if 的实际读取回查同块前一条局部声明，按同轮符号身份、声明种类及类型核对，显式标注另验类型引用。合流块须依次求值短路初始化和条件读取。布尔局部不占用资源槽，右侧调用只登记一次。

[共同样例](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/short_circuit.rs)对两种运算符、两种谓词字面量结果分别验推断与显式类型，共八份局部保存输入，另保留四份直接控制输入。每份均有四条结构路径和两条实际可达路径。逻辑与跳过右侧时，先释放 unrelated，再释放 original。逻辑或跳过右侧时，交付 original 后释放 unrelated。执行右侧时先交付 unrelated，再按结果交付或释放 original。

[逐路径反例](../../../scripts/loan_kernel/phase2_replay/tests/resource_trace/guard.rs)覆盖同型形参、其他局部、别名、可变声明、覆盖写入、非紧邻读取、未知谓词和同根交付。将读取区间改为初始化区间，或换入相反谓词结果的两条结构合法路径，均被拒绝。重编号后仍能核对交付，真实错序、遗漏动作和混入不可达路径仍失败。另保留两份无花括号原例，其中一份交换两个交付根。

独立复审后先复现两项漏检。原测试在 B06 绑定完成后才重编号。改在绑定前交换两个调用块会倒置交付，交换入口和出口还会让调用先于初始化登记。[绑定核对](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/lower.rs)现按 B04 已验的首个求值点排列源码块，块内候选操作仍须按原序核销。十二份输入均验两种置换，逐路径对照也使用重编号后重新核对的交付。另有 if 后复制结果到别名或赋给其他变量曾被 B06 忽略，现短路条件不再套用简单布尔声明和赋值的跳过规则，五种额外使用或声明均被拒绝。

## 5. 正式事实与验证

[B05](../../../scripts/loan_kernel/phase2_replay/tests/b05.rs) 核对两个静态移动。局部保存时，两处 `ResourceLifetime` 延后依次指向短路初始化表达式和外层 if，局部名称读取只用于定位条件边。[B06](../../../scripts/loan_kernel/phase2_replay/tests/b06.rs) 确认普通析构表为空，`prepared_resource_refine_view` 返回 `Ok(None)`。实际路径的交付与清理顺序仅有离线证据。

`cargo test --offline --locked --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml -j1 --test b05 --test b06 --test resource_trace --no-fail-fast` 在复审修复后分别通过 24、21、26 项，共 71 项。同三目标严格 Clippy、10 份 Rust 文件的 `rustfmt --edition 2024 --config skip_children=true --check` 及 `git diff --check` 通过。未运行全量、原生、跨宿主或远程 CI。

## 6. 本地合流

独立复评对 12 份显式返回输入同时调换入口、出口与两个调用块，重建绑定后仍保留交付次序。单独反转条件边时必须拒绝。另 14 个跟随声明、别名和赋值的变体均被 B05 与 B06 拒绝。独立复评选取 `b06` 5 项、`resource_trace` 15 项，30 项未选。

在 `6e8956d8e` 上叠加本片，源码提交 `afffedf93`。合流树以 `cargo test --offline --locked --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml` 选取 `b04`、`b05`、`b06`、`resource_trace`、`call_diagnostics`、`whole_calls` 和 `source_cleanup`，共 282 项通过，无忽略或过滤。相同目标的严格 Clippy 通过。
