# SPEC-1446：CF-01 外层普通 guard 的互补资源退出

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收本有界 E2/E3 切片时 · **唯一真源**：本实施范围与验收，语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1446` |
| 所属 Phase | Phase 3、4（消费既有 Phase 2 typed facts） |
| 语言规范 | 批准时 Guide v0.100；现行 [Guide v0.101](../../guide/README.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；本窄合同不随新增语言能力自动扩大 |
| 批准依据 | 2026-12-26 用户明确批准该窄内部实施合同；经独立 FE/CG 审阅的精确草案 `63e3b4d8432ae8d515b7fb4a3bb9ce30e7d938c3`；不授权其他形态 |
| 前置 Spec | [SPEC-0943](../../archive/specs/0943-conditional-resource-observation.md)；[SPEC-1408](1408-c1-nullable-lexical-resource.md)（复用既有运输边界，不继承 nullable formal 准入） |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 真实正例现仍被拒绝；需封存原真实证明、机械 Refine、严格正负测试、正式门禁及交付 |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-cli` 定向验收 |
| 语言语义变更 | 否。不修改 Guide、公开语法、ABI、诊断或原普通规则 |

## Goal

使原具名三用户源 Project 的三根非空资源在两层正向 guard 后，按真实路径只释放存活根，保持原 L0131 负控。

## 1. 已有合同和实际缺口

[Guide 10](../../guide/10-ownership-borrowing-drop.md) 已规定可观察资源在实际词法退出按仍存活的声明逆序析构，已移动路径不析构，合流后可能已移动的未来使用仍为 L0131。因此本例无需新增语言语义，但当前 Phase 3/4 交接未完成，用户已批准本页窄内部实现合同。

正例使用 [原 Project probe](../../../crates/lang-cli/tests/project_cli/complementary_resource_project.rs) 的 `guarded_split_sink_caller` 和 `write_split_sink_sources`，不替换源码。三个用户文件中，caller 声明三个同类型有可观察 deinit 的 owning 局部根，两个不同的 sibling 各声明一项直接 Own sink；caller 中：

```kotlin
fun work(enabled: Boolean, takeFirst: Boolean): Unit {
    val first = Guard("first")
    val sentinel = Guard("sentinel")
    val second = Guard("second")
    if (enabled) { if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) } }
    println("join")
    return
}
```

实际 host：`ab95cd21aa428cf597d4fbb710c3028dbc928f3c`，真实 Project SourceId 0、1、2；caller SourceUnit17，first/sentinel/second 分别 S6/S7/S8（编号仅现有证据，不做实现常量）。原具名正例 check/build 不具备执行权限；host diagnostics=[]，内层 e21、外层 e22 均有 ResourceLifetime marker，真实 Move 分别为 call17/arg16→Declaration334、call20/arg19→Declaration335，实际 dispatch=true、argument-completed=true。参数来源分别是 SourceId1 14..29 和 SourceId2 15..30。公开 formed/drop rows 未发布，prepared view=None。

实际 raw FE：`fa633ab8aebf653c29e4fc19c37ba71b0bca6049`，`guarded_complementary_split_sinks_report_actual_raw_owner_joins` 所属原测试（见 `drop_planner/owner_transport/tests/cf_guarded_raw_join.rs`），1/1 diagnostic pass；日志 SHA256 `cf1f0cd55ddeb08fe77bc5cce2a7c73844ecff85932cdea2582fe033f8e9b3eb`。三个根分别在独立真实遍历内观察，**不是**跨遍历拼接的同一 generation/state：

| 根 | 内层实际 merge 前 [true,false] → 后 | 外层实际 merge 前 [enabled,disabled] → 后 | 原始 planner 词法退出 |
| --- | --- | --- | --- |
| first | [None, 原 first] → None | [None, 原 first] → None | 无该根 drop |
| sentinel | [同原 sentinel, 同原 sentinel] → 同原 sentinel | [同原 sentinel, 同原 sentinel] → 同原 sentinel | named sentinel，ControlTransfer e26，origin 162..170 |
| second | [原 second, None] → None | [None, 原 second] → None | 无该根 drop |

