# Borrowed closure 的 owned escape 检查

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改 shared-capture 环境的 SSA 交付或值证明时 · **唯一真源**：`lang-codegen/src/ssa/verify/closure_escape` 及直接测试

模块类型/deinit 与函数原有结构、类型、dominance、ownership 验证成功后，独立 guard 检查
Return、Value 调用、aggregate/tagged/heap/shared/container 存储与 replacement、projected-place
Mutate 的 owned 交付。普通堆字段交换与 Inout 接收者字段交换均按替换值在当前程序点的内容证明检查。错误使用现有 OperationContract，location 和 Origin 指向真实消费点。
局部 ClosureConstruct、Drop、同步 Borrow 与 RootPlace 局部 Mutate 不一律拒绝。

类型缓存用迭代图遍历沿实际 owned 存储传播 may-contain：Shared capture 是种子，Owned capture、
字段、owner payload、nullable inner 和 container element 是存储边。FunctionPointer 签名与
SharedReference target 是叶子；类型判定不证明当前值实际有捕获。

按程序点的内容证明覆盖 Value、Place、Loan，保留空容器、null、inactive tagged variant 及其
已知无捕获包装/CFG 运输；合法 Loan retain 从当前借用内容读取证明，未知 entry loan 不一律 clean。
写入更新 owner 当前内容；RootReplace/Swap 分别运输当前旧值、替换值及交换后的两份内容。
局部 root 强更新复用精确 owner/place 配对；inline FieldPlace 还须证明沿同一root的字段地址路径。
heap/shared/container/tagged payload投影不能凭alias overlap视作被替换的新root内容。
未知 may-contain 值缺少无捕获证明时在 raw SSA owned 交付被保守拒绝，不新增 Source L0137 规则。

直接测试先确认旧 verifier 接受合法夹具，再记录真实拒绝测试失败；独立审发现的 Loan retain
及预创建inline字段证明误拒已真实复现并修复。新 guard 已通过41个逃逸正反例，类型分类通过4个类型图测试。
完整消费者及交付验证以 Spec 验收账本为准。
独立的 ownership verifier 在 `ClosureConstruct` 的 Owned slot 移入内层环境时，把捕获
LoanId 交给外层 owner。Owned slot 和 CFG block 参数在同一固定点传播。显式 loan 参数逐入边
核对实际归属，未显式重绑的捕获仍随 owner 运输。外层析构结束嵌套借用，独立 loan 仍需按原合同结束。
`RootPlaceTake` 将当前物理槽中的捕获 loan 交给取出结果。同一槽经 raw `Mutate` 时选最后写入值，
核对其捕获仍活跃且无第三方 owner，并拒绝新旧捕获集合重叠的归属冲突。被覆盖的原捕获沿既有
raw 清理显式结束。
不同物理槽的写入不影响该判定。`NullableTake`
结束非空 proof 时执行与 `BorrowEnd` 一致的 holder 和派生 loan 检查。InlineNullable 沿内层
存储保留逃逸分类，已知空值仍由内容证明放行。

可调用内容证明在 `CallableViewOf`、`SharedReborrow` 和 CFG 重绑时运输实际捕获。调用 view、
调用捕获 view 的外层闭包及同步 Borrow 交付会核对依赖仍活跃。raw 槽写入更新对应物理槽，
保留原 SSA 值和其他直接 `RootPlace` 的内容。thunk 只在模块内所有构造者的对应槽均为 Shared
view 且没有普通调用或地址入口时信任环境投影。

闭包 root replace/swap 延续[既有准入边界](root-ownership-primitives.md)。入口 Borrow loan 的
直接捕获重绑和 raw `SharedReference<CallableView>` 值的逃逸另行复审。

## 单轮迭代中替换闭包

Refine 的单源顺序容器循环可处理一种独立的 callable 重绑定：薄指针初值已在循环前析构，
循环体创建本轮元素的借用闭包及其唯一的外层 owner，覆盖后直接调用且在该调用返回时析构，
然后无条件 `break`。准入核对局部符号唯一写入与调用、真实捕获布局、两条 owner 清理事实与
break/exhaustion 边。初值和替换值使用不同类型的 SSA slot；零轮路径不构造或调用替换闭包，
两种 owner 不经循环边或退出合流传播。未启用跨回边、循环后使用或条件选择异构 layout；
不改变闭包 ABI、borrow/drop 事实或兼容路径。

[原例回归](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/mutable_iteration.rs)
核对本轮 element reborrow、内外两层 closure owner、调用返回后的唯一 Drop 及 element/provider
终止顺序。严格 SSA/LLVM 与 native 覆盖零轮和非空列表；条件版旧 oracle 不变。

直线同样仅支持有证的异构替换：薄指针绑定先结束，接着赋值、调用各唯一且无其他控制边。
新闭包必须共享借用一个真实的自有 List 参数；原 Unit 计划证明在同一个 CallReturn
先析构新闭包、再释放这个原参数。两种 callable 用不同 SSA slot，不复制借用对象，
也不放宽替换前的观察、后续重绑定或多路径的准入。

## 条件两臂选择同一个当前绑定

原 `f = if (flag) f else f` 的两个表达式均读取同一可变局部绑定；与异构替换不同，
无须构造新闭包或引入新准入。普通 Refine 已把唯一形成的 Shared 捕获环境及其原自有 List
沿 true/false 两条边转发到共同调用点：在该调用返回后，先析构环境，再释放 backing List，
每条路径各一次。[原源码回归](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/conditional_reselect.rs)
核对实际 SSA 参数/边与调用、析构使用的实体，验证 LLVM，并以两路 macOS native 验证实际捕获
读取和独立分配释放。此证据不覆盖不同闭包身份、臂内副作用或后续重绑定，不替代下节的旧见证。

## 同一来源不等于同一个闭包实例

[旧原例 `phi_capture_slots_distinguish_same_source_in_alternative_lambdas`](../../crates/lang-frontend/tests/ownership_iteration/phi_layout.rs)
的两个 `move` 分支各捕获同一个 `xs: List<Int>`，但调用前须保留各自的闭包来源与捕获槽；
循环自然耗尽后，只执行选中环境的调用和清理。严格 MemoryDocument Unit 前端通过，
普通 SSA 入口在整个 `if (flag) (move { read(xs) }) else (move { read(xs) })` initializer
报 `UnsupportedNode`；未构造此函数的可验证 SSA、LLVM 或 native。旧 oracle 保留。

[ADR-0009](../adr/accepted/0009-concrete-closure-internal-abi.md#typed-ssa-保留具体-callable-identity)
保留逐 lambda/实例的具体类型，[Refine 的闭包合流](ownership-refinement.md)不擦除这种身份。
物理字段一样不是共享同一 owner 槽的证明。不同类型若要复用现有 ABI，可让各分支持有本分支的
真环境直至调用；合并点只能放在环境和捕获都清理之后，并验证 provider 仅执行一次、调用仍在
循环之后，及每条边实际消费的析构事实。现有单轮无 owner 过边支持不覆盖此形态。
