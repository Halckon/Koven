# Range 的内联借用来源

> **性质**：普通 Unit 的有界实现与验证快照 · **状态**：current · **读取时机**：复核 Range carrier 对借用来源的接管与结束时 · **唯一真源**：下文对应的源文件、定向测试与逐项记录

普通同步调用的通用合同和保留边界见 [普通借用结果的同步 Borrow 实参](synchronous-borrow-result-arguments.md)。

历史红测 `observe(rangeView(id(xs), 0, 1))` 曾报 L0164。当前本地普通 Unit 只在**宿主授权原语**且从已形成的本地 List owner 经具名普通借用返回、以整数字面量作边界、直接同步 Unit 消费（无线程转移）时支持该形态。
[端到端回归](../../crates/lang-codegen/src/ssa/borrow_result_contract_tests/range_custody_leaf_reference.rs)显式授权源，验证两种 Unit 布局和原生执行；不授予应用原语权限，也未默认启用旧 DirectRange 实验。已授权原语的 `own List<Int>` 入口形参直接绑定近例仍报 L0164，非字面量或计算边界同样不开放；不能借具名 `take` 路径扩展原语。
普通应用使用已证明的具名 Range 生产者，例如 `observe(take(id(xs), 1))`：来源是首个 Borrow 实参，count 是 Int 字面量；固定同步消费和显式借用绑定也允许读取已形成的不可变局部 Int，例如
`val n: Int = 2; observe(take(id(xs), n))`。两个实参都无命名或模式改写；真实标准库函数体沿原有证明与信任边界验证，可变名称及调用中计算 count 仍不开放。
上述短期消费不扩大普通应用的原语或 Range 生产者权限。本地 `e54304dc` 另在已授权标准库源中支持狭义表达式体 `firstViaBorrow(xs) = take(entryListIdentity(xs), 1)`：实际两条 Shared 借用均根于同一入口 List，`RangeReturn` 交付其保护链，不提前释放。双布局 SSA/LLVM 和 macOS 原生已验证：调用方读两次后可移动原 List，物理释放一次；同源块式近例仍报 L0164，不新增公开 API 或通用 ABI。

源限定 `RangeUseFact` 在正常结果到达实际消费者时发布两条不同的来源：普通 `id` 真实
来源 loan，以及 Range 消费 `id(xs)` 的实参 loan。这里不发布 `BorrowCallUseFact`：外层 Range 是 Carrier，不是同步 Owned-result 消费者。
范围之外或失败不发布链，默认同步 Owned-result 逻辑保持。Drop planner 搬运同一 backing
owner 到消费者返回，即使调用后无再次使用。Refine 由同一证明发出实际返回 loan 和 Range
操作，结束顺序为 metadata、Range、返回 loan、根 loan，再移交同一列表。未更改 ABI。

Mac 两种 Unit 布局验证了原语完整路径；实际 `koven.algorithms.take` 使用独立 app/std 源，
验证两种 Rooted 输入顺序。`take` 返回先结束 count 借用，实际切片使用结束后才释放列表；
SSA、LLVM 与 native 验证均确认切片值正确、列表只释放一次。Refine 按 Carrier 表达式建
一次索引，同一表达式证据重复时不采信，并复核真正消费者的实参。该证据仅属于本地候选，不等于远端 CI 已验收。

显式绑定 `borrow val part = take(id(xs), 1)`（同样可用不可变局部 Int 替代 count）另用绑定
合同，而不是伪造同步使用。count 借用在 `take` 返回后结束，列表借用则能跨多次使用
保持到最后一次使用。声明型 Range 的固定直线绑定也允许同一函数的 `own List<T>`
入口形参作为原来源，不把借用形参、捕获或原语当作同样的入口所有者。成功的
initializer 把已验证的两条真实来源 loan 交给同一个 `part`；绑定结束之前即使 `take` 已
返回，也禁止移动原列表。最后使用后按子先父结束，才允许后续交付或释放列表。该固定
直线路径也适用于已获授权的 Range 原语；多路径绑定、循环、计算边界和任意返回仍不开放。

