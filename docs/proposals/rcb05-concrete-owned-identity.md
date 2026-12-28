# RCB-05：具体 owned 闭包的泛型恒等移交与返回（窄实施合同）

> **性质**：非规范实施候选 · **状态**：未启用（非规范 proposal；本地窄生产接入与 E2/RCB05 合流定向及构建门禁已验收，待最终合批） · **读取时机**：RCB-05 窄合同开发与复审 · **唯一真源**：本 proposal 正文

> 范围经 Fei ck 2026-12-28 裁决批准。现有 Guide 不变；新 Spec 编号待统一登记。
> 当前状态：仅本合同内的实际普通入口已通过 macOS 定向验证；尚未交付 main。最终统一交付树门禁待补，非全局 ABI 支持。

## 1. 依据与现状

[ADR-0034 §4](../adr/accepted/0034-refine-closures-and-callable-views.md) 的具体实例化路径，
不是 §4.1 的非逃逸 scoped owning descriptor 例外。
[ADR-0009](../adr/accepted/0009-concrete-closure-internal-abi.md) 规定的具体闭包实体仍是内部
ABI；不可借本合同扩大擦除表示或引入新的 public Callable ABI。

实际 15b0ccd7 基线：原生入口中显式类型实参和已标注局部两正例，
单文件与 Project 的 check 成功，build 均因 UnsupportedNode 失败；
裸 lambda 推断 L0140 拒绝对照通过。彼时 native 正例仍是 ignored 待实施门禁，
不能以 check 成功或 plan nomination 表示功能已支持。

## 2. 准入边界

普通同源顶层无 receiver、一个无 bound 类型参数、一个 own 参数，
函数体唯一返回该形参本身（表达式体或唯一 return 的 block）。
不允许额外主体行为或间接/重载未解析调用。具体类型仅为 move () -> Int，
调用具有唯一已解析静态目标，参数与返回替换成同一具体类型。
实参为显式类型实参下的直接 move lambda，或具名 val 显式标注具体类型后的
直接 Move delivery；只允许一个实际 owned/move 资源捕获，无借用、无第二个根。
结果由唯一具名 val 接收，两次只读调用，随后唯一实际最终清理；所有 identity 使用
真实 SourceUnitId、AST、typed 参数/返回及 ordinary validated ownership facts。
仅同类型、同布局或字符串名称不足以证明来源。裸 lambda 推断仍应报 L0140。

拒绝其他 generic 模板、借用/投影根、来源冲突、非唯一 owner、存储/逃逸的 scoped
descriptor、erased ABI。未证明路径仍保留原拒绝，不引入新的 fallback 许可。
不得将 scoped descriptor 拷贝或返回当作 concrete closure。

## 3. 分阶段实现及独立验收（实施计划及不变约束）

1. 源认证：实际 generic formal→return name，唯一来源的 capture/delivery，
   holder 与两次 actual call 的来源，唯一 drop 记录；按 Unit 建立共享索引，
   不按每个调用重复全图扫描。原型只复验实际 source facts，尚不发布生产凭据。
2. 冻结实际来源：专用实例 route 记录 call/operand/formation/target/formal/return/
   holder 和 cleanup identity，绑定同一个 CallableToken；不重用 scoped worker
   或仅放宽 specialize_call 的 non-Borrow 拒绝。每个 actual route 与具体类型
   替换须一致，异源、重复及歧义拒绝。
3. 物理发射：普通 Value concrete closure 参数和返回均使用同一 token 对应完整
   SsaTypeId。callee 的 entry Value 仅经一个 Return 转移，禁止重复 Drop、复制、
   loan/view/pack 替换；caller 将同一实际 argument 交给同一已认证目标，接收实际
   DirectCall 返回实体，两次共享读取/调用，然后清理一次。原 holder 的 move 不得
   再被清理；比较实际 CFG/实体和来源而不是名称或布局。
4. 独立模型验证：读取最终 SSA，用源计划的具体身份及实际 FunctionId、入口、
   return value、DirectCall operand/result、loan/end、drop 和所有真实出口核对，
   拒绝同类型异源 closure/returned holder、替换 ingress/return/目标、
   复制或额外析构、交换调用顺序或漏清理等 mutation。LLVM 验证作为补充。
5. 原样双入口 native 程序必须逐字节输出预期：
   `7 7\ndrop 7\ntail\n`，exit 0。原两种合法写法和表达式体实际全程通过；原裸 L0140
   诊断位置不变。保留借用/错来源/多根/非恒等体/未解析及逃逸负控。
   仅在源认证、实例冻结、物理独立验证和 native 全部闭合后启用窄入口。

## 4. 2026-12-28 实际核销（本地，非 main）

生产准入单独经 Fei ck 批准。仅 ordinary final typed/owned Unit，源认证、实际
concrete token、worker Value→同实体 Return、caller 的唯一 ingress/result
holder、两次只读调用及唯一词法 Drop 完整闭合；不可从 raw/prepared Unit 推断。
最终不可变 SSA 普通验证和独立实际身份重放均必须通过才进入 LLVM；已认证路径
失败直接拒绝，不退回 Compatibility；其他原有路径不变。三个合法写法均通过，
不代表任意 generic、回调存储/返回/逃逸、借用或擦除 ABI 已开放。

