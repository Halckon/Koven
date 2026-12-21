# SPEC-1086：V2 短路初始化中的资源交付与清理

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对布尔局部初始化的短路与资源路径时 · **唯一真源**：本批范围及验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2 求值图与 Phase 3 离线交付、清理对照 |
| 批准依据 | 用户要求沿 V2 路线继续开发并本地合流 |
| 前置 Spec | SPEC-1070、SPEC-1079 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

沿 [V2 路线](../../proposals/v2-kernel-roadmap.md) 的 B05、B06 和 A06，把独立短路表达式扩展到布尔局部的初始化。核对右侧调用的目标、资源实例和交付顺序，区分实际发布的静态事实与逐路径推导。

## 2. 验收

- [x] 用原有反例复现缺口。对同轮类型确定的不可变布尔局部，分别核对 `&&` 和 `||` 两条边，改变局部名和交付根仍按身份核销。布尔值不占用词法资源槽。
- [x] 求值路径只交付一次，跳过路径按逆序清理全部存活资源。篡改根、删除路径或把交付移动到另一侧都须失败。
- [x] 没有直接按值调用、来源复杂或后续使用影响控制流时保守拒绝。保留原有独立短路与循环验收，复查普通所有权的交付、清理和延后情况。
- [x] 定向回归、严格 Clippy、文档校验及独立复审后合流。

## 3. 非目标

不修改 Guide、正式前端、E2/E3、Refine 或 SSA。后续以短路结果再次分支、可变局部、嵌套调用和一般布尔代数另行验证。

## 4. 路径与正式事实

以 `d3b864f28` 上的 SPEC-1079 差量为基础，先将原拒绝样例 `val result = flag && take(unrelated)` 纳入正例。B05 报 `unsupported non-fresh local`，B06 与逐路径入口报 `requires a directly constructed local`。沿用 B04 已核验的条件边，[B05](../../../scripts/loan_kernel/phase2_replay/tests/call_loans/source.rs) 按初始化表达式身份、声明种类及同轮类型排除布尔结果，[B06](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/lower.rs) 在右侧调用的实际位置记录整根交付。两侧都只保留两个资源槽。

[六份输入](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/short_circuit.rs)对两个运算符分别验独立表达式、推断为 Boolean 的 result 和显式标为 Boolean 的 chosen。前两种交付 unrelated，第三种交付 original。`&&` 在真边、`||` 在假边交付一次，函数退出时只清理保留根。跳过时先清理 unrelated，再清理 original。

[逐路径核对](../../../scripts/loan_kernel/phase2_replay/tests/resource_trace.rs)拒绝漏掉跳过路径、反转清理次序、删除条件清理或漏清标志。换根或交换两臂后重新生成的轨迹与计划仍能通过纯资源重放，回到同轮源码核对时被拒绝。[绑定反例](../../../scripts/loan_kernel/phase2_replay/tests/b06.rs)另验同签名目标替换、提前或删除调用及区间篡改。可变或可空布尔局部、无调用、借用实参、复杂操作数、嵌套工厂和用结果再次分支均未准入。

六份输入的[普通交付](../../../scripts/loan_kernel/phase2_replay/tests/b05.rs)均有一项整根移动。整个短路表达式因资源生命周期延后，普通析构表未发布，`prepared_resource_refine_view` 返回 `Ok(None)`。两条动态路径的清理次序仅由离线重放验证。

独立复审发现两处漏检，在六份输入上均已先复现。把返回块的区间替换为入口条件时，B06 和 A06 都接受了错误出口。把交付根及形参一起改到伪造的词法资源类型槽时，B06 已拒绝，A06 仍放行。现从已核验的求值图区分显式返回与函数体末尾，条件和[循环](../../../scripts/loan_kernel/phase2_replay/tests/resource_trace/iteration.rs)共用按声明序核销资源类型槽的检查。两处错误在重新生成自洽的计划和轨迹后仍被检出。另验含两种不同资源类型和显式 `return` 的正例，保留原有准入范围。

## 5. 定向验证

`cargo test --offline --locked --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test b05 --test b06 --test resource_trace --no-fail-fast` 在复审修复后分别通过 23、19、16 项，含原有循环验收。另按 `scripts/loan_kernel/rust/Cargo.toml` 运行 `--test uniform_returns` 通过 36 项。四个目标共 94 项通过，对应 `cargo clippy` 加 `-- -D warnings`、七份 Rust 文件的 `rustfmt --edition 2024 --config skip_children=true --check` 和 `git diff --check` 通过。未运行全量、原生、跨宿主或远程 CI。
- 独立复审后再核对 13 份合流代码，循环与条件路径共用的类型槽、返回位置、清理及标志写入检查均已覆盖。
