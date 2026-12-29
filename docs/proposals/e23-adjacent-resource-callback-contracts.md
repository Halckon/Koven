# E2/E3：CF-X03、LP-X04 Break 与 RCB-08 窄实施边界

> **性质**：非规范实施草案与实际失败证据交接 · **状态**：窄实施已批准，未完成验收，未启用新 Guide · **读取时机**：本批三条独立开发、复审及合批验收 · **唯一真源**：现行 Guide 与已启用 Spec；本页只记录本次有界实施合同与可核对的证据

2026-12-28 18:13（SGT）批准三项独立窄合同。沿 [剩余组合清单](../../conformance/ownership-contracts/residual-composition-checklist.md) 分账，不分配新 Spec 号，不修改 Guide、注册表、公共 ABI 或语言规则。本页不把等待实现的形态登记为已支持，亦不改变 D10 退役条件。源与独立静审可并行，实际构建和定向验收依赖统一的串行门禁。

## 1. 固定基线与实际首门禁

原样公开探针使用本地确切候选 `f8218f103a78618deb6fe548c5043e22aa4519e1`（tree `8181c7cf11b7abf602f8d386c5e12f09092796f7`）的实际 `kovenc`，SHA-256 `e67019e4b3acfa7a84fd108da12646fb44419b5cad39fe9f2aa3184f86d71f58`。证据会话 `e23-f821-cfx03-lpx04-rcb08-raw-20261228-180735`；identity.json SHA-256 `0d32453235fab743cbb1af5b6b74133f5945a62766e12775ca2304a49d1a8363`，results.json SHA-256 `4b2758a3e84e75679648eeff50491cb7f56569c56c3dc50048d181bf57c7af97`。独立复核全部 16 次命令的 32 个 stdout/stderr 日志哈希相符。下面是退出码、实际诊断与产物，不是预期成功结果。

| 组合 | Single check/build | Project check/build | 实际首门禁 |
| --- | --- | --- | --- |
| CF-X03 一 factory 形成 owner | 2/2（同源组合为对照） | 2/1 | ownership analysis contains deferred codegen facts |
| LP-X04 Break | 2/2 | 2/1 | ownership analysis contains deferred codegen facts |
| RCB-08 owned direct field | 0/2 | 0/1 | check 空输出，build UnsupportedSource / UnsupportedNode |
| RCB-08 borrowed field 对照 | 1/1 | 1/1 | L0137，5:25–5:32，lambda 形成与非法逃逸 |

16 次命令 stdout 均为空，未发布 executable、dSYM 或其他额外产物；没有执行 native。以下 stderr SHA-256 对应相同原始日志，不把 deferred、UnsupportedNode 或正确拒绝当成功：

- CF-X03/LP-X04 两入口 check：`551337d3968fac51794fc2010da99366ac1c2a94dfa148c27eb7061f37d7546b`；Single build：`7dce467eeeee4846f89a00491784b5a4829f9a943bcd180ac14e42b6bbccb99e`；Project build：`a3c84a434923a26483a57adf359f86bb04093515488328c96e0e4d9653f7a1a5`。
- RCB-08 owned Single / Project build：`c3083f61d4c176905c81fb2a6228c3fa68be2e50f6a87e5a70ba5d59483ffe3c` / `e956c4a3e4929b7494b337971ae996f6afaa845f1f032be69f62dfad3a90ad1d`。
- RCB-08 borrowed Single / Project check/build：`4d151e5babd0a4c7386cc64cf916088f3f57d557dd852913510169dd9b7f0157` / `23b583861096bfc717ccb81f54c4cc6a676b0fab7ced443fed25952be3b05b99`。

### 确切输入与待验 golden 输出

