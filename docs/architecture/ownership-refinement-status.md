# E3 所有权细化层对账（2026-11-21）

> **性质**：当前交付账本 · **状态**：current · **读取时机**：核对 E3 交付与兼容路径 · **唯一真源**：下列 Git 快照及指向的测试 · [历史发现与证据](ownership-refinement-gaps.md)


[PR #454](https://github.com/Halckon/Koven/pull/454) 已合入 `main`（`c27bfd57`）。
下表记录已经交付的固定形态；后文的本地候选与基点是合入前的历史证据，不是当前待合清单。

| 项目 | 主干已交付的固定形态与边界 |
|---|---|
| A2 · Shared 接收者返回 Boolean | owned 非 Resource、一次无实参调用走 Refine；限定形态有 Protocol 2 收据。 |
| A2 · 一个显式整数字面量 | owned 非 Resource、一个无名称、模式标记、括号或后缀的 Int 字面量传给 `own Int`；验收核对真实实参 SSA Value。 |
| A2 · 单次 Shared 接收者的 Borrow 转发 | 零实参、Int 结果；转发原借用，不新建本地借用终止或所有者释放，也无后端 Protocol 2 收据。 |
| A2 · 同一 owner 两次 Shared 调用 | 同方法、两次零实参调用；借用身份各自独立，最后只释放一次 owner，无后端 Protocol 2 收据。末次 Complete2 不追认首条借用。 |
| A3 · owned nullable `when` | [SPEC-0455](../archive/specs/0455-refine-owned-nullable-when.md) 已交付；原 Node 12、Box 6、Rc 6 个函数实际走 Refine。后续 nullable place 需单独的 Borrow/Inout/字段/元素合同。 |
| A4 · 原 inline `Int?` + `replace` | 原固定源码的普通入口走 Refine，LLVM 通过，native 输出 `ok`。`UnsupportedNode` 是强制旧路径的测试结果，不能据此推出所有可空值与 `replace` 组合均已支持。 |
| [SPEC-0941](../specs/active/0941-refine-array-write-result-field.md) · Refine | 候选已验：直接 `inout Array<Int/UByte>` 写入只结束独占子借用；活动 `Err` class 字段从内到外结束共享借用。 |
| 构造器条件实参 | 非 Resource 普通双 Int class 的精确 return/break 和 break/break 已本地走普通 Refine；本地 `996900c3` 也覆盖具名 Boolean 加括号、两臂均 `break` 后继续的构造；分组提前返回及旧双 `while(true) { return }` 不在这次迁移范围。早期有独立触发条件的对照与本地无锚迁移须分别计证。 |

[#454 PR-event CI](https://github.com/Halckon/Koven/actions/runs/44981089506)
为 `8207b212` / `03699c3a` 的组合提供证据；在
[macOS](https://github.com/Halckon/Koven/actions/runs/44981089506/job/137081749471) 和
[Linux](https://github.com/Halckon/Koven/actions/runs/44981089506/job/137081749515)
的 Targeted 日志均核对到四个 A2 正例、近邻路由负控、构造器正控和 receiver 索引规模回归实际通过。
合并后的 [main push CI](https://github.com/Halckon/Koven/actions/runs/45038013512)
也已在 `d6976cf0` 完成；[macOS](https://github.com/Halckon/Koven/actions/runs/45038013512/job/137256223593)
和 [Linux](https://github.com/Halckon/Koven/actions/runs/45038013512/job/137256223571)
的 Targeted 日志均确认上述四个 A2 正例、近邻路由负控及 receiver 索引规模回归实际通过。
这些证据只覆盖对应的固定形态，不代表全部接收者形态都完成迁移。

上述主干快照尚有**实际兼容路径**，包括三次 Shared 调用、不同被调方法（两者的窄形态见下方本地候选）、
分组接收者、带额外参数或重复调用的 Borrow 转发、
命名／分组／计算实参以及借用形参等固定近邻；Box 和 Resource 接收者有单独有界负控。
这些是后续迁移和取舍的输入，不是任意合法形态的穷尽清单，也不是扩大准入的授权。

### 已合候选的验收项与后续退役条件

- 已合候选同时包含 D10 迁移及 E2 的普通 Unit ABI 注册；未引入 E2 DirectRange 试验，
  不将 E2 试验规划算作 E3 已交付能力。
- 四个原始正例和兼容负控的精确测试名如下。
  公共前缀为 `ssa::loan_region_ssa_tests::receipts::`，下列测试已包含自身的源身份、SSA、LLVM
  和相应 native 行为，不另加重复的 native 过滤器：

  - `receiver_boolean::boolean_receiver_refines_and_preserves_identity_and_owner_release`
  - `receiver_argument::explicit_scalar_receiver_refine_preserves_callee_argument_and_owner_release`
  - `receiver_borrowed::borrowed_receiver_refines_and_forwards_entry_loan_without_owning_release`
  - `receiver_twice::two_shared_receiver_calls_release_one_owner_after_both_loans_end`
  - `receiver_route::neighboring_receiver_shapes_keep_existing_routes`（负控）

- 只有实际生产兼容调用消失，才退役旧函数体路径及迁移专用门槛；保留双方共用的类型、闭包与
  常量入口。保留可定位当前剩余调用的见证，不能按目录名或 Spec 归档量判断完成。

## 早期固定见证复核（2026-11-21）

以下为 #454 合入前的历史记录，主干现状以上表为准。这里只重分类列出的固定源码，不把相邻语法、借用或 owner 形态一并标成完成。
A3、A4 两个测试模块在主干同步点 `8207b212` 与本地复核树 `570a3633` 中无差异。

| 见证 | 复核后的路径与证据 |
|---|---|
| A2 | 本地候选 `0620936c` 只将既定的 owned Boolean 零参数 caller 迁到 Refine。复核树 `570a3633` 为借用参数、同 owner 两次共享调用、一个显式标量实参三项保留原 Compatibility 路由，并补了两种 Unit 布局中的 SSA/LLVM 及 native owner 释放见证（§7）；其余形态不推论。 |
| A3 | [原始 owned nullable 源的路由与验证](../../crates/lang-codegen/src/ssa/refine_subset_tests/nullable_when.rs)：原普通入口验证 `Node` 12 个、`Box` 6 个、`Rc` 6 个函数实际走 Refine，完整 SSA/LLVM 通过；另一项测试复核三份源的两种 Unit 布局。不覆盖借用位置或其他更宽的组合。 |
| A4 | [原 inline `Int?` + `replace`](../../crates/lang-codegen/src/ssa/refine_tests/map_condition_tests.rs)：普通入口下 `replace_then_select` 实际走 Refine，LLVM 通过，native 输出 `ok`。定点 `UnsupportedNode` 仍保留，仅在测试强制 per-family 路由时被观测；不再将此固定源码的普通路径算作未实现。 |

在 macOS 上使用复核树 `570a3633` 的 `lang-codegen --lib`、feature
`loan-observation-test-support` 精确复跑 A3 两项和 A4 一项，均通过。
这是定向本地复核，不代表生产路径已全部退役或远端 CI 已验收。

另有一项独立可行性探针：仅在显式标量实参见证的 caller 里加入空的
`Int?` 局部绑定作为既有 Refine 路由条件。两种 Unit 布局实际由通用 Refine
实现完成原接收者、实参与每个释放动作，无 Protocol 2 receipt。
在探针基线 `461256d4` 上，原始无附加条件的源码仍走 Compatibility。这证明基本
lowering 能力，不是该形态直接准入或实际 receipt 所需证明的替代。

### A2 单个显式 Int 字面量本地迁移

候选提交为 `8d639f4b`。

以 `461256d4` 为基线保留原一条语句的 owned 非 resource caller，仅给
无名称、无模式标记、无括号的单个无后缀 `Int` 字面量补 Refine 准入；调用的
唯一直达参数须为 `own Int`，返回类型仍是 `Int`。基线对同一源码接受但不进入
Refine，作为红测。新路径不改变借用开始/结束或 owner drop 的产生，不增加
Protocol 2 的三个动作和五个 SSA 生命周期指令。

私有校验记录跟踪原字面量范围、值、已降低的 Slot 和实际 SSA 定义/Value，验证
该 Value 紧邻调用且是真实实参。双布局的观察 ON 核对原 Complete2 和 SSA
生命周期端点，真实 OFF 核对同一路由与等价 SSA/LLVM，native 核对同一 owner
唯一释放。独立 anchor 正控仍无 receipt；命名、借用形参、带括号及计算表达式
负控不继承此直达准入。本次标量迁移未改变借用接收者和多调用路由。

### A2 借用转发与双调用的独立 Refine 对照

本地测试提交 `62263079`、`a798dd97` 保留原始源码作 Compatibility 对照；
各只增加 `val anchor: Int? = null` 便经普通入口选中 Refine，不改变原样准入。
借用参数 caller 只用导入的 loan 作方法接收者，不创建或退休本地 loan，也不 Drop；
外层才建立、退休借用并释放原 owner。两路径均无后端 receiver receipt。
双调用依序使用同一 owner 的两条不同 loan，中间无 Drop，第二条退休后才唯一 Drop。
原样前端按调用范围分别为 Partial、Complete2，末次局部证书不覆盖第一次；
带声明的对照不符合「仅调用表达式」观察门槛，两条为 Unsupported，均无后端 receipt。
两种 Unit 布局的实际 SSA、LLVM 和按分配身份唯一释放均在 Mac 验证。
本地候选 `63973d9d` 迁移原样借用转发；`38828620` 迁移原样同 owner、同一直达方法的两次零实参 Shared Int 调用。两者均无后端 receipt，真实观察 ON/OFF 路由及 SSA/LLVM 等价。
双调用候选实际 ROp 和 SSA 分别核验两条独立 loan、只在第二条结束后释放原 owner，保留双布局 native 唯一释放与反例。Mac 和 Linux 定向各 70 项通过；末次 Complete2 仍不覆盖首条借用，不主张远端验收或整体退役。

## 本地工作树补账（2026-11-22）

对照 `8207b212` 与上述累计候选，按祖先和补丁等价性检查本地分支，
并读取 331 份可访问的注册工作树状态，跳过 93 份已失效或缺失的注册记录。
未发现漏纳的、已验证且属于本轮范围的 E3 生产改动；只恢复两项增量测试：

- `ae27ddad`：恢复原暂存的结构性循环提前返回构造器。与原 Mac 定向验收树 `942b019d`
  的测试文件完全一致；原证据覆盖两种 Unit 布局下实际 Refine、LLVM 与 native，
  不把该旧实跑归作组合候选的新运行。
- 定向运行树 `a43932e0`：原本地暂存的 Node nullable `when` 所有者身份验证 Mac 1/1 通过。
  在两种 Unit 布局下，核对两次读取的真实控制流都来自同一 owner；非空分支唯一取出并交付
  给实际 consume 调用。SSA 和 LLVM 验证通过；这是既有 Refine 行为的新回归测试，不是重新迁移 A3。

未纳入旧的整对象退出、nullable 写回和 pending-argument 探针：它们是未验收的研究，
不算生产修复。两个旧 post445 快照共有的 30 个暂存文件中有 18 个与当前候选逐字相同，
其余含后继拆分或路由差异，不用旧快照覆盖新实现。原工作树、分支和研究均保留。

### 本地跨源清理索引（2026-11-23）

`6b11a4b1` 按实际源码和函数范围预选普通 Unit 的清理事实；不同文件的相同偏移不会串源。
Mac 定向验证了同偏移路由正反例、单源 8/16 规模计数和跨源成对 receiver 的 SSA、LLVM 与 native。
这是 #455 后的独立本地变更，尚未合入或通过远端 CI，不沿用上述 A2 主干证据。
本地 `1a1669a3` 的[跨源回归](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests/cross_source_methods.rs)在两种文件输入顺序核对：应用端两条零实参调用各指向库内实际不同的 Shared 方法，按源码顺序转发同一个继承的 receiver loan。本地 `73c2ca4d` 之后的隔离测试证明其中一条加唯一无前缀/后缀 Int 字面量、正式形参为显式 `own Int` 时，精确测试范围内可走 Refine：两布局 SSA/LLVM 与 Mac 原生保持实际 Value ABI、调用顺序和外层唯一释放，调用方不结束继承借用。该隔离证据本身不等于普通迁移；随后仅下文精确首调用的一参形态纳入本地普通路径。三次调用仍不获准入；E2 的独立早退重借合同不作为 E3 证明。

### 本地双方法 Shared 接收者迁移（2026-11-23）

普通 Unit 中同一个 owned 非 Resource、非泛型 class 根上的两次连续 Shared 调用，
各自以原类型事实核对零实参、Int 返回与非委托的直接方法目标；两个目标可以不同。
两条借用分别开始和结束，第二条结束后唯一释放原 owner。不同方法不获得后端 Protocol 2 收据，
也不沿用原同方法的专用审计。分组接收者、三次调用、带参数及混合 Int/Boolean 保持原路由。
Mac 定向验证了无额外触发条件的异方法原源码、同方法、近邻负控与索引规模，
并在异方法的两种 Unit 布局下核对观察开关、实际 Refine 操作、SSA、LLVM 和 native 唯一释放。
此候选未推送，尚无 Linux 或远端 CI 证据。

### 本地三次 Shared 接收者调用（2026-11-23）

同一 owned 根上的直达 Shared 调用可在上述条件下连续三次，仍逐调用查核真实借用与终止事实，
最后一次返回后唯一释放根，不产生新的 Protocol 2 收据。四次调用、分组接收者、带参数和
混合返回类型保留原路由。Mac 用两个本地表达式 ID 相同、但来源不同的函数核对各自的三个
实际方法目标、三次借用起止和唯一释放，并复核反转输入的 SSA/LLVM 产物与 native 释放顺序。
本地候选尚未推送，无远端 CI 证据。

### 本地多次 Shared 调用的括号接收者（2026-11-23）

两到三次调用的既有边界内，`(node)` 与 `((node))` 可与裸 `node` 混用。
只为验证具名根而去除分组；仍按原始外层表达式核对类型、借用起点和实际调用，
不将分组误认成临时值或独立 owner。单次调用、四次以上、非具名根仍不因本片改变路由。
这不是新的 Protocol 2 收据，也未修改独立的单次调用门禁。Mac 定向验证了跨文件重复 ID、
实际 SSA 借用起止与唯一释放、反转输入的 SSA/LLVM 等价及 native 顺序；无远端 CI 证据。

### 本地入口 Shared 借用转发：迁移与兼容边界（2026-11-30）

`674f60ad` 时，普通 Unit Refine 对非泛型、非 Resource class 的入口 Shared 借用逐调用
验证实际直达目标、源限定调用点、借用根与精确 Int 实参。单根支持无参或位置 Int
字面量／已验证的无输入普通 Int 生产者；两活动根支持无参序列加至多一个这样的实参点。
双布局 SSA／LLVM 与 Mac 原生核对实际值、顺序、同一入口 loan 和各外层 owner 唯一清理；
无 feature 的跨源及规模回归另核对调用身份与索引工作量，不是耗时基准。
具名实参仍有实际回退；见[现存兼容消费者及下一道依赖](ownership-refinement-gaps.md#入口-shared-借用转发的兼容消费者)。

### #449：默认路由迁移不等于兼容实现退役

固定原语 `rangeView(id(xs), 0, 1)` 已在宿主授权的本地 List 来源下验证；普通应用用 `take(id(xs), 1)`，不获原语权限。真实 Carrier 来源凭据、原生验收及保留拒绝见 [Range 内联借用来源](synchronous-borrow-result-arguments.md#本地候选range-的内联借用来源)。
Map 构造／大小、Rc 构造及顺序容器大小的独立用例、先替换而不读旧值的混合函数，默认已走 Refine；这不等于 Compatibility 退役：普通 Unit 混合函数不满足整个 Refine 子集时，仍可能经 Compatibility 发出这些操作，不能以存在 Refine 正例替代旧消费者消失的证明。 BR-04 本地候选（基线 `9927b0f0`）迁移 [Map 一级可变字段 `put`](../../crates/lang-cli/tests/project_cli/map_field_put.rs)：实参全部完成后才激活独占字段借用，原位回填更新后的 Map header，随后结束该借用。Mac 定向验证 7/7（3 个 SSA verifier、1 个 Refine 路由、3 个单文件／两文件原生回归），覆盖扩容、替换析构、提前返回及异根允许／同根 L0135 对照。仅验证该形状，不涵盖字段下标赋值、Inout Map 形参、多级字段或任意泛型组合，也不代表已通过远端 CI。
本地 `46bb895d` 将原 `c200c909` [混合回归](../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/read_then_clear.rs)迁到普通 Refine：非空臂恰为 `observe(x); x = null`，同一真实投影先观察、结束借用，再释放原对象并清空。双布局 SSA/LLVM 保留四项 Map/List/Rc 操作；Mac 原生核对两次观察、空输入跳过及三次正确尺寸。本地 `7da6aa51` 另迁入精确四句非空臂：`observe(x); x = null; if (x != null) { observe(x) }; println("clear")`。原 Shared 借用在第一次观察返回时结束，再释放同一原 owner 并写入新 nullable SSA 值；后续真实判空使用新值，非空边产生不同的 Shared 投影及实际调用返回结束凭据，不依赖常量折叠或运行时跳过。无 feature 定向 3/3（含原短形态及覆盖对照）；双布局 SSA/LLVM 与 Mac 原生核对旧值只观察一次、刷新后跳过并唯一释放原分配。分组判空与再加无关语句仍走 Compatibility；证据不外推其他路由或远端 CI。

当前两例断言实际 `f` 走 Refine 并验证 SSA/LLVM：别名用例只在被调函数读 Map 大小；可空 Map 循环在 `f` 中只写入 null 并检查结果，Map 构造只在原生驱动中（清空、未进循环、空输入）。历史 `a2014e81` 已验证旧用例。在本地 `f88d69e2` 临时组合恢复两个互不干扰的历史路由限制（借用 Map 别名、带非空视图的 while），当前两例均可完成 lowering，但在各自的 `expected refine routing` 断言处按预期失败。补丁已撤回；未重跑无变异基线，不改变默认路由。

历史回归 `ccfb8edc` 的三个 SSA 对照显示：当时非空分支内替换（含新判空）仍走 Compatibility，前置替换已走 Refine。
当前已迁移的固定写回形态见下文，不能沿用历史结论覆盖整类写回。

2026-11-24 本地后续：上面固定候选中，非空分支第一句直接以同类型变量覆盖拥有的
`class?` 本地根。原用例在类型表里只有赋值目标见证，没有 payload 读或借用，且存在
旧 owner 在 subject 求值后的实际清理事实。Refine 现在对这一片只检测是否为 null，
不创建指向待释放旧值的借用；覆盖后的判空重新建立自己的证明。原样 Map/Rc 混合用例
已走 Refine；守卫有无和前置覆盖对照通过。MemoryDocument/Rooted 的具名普通 class
回归通过 SSA/LLVM，native 检查四个独立分配按旧值、替换值及跳过分支的次序各释放一次。
带显式 `deinit` 的同形尝试仍在前端 deferred 为 `ResourceLifetime`，不扩展该能力，
不凭这些窄迁移删除 Compatibility：先替换的 `x = null`、同型无字段主构造与本地 `c3eacec8` 的[无参工厂覆盖](../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/constructor_overwrite.rs)均走普通 Refine。后者仅已知同步直达、返回同一非泛型、非 Resource 普通 class 的 Owned 工厂；保持已发布的旧根释放点（主题 ASAP 或 RHS 求值完成，非一律 RHS-first），空臂不调用，非空臂用真实新返回值。两布局 SSA/LLVM 与 Mac 原生证实工厂唯一派发、两个物理分配各释放一次；同一窄形现也支持直接传唯一位置、无后缀且按值的 Int 字面量（如 `make(7)`），沿用真实旧根释放点与新值交付，不改析构生成。双布局普通 SSA／LLVM 和 Mac 原生通过，原／新分配各释放一次；同一覆盖形态现也接纳 `make(3 + 4)`：两个无后缀裸 Int 字面量相加且和在 Int 范围内，保留实际 checked Add 与 Value 传参，失败边不能进入工厂。两布局 SSA/LLVM 与 Mac 原生核对原／新 owner 各释放一次。溢出加法、含调用的加法及更宽计算实参仍走 Compatibility。 [checked-factory 对照](../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/constructor_overwrite.rs)区分真正的卡点：现行 Abort 终止进程，不展开；普通 Refine 的 checked edge receipt 要求失败块为空、直达 Abort，并非缺少应补发的 Drop。剩余依赖在正常边：嵌套生产者完成、checked Add 成功、实参交付和已发布的旧 owner 释放点必须贯穿同一真实路径；单有 Int 类型不能证明无溢出。该 write-only 见证按完整 control ID 建一次有序索引，准入和发射只检查该控制的行，重复见证仍拒绝。 typed 描述符也按完整控制表达式 ID 建一次索引，保留首项匹配；owned 计划沿用自己的二分查询并仍交叉核对。 Refine 的 owned String 纯判空也共用 typed-use 索引；provider 仍用原独立检查。覆盖旧具名根的清理证明复用现有按精确结束点分桶的发射索引，只读且不消费清理；无索引仍顺序查找。临时主体的提前清理缺席检查和控制点 0/1 次清理证明也共用该索引，保留括号层之间的交叉匹配及重复拒绝。受限的普通 Refine `make() ?: return` 同样按精确转移点查询唯一普通清理，仍拒绝额外同点清理。普通可空 String 字段判空的临时父对象查找也复用比较完成点的精确桶，保持原首项选择和未索引回退。普通标量容器元素复合赋值通过同一索引检查写回点必须没有析构，不再为每次写回扫描或分配记录集合。

本地无锚[运行回归](../../crates/lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for/mixed_constructor_loop.rs)：非泛型、非 Resource、两个 Int 字段且有完整根计划的普通 class，首实参为完成的无参直达调用；第二实参限定具名前端 Boolean、两臂有真实 loop 终止计划。原 return/break 只在继续臂构造；`0056255f` 的 break/break 两臂实际交付 1/2，SSA 保留第一实参，双布局 SSA/LLVM 和 Mac 原生核对字段及每次唯一释放。本地 `996900c3` 的分组具名 Boolean、两臂继续，在原样普通路径和双布局 SSA/LLVM 通过，Mac 原生两路均核对正确字段值及一次分配和释放；分组的提前返回仍不在本片。旧双 `while(true) { return }` 在实际保留路线只执行首实参、不分配，前端仍保守发布正常根计划；不能复用上述证据或把它当已退役。
双 Unit 布局的实际 SSA、LLVM 和原生行为均核对前序实参先执行、不继续臂返回且不分配、继续臂唯一构造及清理；未执行 Linux 或远端 CI。已知可续行的构造不会进入提前退出计划查找；不续行构造使用 Unit 共用唯一计划索引，8／16 个真实调用者各一条索引记录及一次查询。普通函数体仅有一个顶层 for、直接由 Int 字面量构造临时 Array、具名元素且前端计划只有正常迭代/耗尽时，已有 provider 可直接进入 Refine，无需无关 anchor；同样接入直接无参、无 receiver 或泛型实参的 owned-return Array<Int> 生产调用，校验已规划直达目标和原临时根；有参调用与显式跳转保持原路由；同一临时 provider 的普通纯字面量 String Array 仅在单顶层具名 for、实际正常落底／耗尽清理计划成立时可进入 Refine。落底结束该轮元素借用；耗尽结束该临时来源借用，再唯一释放同一数组。正文继续走普通子集校验；Break、Return 和非字面量源不由本入口新增准入。单 type parameter 的表达式体泛型恒等函数，可按原入口 Value 交付同一个已实例化普通非 Resource class，不再需独立 Refine 触发条件；保留原签名和 Drop 检查。普通临时 Array 的 provider 准入和发射用同一 source-qualified statement 索引按首条计划定位；特殊 handoff 保留旧点查。纯标量函数中的裸 loop 已可直接按其明确可续行事实进入 Refine，仍检查整个标量签名和循环体，不改变其他类型的迁移条件。纯标量具名整数本地复合赋值也直接走 Refine，准入以已验证的同目标、同操作和同类型赋值事实为准，不增加字段或参数支持。直接自由函数的一次具名普通非 Resource class 借用现在按唯一 Shared loan、调用返回结束及同点唯一 owner 清理进入 Refine；String-only Protocol 3 收据范围不变。非泛型 `own String -> String` 的裸参数返还也通过既有直接 owner 转交进入 Refine；函数内无复制或释放。无参 String 表达式体直接拼接两个无插值文字也复用既有普通 Refine concat；原生验证实际 UTF-8/NUL 字节和一次分配释放。既有跨文件 `same/different/decorated/prefix` 的纯 Borrow String 二元函数也走同一设施，沿用入口 loan，不扩大 mixed Owned 或分支操作数。现有容器调用的纯 Borrow 普通非 Resource class 标量 getter 也由入口 loan 直接读取字段，不在 getter 内重借或释放。普通非 Resource class 的单 owned 空 Unit sink 则必须消费唯一真实 FunctionEntry 清理；原 Packet 例在 native 验证容器与 String payload 各释放一次。

## 局部组合候选验收（2026-11-22）

本地组合实测 `de7bc251b38a27cd0b80bdec3887425e6ffa656c`，树
`167c2c23307721481f12f2c5d147c37a6f7ad79f`，以 `8207b212` 为共同基点。
纳入 D10 `958149cf`、E3 `3d9a7fdf` 以及单独通过定向验证的一文件 E2 函数 ABI
注册 `aa7cc7a8`。未纳入旧 E2 聚合分支、#451 变更或 DirectRange 实验。

Mac 默认配置一次构建，两条精确测试均通过：

- `ssa::refine_subset_tests::temporary_sequential_for::mixed_constructor_loop::independently_anchored_mixed_constructor_preserves_both_native_edges_on_refine`：
  两种 Unit 布局中的实际调用者 `f` 走 Refine，SSA、LLVM 和 native 均确认只在继续分支构造并释放。
- `ssa::loan_region_ssa_tests::receipts::receiver_route::neighboring_receiver_shapes_keep_existing_routes`：
  15 份固定近邻源码 × 两种 Unit 布局均成功生成并验证 SSA/LLVM；未触发新的 Refine 路由或收据。

这只验证了此次组合范围内的路由正反例，不替代最终同一候选上的四项 A2、
默认／观察开关、Mac/Linux 与发布 CI 的验收，也不退役 Compatibility。