同一原列表还可同时支持两条独立的内联绑定，例如第一条 `take(id(xs), 1)`、第二条
`drop(id(xs), 1)`。真实标准库 SSA 核对各自的原始和返回 loan：第一条使用结束后仅清理
第一条链，第二条仍可读原列表的另一段；第二条清理后才移交 owner。Mac native 确认两个
切片依次读取不同元素、同一原列表只释放一次。一个同步 Unit 消费者可以接收两个来自不同已形成列表的匿名 Range，两个独立来源都保持到实际消费结束；本地候选 `f0ad1f03` 另在默认普通入口接纳同根的窄形态：`take(id(xs), n)` 与 `drop(id(xs), n)` 必须是获授权的互补标准库操作，共用实际 List 根和同一个具名 count。两个 Range 和来源链独立，实际 `compare` 返回后按反序结束两链，再唯一释放共同列表。两种 Unit 布局和镜像实参顺序都通过 SSA/LLVM 和 macOS 原生验证，输出随实参顺序反转。同操作、不同 count、匿名常量或更高实参数未获该路径准入；保有同根借用时提前 move 仍报 L0135。同步 `observe(drop(take(id(xs), n), 1))` 也可让匿名父 Range 先结束、子 Range 继续保护同一列表；只限两层已证明的声明型来源。若把子 Range 绑定为 `borrow val child = drop(take(id(xs), n), 1)`，同一列表仍受保护，直到该绑定的最后一次读取。

直接迭代 `for (item in take(id(xs), n)) { observe(item) }` 只支持固定直线函数的单个循环、同步 Borrow 元素的 Unit 消费者，不借用绑定路径。count 在 `take` 返回后先结束，每轮先结束元素；实际 exhaustion 与唯一受限的 `if (stop) { break }` 各自结束 provider、Range、两层来源，最后释放原列表，共享出口不重复清理。不开放其他跳转或循环形状。

前端检查中的短 Range 交付只查本次表达式求值新记录的借用，再把实际来源直接交给接收调用或迭代，不为交接反复查找历史记录。未生成新来源时不会复用同一语法位置的旧来源；已发布的 Range 事实仍按表达式查询，赋值回滚同步撤销被截断的记录。
本地 `caacfe89` 将匿名 Range 的后序实参早退接入默认普通路径：同一无接收者的同步 Unit 调用前两个 Borrow View 实参各从不同、已形成的原 List 取得已授权 Range，最后一实参为具名 Boolean、真臂唯一裸 return、假臂 Int 字面量。两个来源只在同一真实早退和正常调用终止均齐全时发布。双布局 SSA/LLVM：早退不调用消费者，先右后左结束 Range 与两层来源，再各释放原 List；正常实调一次、结束两链，再按左、右移交原 List。`c8e1746c` 的默认入口 macOS 原生对照实际读 7／17，四次分配各唯一释放；既有单 Range 与普通同根互补双 Range 邻接用例也通过。后续本地无开关路径支持同一已形成 List 上、使用同一已形成不可变计数的互补 `take/drop`，两条独立链配一个所有者：早退不调用消费者，先右后左结束两链后唯一释放；正常调用一次，两链结束后唯一移交原 List。双布局实际 SSA／LLVM／macOS 原生已验收；同操作、不同计数仍拒绝，额外实参、派生或任意提前退出不由此合同准入。
本地 `3686fab0` 在默认普通路径接通混合实参 `paired(id(xs), take(id(ys), n), if (stop) { return } else 1)`：两个独立原 List，先普通 List、后授权 Range，调用者限单参数、非泛型顶层函数，恰好六条直接语句且调用后紧接两个原 List 的直接移交。双布局 SSA/LLVM 验证提前边无消费者调用，先结束右 Range 及其来源，再结束左借用，最后释放右／左原 List；正常边实调一次，结束借用后按左／右移交原 List。`828a0a93` 默认入口 macOS 原生验证实际读取左 7／右 17、提前边无消费者调用，两路径四次原 List 分配各释放一次。该合同只处理末位标量实参早退。
另有默认普通的实参之间早退限形：`paired(id(xs), if (stop) { return } else take(id(ys), n))` 早退时只结束左 List 借用；`paired(take(id(xs), n), if (stop) { return } else id(ys))` 早退时只结束左 Range 及其来源。两者都要求不同原根和单一裸 return，同根或额外控制仍拒绝。早退不执行右实参或调用消费者，随后依次释放右／左原 List；正常边才形成右侧借用、实际调用一次，再按左／右移交原 List。两种调用顺序均通过 macOS 双布局 SSA/LLVM、单布局原生两路径，四次原 List 分配各释放一次；未跑 Linux、全工作区或完整 CI。
