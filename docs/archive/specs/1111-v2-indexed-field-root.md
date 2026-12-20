# SPEC-1111：V2 字段下标求值后的根可用性

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对顺序容器字段下标中父对象的交付时 · **唯一真源**：本批范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3 所有权影子，复用同轮 Phase 2 事实 |
| 批准依据 | 用户要求沿 V2 路线继续开发，复用已有工作并本地合流 |
| 前置 Spec | SPEC-1054 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

接续 [V2 路线](../../proposals/v2-kernel-roadmap.md) 的调用交付和诊断对照。按[顺序容器读取](../../guide/12-collections-destructuring.md)和[调用时的所有权规则](../../guide/10-ownership-borrowing-drop.md)，下标表达式交付了字段所属的整根后，只有继续读取元素的路径需要该根仍可用。现有正式前端拒绝 `h.xs[take(h)]`，影子仅在下标前检查字段，漏报 L0131。

## 2. 验收

- [x] 在同一轮名称与类型分析中，先复现最小输入和 `793254d9d` 中 `owner_moves_only_on_the_returning_arm` 的原始拒绝例。核对 L0131 的完整下标区间和移出来源。
- [x] 沿可达路径复核有定型证据的字段链根，保留提前返回、异根、重新赋值、分组和多级字段的结果。更早的根移出和实参借用冲突仍须先报告。
- [x] 连续下标只在末级取值，成员投影与实际读取分别核对。外层下标跳转或终止时，不因中间元素地址误报。
- [x] 顺序容器与 Map 的内建 `size` 读取核对完整接收者区间，普通值读取与同名用户字段不改变。
- [x] 定向重放和严格 Clippy 通过，记录实测范围。
- [x] 独立复审与合流 `main@aaefbdff1` 后补充联合验证。

## 3. 非目标

不改动正式检查、语言规则、纯内核、E2/E3 或生成代码。不扩大元素借用、元素写入和移动专属元素移出的准入范围，不把一致的诊断作为原生清理或切换判定的证据。

## 4. 复现与实施边界

基底 `c2ede20acbb7bc1fb957e3f46f82cad19969f281`。复用 `793254d9d` 的 `owner_moves_only_on_the_returning_arm` 和 `a_real_borrow_from_an_earlier_argument_still_protects_the_owner` 源码，未引入该提交的实现。原例从提前返回换成返回下标 0 后，正式 L0131 主区间为 `146..183`，移出标签为 `168..169`。最小例的对应区间为 `81..94`、`91..92`。两者原先均为 `SilentLoss`。

[元素投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/element.rs)在原有接收者和下标求值之后，复用同轮元素描述符、字段链投影和符号绑定，只对下标中提到的跟踪根补充可用性读取。提前离开的路径没有通往读取点的边，沿正常路径恢复根值后再读仍可通过。

初版将补查放在完整下标区间，按起点取首错时遮住了先发生的字段不可用和下标内实参错误。现按真实读取点 `]` 核对，轨迹接口 `Projection::single` 保留该点。[合并判定](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/verdict.rs)选出首错后，只在对应函数体或 lambda 体内对根槽、读取点均匹配的 `LOAN_UNAVAILABLE` 还原完整下标区间。

独立复审发现，若把中间下标当成元素读取，`h.xs[take(h)].n` 会多报 L0131，连续下标会提前在内层报错。按[正式元素检查](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/container.rs)和[成员读取](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/traversal/expression_ast.rs)的实际用途修正。字段链后的连续顺序容器下标逐层校验同轮表达式、接收者和下标身份，再由内到外各求值一次。中间元素只用于求地址，`h.xs[take(h)][0]` 在外层取值，`h.xs[take(h)][take(h)]` 先报第二次交付。具名字段投影保留原有 `IndexPlace` 延后。内建 `size` 和用作下标实参的元素仍需取值。直接名称根沿用原路径。

接续复审发现，`(h.xs[take(h)]).size` 的正式 L0131 覆盖 `87..102`，仅使用下标本身会缩为 `88..101`。按[共享接收者读取](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/string.rs)保留同轮顺序容器或 Map 的 `size` 描述符所指向的完整接收者，继续用未分组的下标右方括号排序。普通值读取和按值实参仍定位到下标本身。

## 5. 定向验收

Cargo 命令使用独立 target、`CARGO_PROFILE_TEST_DEBUG=0`、`--locked --offline -j1`。重放使用 `--manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml`。

| 验收项 | 目标或过滤器 | 实测 |
|---|---|---|
| [首错和读取路径](../../../scripts/loan_kernel/phase2_replay/tests/general_element_access.rs) | `cargo test --test general_element_access field` | 初始 2 失败、2 通过。首版补查后新增两例，2 失败、4 通过。修正后 6 通过。每次均有 18 项未选 |
| [独立移出来源和读取时点](../../../scripts/loan_kernel/phase2_replay/tests/general_element_borrows.rs) | `cargo test --test general_element_borrows the_field_read` | 1 通过、4 项未选。用 `unique_prior_move` 核对移出实参，分别断言原始轨迹和最终诊断区间 |
| 首轮重放 | `cargo test` 选取 `general_element_access`、`general_element_borrows`、`general_element_writes`、`general_field_arguments`、`general_lambda_bodies` | 24、5、3、29、15 项通过，共 76 项，无忽略或过滤 |
| 复审反例 | `cargo test --test general_element_access`，另选 `exiting_the_outer_index` | 新增四项后先复现 3 失败、25 通过。外层直接返回另复现 1 失败、28 项未选。修正后全部 29 项通过，覆盖直接返回、两臂返回、跳出循环和终止调用，四者均无诊断和延后 |
| 中间地址修正后重放 | 首轮五个目标及 `general_component_moves`、`general_value_jumps` | 29、5、3、29、15、7、4 项通过，共 92 项，无忽略或过滤 |
| 中间地址修正后静态检查 | 七个目标和 `-p lang-frontend --lib` 分别运行 `cargo clippy` 并附 `-- -D warnings`，改动 Rust 文件格式检查，`git diff --check` | 通过 |
| 分组接收者 | `cargo test --test general_element_access size` | 先复现 2 失败、2 通过，修正后 4 通过。两次均有 27 项未选 |
| 分组修正后定向复核 | `general_element_access`、`general_element_borrows`，两目标和 `-p lang-frontend --lib` 分别运行严格 Clippy | 31、5 项通过，无忽略或过滤。严格 Clippy、改动 Rust 文件格式和 `git diff --check` 通过 |

| 与 `main@aaefbdff1` 合流联合验证 | `lang-frontend-kernel` 全部单测与 25 个集成测试、`lang-frontend --lib kernel_projection`、`phase2_replay` 全量 61 个目标、`lang-cli --test ownership_shadow_cli`、全仓 `scripts/check_ownership_shadow.py` | 全量通过；全仓 833 个用户文件、2,398 个函数中 2,396 个一致、2 个范围外、0 分歧（4 个带报告文件退出 2） |

本片未运行远端 CI 与全量代码生成测试；文档门禁与库存随本合流同步核对。