| 组合 | 源字节及 SHA-256（完整） | 预期 stdout（尚未实测） |
| --- | --- | --- |
| CF-X03 | Main.ko 356 B `a3a1218e037029c4f74535076c100b28f104b335633ec12924e0ef7a1674b171`；Sink.ko 168 B `47fc1b30c398db5972954b048f9215a05550ca5e2981a11dffd517d9e7bd163a`；组合 Single 524 B `b00bbeae2962cae9bbb1f68616cff5a297c70e26769a0e4d5aeb869ef9ead8e8`；原 Project manifest 115 B `4d8834f2c1efa56cba69ffc30d4bb98505f967b9e92ddc18f0c202aca121848c` | 原 sibling fixture 77 B `cda9eab37e4564debd41dec6d0742e5f3f16b1a0aed513656c363782343e7e2a` |
| LP-X04 Break | Single 758 B `60f2005179adac7644ba421cf5467e9c43dc18f25d5a4804bb404946be3dbcc2`；Project app/main.ko 770 B `10d0bb50c3ab18ad6d3572cddeccdd49dcc7e4a8050c10d2ba3d2285d37a65f1`；原 Project manifest 109 B `ccd5fae1240c808308eedc0ac870202080143856100cabd9ae628685f47eae42` | 150 B `30e410441b09d41b662dd22b25b60c22f994dc8dd364776983d10230874c60dd`（原 Continue 185 B，仅删除第 4 轮） |
| RCB-08 | owned 238 B `668087365d79338239b095ec09118bd603937d93d36c56228c1fdb0797fa063a`；borrowed 228 B `415fce5d8d5397eecb390709ecede99b3b7ba67ee1e39c807e872a25679a09fe`；同 manifest `b31f468e20569a9873d4fafa1f8e1a657b90627b488e7c181ee6a583e5259591` | owned 14 B `9213999c3d75b6bfc9f96b9c86f7230564ea2e0d24a01fd77f34459873d633b5`（`7\ntail\ndrop 7\n`） |

## 2. CF-X03：单个真实 factory 形成最早声明 owner

依据 [Guide 10](../guide/10-ownership-borrowing-drop.md) 的资源唯一拥有、消费与逆声明清理；复用 [SPEC-1446](../specs/active/1446-cf-guarded-complementary-resource.md) 的真实来源/退出认证思想与已存在普通互补双列，不复用两级 guard 或第三 sink 的授权。原 [distinct sibling Project 测试](../../crates/lang-cli/tests/project_cli/complementary_resource_project.rs) 的 Main 359 B、Sink 128 B，保持两个真实生产用户源码和原两个 distinct direct-own sinks，仅作：

- 调用方原 `val first = Guard("first")` 改为 `val first = makeFirst()`；中间 sentinel、second 直接构造、selector 和两臂、common print 与裸 return 原样不变。
- 同一份已经包含两个 sinks 的 sibling 源文件追加唯一普通非泛型无 receiver、零实参的 `fun makeFirst(): Guard = Guard("first")`。直接表达式体与一实际 inert String literal 构造；不是两个 factories、额外源、不同资源布局、间接调用、Result 或新增泛型 ABI。
- Single 合并源仅作为另一个同源对照，不能冒充经认证的 Project 两源 host；合法但不符合本切片的形状不自动放行。

实施时须先验证真实 SourceId/SourceUnitId/decl/root、resolved typed call/return、actual construction descriptor 与 field literal 交付计划，在同一 checked Unit 中验证 caller 已形成的 first owner、实际 branch move/retained generation、原 sentinel、second 及逆序清理。构造验证不得依据同类型、函数名、假设返回值或重复扫描全 Unit；按一次真实索引认证唯一记录。作为新窄凭据进入 prepared handoff 前，保证实际异常、缺失、重复、错源均拒绝；不得手动清 deferred 或用未消费凭据放行。

Refine 复用普通 DirectCall 所产生的 first owner，验证 factory 实际 source-qualified FunctionId、无实参、实际构造及唯一 owning Return，正确保留两个互补物理前驱、同型但不同 owner 的消费/nullable carrier、sentinel 与退出顺序。Project host 只允许真实同 sibling factory/sinks 和原两用户源，禁止依赖或第三源码替代。既有 CF-X01/02 以及同源、两臂镜像和已消费复用 L0131 保持原义。

待验：当前私有实际原始 planner/source/constructor 证据与严格负控；普通 prepared receipt 仅随完整 consumer 原子接入；两布局或注册顺序严格 SSA/LLVM，确切 factory 与两个 sinks/owner/exit 身份，错来源/同型错误 owner、重复消费、额外清理拒绝；实际公开两源 Project check/build/run 并关联同一 object/executable 的精确 stdout、真实 route。Single 对照独立记录；未获该形态合同不自动变成功。

## 3. LP-X04：一 invariant 与两个当轮 fresh 的 Break