两次实际 merge 分别追加内 e21、外 e22 ResourceLifetime；join 处没有 drop；最终 raw marker pair 与真实 sentinel row 存在，但恢复产物 drops=[]/prepared=[]。单根 raw 观察不能证明新 pair 凭据；发布缺失不等于源码未形成资源或运行中已泄漏。未进入 native，不宣称本例已成功。

原因：现有 `partial_resource/sites.rs::sites` 的多列直接候选限定单层显式互补；`partial_resource::observe_if` 对 multiple 需要显式两臂和相应 site；`multi::paired_columns` 可认证内层互补真实 survivor，但现有 receipt 没有此两层外 guard 的关系。普通 `resource.rs::merge_resource_states` 在两处按资源路径差异记录 marker，再取实际交集；外层 enabled post-inner 缺失两根，不能据此断言二者均已消费。`analysis.rs` 对未完整匹配全部 marker 的情况返回 recovery default rows。不可仅扩大 site 的形状匹配、清除 marker 或直接允许该 host。

## 2. 有界形状与认证要求

- 同一非泛型、无 receiver 的 Unit caller，恰好三个独立不可改写且同词法 depth 的具体非空 resource owning locals；各 initializer 实际正常完成，根、名义类型、绑定/声明、来源和现有 generation 均真实。词法顺序由真实声明与 state 排列证明。此次不推广到其他根数、类型混合、局部源 sink 或其他 host 形态。
- 两个彼此独立的普通 Borrow Bool 形参，各为实际 `Name` root reference，真实 outer/inner typed control；外层正向 true 是唯一内层 if，隐式 false；内层正向 true 唯一直接 Own 第一根，false 唯一直接 Own 最后一根。候选限定该 polarity，绝不能依 fixture 名称、硬编码 ID 或猜测类型推导。
- 两个 distinct sibling sink source、target DeclarationId、concrete instance 和参数模式/类型、实际 call/arg/mapping、root place、Move、已进入且 argument-completed、实际 dispatch 与正常继续边均认证。复用 `observe_normal_resource_move` 和现有 complementary proof；实际未发生 Move 的边不据 absent state 补造。不得有 receiver、active root loan、重新绑定、额外 owner、其他 take/borrow/alias/escape、额外控制或提前退出。
- 外层后仅原 intrinsic literal Unit print 和实际裸 return，允许它独立闭合的短 temporary loan/drop，不得涉及三根。认证真实 lexical return point `ControlTransfer(returned)`，不要将 AST 邻接视为真实退出。任一路径可能移动的根后续使用，普通 L0131 优先；不能由 prepared lane 恢复其 source binding。

## 3. 前端 sealed receipt 与发布

建议新窄 sibling variant，暂称 `PreparedGuardedComplementaryResource`。沿现有 `owner_transport/branch.rs` actual traversal 捕获，在 inner actual merge 前**同一次遍历联合认证**两个互补列和原 sentinel rank/generation/source/type；在外层实际 enabled continuations 认证该内层证明的唯一作用域关系及真实出口，disabled actual state 恰保留原三根。从 inner proof 运输 custody，不从 outer after-intersection 的 None 恢复任意 owner。复用已存在 normal Move、same_generation、exit_order 等共享合同；不做语义重算、不改普通 ValueState merge、不增加任意 owner lattice。

sealed 数据应仅包含：caller/canonical type/三根真实 formation、source/generation/origin/rank；outer/inner source-qualified controls、distinct selector/formal identities/polarity、真实 arm ownership edges/continuing exits；两条真实 Move+call target receipt；两个确切的 marker；实际 lexical return 及观察到的唯一 raw sentinel drop（完整 target/point/origin）；实际 normal print 的安全效果、最终清理列顺序。只可在证明实际 `ControlTransfer(returned)` 前后且无另行资源义务/额外 error 后 seal。原 raw sentinel row 既非 conditional carrier 又非合成 drop，保留真实行、身份与排序。在 seal/finalize 中若不能证明前后义务完整则保留原 deferred/recovery，不发布任何该 candidate。

