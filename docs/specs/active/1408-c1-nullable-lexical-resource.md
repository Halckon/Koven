# SPEC-1408：C1 可空资源局部条件消费至词法清理

> **性质**：实施合同 · **状态**：approved · **读取时机**：实现和验收 E2/C1 可空资源两层合流凭据与机械 Refine 时 · **唯一真源**：本合同的有界实施范围与验收，语义仍以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1408` |
| 所属 Phase | Phase 3、4（消费既有 Phase 2 typed facts） |
| 语言规范 | 现行 [Guide v0.100](../../guide/README.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |
| 批准依据 | 2026-12-26 04:26 SGT 用户选择「批准窄实施 Spec 并开发（推荐）」；精确 reviewed draft `7b93675bf517693b85a56943129d5d410ab771d7`，经独立 FE 与 CG/SSA/LLVM 审阅后批准，不授权其他形状 |
| 前置 Spec | [SPEC-0943](../../archive/specs/0943-conditional-resource-observation.md)；[SPEC-1376](../../archive/specs/1376-v1-n03-nullable-when-arms.md)（均只授权各自已归档的有界边界） |
| 前置 ADR | [ADR-0017](../../adr/accepted/0017-nullable-handle-ssa-abi.md) |
| 关联 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 有界本地 FE/Refine/CLI 定向实测已通过；待最终固定树的受影响全量验收、真实 Project 同对象路由、适用双宿主验收及交付；不允许仅删 marker 或扩大现有 gate |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-cli`，现有单文件/Project/SSA 验收 |
| 语言语义变更 | 否。不修改 Guide、公开语法、ABI、nullable 表示或新诊断码 |

## Goal

使已符合现有语义的原始 `own R?` 资源函数，在外层直接判空、内层普通 Boolean 条件消费、继续执行一条直线输出后，于真实词法结束正确完成唯一资源清理；两种公开入口按实际身份和清理顺序验收。保持其他条件 owner 形状、诊断、既有 host 规则和程序可观察语义不变。

## 1. 现有规则与确切证据

语义依据：[Guide 10](../../guide/10-ownership-borrowing-drop.md) 的资源词法逆序清理、消费路径不再析构；[ADR-0017](../../adr/accepted/0017-nullable-handle-ssa-abi.md) 的既有 `NullableHandle`、同 owner active view 的 `NullableTake` 和空值无副作用 drop。历史 [SPEC-1376](../../archive/specs/1376-v1-n03-nullable-when-arms.md) 明确将一臂移走带 `deinit` 资源且后续继续的 `ResourceLifetime` 推迟留给 E2/E3；不因 #992 的一般非空臂交付而开启本片。[SPEC-0943](../../archive/specs/0943-conditional-resource-observation.md) 是现有有界条件资源观察/清理基线，不推定它已经认证本片两级可空 carrier。

基线：官方 main `127ac7f784cc437371824f0f7dd882f6d7856c58`（#992），本地实际 `2015a8ed99619f38ba384d55bb0f7aebd128898b`。原源码来自 `conditional_ownership_cli.rs::asymmetric_consumption_beyond_the_null_edge_stays_deferred` 第一条；`R` 有可观察 `deinit`，`eat(own r: R)` 打印 `r.n` 后在其词法范围释放一次。保持原空 `main` 的精确输入及哈希来源，不用新造“相似”正例替代：

```kotlin
class R(val n: Int) { deinit() { println("drop ${this.n}") } }
fun eat(own r: R): Unit { println("${r.n}") }
fun f(own o: R?, c: Boolean): Unit { if (o != null) { if (c) eat(o); println("mid") } }
fun main(): Unit {}
```

两布局真实前端事件（相同 source-qualified 身份；数字只是现有日志，不是硬编码常量）：SourceId 0，root symbol 6，call16 / argument15，inner if17，outer if21。现有 CG 诊断 `original_c1_nested_nullable_partial_move_observes_resource_gate` 实际拒绝落在 inner17，span 163..176，`ResourceLifetime`；raw Value delivery 为 Move、dispatch=true，published drops=[]、prepared=None、普通执行权限缺失，未进入 Refine/native。现有 FE `original_c1_nested_nullable_records_actual_raw_owner_joins` 在 exact2015 实测如下：