真实串行 Mac 证据（下列日志 SHA-256 为原文件字节复核，并非新一轮构建）：

- 私人完整驱动 `6ec9e0dff8a1c085a43a57faf545ca21259f6ab6`，
  evidence `e23-6ec9e0dff8a1-actual-20261228-124447`：
  `generic_own_callable_private_full_driver_actual_native_controls` 1/1，
  原两形式加表达式体 × memory/actual rooted 两布局，共六原生输入；
  普通 SSA、独立源/物理重放及 LLVM 均通过，实际输出逐字节一致；
  同类型替换/非恒等返回、错误捕获/输出/时序等真实变异的专用拒绝保留。
  此时公共入口仍拒绝，不计公共验收。
  stdout `2a462bda1c2cd6a209685b26c85511d0637fc8329413dc4fda3951b8859fdcef`，
  stderr `f21b0a539dd565778f2ec1a33ef51db5d8e1c47dd5a128cd50b80a302fdd9048`。
- 窄生产候选 `276c6098edce4dc4a8a476b4d0ed80904ce42d85`，
  evidence `e23-276c6098edce-actual-20261228-131906`：
  CG 三 selectors 3/3 实际通过（六个实际 sealed ordinary Unit 准入，
  raw 无最终 receipt 拒绝以及相邻负控）。原样不接受其它形状；
  非测试 CLI compile 因三个 unused/dead-code 拒绝，公共 native 未运行。
  `generic_own_callable_private_full_driver_actual_native_controls`
  stdout `36f645bd2c219f0fa0c236134c84aa239b4ecaeac80091d8ddd39fe38b8a323e`；
  `generic_own_callable_source_authority_rejects_legal_outside_shapes`
  stdout `69aa887030dde8de87b27600de4e7eeb1aa256a31f6a00bd26ca4156ed9bcae9`；
  `generic_own_callable_private_plan_rejects_computed_constructor_or_different_output`
  stdout `fb60ddca474c76e993d974dbc324d120cf8fcbfa26c406e2911a03de823fcabb`；
  非测试 CLI compile stderr `c85e206334825ae6f162429fe5aef12b8bf90e93df535227f58443b7ea9a34a9`。
- 三项 unused/dead-code 的最小 cfg 修复子提交
  `dfe37269d2d866f8b5ce854feeb5636bdb4a7fe3`（tree
  `3886860a023a52a81ef4e440e88d1b912ef112b6`），evidence
  `e23-dfe37269d2d8-actual-20261228-132739`：
  非测试 CLI compile、公开正负 controls 与同对象 Project route 共 6/6 selectors；
  以下表格各正例的单文件和 Project 均实际 check/build/run through public CLI，
  stdout 精确 `7 7\ndrop 7\ntail\n`（16 bytes）、exit 0、stderr 空。
  两个合法相邻形状（计算构造实参、不同插值分隔符）仍 check 成功、
  两公开入口 build 明确 UnsupportedNode 且无 artifact；裸 L0140 原始
  262 bytes 双入口 check/build 均拒绝、诊断 span/label 不变、无 artifact。

| Public native-cli selector（模块 generic_own_callable） | 结果 / stdout SHA-256 |
| --- | --- |
| `generic_own_identity_bare_lambda_inference_requires_l0140` | PASS `67e344eec23590df7d3f1908bad5caa096778bafcb084b280ae6f1c3f5e86828` |
| `generic_own_identity_explicit_move_callable_type_first_gate` | PASS `343c44c7a72182ade6f294a05deb5cc7dadcadb81d11bc3e973638981d398e85` |
| `generic_own_identity_prebound_move_callable_first_gate` | PASS `e419d4349300839b3ee3172e6df84eba658a812055b72c39f57d0631b18866e3` |
| `generic_own_identity_expression_body_move_callable_first_gate` | PASS `ae07a6971f103b0424ff2f4e32ef7f7ba791826a51ae26382be9de21d96f47d5` |
| `generic_own_identity_legal_adjacent_is_not_admitted` | PASS `cf7d4d83dd172e6878ee6162cc134fefdceb857f637a41c4093cb8c23ef046f0` |
| `frozen_project_routes::generic_own_identity::generic_owned_identity_actual_project_routes` | PASS `df6b7b4a273e210967e1013948ef5643cb0b11bd9159e53eb3538ca78060d403` |

上述第五个是双入口两负例，不是额外运行成功。最后一行是独立、
feature-gated 显式执行的真实同对象 Project observer（保留现有 ignored 约定，需
专项运行，非日常默认覆盖）。实际 Basic 三次：explicit/prebound/expression-body
各 4 Refine、0 Compatibility、0 未分类，合计 12/0/0；caller/专用 identity
worker/实际 lambda thunk/deinit 都独立 source-qualified 核对；实际对象
12304/12360/12320 bytes、同对象链接 executable 35160/35160/35176 bytes，
精确 16 bytes、exit 0。此分母不合并至历史固定/扩展/D10 全局普查。