仅从 [原有界三同轮资源夹具](../../conformance/refine-extended/pending/lp01_three_same_round_roots.ko) 的已批准 LP-X04 Continue 变体出发；后者已有真实 FE/SSA/LLVM 与 native/Project 证据（见[所有权账本](../../conformance/ownership-contracts/coverage-checklist.md) LP-X04）。只把唯一 `continue` 替换为 `break`，原 `i == 3`、输出、callback/消费选择、自然 backedge 均原样。保留 preheader 唯一不变 older、当轮 peer 与 carrier、循环后 `show(older)`、外部 outside Borrow；不是三同轮 fresh，不扩 Return、双 invariant、内层循环、普通 `?`、跨代 mutable carry 或额外 loan。

须从实际 planner 认证：自然 header/generation，Break 物理目标与真实退出边、callback Shared loan 先结束；当轮保留/转移各自的唯一 cleanup，peer→carrier 次序，已转移 carrier 不补 Drop；older 在 Break 与耗尽后仍保持原 owner，执行真实 postloop Borrow/End 和单次词法退役。保持 0/1/2/4 轮原边界及真实 moved-edge 邻控，L0131 已消费复用必须拒绝。现有 `an_outer_owner_is_not_a_third_same_round_resource` 对其他 role 的拒绝不应放松；仅批准该 Break 子形态。

待验：以原始 758 B 单文件与 770 B Project 源、原 expected 150 B，严格 FE/物理 SSA/LLVM 与真实公开双入口，核 Break、natural exit 和确切所读 older source，拒绝倒序/多余析构、错误 generation/Branch polarity 等变异；真实同对象 Project route 不能由 stdout 推定。已有 Continue 证据不重跑无影响部分，原 Return/可变跨代另行裁决。

## 4. RCB-08：普通 class 的单 concrete owned Fn 字段

依据 [Guide 07](../guide/07-calls-lambdas-closures.md) move capture 可存储、普通 borrowed capture 不得逃逸，以及 [SPEC-1391](../archive/specs/1391-returned-closure-lexical-drop.md) 对拥有资源的闭包按词法寿命清理的规则。原 238 B 形态如下：

```kotlin
class D(val n: Int) { deinit() { println("drop ${this.n}") } }
class Stored(val callback: move () -> Int)
fun main(): Unit {
    val d = D(7)
    val holder = Stored(move { d.n })
    println("${holder.callback()}")
    println("tail")
}
```

仅 ordinary 同源 immutable class 直接一个 concrete `move () -> Int` 字段，唯一 owned resource capture，直接只读字段调用一次并返回 Int；真实 holder 最终词法 Drop 再清理环境与 D。没有 Result wrapper、nullable、容器、替换、多布局/泛型/擦除、跨线程或其他存储/返回。禁止沿此合同给一般逃逸或任意 ABI 授权。

实际 source/typed/ordinary owner proof 必须同时认证具体 closure formation、capture source、构造 field slot/交付、实际 direct field receiver/CallableInvoke 和 drop origin，不能以函数类型或同布局代替身份。真实 SSA/LLVM 核查持有人正常路径一次调用、读取实际捕获、按词法释放（不得最后调用即析构）；保持原 borrowed 228 B 对照确切 L0137 两入口无产物，保留 L0131/L0135、错源/未认证字段/异 layout 邻控。待验公开原样输出 14 B、实际同对象 Project route 及普通 strict Codegen，先前 check 成功不是生成支持。

## 5. 实施交接与完成口径

三条 lane 各自保留原输入与拒绝。当前本地 source/test 工作仅为候选，不计实际通过：CF-X03 私有 factory 源与实际 constructor plan 证明候选 `3aa0e78024549bcf7f8d225e6706cf2799035764`（依赖先前原始 planner 测试）；LP-X04 Break 窄实现候选 `6014301c93d85dd1c1d059ab6f4521f63fd34b3b`；RCB-08 私有诊断候选 `0e65f2e93bc8bbab2e5bcdba21aec6a0cea42293`。本页记录这些可重用候选身份，不替代独立静审或最终合流的 exact tree 实测。

先通过各自最小真实门禁再将可消费的 sealed proof 接入产品；避免重复设计、全表扫描、来源伪造、手动清除 deferred、忽略正例、Compatibility 假绿和未批准的语言范围扩大。将最终合流实际 test selector、输入/日志/产物 SHA、结果分母、真实路由补入原有 E2/E3 核销账本；在实现并通过全部要求前，本页状态保持未验收，不启用新 Guide、编号 Spec 或宣布 D10 完成。