| 实际事件 | 连续状态（按实际 true/false 边） | 规划原始清理与 marker |
|---|---|---|
| 内层 Null settle 前及实际 merge 前 | 已消费 `[None]`；保留同一个 root generation `[Some(root)]` | 均无 |
| 内层实际 merge 后 | `[None]`（普通交集丢失保留义务） | `ResourceLifetime` 标记 inner17，未产生根 drop |
| 外层 Null settle 前 | `[None, Some(root)]`；后一项是同原 wrapper | inner marker 仍在 |
| 外层实际 merge 前 | `[None, None]` | 原 null edge `BranchExit(outer21,1)` 对 named root6 的真实 drop，origin 119..120 |
| 外层实际 merge 后、原始 planner 最终 | 根不存在 | 同一个 raw drop 和同一个 inner marker，未发布普通执行权限 |

原始 FE 诊断是单次真实静态遍历、不是运行轨迹，不证明有泄漏、重复析构或当前可执行。外层 intersection 后的 absent 不足以证明内层保留分支已被消费；不得从缺失 root 倒推真实 custody 或从 raw drop 推测运行时 null。现有测试/证据继续保留。

## 2. 窄准入与不变量

- 一个不可改写的 `own` 形参，其已完成具体名义 class 资源类型为 `R?`；`R` 是资源，且既有 nullable handle 可表示。另一个普通 Bool 形参用于真实条件读取。不引入其他 owning 根、receiver、泛型、inout、closure/provider/alias、跨线程、迭代、提前退出或重新绑定。
- 外层唯一真实 `if` 为正向 typed null comparison、同一 root、非空 true、无 else；两边正常可达。非空体恰有两个源码语句：内层直接 Bool 形参条件 `if`（无 else），true 臂仅 `eat(o)` 形式的裸正常直接 Own 调用；随后一条已有 intrinsic literal String `println` 输出。只限制这次实现，不将源码拼写当语义判定。
- 真实 sink 的来源和实例由 typed `UnitCallTarget` 与 call/arg/parameter 映射认证；实参通过 `non_null_use` 将同一 R? root 缩窄至 canonical R，根是 immutable owning place，参数模式 `Value`，类型 R。必须是已实际进入、实参已完成、正常继续、实际 Move delivery 的 call；不靠返回类型或函数名猜测。FE 认证的 Move 是源义务交付，**不是物理 SSA NullableTake**，后者由 emitter 及独立验证证明。
- 同层 actual inner source edge，true 仅移走同一原始代、false 保留该代；外层 false 是 typed null 边且仍持同原 wrapper，并非任意新生成的空 owner。确认 generation、declaration/origin、scope、source unit、actual branch role，不能把 `None` 当 move 凭据。无 active root loan、第二次 take、其他 owner、额外 cleanup、root 后续读取或未认证控制；literal 输出可有它自己闭合的短 Shared loan 与 temporary cleanup，不能误禁其正常行为，更不能允许 loan 指向 root。
- 最终边界为原函数显式 block body 的真实正常词法结束 `AfterStatement(body)`，不是生成 Return expression，也不是 inner/outer branch exit。以真正 `function_block` 正常完成和 `drop_all(AfterStatement(body))` 前后观察认证；拒绝任何非预期 marker、诊断、未封闭 loan 或其他 prepared/ordinary special lane 交叠。原 L0131 等诊断优先，不以本片消除错误。

## 3. 最小前端凭据及发布合同

新窄、sealed 内部 fact（暂称 `PreparedNullableLexicalResource`，命名/布局待评审），保持旧 `PreparedPartialResource` 的真实 returned 与 nonnullable root 假设、`PreparedWhenResource` 的 tagged take 假设不变；不要给现有字段填造出来的 Return/非空类型或混合 OR 解释。可以作为 `prepared_partial_resource.rs` 独立 sibling 类型，不改共享语言层。