同一 dfe 子提交 opt-in `two-source-unit` 非测试 check PASS（stderr SHA
`b9242f0524dab3592e535ef0f02335d9a3ddfbcfa17a5f20195edbb94d50d99a`），
workspace all-target check PASS（stderr SHA
`4831e200e27d174e0249f21ba0f3d9910b886c2aa14f3cb52eaa948f7fc75d7e`），
fmt/diff PASS。默认及 feature CLI Clippy **FAIL**，
唯一既存其他线 `prepared_partial_resource/guarded.rs:98 collapsible_if`；
stderr SHA 分别 `bd7f10a63322323e178450adc820c9c873db215ddc287f44cfeba9b2376d5220`、
`cd1caacabe16e48ecb7ac4d58b0f408e604ee8f17821f9a57b12536bcde19793`。
当时不在 RCB05 重复修改其他线 guard；其后已合流并补验，见下文。该失败保留为历史记录。
日常 native 五 selectors 的 ignore 在仅测试子提交 `97d2f84714f42b94fa394ed3fafc85a8f094b285`
移除，测试逻辑与上述实际运行字节不变；以下为合流后的真实补验证据。

### 2026-12-28 E2/RCB05 本地合流与等价 lint 补验

官方基线为 `5fb316e3d810f155a04054ea477a67159670fd36`。合流 SHA
`43ddc1638c04df59d009c6b33a697791402ec4e5` / tree
`d43d3bc2019733f8647397a40862fa3477bd1499`，evidence
`e23-43ddc1638c04-actual-20261228-134358`：实际 E2/RCB05 14/14 定向 selectors 通过；
其中本线 CG 3/3、normal native_cli 五项（原裸 L0140、两个合法相邻拒绝、三种正例的
双入口）及 feature 同对象 Project 1/1 均通过。Project 三写法各 4 Refine，
合计 12 Refine / 0 Compatibility / 0 未分类；实际对象各 12304 / 12360 / 12320 B，
executable 各 35160 / 35160 / 35176 B，精确 16 B stdout、exit 0。
同对象观察日志 SHA-256 `c4f49ee0bcc5e1774222986a85f666c299766b98892dd83824d40e2c5ee7019b`。
FE/CG/非测试 CLI 编译、列表、workspace all-target check、two-source-unit check、
文档/行数/fmt/diff 均通过；实际 43dd 两种 strict Clippy 均失败于本线
`ssa/refine/build/expression/call.rs:587` 的同一个 `collapsible_if`，不是此前 dfe
其他线的 guard，也不是产品执行失败。feature/default stderr SHA 分别
`b52a5770b53cfc46f48a6da942e079a4aa032f612e065fdfb2cace2a606f13db`、
`db4ee0240ed3b0cb6c065aab6ccee75bb59c62422304288e0071354990e0b708`。

直接后继 `d2b3b2d5a81f36f6540833b5644dbe1d1287650f` / tree
`108aaa28b99b3733347b5663ff70e220ff5efcba`，evidence
`e23-d2b3b2d5a81f-actual-20261228-135806`，仅将真实 physical slot 原嵌套 if
改为同样短路的 let-chain，保持 Some(physical)、Value slot/前缀严格拒绝、错误及 span。
实际 CG/非测试 CLI 编译、列表、四项受影响定向验收 **4/4**、feature 与 default
strict Clippy、fmt/diff 均通过：

| 受影响测试 | stdout SHA-256 |
| --- | --- |
| `generic_own_callable_private_full_driver_actual_native_controls` | `90b539f679227c8faa75572d8d3578654996f308027eb19f534500f667faa439` |
| `generic_own_identity_explicit_move_callable_type_first_gate` | `10f0ff7ccfa7e4c8c2386a15a3ebc96229a6b8ec405268f7269fe1268990f3d9` |
| `generic_own_identity_prebound_move_callable_first_gate` | `0d47369fe7c89dcca1ad66ef4571c4b9202869489de7158d317bd5a640855e48` |
| `generic_own_identity_expression_body_move_callable_first_gate` | `5d72062a7723e9c037b5a5bf0daf18dbbdea99a9e5f576e704209caddfc5523e` |

实际 strict Clippy stderr SHA：feature
`9c6152a391f21bbdf97ebe3f19b83a3e34f7ea3156926403aa3af752bd13a6fc`、default
`4be909272cbf71334a7f3a8854e3690056d4dc2c711c97b180f30da86598f36b`（均 rc0）。保留 43dd 未受影响的
另外 10 项与 workspace/two-source/静态检查证据，不将 14+4 重复累计为 18 个独立能力，
也不称此前 43dd Clippy 已通过。此处仅本地 E2/RCB05 窄组合验收闭合，最终统一
交付树、远端 CI 与 main 合入仍未验收；不扩大一般泛型/回调或 ABI，也不启用新规范。