`analysis.rs`、product validation/handoff 只认证准确的两 marker、无其他 deferred/diagnostic、无重复 control、唯一 caller，排除其他 prepared/constant/mixed/when/loop/callback 等互斥 lane。遵守既有 prepared marker 的临时 mask/restore 与 veto 顺序：两 marker 在真实全部条件成立时允许发布已认证 ordinary facts，保存 marker 身份且任何 veto 恢复原 recovery。普通 `validate()` 不得因临时空 marker 而成功；如封装为 existing prepared subtype，应证明原 validator 不会把它当单层或 sequential receipt；不可借旧字段填假控制/退出。真实公开 sentinel row 只消费一次，未发布的 first/second raw drop 不补造为普通 named facts，其最终义务由 sealed columns 持有。SourceMap/Inputs/Names/Typed/Owned 同一 provenance，任一额外 marker、row 或冲突必须失败。若新 subtype 需要扩展现有 view，沿既有 prepared resource 专路提供最小内部能力，不加公开 CLI 或默认旁路。

## 4. Refine 物理运输与实际清理

复用 [C1 已批准双层运输](../../specs/active/1408-c1-nullable-lexical-resource.md) 的实际 predecessor/source/consumed 状态约束与 `partial_resource` 的旧互补列 cleanup；不复用它的 nullable formal/non-null take/隐式词法 AfterStatement 数据。输入仍是三份普通非空 resource。仅用既有内部 nullable owner carrier 和既有 ABI。

- inner 两条实际 continuing exit：每列独立 materialize，已消费边制造该列空 carrier、未消费边将同一原始非空 owner 运输为其 canonical nullable carrier；sentinel 不变。只持有两列 private intermediate，不提前安装为可执行 lexical cleanup；不能由最后一次 branch traversal 的 dead set 代表所有真实前驱。
- outer enabled 实际 exit 持有 inner 同型 intermediate，disabled 真实 exit 仍持有三份原始 owner（两条件列各正常包为同型 nullable carrier）；两实际 exits 合流到同一 final join，按实际 edge 传输两列。实际 CFG entry/exit 可能不同；每级必须完整核对实际 predecessor 集合、极性、类型、根、loan、唯一 custody 与 rank，在突变前验证，拒绝额外 predecessor/错误参量/多次运输。只能一次消耗 intermediate 并安装两个最终 carrier，在正常 return 前验证不存在残留 intermediate/未兑现 final obligation；不得全局覆写外层 disabled 路径仍需的 root slot。
- 从现有 `maybe_finish_partial_resource`／普通 return cleanup 复用 lexical 清理机制。必须先执行 `println("join")`，在实际裸 return 边按原声明逆序兑现 second carrier、真实 sentinel row、first carrier；空 carrier 析构无资源 deinit，不制造重复 named drop，不提前释放、不重复执行真实 sink。两列及 sentinel 的实际身份和唯一消费需独立从 SSA 观察；SSA verifier/LLVM 规则不放宽。禁止重复 wrap 已存在 nullable carrier、错误同型 substitution、额外 ABI flag 或 verifier 豁免。

| enabled | takeFirst | 实际 sink 与其析构 | join 后真实资源 cleanup |
| --- | --- | --- | --- |
| false | false/true | 无调用 | second → sentinel → first |
| true | false | sinkSecond(second)，second 一次 | sentinel → first |
| true | true | sinkFirst(first)，first 一次 | second → sentinel |

## 5. 消费者、host 限制与验收