仅记录：callable、root、原始 binding/origin/generation 的真实来源、canonical R? 与 R；outer/inner 真实 control、typed null/Bool condition、两边 polarity、实际继续边与同代 custody；sink call/arg/callee/真实交付与输出；真实 lexical body/exit point；唯一 ResourceLifetime marker 和实际 raw null-edge `UnitDropFact` 身份。动态 owner 不需要 runtime flag 或公开 nullable 新表面，也不重放变更后的所有权分析。

- 跨 `drop_planner/owner_transport/branch.rs` 已经实测的真实 branch states 与 `resource.rs` 的 take/merge 建立候选，不从已交集的 ValueState 认证。复用 `partial_resource.rs::observe_normal_resource_move` 的 dispatch/ownership/loan/参数安全检查；它当前要求 root 类型与 sink 参数相同，新增专用窄 nullable proof 必须验证原 root 的 R? 及真实 `non_null_use` 的 R，不能放宽既有通用检查。候选只在原 `item_traversal.rs::FunctionBody::Block` 的 `function_block` 正常返回后、真实 `drop_all(AfterStatement(body))` 前后核对实际清理和闭合条件再 seal；此位置需额外 source-matched lexical witness，不能用 body AST span 代替执行边证据。
- `analysis.rs::finish_analyzed_planner` 只在上述唯一 sealed 条件下识别并替换 **已实际观察的** 外层 false 原 null-edge drop（保留其完整 target/point/value_origin 与 exact row identity、位置及消费记录在凭据中）。以后原 wrapper 沿外层 null edge 正常交付给 final carrier；不能既发布旧 drop 又把同 wrapper 交给 carrier。其他 raw cleanup 完整保持顺序，包括 sink 与 literal output；诊断/额外 row/marker 或 source mismatch 时整个 receipt 不发布，原 deferred/拒绝不变。不得在普通 ValueState 中“恢复”root 以伪造继续可用。
- **marker 不删除**：参照 `CompilationUnitOwnership::new` 中 `covered_when` 的发布方式 (对应 `PreparedWhenResource`)，唯一已覆盖 marker 在 `successful` 且不与任何其他 sealed/special lane 重叠时才临时 mask，以允许真实相关资源事实通过 publication，随后无论该 prepared intake 是否被 veto 都恢复原 marker；`raw_complete`/普通 validated product 必须明确挡住该新 receipt，绝不能把临时空 deferred 当普通成功。严格禁止多 marker、不同 source、同名他人 root、其他 prepared partial/when/loop/callback/rotation 等互斥权威复用同事实；额外检查不许扩大旧路径。正式 product 保留原 marker 及 prepared 事实，prepared 专路才认证；原非执行的 ordinary 仍不得 `validate()` 成功。
- `validation.rs` / `handoff.rs::prepared_resource_refine_view` 校验上述 sealed provenance（实际 SourceMap/Input/Names/Typed/Owned 同源）、marker 数量/身份、suppressed raw drop 的唯一证据、其他 ordinary rows 精确完整、唯一 callable，且旧 route 排他。不能要求在已经替换的公开 drop 表内再次“找到”那一行，然后补造它；该行的原始身份和消耗必须由 seal 保留证明，新授权表不能再包含该行。使用既有 prepared API，若 product/接口不能在现有权限边界内表示这类事实，则停在合同并评审最小 variant；不加用户接口/新的 CLI path。`unit_build.rs` 继续走现有真实 prepared view，任何诊断或 unsupported neighbor 不产生 object。

## 4. 机械 Refine：两次同类型 owner 合流、唯一词法清理

### 4.1 既有机制和不能复用的假设

`build/expression/nullable_argument.rs::take_nullable_owner` 验证并消费原 owner 的实际 active proof，产生原 R? 的 owned R；结束其他属于该 root 的 view、记录实际分支 dead。`build/when/joins.rs::join_views` 结束 predecessor 非公共 view。`build/partial_resource/optional_owner.rs::OwnerPredecessors::materialize` **只能**把非空 inner owner 以 `NullableWrap`/`NullableNull` 合流；本例 retained owner 本已 R?，不得套这个 nonnullable wrap 或构造 R??。保持旧 helper 和现有 `PartialResourceCarrier` 的其他正常行为。

