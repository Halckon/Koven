# E3 Refine 扩展语料核销清单

> **性质**：非规范回归索引 · **状态**：in-progress · **读取时机**：核销普通 Unit → Refine 扩展回归时 · **唯一真源**：本页的待核销扩展用例

早期对账基线：main `dd519fc3`（#917，Guide v0.96）。按语义能力分家族，容器或入口只作标签。与 [E2 清单](../ownership-contracts/coverage-checklist.md) 共用源码，但前端接受、Refine/SSA 和原生通过分别记账。这里不改变 Guide 或 v1.0 门槛。

## 交付状态与证据边界

对账基线：main `aaefbdff`（#929，Guide v0.99）。

- [#922](https://github.com/Halckon/Koven/pull/922) 已合入 `3f11e1b0`。head `f887d35a` / base `358a87e9` 的测试合并提交 `ace21b45` 与实际合入 Git 树均为 `adab9308e39b281e01e99fe3bfd64599bf47ce19`；[双平台 Code CI](https://github.com/Halckon/Koven/actions/runs/50600150028)、[精确候选证据](https://github.com/Halckon/Koven/actions/runs/50600150028/job/156147735379)、[F5](https://github.com/Halckon/Koven/actions/runs/50600150079) 和 [F6](https://github.com/Halckon/Koven/actions/runs/50600150058) 通过。证据只对应这棵树和相应选集，不是所有扩展行的复验。
- [#929](https://github.com/Halckon/Koven/pull/929) 已合入 `aaefbdff`（head `49618072`），补充有界的可空 String 多臂 `when`、可空字段和集合读取、Result/Elvis 传播和提前退出清理、同步 `View.map` 等。合流保留 #922 的 Map 借用和 #929 的跨线程标记。旧候选 `c53c941a` 的[双平台 CI](https://github.com/Halckon/Koven/actions/runs/50582058509) 不覆盖实际合入树；本清单不作新主干 CI 通过声明，不代替 CF-01、E3-01 或独立接受条件。
- 历史 #922 候选 `3a25cfd1` 在 `c073a069` 上定向 16/16；其中 inout 子 loan 清理 1 项，safe member/call 与 Elvis 14 项，M09 内层退出 1 项，只用于记录当时的合流边界。[SPEC-1043](../../docs/specs/README.md#spec-1043) 只覆盖 CB-03。

### 为什么这两项可复用现行语言合同

- **N03**：`borrow val nx = n.next` 对稳定字段建立确定的 Shared loan，字段 payload 仍是 nullable；真实 `nx != null` 只缩窄同一借用根，正臂复制标量，两个返回边先结束借用，不转移字段或 owner。
- **CB-02**：Guide 06 的值位置 `if` 只求值选中臂，Guide 07 的普通闭包保持同步非逃逸，Guide 12 的 `withValue` 仅命中实际槽位时调用一次；组合不会让未选环境执行，也不引入新的回调生命周期。

在已核对的窄片内，这两项是补齐现行规则允许的组合，不是启用新语义；归档实施合同的范围和实际组合验证仍分账。CB-03 的内部 ABI 例外不从上述规则推定，单独按已批准的 ADR-0049 / SPEC-1043。

### 历史本地合流证据

`7f11d831a332321e1bb8737217fb989ce448e74b`（tree `ce148c0bdbcf8eebe3dea4ba2c26c02c2d476634`，
基于 `d01aad7a`）一次定向 4/4：N03 词法递归借用、M09 内层 while/break、CB-02 命中与未命中、
LP-01 实际边两根清理，均为单文件及 Project 原生入口。更早独立 E2 `49f71050` 的 22/22 与独立 E3
`60cef3ff` 证据保留，未在合流上重跑。上述是历史本地验证；这些 SHA 不作为现 PR 或最终合并候选的远端证据。
编号或现行语义基线不等于本批正式验收与归档。

同步 #917 后的实现头 `a7cf79a3c251c514e25142f496a663d232fa7b80` 在 `dd519fc3` 实测
交界用例 3/3：Map 真实槽位直接借用、泛型 receiver 的单文件/Project、owned 形参的
索引越界/仍存活/错误来源保护。未重跑旧 4 项，不修改上游 N09 或 q17；此文档不算新的实现验证。

| ID / 优先级 | 当前证据 | 下一条核销条件 |
|---|---|---|
| z37 · 已合入 | [#919](https://github.com/Halckon/Koven/pull/919) 已单独交付 Copyable 可空标量字段；对账基线的 [known_unimplemented](../known_unimplemented.json) 均为空，[oracle](../expectations.json) 的 `z37_nullable_scalar_field` 已是 `run_ok`。 | 不重做、不与 N03 词法递归字段借用混核销。 |
| N03 · 递归字段借用 · P0 | [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定) 允许已证明稳定只读 place 的显式借用，nullable 是被借用存储的 payload；[Guide 09](../../docs/guide/09-nullability-errors.md) 约束判空证明，[SPEC-0764](../../docs/archive/specs/0764-recursive-class-refine-storage.md) 是自递归字段布局基线。历史 `7f11d831` 原样双入口通过；`shared_recursive_field_if_keeps_the_lexical_owner` 与错根负例分别覆盖提前退出的清理与拒绝。 | 已随 #922 合入；只接纳具名 Shared 形参、同源非泛型类的直接不可变可空递归字段、词法借用及已证明的直接 if/return；不代替 #927 的 safe call/Elvis、不给更广 N03 晋级。SPEC-0764 不证明该借用，未找到直接覆盖此组合的编号 Spec。 |
| Fold / LP-01 / MP-01 / Q3.2 | [#915](https://github.com/Halckon/Koven/pull/915) 已合入主干 `37750742`；`e747db69` 的改动含 Fold 双调用点回归。 | 不重复验证已合入范围；Fold 使用真实标准库，LP 分文件证据不代表任意同 Unit，MP-01 保留等值键、删除及 Elvis 副作用断言，Q3.2 保留 val/var move 捕获写入负例。 |
| CF-01 / CB-01 / CB-02 · P1 | [Guide 12](../../docs/guide/12-collections-destructuring.md) 与 [SPEC-0288 §2.9](../../docs/archive/specs/0288-map-native-execution.md#29-withvalue-恢复开发与最终验证) 规定 withValue 仅命中时同步一次且非逃逸；[Guide 07](../../docs/guide/07-calls-lambdas-closures.md#捕获方式的选择) 约束捕获。CB-02 的历史 `7f11d831` 双入口覆盖双臂不同 Shared 根、命中/未命中、反转选臂、continue/break、循环后读；选择器 `map_callback_choice_dispatches_only_the_selected_environment_on_hits`。 | CB-02 已随 #922 合入，限实参表达式直接选择两臂，各自证明环境、清理及真实 dispatch；CF-01 正例与镜像在独立 `6c149ca7` 单文件已通过；Project 原样在后继 `27634d91` 已独立通过 1/1，两项证据不属于同树，见[所有权清单](../ownership-contracts/coverage-checklist.md)。CB-01 尚需核对逐臂实际捕获根和调用次数。预绑定、存储、返回、跨层回调与更复杂组合不随之启用。 |
| CB-03 · P1 | 零捕获一跳与捕获环境分开；`dd519fc3` 上的本地诊断 `3f5db0e7` 已观察到真实插值 SSA，旧 effect gate 仍拒绝。候选 `25ae188b` 含 CB-03 三项定向通过，实际回调在单文件原生独自输出 `-37`，同批编译器对字节一致源码的真实 Project 构建与运行也通过，stderr 为空。 | [SPEC-1043](../../docs/specs/README.md#spec-1043) 已按 ADR-0049 的窄范围获批；两项审阅修正已通过本地定向测试。已随 #922 合入，SPEC-1043 验收账本及归档单独核对；其他 E2/E3 项、存储、返回、逃逸及更多布局不随本片启用。 |
| C4 · P1 | [#918](https://github.com/Halckon/Koven/pull/918) 已合入 `d01aad7a`，范围为已证明的 Result 活动字段投影。 | 不重复验证已合范围；不代表严格 Linux fd 签收。 |
| C9 · P1 | [#918](https://github.com/Halckon/Koven/pull/918) 已合入，含具体 Result Copyable enum 字段和 UDP 借入结果标量字段路径。 | 不扩大到所有字段/容器投影；不与 C4 或 Linux fd 合并签收。 |
| BR-01 / BR-02 / BR-03 / BR-04 · P1 | 递归堆根共享拓宽与 Box 活动载荷已有本地路由证据；索引和 Map 借用返回依赖 E2。E3 BR-01 不等同 E2-BR-01。 | 链表/树、Box、错根及 E2 同份源码优先复用；新的 BR 组合仍待最终边界核对，不重复已有入口。 |
| E3-01 · 本地 | 候选 `9f677e7e` 基于 `aaefbdff`：构造参数中的 `while` 提前返回；Mac 上 `constructor_while_returns_before_allocation_in_both_public_entries` 精确定向通过 1/1（单文件与分文件 Project）。此前 `5c82aadc` 在 `358a87e9` 上的 1/1 和更旧基线的 13/13 均为历史证据，不作本轮全套或双宿主验收。 | 本地合流 `c955ce0d` 三项定向已通过 3/3；不是全量、双宿主、远端 CI 或合入证据。其余 Compatibility 消费者按 [SPEC-0341 退役登记](../../docs/architecture/unit-retirement-blockers.md) 单列，不随此窄片关闭。 |
| SC-01 / ABI-01 / FX-01 · P2 | SC-01 独立 `fe8d916` 的 `recoverable_conversion_elvis_reads_only_the_selected_edge` 本机 1/1；此独立证据与 `c955ce0d` 整批 3/3 分开记账。ABI-01 最终跨文件夹具、FX-01 扩展失败边均未核销。 | 只复验实际受影响的交界；ABI-01 确认最终夹具与两处真实实例目标，FX-01 保留已有拒绝证据，不重复直接入口。 |
| SPEC-0333 · 已归档 | [正式 Spec](../../docs/archive/specs/0333-static-map-callers.md) 已归档；[#910](https://github.com/Halckon/Koven/pull/910) 的 12 个原源 × 双入口及 4 个 P24 邻控有 28/28 原生证据。 | 不重复分派或重跑，不代替 MP-01、BR-04 或 C9。 |

NET1 的 Linux fd 验收另见 [SPEC-0971](../../docs/archive/specs/0971-net1-tcp-stream.md)：26 份去重探针 × 双入口的严格 Linux 验收未签收，由 Socket 单列。macOS 行为检查、sanitizer 或软件包不能替代逐世代 fd 证据。

## E2/E3 有界回归交付批次

基线 `18935c3d`；代码候选 `fc3f4536cb8fd872f5f6a439e90728e8747cbb1c`（tree
`dd6b1be73238de2c3da55b45f6a4a27b2d8bf875`，22 个变更路径）。只修复现行合同的有界组合，
不扩大语义，不替代 [SPEC-0341](../../docs/specs/active/0341-shared-lowering-core.md) 退役验收。

| 范围 | 本批边界和现行合同 |
|---|---|
| CF-01 互补分支资源清理 | 按 [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md) 保留真实两臂来源；仅处理可认证的一份同级源码内两条互补消费边，不放开任意跨源或多根。 |
| BR-04 Map 字段借用 | 按 [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md) 和 [Guide 12](../../docs/guide/12-collections-destructuring.md)，直接 owned 字段可做已证明的 `requireValue` 词法借用；仍有效的借用阻止消费宿主（L0135），不开放一般字段投影。 |
| 借用 String 打印后返回 Int | 保留经验证的 Borrow String 打印，后续只接纳当前 Borrow Int 形参的 Copyable 读取或现有窄 Int 字面量返回；见 [Guide 07](../../docs/guide/07-calls-lambdas-closures.md)、[Guide 10](../../docs/guide/10-ownership-borrowing-drop.md) 及 [SPEC-1186](../../docs/archive/specs/1186-v1-nullable-integer-when-range.md) 原样夹具。 |
| 字面量 Array 循环提前返回 | 按 [Guide 06](../../docs/guide/06-blocks-control-flow.md) / [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md)，允许原样直接返回当前 Borrow Int 形参的 Copyable 值；保留既有退出清理及计算式负控，不扩大工厂路径。 |
| SPEC-1194 可空枚举组合 | 按 [Guide 06](../../docs/guide/06-blocks-control-flow.md) 及 [SPEC-1194](../../docs/archive/specs/1194-v1-nullable-copyable-enum-when.md)，否定选择器未命中但载荷仍存在时保留载荷，正选择器只窄化已证明的 case；null、A、B(7) 输出 `-1 -1 7`。 |

历史证据分树记账：`b06766d0` SSA **7/7**；`a49139a018` CLI **6/6**（CF-01 加三项对照，
BR-04 原样正例单文件及 Project、新 L0135 负例单文件 `check`）；`be36a24af` SPEC-1194
原生定向 **1/1**（单文件及 Project）。合流代码候选 `fc3f4536` 已独立静态复审，实际只复验
SPEC-1194 原生选择器 **1/1**，单文件及 Project 输出精确匹配，stderr 为空；不把各历史候选
结果相加为合流树通过，不据此声称 Project 实际路由。

最终本地 Mac 验收：在 `fc3f4536` 精确代码树上使用全新独立构建目录，核实使用本候选
`lang-frontend` 后，定向验证 **14/14**（SSA **7/7**、CF-01 / Map CLI **6/6**、
SPEC-1194 **1/1**）。`cargo check --locked --workspace --all-targets` 通过；
lang-frontend、lang-codegen、lang-cli 的 all-target Clippy（`-D warnings`）通过；
全仓格式检查、diff 检查及 Rust 行数门禁均通过。最初共享缓存尝试在执行任何用例前报
`E0599`，不计作验收证据。原生入口用例验证行为，未观测 Project 实际 lowering 路由；
未运行双平台 CI、未推送，不代表全量或主干交付。

**交付状态与固定基线复验。** [#958](https://github.com/Halckon/Koven/pull/958)
实际合入 `38a575aa2`（tree `585a8dd7`）。以下两批为 `77e3a1bc` 固定基线的历史独立新鲜构建，
不等同后续 PR 或主干验收。

| 本地候选 | 已核验 | 未核销 |
| --- | --- | --- |
| A · `1d93c761` / tree `d23240c7` | **30/30**：前端 5、Unit SSA 6、原生 19。覆盖 Map/Range 选择器、N08、RHS 提前退出及 6 个既有交界保护（共享打印、枚举、String 缩窄/拼接）。 | 该历史候选未独立推送；未验证当前主干、Project 实际路由或双平台 CI。 |
| B · LP-01 `98bbe97f` / tree `31649262` | **8/8**：前端 4、SSA 2、原生 2。双入口核对 `i == 3` 保留项 continue 和 `i == 2` 已转移项 continue，并保留旧两根邻接对照；同轮资源顺序与已转移项不重复析构均由原样输出断言覆盖。 | 不覆盖旧 `i >= 3`、任意多根或跨轮；该历史候选未独立合入、未测 Project 实际路由或双平台 CI。 |

A、B 各有专属 target/build，38 项不重复累加到旧树证据；不能据此核销 Compatibility 退役。

[#969](https://github.com/Halckon/Koven/pull/969) 已合入 `6202aa37`；PR head `5c2d943a`
（tree `e09aca02`）另有 workspace check、三 crate all-target Clippy（`-D warnings`）和
**10/10** 定向（前端/Unit 4、原生 6）证据。Linux Code CI 与 F6 通过，macOS 作业取消，
不能作双宿主或合入树全量验收。原生行为不等同 Project 实际 lowering 路由。

### 后续组合探针（仅测试、待运行）

本地测试候选 `8bf3e778`，不进入前述交付候选。以下七项仅列出预期断言，尚未观察入口行为、
Refine 路由或退役证据；各用例均准备单文件与 Project 入口。

| 测试选择器 | 待核对的预期 |
| --- | --- |
| `map_borrowed_string_binary_membership_retains_key_and_named_map` | 借用 String 键的二元对照：`in` / `!in` 命中与未命中，调用后键和具名 Map 仍可用，精确输出 `present / missing / 1`。 |
| `map_borrowed_string_when_membership_retains_key_and_named_map` | 相同输入与输出，用 `when` 选择器核对键借用与具名 Map 生命周期，不从二元对照推定后端行为。 |
| `binary_membership_reads_guarded_nullable_range_values` | 已判非空的可空 Range 右值参与二元成员判断，命中和未命中；空值不执行判断，预期 `true / false / absent`。 |
| `when_membership_reads_guarded_nullable_range_values` | 同样的右值判空和输出，改用 `when` 选择器；不同于此前的可空主体。 |
| `when_range_endpoint_result_propagates_original_error_before_any_later_effect` | 下界 `?` 传播原 `Err(71)`，失败时不求上界、不执行尾部；较早匹配分支不求两端，正常命中与未命中保留完整输出。 |
| `mixed_loop_invariant_outer_owner_outlives_both_fresh_carrier_edges` | 0/2/4 轮对照，外层不变 owner 在循环后可读，每轮新 carrier 在正常回边和 `continue` 上按保留/转移的实际路径各清理一次。 |
| `mixed_loop_continue_cannot_reuse_a_consumed_outer_owner` | 将外层 owner 移交后立即在 `continue` 分支读取；预期 `L0131` 精确指向注入读取的源码及字节跨度，不拿循环后读取代替。 |

**具名 Value 实参（复用历史证据，待新树验证）。** `775f246f`／`94175ddd` 历史批次在
Rooted 与 MemoryDocument 两种 Unit 布局验证了有界 Refine 路径。后续候选 `bb2a3424` 的
生产检查与单根用例文件和 `94175ddd` 逐字节一致；当前双根测试仅把具名右根那项的预期改为
Refine，同根重复移动负例保持不变。不放开一般具名实参；本候选未构建，历史 Unit 证据不算
本候选验收或实际 Project 路由。

**逆序具名实参的词法求值（历史证据，待新树验证）。** 历史修复 `262a2381` 的定向测试
**1/1**，路由日志分别记录两种 Unit 布局中 `nextB()` 和 `nextB(9)` 完成 Refine，共四条。
后续候选 `63cd66a5` 复用该生产文件，仅覆盖普通无后缀位置 Int 字面量；测试保留 B → A
求值、ABI 槽顺序与清理断言，未恢复观察桥。当前候选未运行，不是 Project 路由证据。

每项记负责人、原始源码/选择器、候选 SHA、入口、路由、SSA 和原样行为，按证据分层核销。复用同合同证据，只有相关源码、实际入口或最终合流变化才补定向验证。未运行、失败或取消不能记通过。