沿 `orchestrate.rs`、`planned_body.rs`、`refine.rs` authenticated prepared lane 唯一绑定真实 caller instance 与两个 source-qualified sink targets；不靠数量、同名项、额外实例或 unreachable 隐匿 receipt。实际 source instance 只执行正常 default Refine；无 Compatibility/forced route 回退。CLI 复用 `resource_intake.rs` 现有真实 Project complementary user triple，按 actual user SourceId↔SourceUnitId、caller+resource+两个不同 sibling source、callee/parameter 对账；不得允许 standard/dependency source 替代或 Single/Disabled/用户 pair，或未认证额外 user。旧普通与旧 prepared 路线的 host 范围保持不变。

- FE 保留原 raw diagnostic evidence；增加单次联合实际 proof、两 marker exact sealed validation、实际 one sentinel lexical row，正例及 source/symbol/generation/selector polarity/loan/额外 marker 等失败负控；不能仅根据独立观察日志合成 proof。
- CG 实际 verified Program 及 LLVM：原三个文件布局及其注册顺序镜像；实际 Refine、source-qualified FunctionId、两级真实完整 predecessors、移动责任/载体身份、真实 sink direct call、join 前不析构 retained、真实 return 的 second/sentinel/first 顺序。错误同型 root/column substitution、交换真实 branch target、重复/额外 edge/drop、wrong caller/source 均须严格拒绝。原单层三至五根正例与 SPEC-1408 独立回归保持原义。
- Public Project 用现有 `guarded_complementary_split_siblings_keep_both_or_retire_one` 原 probe check/build 并执行同一发布 artifact，四组合 exact stdout（原黄金文本）、exit0、stderr 空、无临时产物；保持原 `...do_not_restore_maybe_moved_roots` 两个根的 L0131 primary source/bytes 与 check/build 无 artifact。未认证 host／引入额外 guard/owner、改写/逃逸或其他 root 形态保持 fail-closed，不能把超出本片的合法形态误宣称为语言非法。
- 串行正式构建与实际测试通过后才更新此条 ledger；上述未验证的候选边界不等于 V1 已实现或 D10 已退役。

## 6. 批准后的边界

按 FE proof → CG materialization → CLI actual Project tests 的依赖执行。独立 sealed subtype 为首选；等价扩展现有 closed variant 必须保持 validator/exclusivity 和原字段含义不变。本次只批准原确切 3 用户源/3 根/2 层 guard；其余形态另有实际证据后再审，不新增语言限制。


### 后续 CF-X02 窄切片证据（独立批准，不改变原 CF-01 范围）

2026-12-27 22:59 SGT 用户另行批准五组窄合同之一 CF-X02。复用本页两级 guard、source-qualified sink/owner、同次 actual planner 与 SSA 义务的基础；仅新增同一 caller 最后一个原始 owning local C（four roots A/P/B/C）、另一 distinct sibling direct-own sink 且 outer false 唯一移交 C，四个生产用户源、两个普通独立 Bool selector，原 sentinel 和 literal output/bare return 保留。内层两条实际路径 C 均保留，外层两真实前驱认证 C 的 Wrap/Null 与原两列，最终逆序 C/B/P/A；普通 named sentinel 从真实 planner row 兑现。既有二列和其他 host/ABI 不扩大。实际用户批准的是这一个窄组合，不是修订 Guide 或任意 CFG 语义。

本地 a5 定向 8/9（真实失败保留）；仅更正严格物理测试的最终 PHI 身份 oracle 的后继 7e，原选择器重跑 1/1（两源注册顺序的真实 SSA/LLVM 与物理 C/B/P/A、变异负控）。同生产源码已有真实四源 Project 同对象 Refine 与原生正负测试证据。见[核销条目](../../../conformance/ownership-contracts/residual-composition-checklist.md)及[完整实际证据账本](../../../conformance/ownership-contracts/coverage-checklist.md#2026-12-28-cf-x02-四源窄切片实际证据)。未推送／未合入；此处仅附实际证据，原 CF-01 §2/§6 的批准范围及其他未批准形态不因此扩张。