应复用现有同型 CFG owner transport/slot rename（现 RefinedBody `ROp::Alias` 是构图期 identity 运输，不能让它当真实 copy 或允许重复同一 MoveOnly owner）。若在当前 renamer、predecessor slot、SSA verifier 中不能证明同型 MoveOnly 唯一运输，先停在该边界，不增 LLVM 例外、逃避 verifier 或新 runtime flag。不得将源语义验证交给通用 SSA verifier：后者验证 well-formed IR 数据流/ownership/active proof；同型的不同 source owner、错误 call、错误源码条件仍可能构成有效 SSA，因此在 source-aware Refine route/receipt 层独立绑定这些身份，并以负控区分职责。

### 4.2 必须认证的实际 CFG

进入既有 `condition.rs` 的外层真实 `NullableBranch`：非空 true edge 建立原 root 的 active view，null false edge 不拥有该 view。inner 是真实 Bool `Branch`，分别保留实际 selected entry 与实际 continuing exit；若某个 call/take 拆 block，不能假定 entry==exit 或冻结 block ID/顺序。两层 `Goto` predecessor、branch polarity、source context、real completion 应在所有 edge 突变前校验：每层都要核对实际完整 continuing predecessor 集合恰为两条已认证的不同边，不是只挑其中两行；任何额外实际 predecessor、错误同型 source slot 或不一致真实 exit 都须在 mutating edge 之前拒绝。所有路径真实如下：

| 路径 | 内层边处理 | 外层边交付 | 原词法结束 |
|---|---|---|---|
| 外 null（c 任意，内层未执行） | 无内层 CFG 动态执行，原 `R?` 空 wrapper 仍 owned | 原 wrapper 同型运输 | drop carrier，无 `deinit` |
| 外非空、inner false | 原 owner R? 保留，结束离开边不再可用的 view | 原 R? 运输到 inner carrier；`mid` 后该 carrier 同型运输到 outer carrier | 唯一资源 `deinit` 在 `mid` 后 |
| 外非空、inner true | 真 `NullableTake` 原 owner + 原 active view → R，真 sink direct own delivery；consumed 边新 `NullableNull(R?)` | null 运输到 inner carrier；`mid` 后运输到 outer carrier | carrier null drop 无 `deinit`；sink 早已释放一次 |

具体约束：内层 consumes/retains 的两个已认证 Goto edge 交付同一 canonical R? `EntityType::Value`，必要时新窄同型 `OwnedPredecessors` helper 只负责验证实际 typed predecessor、同模块一致类型、distinct exits/distinct join、单一合法 source/edge 后把 slot 交给现有 renaming；其一 `NullableNull`，另一保留 original R? 的所有权转移，禁止 wrap、重复 owner 或借用逃逸。其后不可再使用源绑定的 non-null view；**不能全局删除/重绑原 source root**，外层 false edge 仍需原 wrapper，采用分支局部 custody/slot/loan/dead 状态。inner carrier 仅存于私有中间阶段，不安装为可清理的 `PartialResourceCarrier`。外层两个 actual exits 收此 intermediate 和原 null wrapper（都 R?），再一次普通同型 transport 至 outer join；仅在第二级完整合流成功后消耗中间阶段、安装唯一最终 `PartialResourceCarrier`。最终 carrier 精确绑定真正 lexical hook/body `AfterStatement(body)`，只在 outer join 之后的此 hook 消费一次；在其正常隐式 Unit Return 之前必须独立验证 intermediate 已空、final carrier 已空且唯一 consumed 状态恰好一次，ordinary peers（本片无其他资源根）与 literal output 的原短借用/drop 仍按已有 contract 执行。inner/outer 阶段、最终 `consumed` 及禁止重复 materialization 要有唯一状态机，复用现有 `PartialResourceCarrier` / `maybe_finish_partial_resource` 清理时机，而不是人为生成 Return/drop 或静默删除旧 row。禁止带同源 root 的 live view 到最终 join/drop，不可误以最后遍历的 branch dead 集合代表所有 predecessor。

