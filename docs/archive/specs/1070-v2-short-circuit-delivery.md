# SPEC-1070：V2 布尔短路右侧的资源交付

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：复核布尔短路右侧条件交付及跳过时保留的资源 · **唯一真源**：本批范围及验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2 离线求值图、Phase 3 交付和清理对照 |
| 批准依据 | 用户要求按 V2 路线推进，复用已有工作并本地合流 |
| 前置 Spec | SPEC-1058、SPEC-1061、SPEC-1064 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

按 [V2 路线](../../proposals/v2-kernel-roadmap.md) 从 B04 已核对的两条短路边，追踪被求值时才交付的资源。复用[双根原件](../../../scripts/loan_kernel/differential_cases/cleanup-conditional-after-join.ko)，将整个条件语句换成独立表达式 `flag && take(unrelated)` 或 `flag || take(unrelated)`，附加 `fun take(own item: Resource): Boolean = true`。保持构造、共同尾部与两个入口实参不变。先验收右侧结果未被后续控制流再次使用的情形。

## 2. 验收

- [x] B05 在同轮已核验图上独立绑定直接实参、形参、真实声明、构造根及调用位置。两个运算符都只在应求值的边交付一次。核对普通前端实际发布的交付，缺失与延后单列。
- [x] B06 从同一源码保留求值和跳过两边，使用现有清理计划和实际根核销调用方的资源去向。求值路径只释放 original，跳过路径依次释放 unrelated 和 original。校验两边清理标志和路径覆盖，不能凭另一个同型根或同签名调用替代。
- [x] A06、C03 核对各路径的交付、释放及顺序，交换边、挪动或删除调用、错换根或目标、删除清理动作或标志均须有反例。保留短路结果继续驱动 if 的原负例，检查正式投影、后端准入、定向回归和独立复审。

## 3. 非目标

不更改正式所有权、代码生成、Guide、内核中立操作合同或 E2/E3。只对照直接一元调用的调用方资源交付，布尔结果不得被当成 Unit 值或交付证明。更复杂的嵌套、短路值继续控制分支、携带值的局部初始化和间接调用保留原边界。

## 4. 路径证据与限制

- [共同输入](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/short_circuit.rs)只替换条件语句并附加直接调用的声明。`&&` 走真边才执行右侧，`||` 走假边才执行。原 B04 图已有两条边，[B05](../../../scripts/loan_kernel/phase2_replay/tests/b05.rs) 只接受直接 if，[B06](../../../scripts/loan_kernel/phase2_replay/tests/b06.rs) 拒绝该表达式。初次针对性测试分别为 19/20、15/17，通过支持该形状后均全数通过。
- 同轮名称和类型须能解析出 `take`、对应形参、实参、资源根及 Boolean 返回。离线清理只用 `CallUnit` 表示调用方的交付效果，不把表达式的类型改为 Unit。两个实例由构造点区分。求值时只交付第二个根，再释放第一个。跳过时按第二个、第一个的次序释放。
- 普通所有权检查在整个短路表达式处延后，仍可核对一份交付，无普通析构动作。`prepared_resource_refine_view` 返回 `Ok(None)`。借用形参、嵌套、结果初始化局部或控制 if 均不得套用本批对照。

## 5. 反例与独立复审

- 分别交换分支、把调用挪到跳过边或入口、删除调用、替换同签名声明、改为另一个同型根、篡改调用位置。即使清理图单独仍可枚举两条返回路径，绑定核对也必须拒绝。
- [逐路径验证](../../../scripts/loan_kernel/phase2_replay/tests/resource_trace.rs)另将两臂调换后重新生成自洽计划，回到同轮求值图时识别交付路径错误。保持事件数不变而颠倒释放次序也会被识别。独立复审后分别补验整条条件析构被删除、交付后的标志未清除，以及普通延后与专用准入的结果。复审通过。

## 6. 本地合流验收

- 在 `5dd309031` 上叠加本批九个离线 Rust 文件。B04、B05、B06、A05 调用诊断和逐路径目标分别通过 16、20、17、5、9 项。共享清理另选调用目标、受保护输出、替换入口共 20 项，通过相关严格 Clippy 和离线全目标编译检查。未执行工作区全量测试。
- 以 `24663eb4bbff` 与 `2ed590ce4b41` 两份 CLI 的 SHA-256 前缀标识前后快照。直接丢弃、赋给局部和作为 if 条件各取两种运算符，共六份输入。两版 `check` 和 `run` 的退出码、标准输出与错误输出均相同，每份 4 个函数对照一致。十二次调用各以 2 退出，构建被延后的所有权事实阻止，没有程序执行成功。
- 九份变更 Rust 文件定向 `rustfmt --edition 2024 --check` 通过。离线工程整体 `cargo fmt --check` 仍报告 `general_control_results.rs` 和 `general_destructure.rs` 两处既有差异。两文件的 Git 对象与 `main@c073a0695` 一致，未改动。
- 尺寸门禁核对 4,381 份手写 Rust 文件，5 份既有超限文件，本批无新增超限。

## 7. 迁移收益的观察

已复用 B04 的[构图](../../../scripts/loan_kernel/phase2_replay/tests/call_graph/project.rs)、[独立验证](../../../scripts/loan_kernel/phase2_replay/tests/call_graph/verify.rs)和 A06 的 `check_paths`，没有改动内核清理算法。除共用样例和 6 个测试外，5 个文件适配交付和清理。[B05](../../../scripts/loan_kernel/phase2_replay/tests/call_loans/conditional.rs) 区分真假臂，[B06](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/lower.rs) 按步骤身份放置效果，两者各需一次形状判断。B06 保留独立的绑定回查以检测自洽的错误图。各自沿用同轮事实，仍分别构图。未省去任何生产分派点，未测构图或维护工时的净变化。
