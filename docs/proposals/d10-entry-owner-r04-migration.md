# D10-R04：入口纯内存 owner 清理与直接返回的窄迁移边界

> **性质**：非规范工程候选 · **状态**：未启用，已批准窄内部实现，本地候选待实际验收 · **读取时机**：D10-R04 两组既有合法 Compatibility 消费者回收时 · **唯一真源**：本候选仅描述拟准入证明，现行行为以 [SPEC-0341](../specs/active/0341-shared-lowering-core.md)、[Guide 10](../guide/10-ownership-borrowing-drop.md#asap-析构) 与 [D10 核销账本](../architecture/unit-retirement-d10-checklist.md) 为准

## 1. 实测锚点、非目标与工程定位

基于 main `5fb316e3d810f155a04054ea477a67159670fd36` 的独立 D10 树 `5ed7e832dd87747ef0102d6e7180cd4530ce09db`，
R01/R02 的已验账本在 `53e822dc7db308ed7d96eab0ee3a02a36131c2c8`。父树 `bfb343610b5a0e6b48643dc9540a41b9ee06cfd6` 已含 R03 生产改动，本 R04 增量不修改 R03。
R04 的真正迁移前证据仍是账本 §6 的固定 `ca048fc76d9c5603070f72210c431bf09dff22cd`，
四个 R04 定向选择器真实通过（两个 Codegen 双布局物理证据、两个 Project 原证据），
两个合法 Project 的实际 route 分别为 2 Compatibility 与 1 Compatibility + 1 Refine。
这证明原样有合法回退，不证明迁移通过。本轮不重跑旧路由；获准为下列窄条件准备本地 production family，仍待实际验收，不修改 Guide/ABI/Spec 编号。

| 原样 | 原独立函数输入身份 | 现有 family 的限制 |
|---|---|---|
| N：三个 owning Node 形参，返回其中一个 | 76 B，SHA-256 `b58df5aa97931f9ab9fe4c0abd2a9e5b116ff8e83c66886fcba1ce0c0bf22173` | [direct_owned_parameter_identity](../../crates/lang-codegen/src/ssa/refine/subset/scalar_text/signature_routes.rs) 只接受一个 owner identity，或另有恰一个 distinct entry owner 的两参数 concrete class |
| S：own unused String 与 Borrow text String，返回拼接 | 60 B，SHA-256 `41f08f1e69ae0583c74bf45788ef96bc25efda902a516af12c75ff8c65bfbc84` | [closed_string_binary_return](../../crates/lang-codegen/src/ssa/refine/subset/scalar_text/receiver_routes.rs) 要求每个 formal 参与 binary；单独解除该条件仍会误拒绝 RHS literal 的实际 Temporary retirement |

```koven
class Node {}
fun f(own a: Node, own b: Node, own value: Node): Node = value
```

```koven
fun f(own unused: String, text: String): String = text + "x"
```

原样由 [r04_source](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/r04_source.rs) 从历史测试原文字节提取；
保留原 literal、函数名、参数顺序、正文与既有 derived Project driver，不用另造近似程序替代。
Guide 已规定纯内存未用 owner 的 ASAP、owned-value move 和 incoming Borrow 不由 callee 释放。
现有 FE [item_traversal](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/item_traversal.rs)
从真实 live-in 得到未用 owning 参数，并按源绑定逆序发布 FunctionEntry drop。
[string_binary](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string.rs) 已在双方操作数求值并读取后发布
AfterBinaryOperands 清理；此前独立 R04 Codegen 物理证据已经实际核对 entry facts 与 emitted SSA。
遗留 [builder_input](../../crates/lang-codegen/src/ssa/refine/build/builder_input.rs) 普通绑定后进入 FunctionEntry，
[drop_emission](../../crates/lang-codegen/src/ssa/refine/build/drop_emission.rs) 消费实际有序 drop 行；
[expression](../../crates/lang-codegen/src/ssa/refine/build/expression.rs) 的既有 StringConcat 后正常消费 AfterBinaryOperands。
这里只缺精确 family nomination 合同，暂无依据改 FE liveness、真实发射、ABI 或 verifier。

## 2. 共有的入口 owner 凭据（待实现）

建议从原 `unique_owned_entry_drop` 提炼一个**仅证明、不生成/重排 fact** 的 indexed exact proof，供 N/S 两窄 family 复用。
不把普通单入口或旧泛型 identity 路径无条件推广：

1. 使用真实 ordinary planned function 的 source token/target、实际 SourceUnitId/SourceId、无 nominal owner 的声明，
   验证 `source_function_item` 精确 root、item、name 与 body，参数 AST marker、已检查 callable signature、
   UnitSymbolId、类型、ParameterMode::Value、OwnershipBindingKind::Owned 一致；不得有 receiver、extension、StaticSelf、
   泛型/substitutions、Borrow/carrier result、capture 环境或其他类型/shape 授权。
2. 只核销各 family 明确列出的 unused pure MoveOnly formal，要求 `RefineDropIndex::emission_rows(FunctionEntry(actual UnitItemId))`
   的实际所有行与预期未用集合一一对应。每行必须是该 point、Named(actual symbol)、value_origin 等于实际 marker、
   非 conditional；数量精确、绑定彼此不同、无遗漏/重复/额外、不能是被返回/读取的 formal。
3. 源码资格以真实 typed facts、实际 source-qualified references 和既有 Checker 为准。
   在接受形状的实际完整 function span 用共享 scoped drop/conditional index 封闭其余清理事件，不能依赖名字、裸索引或相同类型代替来源。
   不允许对整个 Unit 每个候选重新扫描全表。正常生产须有真实 drop index；缺事实不得制造默认点或默认 drop。
4. 保留原 ordinary emitter 按**实际发布行顺序**逐个发射，而不是为过测试排序或从 AST 推导 drop 时序。
   独立物理 oracle 同时核真实 formal、FE row source/order 与 SSA 实际 Entry 参数及 Drop order。
   N 的原源码 `a,b,value` 中参数源顺序确定 unused 的发布应为 b、a；generic emitter 必须原样消费该已发布顺序。
   不把这个局部例子扩展成任意未用 owner 的跨边、资源词法、异常或析构顺序新规则。

## 3. N：双 independent entry drop、return identity

候选只覆盖普通非泛型表达式函数，恰三个 distinct Value/Owned formal，三个实际类型均为
同一 concrete、非泛型、nonresource MoveOnly class（现有 closed_nonresource_class，不能是含资源的类型）。
返回 owned 同一 nominal，唯一 body 为真实 typed Place 的 Name，引向其中**一个实际 owning formal**
（首片仅原参数顺序中第三个 formal，不由名字决定）。其余两个均由 §2 的独立真实 FunctionEntry
fact 核销；整个函数除这两行外无其他 drop/conditional fact 或局部 loan/end。
既有 direct-owned transfer emitter 与通常 signature/body/drop 检查不变。严格 verifier + SSA physical test
应见实际三个不同 Entry owning parameter、真实两 Drop（与 FE 发布顺序同一）、直接返回剩余真实参数，
不得在 return 前释放、clone 或重建该参数。

负控计划：返回非第三个 formal 不由本首片放行；缺任一 entry row、相同 root 重复、把返回 root 填入 row、外源同名/同类型 root、正确 root 配错 marker、
错 point/conditional 或额外 scoped drop、物理两 Drop 倒序/交换任一为返回 root，均拒绝该凭据或物理 oracle。
合法相邻形状（有可观察 deinit/递归包含资源、泛型、非直接 Name、其它 arity）不由本 family 放行；
若已被其他正规 family 支持，不把全局 Compatibility 当唯一负控。

## 4. S：独立 unused owned String + Shared left + literal right

候选只覆盖普通非泛型表达式函数，精确 [Value/Owned builtin String，Borrow/Shared builtin String]，
结果 owned builtin String，真实 Binary Add：left 是 source-qualified 实际 Shared formal 的 Name，
right 是精确 String literal（无 interpolation、无 grouped/调用/所有权原语/其它 producer）。
三个实际 typed expression 均 String、正常完成，左不是 owned unused，unused 不在任何实际 body reference 中。
§2 只接受第一个 formal 的 Entry drop；再精确核 binary 的 AfterBinaryOperands 只有一行
Temporary(actual RHS UnitExpressionId)，value_origin 必须是 RHS literal 实际 span，nonconditional；
封闭 function 内 scoped drops 为这两个真实行且无 conditional 或其他 local loan/end。
借自调用者的 Shared String 不产生 local BorrowEnd 或 Drop；结果不是旧入参，使用既有 StringConcat emitter
取得鲜活 owner，再释放 RHS literal；不全局放宽旧 all-participate binary 名单或改变其他已迁移 family。

负控计划：误把 unused 当 left/让 unused 被读、把 left 改成 owning/inout 或 unrelated symbol、
反向 literal+text（本首片不覆盖）、interpolation/nested call/非 String、
错误 RHS source/expression/span、同型但错误 origin、缺失或重复 literal row、在 concat 前释放 RHS、
给 Borrow text 生成任何 local end/drop、把 result/drop owner 混同、颠倒 entry→literal→concat→literal-drop 顺序，
均拒绝窄凭据或真实物理 oracle。其他独立合法形状已有的正常 route 与语言诊断保持不变。

## 5. 验收执行与不可宣称项

- 先核实际旧行再迁移，仅复用新树上已有的 [r04_entry_cleanup](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/r04_entry_cleanup.rs)
  两个原样双布局 selector（原 route 断言从历史 Compatibility 改为目标真实 Refine，保留每项 source & physical checks）。
  若需要负向 mutation，在 test-only 的实际证据投影或已验证 SSA 克隆注入，与 production row/SSA 保持独立身份；
  不为 Codegen 测试开放可伪造 FE fact 的 constructor，不把测试 oracle 作为生产来源。
- 保留 [entry_owner_neighbor](../../crates/lang-cli/src/frozen_project_routes/entry_owner_neighbor.rs)
  两个源真实 Project selector 的 exact 原始函数与 derived driver，真实同已验证对象身份、source/target/actual DirectCall、
  stdout `kept\n`（5 B）与 `basex\nbase\n`（11 B），真实 target route Refine，完整 emitted inventory；
  单独记录 main 的实际 route，不根据 f 或 stdout 推定 main 已迁移。N 的返回对象 identity 仍由物理 oracle 独立证实。
- 单 Mac slot 串行，两 Codegen + 两 feature-gated Project 精确新增验收；旧 ca048 证据不重跑。
  仅真实当前候选通过才更新 R04 账本；任何意外 first-gate/SSA/LLVM/native failure 先定位，不回退到放宽准入。
  R01/R02/R03 与其它 D10 余项、正式 CI 仍独立；本候选不是默认生产改动，不宣称 D10/Compatibility 退役完成。
