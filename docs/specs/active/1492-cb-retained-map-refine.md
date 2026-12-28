# SPEC-1492：CB-01/CB-02 预绑定 Map 回调的有界 Refine 消费

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收预绑定 Map 回调的 Refine 接入时 · **唯一真源**：本实施范围与验收，语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1492` |
| 所属 Phase | Phase 4（消费既有 Phase 2/3 已认证产物） |
| 语言规范 | [Guide v0.101](../../guide/README.md)、[Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改变现有规则 |
| 批准依据 | 2026-12-27 20:21 SGT 用户明确批准单独的 CB 窄 Refine 后续实施，不授权扩大语义、ABI 或合入本地主批 |
| 前置 Spec | [SPEC-1448](1448-cb-retained-map-choice.md)（普通 Unit FE 窄凭据须先实际成立）；[SPEC-0288](../../archive/specs/0288-map-native-execution.md)（既有同步 Map callback） |
| 前置 ADR | [ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) |
| 阻塞项 | 具体 Unit 实例规划、Refine 机械消费、物理身份/清理、正负原生和实际 Project 路由均待实现与验收；前置交付与本合同交付分别验收 |
| 影响范围 | lang-codegen、lang-cli 定向验收；复用既有 normal Unit FE receipt，不扩张 FE 准入 |
| 语言语义变更 | 否；不改 Guide、公开语法、诊断、ABI、SSA opcode 或 runtime |

## Goal

只将已经取得真实普通 Unit 凭据的两个预形成 Borrow 回调一次选择、同一 Map 三次同步 `withValue`
组合机械迁入 Refine。两个 concrete holder 保持各自身份与清理，不构造统一 owning closure 或新增一般逃逸语义。

## 1. 事实与前置边界

- [SPEC-1448](1448-cb-retained-map-choice.md) §3.1 的 ordinary Unit FE-only publication 已在本地主批
  `ad89acf31ef52e40634017d75f436c290e3332c6` 实测：正常产品 original/rename/reverse 两布局共六正例，
  unsupported 及 missing/ambiguous rows 等负控；两条定向 publication test 通过。详见
  [验收账本](../../../conformance/ownership-contracts/coverage-checklist.md)（主批后继本地 `698b3cc1` 尚未正式交付）。
  真实 `retained_map_choice`、`retained_map_choice_at` 的 sealed receipt 仅供阅读，当前不选物理表示、路由或 ABI；
  实际 selected binding 没有 joined owner token，不能推造。历史失败与既有证据仍留 SPEC-1448，不视为本合同通过。
- 复用 [SPEC-1448](1448-cb-retained-map-choice.md) §3.2 已批准的有界方向、既有 concrete closure formation 与
  Borrow MapWithValue 机制、原 [native fixture](../../../crates/lang-cli/tests/native_cli/runtime_constructor.rs) 和
  [CG physical oracle](../../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/cb_prebound_map/physical.rs)。
  本地独立 test-only donor `da8055f43a432de24cd4543b21f8d267996120cf` 已静审，尚未实测，
  有 source-qualified formation/thunk、反向选择、错误 thunk/capture/result branch 等负控；不得把忽略测试视作验收。

## 2. 唯一实施范围

- 只接受 SPEC-1448 的两个预形成 immutable holder、各自捕获 distinct Owned String 形参的一条 Shared loan、
  同 ordinary callable 的 Borrow Boolean 形参一次 If 选择。无存储、返回、逃逸、move closure、重新形成、重赋值、
  多捕获、别名拓广、其他 receiver 或循环；不新增 arbitrary CFG、callback ABI、SSA opcode、runtime 或 Guide 规则。
- Unit plan 仅消费 normal Unit 已验证 receipt。一次索引认证实际 source unit、caller/scope、ordered statements、
  selector/split、true/false holder/formation/capture root 和真实 typed signature、receiver/key/action call descriptor、
  result/guard/print、root/tail 路径；三处必须唯一同一 Borrow Map<Int,String> root，action 是同一 selected Name operand。
  所有实际 checked receiver/key/action 及其 ordered registered/removed rows 必须 identity 一致；前两次 selected 不 Drop，
  opposite holder BranchEntry、final selected Drop、两 backing root tail Drop 均保持实际 row/ordinal。缺失、重复、错源、
  拒绝/延迟、错根或不匹配均停在原门禁；不得从 span、空 pending、类型相同或名称推造事实。
- Refine 一次求值真实 selector，保留实际 polarity，每条分支保持自己的 concrete holder；只清理实际未选 holder。
  复用已存在的 concrete formation/thunk 与普通 `MapWithValue`，按原序三次查找、同步命中一次/missing 不调用，
  各次 Boolean 结果和对应原只读输出保持一致。每次实际 receiver/key/action 短借用按原凭据退役；不结束 incoming root
  loan、不提前释放捕获根或 selected。在实际最终 selected Drop 终止该 holder 和其捕获 loan，再沿真实两个 predecessor
  合流非 callable 状态进入公共尾部；保持两根真读及真实尾部清理，不合流异构 owner。
  仅允许该有界复制（两分支、三调用），一次 Unit 索引，不逐调用扫描全 Unit 或借任意递归展开放大编译复杂度。
- SSA/LLVM 必须独立核实 plan 与实际物理 source/CFG/loan/cleanup，不能只因有 receipt 即授予其他 ABI/route。
  无新 verifier 豁免；现有 ABI/runtime/opcodes 保持，现有已支持 inline/retained/direct callback 路径及负控不变。

## 3. 验收（全部待本合同实测）

1. FE normal receipt 的原六正例、unsupported/missing/conflict 负控继续成立，L0135 两捕获根提前移走、Map 访问冲突、
   L0137 捕获逃逸保留；不获得新 shape receipt。原先 FE-only 通过不证明 native 成功。
2. 在 MemoryDocument/Rooted 两布局对 original/rename/reverse 实测普通 Refine、SSA/LLVM verifier 完成。三个 authored
   source sites，各自对应 true/false branch 的真实 MapWithValue（六物理操作）；核实际 selector 极性、thunk Origin::Source
   formation、同一 branch concrete holder 的真实捕获 operand/slot、key、loan、result conditional/print、opposite/selected
   Drop 与公共尾部，拒绝交换 thunk、错误同类型 capture、交换第一处实际 result branch 以及错源/缺失/重排/重复 end/drop。
   负控必须实测 oracle 或 verifier 拒绝，不虚报为普通源码错误或将 oracle 误报为 verifier 修复。
3. 两公开 Single/Project 入口 check/build/run 原始程序及仅交换 arms 的真实反向对照。原输出按 SPEC-1448 §4；
   反向精确 stdout 为 `right\nfirst\nhit\nmiss\nright\nthird\nlast\nleft\nright\nleft\nfirst\nhit\nmiss\nleft\nthird\nlast\nleft\nright\n`。
   均 exit 0、stderr 空、missing 无调用、两根尾读顺序不变；Project 用真实同一对象送链路观察，必须验证实际 emitted route
   不含 Compatibility 或未分类，不能仅 stdout 推断 Refine。保持实际身份来源、禁止强制测试路由冒充普通入口。
4. 只有上述各层正负、格式/行数/依赖、受影响 Clippy/workspace、普通 CLI build 和实际交付所需门禁真实通过后，才记录
   成功并取消本合同正向临时 ignore。历史/实际分账，不计算重复或未运行用例；保持 SPEC-0341 其余消费者未核销状态。

本合同已批准，不是新语言启用；尚未实现或验收，且与前置主批分开交付。
