# 用户 deinit 与资源生命周期

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改用户析构、资源分类或 drop glue 时 · **唯一真源**：frontend resource/drop planner 与 codegen deinit 代码和测试

语言规则见 [Guide08](../guide/08-class-family-members.md#deinit-成员语法与资源析构契约)与
[Guide10](../guide/10-ownership-borrowing-drop.md#双轨析构策略纯内存与资源类型)。这里记录实现边界，
不以类型接受或 IR 存在代替运行证明。

## 类型事实

单文件 `NominalDescriptor::deinit` 与 unit `UnitNominalSignature::deinit` 返回私有字段的可信
描述符：声明 owner、item、body、receiver type 与固定 Borrow mode；unit AST 身份含 source-unit。
`has_deinit` 由描述符派生，析构不进入可供源码选择的普通 callable 集合。

`TypedFile` / `CompilationUnitTypes::is_resource_type` 返回三值分类。字段、enum payload、nullable、
标准容器递归承接资源义务；未证明的开放类型/closure capture 返回 None。具体泛型通过字段持有的
类型参数依赖摘要求有限固定点，再组合实参；不创建 TypeId、不展开不断增长的泛型实例。
编译器内建 `Thread<T>`（[SPEC-0915](../archive/specs/0915-thread-frontend.md)）直接分类为资源，
不依赖 `T`；持有它的字段、payload 与容器同样递归承接资源义务。
channel 端点 `Sender<T>` / `Receiver<T>`（[SPEC-0917](../archive/specs/0917-channel-frontend.md)）
直接分类为非资源，不因 `T` 含 `deinit` 而沿容器 Aggregate 提升为词法资源，以便发送端在最后一次使用后自动关闭；
owning 内建容器（`Box`/`Rc`/`Array`/`List`/`MutableList`/`Map`/`MutableMap`）继续递归承接元素资源义务。
原生端队列内未消费资源载荷的排空析构与 `Sender<Res>` 自动关闭由 `native_cli channel_native`（[SPEC-0919](../archive/specs/0919-channel-lowering.md)）覆盖。
只在最终 typed 产物内缓存摘要，checker trial 不参与缓存；phantom 参数不引入不存在的资源字段。
Unit 通过同一份摘要追踪实际存储的函数值。具名 owner 与 lambda 的 owned 捕获都检查聚合值中可能持有资源的闭包，
包括 `Result` 载荷。未用于存储的函数类型实参不会推迟通道端点关闭。
分类支持不意味着所有对应类型已可 native 执行。

## 所有权与时机

两条 drop planner 将 ASAP 路径和强制 scope/控制退出路径分离。已证明纯内存 owner 保持原来
的 last-use 清理；资源保留到声明 scope 退出。未使用的 owned 资源参数也保留至函数退出，Borrow
参数没有 owned drop。移动转移唯一义务，替换先完成 RHS，再清理旧值；unit 另保存声明 Span，
重绑后仍按声明逆序清理。return/break/continue 复用现行退出作用域，Abort 不展开。

closure 类型本身不暴露 captures；planner 使用已检查 capture 事实判别已知环境。owned resource
capture 不能被当作纯内存；shared capture 不承接被借用资源的析构义务。纯内存 closure 的既有
ASAP 与 loan 结束顺序继续有回归证据。开放的 opaque closure 仍不能据此宣称资源分类已闭合。

资源条件运输有明确边界：

- single 条件移动的 surviving owner 仍发布词法出口 conditional fact；现有 backend 不会执行该
  可缺席 owner，因此带 exact value-origin 的 Unsupported 阻断 native，并保留已有输出文件
- unit 分支不对称移动 outer resource（含 own 方法的 `this`）发 `ResourceLifetime` deferred，并原子清空可执行 drop facts；
  接口默认方法的 `this` 按编译单元内的实现类判定资源性，泛型模板按单元内出现的实例判定，实例仍含类型参数时须单元内没有任何资源来源才按纯内存处理
- unit 的 `if` 条件直接判空、绑定不可改写时例外（SPEC-1334）：非空分支消费可空 owner 后，空值分支在
  `BranchExit` 释放必为 null 的 owner，不触发析构；`&&` 组合、嵌套条件消费与 `var` 仍 deferred
- 两入口循环内消费外层 resource 的旧循环运输未闭合，同样 deferred；loop 内层资源与未移动外层
  guard 的 break/continue 清理可执行

这不是允许分支末提前释放资源，也不增加 NLL 或新的借用语义。

### 不对称分支后共同退出：仍未交付

`merge_resource_states` 在实际 `if` 识别继续路径的资源持有状态不一致并发出
`ResourceLifetime`；`merge_value_states` 只保留各继续路径共有的值。后续共同
`return` 无法从这份状态恢复仅一条路径仍持有的资源。因此 SSA 不应补发无条件
`Drop`，也不能把析构提前到分支末：前者可能重复释放，后者改变可观察的析构时机。

解除此限制需要前端为同一声明及世代保留分支限定的资源清理义务，再由 SSA 在共同
退出消费该凭据，与始终存在的资源按原声明逆序组合。这不等同于临时值的条件清理。
继续使用 `asymmetric_observable_resource_at_common_return_defers_in_unit_ownership`
作当前边界；将来迁移时，应在两种 Unit 布局分别验证：消费分支在合流前交付资源，
保留分支在合流后按词法顺序析构；两路都恰好析构原资源一次。另保留已移动路径参与
合流时的读后移动诊断，以及 Abort 不展开的行为。

## SSA 与 LLVM

SSA `Module::set_deinit` 关联具体 HeapOwner 和隐藏函数；verifier 重新检查同一 module 的精确 owner、
唯一 Shared Loan receiver、恰一个入口参数及无返回值。关联不能指向普通 owned/exclusive receiver
或不同 class。调试 renderer 以稳定 type/function ID 展示关联。

单文件为 typed descriptor 创建隐藏 body，并将仅在 body 中使用的泛型顶层函数纳入实例规划；
unit planner 从 reachable storage layouts 求隐藏 body 与普通调用的固定点，跨文件与输入排列保持
确定性。基础及 constant-enabled unit 共享 body lowering，后者消费既有常量物化计划。

LLVM 先声明全部函数，再定义 drop glue。HeapOwner 析构为句柄建立局部 slot，以既有 Borrow ABI
调用用户 body；正常返回后继续现有 aggregate 字段逆序 drop，最后 free 实例。body 中的字段仍
可读取；Abort 直接终止，不新增 unwind。没有额外 retain、copy、clone 或堆分配。

`ownership_resource_deinit/unit_plans` 固定两种 Unit 入口对原字段写入和 Inout 实参的
完整拒绝诊断：L0134 分别锚定 `this.value` 与 `&`，保留字段及所选参数标签顺序；
错误产物不发布 drops，且不能通过 owned validate。原 Single 诊断差异见证保留，
这是[前端合同补全](../specs/active/0341-shared-lowering-core.md#deinit-只读能力双入口拒绝合同2026-11-08)，不扩大 native 或借用清理撤销范围。

两入口 body 的 Shared `this` 接收者只允许读取与同步共享借用。unit 的 this 字段链核对 typed
projection 和 ownership loan target，派生 loan 按创建逆序结束并参与 pending-call 控制退出；
单文件只支持当前已验证的直接字段调用借用与 nested Copyable 字段读取。

单文件局部 MoveOnly 初始化根据前端解析后的 copyability 注销来源 binding/temporary，再建立新绑定；
包括 group 与受支持的纯 class nullable wrapping，后继 CFG 只运输当前 owner。
资源移动链在条件 return 两分支及词法块退出后继续 CFG 已通过实际输出和逐指针释放顺序验证；
Copyable 初始化保留原绑定，标量及具体泛型原值后续读取仍有效，不扩大资源 nullable 的 native 范围。

单文件控制体正常退出先保存尾值，再消费前端 `AfterStatement(ControlBody)` 清理事实；
与 unit lowering 保持相同顺序。尾值 owner 交付后仍有效，Diverged 路径只用既有控制转移清理。
嵌套 if 的两资源同层、每层一资源与显式 return，已由四组动态 Boolean 条件的 native 输出和
逐指针释放计数验证；SSA 另覆盖两类 when 与 MoveOnly 尾值保留，不扩大条件 owner 合流范围。

## 与 owned root 原语组合

`replace` / `swap` 仍只运输完整 owner，不在 commit 中执行 deinit。资源根在提交后继续服从
词法义务；replace 的旧 owner 由返回值交付，swap 的两个新 owner 仍按各变量声明顺序逆序释放。
与 [root 原语](root-ownership-primitives.md)的交叉 native 检查正常提交、旧值返回/借用、
pending 控制退出与 Abort，保留既有纯内存类型及 root 专用操作的字段/index/Inout 参数边界。
独立[一级字段 replace](direct-field-replace.md)与当前 main 资源析构已有 4 项前端及 8 项
single/unit native 交叉证据，覆盖 parent/old/new 的词法顺序、唯一返回/借用、提前退出和
Abort；不会在 exchange commit 中调用旧值 deinit。整合后 core/stage/Guide 已重跑。

## Native 范围与未交付项

已接入普通、具体、非泛型 class，包括未声明 deinit 但持有普通资源字段的 class。字段可以是
已有纯内存表示或普通资源 class。用户 body 的 Unit 正常结束/return 和 Abort 使用现有控制流。
测试以真实 object/link/run 的 stdout 验证变量、body、字段与动作相对顺序，使用 allocator 插桩逐
pointer 核对 owner 唯一释放；插桩只存在于测试，不成为运行时 ABI。

unit 另支持 Array/List/MutableList 与非泛型 value-class 递归持有普通资源 class，planner
沿这些 reachable storage layouts 注册隐藏 deinit；真实 for 的 nested return 与逐 pointer 析构
顺序已有 native 证据。single 顺序容器资源元素范围见[顺序迭代](finite-sequential-iteration.md)。
resource-bearing generic、nullable、Box/Rc、enum wrapper、interface 继承及 closure 路径仍未
交付通用 native 能力，均保留显式拒绝。例外是普通 class 的可空 owner：unit 收窄后可按值作实参、
返回或由 `move` lambda 捕获；绑定到新局部、构造实参与 own 接收者仍为 `UnsupportedNode`。类型分类广于此 native 范围。single 仍保留普通
instance member 调用和 nested field chain 作为 Borrow 实参的原有限制，不因 deinit 顺带扩展。

原 `Holder<Resource>` 泛型包装拒绝用例现经 strict Unit 入口，保留源码、真实声明身份及
构造表达式上的完整 `UnsupportedNode` 错误；nullable resource 与直接泛型 deinit 的原
Legacy 见证仍保留。这里只迁移一条测试输入路径，不扩展泛型资源执行能力；精确保全证据见
[SPEC-0341](../specs/active/0341-shared-lowering-core.md#泛型资源包装拒绝消费者迁移2026-11-09)。

证据入口：frontend `resource_deinit_type_facts`、`ownership_resource_deinit`；codegen
`deinit_tests`、single/unit deinit lowering 与 native 测试。当前验收记录见
[SPEC-0245](../archive/specs/0245-resource-deinit.md)，不代表整个语言/全部 frontend 完成。
