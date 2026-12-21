# SPEC-1094：V2 短路条件直接控制 if 的交付与清理

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对短路条件控制分支时的调用、返回路径及资源去向 · **唯一真源**：本批范围及验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2 求值图与 Phase 3 离线交付、清理对照 |
| 批准依据 | 用户要求沿 V2 路线持续开发并本地合流 |
| 前置 Spec | SPEC-1070、SPEC-1079、SPEC-1086 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

按 [V2 路线](../../proposals/v2-kernel-roadmap.md) 的 M2，验证直接用 `flag && take(b)` 或 `flag || take(b)` 控制 `if`，真臂另将根 a 交给一元函数时，哪些调用实际发生、哪些资源由调用方逆序释放。先按同轮源码、名称、类型和 B04 求值图建立预期，再对照正式前端实际发布的事实。

## 2. 验收

- [x] 用实际源码复现原有拒绝。B05 核对单个布尔形参、已选右侧声明的直接布尔字面量结果、真臂调用、按值形参与实参根。枚举形参两值，分别验证两种运算符及两种右侧结果。无法确定的右侧结果拒绝进入本批对照。
- [x] B06 和 A06 区分图上完整路径与源码实际可达路径，逐项核对调用位置、交付实例、返回位置和逆序释放。保留跳过右侧但执行真臂、执行右侧但跳过真臂等对照。
- [x] 交换根、目标或边、漏路径、混入不可达路径、遗漏交付或清理、错序等故障须被识别。保留原有独立短路、局部初始化与循环覆盖。
- [x] 核实同轮普通交付、清理及延后边界，记录定向测试与未运行项。
- [x] 由合流线统一安排独立复审、文档门禁与本地合流。

## 3. 非目标

只验证一个直接条件、两个独立新建的词法资源和同一函数出口。暂不支持复合右值、间接调用、结果经局部再次控制分支、一般布尔代数或嵌套控制流。不修改 Guide、生产前端、内核、正式诊断、Refine、SSA 或代码生成，不把离线路径视为原生运行证据。

## 4. 有界证据

在 `c97527c3c` 上复用[双根原件](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/short_circuit.rs)，右侧调用 take 交付 unrelated，真臂调用 consume 交付 original，无 else。两种运算符各取右侧声明直接返回 true 或 false，共四份输入。初次运行均通过 B04 验图，B05 报 `unsupported statement`，B06 报 `expected a resolved direct local name`。

[同轮声明](../../../scripts/loan_kernel/phase2_replay/tests/call_graph/guarded.rs)确定形参、操作数和实际选中的函数体。[B05](../../../scripts/loan_kernel/phase2_replay/tests/b05.rs) 从左侧参数的真假分别求值，[B06](../../../scripts/loan_kernel/phase2_replay/tests/b06.rs) 从每条路径有无右侧交付及调用结果筛选后继。每图七块、四条结构路径，供 C03 核对完整静态计划。其中两条可达。下表按原件给出调用方实际发生的动作。

| 路径 | 交付顺序 | 返回清理顺序 |
|---|---|---|
| 逻辑与跳过右侧 | 无 | unrelated、original |
| 逻辑或跳过右侧 | original | unrelated |
| 执行右侧、结果为真 | unrelated、original | 无 |
| 执行右侧、结果为假 | unrelated | original |

四份原件均发布两个静态移动，依次在整个短路表达式和 if 处以 `ResourceLifetime` 延后，普通析构表为空，专用 `prepared_resource_refine_view` 返回 `Ok(None)`。即使逻辑与右侧恒假，真臂仍有静态移动记录。[A06](../../../scripts/loan_kernel/phase2_replay/tests/resource_trace.rs) 先按块核销静态调用，再沿两条可达路径逐项检查交付、构造实例及剩余清理。

[故障注入](../../../scripts/loan_kernel/phase2_replay/tests/resource_trace/guard.rs)另验交换根并更名，加入同签名、相反返回值的干扰声明。交换任一条件边、改目标、换根、挪动或删除调用、伪造条件与出口区间、替换类型槽、遗漏结构或可达路径、混入不可达路径、漏动作和错序均被检出。复查另发现 A06 放过可变性篡改和多余被调声明，两项均已先复现再补验。未知返回值、借用、同根交付、嵌套工厂、额外假臂和经局部再次分支保留在范围外。

独立复审后先复现两项缺口。交换普通 if 的两臂块号并同步入边，B04 验图通过，B05 却报交付错序。修正 B05 后又复现 A06 错配调用。[B05](../../../scripts/loan_kernel/phase2_replay/tests/call_loans/conditional.rs) 现按源码臂和调用点分组，A06 先核对静态顺序，再按调用身份核销各块。普通 if、逻辑与和逻辑或的等价重编号均保持静态交付和逐路径结论，单独倒置交付次序仍被拒绝。另一项是把源码 var 的候选槽伪装成不可变后仍通过绑定。[B06](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/lower.rs) 现从原声明保留变量种类并独立比对，两个根均覆盖 val 与 var 双向篡改。

## 5. 定向验证

`cargo test --offline --locked --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test b05 --test b06 --test resource_trace --no-fail-fast` 在复审修复后分别通过 24、20、22 项，共 66 项。相同三目标的 `cargo clippy` 加 `-- -D warnings`、10 份 Rust 文件的 `rustfmt --edition 2024 --config skip_children=true --check`、`git diff --check` 通过。未跑全量、原生、跨宿主或远程 CI。

独立复评在隔离副本执行 11 项短路与故障注入，16 项未选。对四种组合加入显式返回并反转全部七个块的编号，路径和交付结论保持不变。反转静态交付次序、将不可达路径替换进可达集合的 16 个变体都被拒绝。与嵌套访问一起合流后，16 个离线目标共 289 项通过，详见 [SPEC-1093](1093-v2-nested-field-call-prefix.md)。