### 4.3 Route / consumer / entry

`unit_lower/orchestrate.rs::{EitherCallerSet, lower_prepared_resource_unit, consumers}`、`planned_body.rs` 将 authenticated callable 唯一绑定到一个真实 planned concrete instance（原空 main 即使不调 f，现有 prepared when 的 reachable root 补充原则亦应保证 f 被实际 lowering，仅原 entry 启动；test entry 不丢失 receipt）。实际 consumer identity 集合与预期 receipt 一一对应；禁止只看数量或同名 item/不同 source 充数。`refine.rs::Inputs` 增新 private sealed variant，family/preflight 必须使用该真实凭据，检查其他 specialization/receipts 排他；不能强制 route、回退 Compatibility 或改默认普通 gate。普通 callee/cleanup 仍走现有合法路径。

CLI host 边界为 `lang-cli/src/unit_build/resource_intake.rs::ResourceIntake::allows`，新 sealed subtype 必须显式按相同真实用户 `SourceId`↔`SourceUnitId` 关系核验，原 `f` 所含 source、canonical resource R 的实际名义声明及已解析 sink 的实际声明均属于同一确切用户 source，不能取同名或其他单元代替。Project 仅允许真实 `users = [exact user]`，拒绝 triple-special 和其他 prepared/receipt lane；Single 也独立执行新 subtype 这一约束，不能继承既有较宽 `allows` 规则直接放行；Disabled 始终拒绝。保持所有旧 receipt 的 Single/Project/Disabled 及原特例边界不变，不增加公开入口。对正例公开 CLI 沿现有 prepared gate、完整 Unit→Refine→SSA verifier→LLVM，`check` 与 build/run 的权限一致，不能因 `main` 未调用而隐匿原 deferred。独立 lower consumer 报错必须真实传出。

## 5. 方案比较与阶段停点

| 方案 | 判断 |
|---|---|
| 内层 false 分支先析构 | 不可用；保留资源应在 `mid` 后的词法结束，而非合流前释放。 |
| 给 retained R? 再做 `NullableWrap` / 伪造非空值或 Return | 不可用；双层 nullable 或虚构所有权/控制边，违反现有 ABI 与凭据。 |
| 保持 raw null-edge drop，再新造 null carrier | 空值或可无外部副作用，但制造额外 wrapper obligation、复杂消费账本；本片优先保留原 wrapper，不选择。 |
| 一般化任意多根/多层 CFG 条件 owner lattice | 长期可统一，但无当前实现/验收证据支持，不在本片。 |
| 复用原 carrier 协议，sealed 原 nullable root 的两级同型合流 | 推荐，前提是实际同型 MoveOnly CFG transport、原 lexical hook 与唯一 source-aware consumer 均可认证；任一点不成立则保留原拒绝，回到审查。 |

按批准的范围拆两个独立 donor：FE 先交 sealed fact、真实 raw 边和 lexical finish 证据（无 CG 授权旁路）；CG 在同一合同接口及真实 SEAL 上交 source-aware 两级 transport；主 agent 合流、一次串行构建/验证。不得将任一 donor 的局部成功当端到端通过。本 Spec 已获批准；两端必须各自保留上述 fail-closed 边界，不允许独立实现扩展范围。本地有界实现和定向验收已完成（见 §7）；正式交付及其余全量验收未完成。任何超出该窄片的需要另行评审。

## 6. 验收合同（实际定向结果见 §7）

| 层 | 正例 | 保留/新增反例 |
|---|---|---|
| FE actual trace 与 sealed view | 复用原始 C1 fixture/两个布局与现有 raw probe，加入真正 lexical `drop_all` witness；匹配真实 same generation、null proof、Move normal call/arg、scope、marker 与被替换 raw null row；原始 raw观察不消失而明确认证这些事实。正式 ordinary 仍 deferred，prepared view 严格可用、唯一来源/consumer，marker restored，包括 veto 后仍拒绝。 | wrong source/root/arg/typed instance、同代不成立、反 polarity、重复 marker/row、额外 owner/loan、后续 root 读取/重新赋值/未知 tail/提前退出、cross-lane/callable 冲突；全部不发 sealed authority，保留 L0131/无 object。真实原 compound `if(o!=null&&c)` 与 else `var` 重写两条保持明确 deferred，不擅改。 |
| CG actual route + SSA/LLVM | 原空 main fixture 及真实 source-qualified f（两布局）实际 unique prepared→Refine；两个真实 joins 的 distinct predecessors、原 view/owner `NullableTake`、实际 R sink、保留 R? 沿 inner/outer 的同型交付及 null wrapper identity、无多余 owner/loan、唯一真实 lexical Drop；完成 verify_program/LLVM。 | 在 source-aware proof 层拒绝错误 root/view/call/同型 owner 替换/条件 polarity/inner-outer slot 身份/非实际 predecessor; 通用 SSA verifier 另拒绝 malformed block args、同 owner 重复消费/drop、loan 未结束/错误 NullableTake 等实际结构不合法；不要求通用 verifier 拒绝 source 信息无法区分却结构合法的替代 SSA。不要替换真实失败为通过的空诊断。 |
| 公开 native 两入口 | 只替换原空 main 为 `f(null,false); f(R(1),false); f(R(2),true)`，精确 stdout `mid\ndrop 1\n2\ndrop 2\nmid\n`；null 无输出，retain 在 mid 后 drop，consume sink 中 drop 后 mid；exit0、空 stderr，可将 null/true 追加同一测试，不多开重复验证。 | inner true `eat(o)` 后再读 `o.n` 明确 L0131，两入口拒绝无 executable；原另外两个 deferred 保持原诊断与不生成 executable。不扩大已有 Guide、Socket、任意 CFG、循环/回调/多根。 |
| 合流 gates | 一次串行定向 FE/CG/CLI，workspace check、strict Clippy、受影响旧两根资源控制、#992 nullable_when_arm 四原生与普通/canonical census；所有结果按确切树归属。 | 不把旧 ordinary/canonical zero Compatibility census 当本项不存在（该合法源先被拒绝）；不重复旧历史、不纳入 Socket FD、不宣称全局 D10/E2/E3 退役。 |

§1 为批准前的历史拒绝，不能覆盖 §7 的真实本地结果。独立前端与 SSA/LLVM 审查已确认本实施范围；当前内部凭据为 `PreparedNullableLexicalResource`，不改变既有公开语言表面。


## 7. 分工及实施验收账本

- [x] FE：同源真实候选、两层边与 lexical finish witness，封闭且排他的 prepared receipt，原 marker restored 和原 null-edge row 精确替换；保持普通 gate、L0131 与其他拒绝不变。
- [x] CG：按 sealed 身份唯一实际 consumer、完整 actual predecessors、两级同型 CFG owner transport 和唯一 lexical cleanup；严格源身份与 SSA/LLVM 反例，原未调用 `f` 的空 main 实际 lowering。
- [x] CLI host：同源 Single、唯一实际用户 Project 的准入与 Disabled/跨源/triple-special 拒绝；保留所有旧 receipt scopes。
- [x] CLI 原样：两个入口实际 `check`/build/run，stdout 与空 stderr、退出码、没有遗留产物；只晋级原三组中的第一形状，另外两条原 deferred 和独立 nested L0131 check/build 无 executable 仍成立。
- [ ] 合流：已完成定向 13 组分树验收（下列证据）；其余受影响全量普查、最终固定树格式/行数/文档门禁、remote CI 与最终合入另记，不重复历史计数。
- [ ] 验收账本、实现事实与清单按确切 tree/实际 log 更新；正式 done/归档、库存和依赖图迁移必须待真实验收及主 agent 确认，不据批准或局部 test 宣称完成。

### 2026-12-26 · 实际本地实施与定向验收

官方 main 仍为 `127ac7f784cc437371824f0f7dd882f6d7856c58`（#992）。本地合流 `cc213bc41cff8c4c595cc252030d82a6c6c66bb9` 的初次 workspace check 因 SPEC-1379 测试实参类型失败；修复该测试及 FE 公共 getter 文档后，确切候选 `9ce3f7601994905bc0c37221454927e00a7e89a2`（tree `c663fa0756e5073f2d67a326d057f81912435d7b`）实际 **12/13 EXIT 0**：workspace all-target check、三 crate strict Clippy、CG 原样/拒绝/既有 scoped gate、CLI host/CF4/CF5、公开 C1 正负两项及 SPEC-1379 两项 native 回归。唯一失败为 FE 重复移动负例误把 Int 直接传给 String println，实际 L0084 span188..191；该轮首布局原样 receipt 已成功，不能把整个 FE 项记为通过。

确切后继 `fe13d5931232e684a595462f6f625ba61e7fa244`（tree `3770d40124476a2795422bca9b6c636da98179fa`）只修改负例 `println(o.n)` 为与公开 CLI 一致的 `println("${o.n}")`，不改生产代码、原正例或 L0131 断言；实际仅重跑此前失败 FE 项，**1/1 EXIT 0**，两布局各七条真实 raw 事件、sealed receipt、原 marker restored、raw null-edge row 精确替换、反例及普通 validate 拒绝均通过。12 个未受影响的组仍归前树实际证据，合计定向 13 组核销，不称后树全量重跑。

CG 原样两布局实测相同确切源 inner marker span163..176；实际唯一 f 为 F2，内层 B5/V5、外层 B6/V6，同型 carrier；sink i1、literal output i8、lexical Drop i11，真实 source-aware Refine、SSA 和 LLVM 验证均通过，ordinary 仍 deferred。数字 ID 只为本次追溯。原空 main 真实源码 SHA-256 `407ba98920e6e9585f8aa5eb0b185a56790d67b027590a1182a069ad07d9caa8`，四路径 native 源码 SHA-256 `dfb4585e1112815d88a6c5152644dfd9a17f41e11a04a30e9737be7cfb074797`，在 fe13 后均未变动。CLI 真实 single/Project 正例 check/build/执行四条输入（null false/true、retain、consume）准确 stdout `mid\ndrop 1\n2\ndrop 2\nmid\n`、exit0、stderr 空，两个原邻例仍 deferred；独立 L0131 两入口 check/build 不生成 executable。CF4/5 旧 host 回归及两个 SPEC-1379 合侧/负侧 native 控制同轮通过。

可核验原日志 SHA-256（前树）：CG 原样 `4dc200dc9545290c44e58cc440830331cfcd8a3acbe5d766a92417e29b0d2f04`，CG 结构负控 `c69a84204e793ef6510c14b4ccdc0bb852c4574989ba0f7ca6980234262c63e5`，CLI host `8332c61749abbebcb0687957772dc02f0c7522abb6e4bb0c412ecf55cb59596f`，公开原样 `73031da3f349cb366c59e179cccf60796a2a2fc3286673f692d464465cd24310`，公开 L0131 `5810b9b05a9f32f904c8e78a12c166b91840b58ea5a2bec0862c0e29af08d34d`；前树失败 FE `471f2cdd81810cc02da626e7bcad18bbec3660dc55680667d5d1b3a2d8f46cf2`；后树实测 FE `81a13234cbe9ae8d1bbb1f602207000a3983e0f0ef9b78afee691c84a571755d`，日志清单 SHA-256 `6c3148cbd58497dd52fb131d5eb8915a5acc6c8ff69453e36c2dc4aa25e83b66`。

该 Spec 保持 approved、active（原用户授权未变），不是 released/done/归档，不启用新 Guide。以上只核销本有界 C1，不外推任意多层/跨源合流、逃逸或动态 owner；后续另做真实 Project 同一对象 route + 输出的 13 冻结程序普查（当前仍未知），不由普通/标准库 canonical 图推定。当前未创建新 PR、未合入 main、未完成本候选双宿主发布。D10/SPEC-0341 不随之关闭。表面语法门禁 N/A（无语法变化）；不纳入 Socket FD。所有后续提交以本 Spec 为界。
