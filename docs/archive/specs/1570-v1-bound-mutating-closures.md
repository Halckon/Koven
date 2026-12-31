# SPEC-1570：绑定到局部的可写闭包

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对绑定到局部、传给借用形参或没有私有 worker 证明的可写闭包，根槽的打开与归还，或只读闭包在 `when` 分支入口释放时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1573](1573-v1-loop-closures.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N04](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md#mutating-closure)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；不改语言语义 |
| 架构决定 | [ADR-0036](../../adr/accepted/0036-exclusive-closure-capture-storage.md) |

`var c = 0; val add = { c += 1 }; add(); add()` 原先 `kovenc check` 通过，而 `kovenc build` 以 `UnsupportedNode` 失败。本片按 ADR-0036 接通它。

## 范围

| 写法 | 现在 |
|---|---|
| `val add = { c += 1 }; add()`，含形参与返回值 | 可用；闭包每次调用都写同一个根槽 |
| 捕获标量、`String`、带 `deinit` 的对象、容器、枚举、值类、`Rc`、`Result` 及可空形式；可写与只读捕获混合 | 可用；旧值每次改写时析构一次，根变量最后析构一次 |
| `ap(add); add()`、`two(add, add)`、`hop(add)`、泛型与成员函数、`List<Int>(3, add)` | 可用 |
| `if`、`when`、`for`、`while` 内绑定或调用；`return`、`break`、`continue`、`?` 提前离开 | 可用；分支不再使用闭包时在入口释放，根变量随即可读写 |
| `ap0({ p = P(5) })`，`ap0` 不使用形参；回调函数返回 `String` 或对象 | 可用 |
| `ap({ m += n })` 同时读取 `this` 的字段；可写闭包体内再形成只读 lambda | 可用 |
| 闭包结束后移走、返回、重新赋值、`replace`、`swap`、逐元素改写或再次捕获根变量 | 可用 |

两处相邻缺口随之解决：

- 只读闭包只在 `when` 的部分分支使用（`when (j) { 0 -> add(); else -> … }`）：前端已发布分支入口的析构事实，原生只在 `if` 消费它；
- `inout b: Rc<P>` 的 `b.value` 与 `b.share()`：原先只准入自有与共享借用的句柄。

## 决定

- **根槽**：被有环境的闭包可写捕获的局部改由一个 typed 槽保存。SSA 用一条独占借用表示槽：`capture_slot.open` 消费初值，
  `capture_slot.close` 归还并取出当前值，跨 CFG 仍经块参数传递。读写、判空与逐元素改写沿用 `inout` 形参的路径，只有整体移走、析构与重新初始化
  使用槽操作。LLVM 为每个打开点在函数入口分配一次栈空间，循环不累积。
- **环境**：新的 `exclusive` 捕获类别，字段只存槽指针。构造闭包时接管一条整槽再借，闭包析构时归还；thunk 用 `capture_slot.project`
  从自己的环境入口取得访问。隐藏环境参数仍为只读。
- **两条路径**：直接传入且已证明只被同步调用的可写闭包，仍走 [SPEC-1573](1573-v1-loop-closures.md) 的私有 worker（没有环境，调用后写回绑定）；
  绑定到局部、形参未使用、回调返回非标量、读取 `this` 或体内含 lambda 的走根槽。同一变量可先后经过两条路径，已在槽中的变量由 worker 路径从槽再借。
- **重叠证明**：接收函数值的可写闭包不能借出（`run(f)` 中的 `f({ f({}) })` 会在执行期间重新进入同一环境），可写闭包也不能再被捕获；原生以
  `UnsupportedNode` 拒绝，验证器另有同样的检查。根变量是资源时，前端已先以 L0164 拒绝再次捕获。

## 验证器

没有放宽已有规则，Guide 与所有权影子内核没有改动。新增规则及反例见 `closure_operation_tests/exclusive_capture_tests.rs`：

| 规则 | 反例 |
|---|---|
| 闭包存活期间，环境持有的独占借用不能读取、再借、结束或再次捕获 | `EndHeldLoan`、`ReborrowHeldLoan`、`CaptureHeldLoanAgain` |
| 同时不能读取、替换、归还或再借它的根槽 | `ReadRootWhileHeld`、`ReplaceRootWhileHeld`、`CloseWhileHeld`、`CaptureSecondReborrow` |
| 独占捕获只接管整槽再借，环境类别须一致 | `CaptureRootItself`、`CaptureAsShared` |
| MoveOnly 槽恰好归还一次，只能从根归还，不能以 `borrow.end` 代替 | `ForgetRoot`、`CloseTwice`、`CloseReborrow`、`EndRoot` |
| 同一打开点再次执行前，上一条根借用须已结束 | `reopening_a_slot_that_is_still_borrowed_is_rejected` |
| 投影只能来自闭包自己的 thunk 入口，该函数不能被直接调用或取地址；同一字段同时只有一条投影，返回前归还 | `ProjectOutsideThunk`、`CallThunkDirectly`、`ProjectTwice`、`ForgetProjection` |
| 从根槽派生的借用不能返回；闭包持有的可空借用不能作分支判断 | `a_borrow_of_a_slot_cannot_be_returned`、`BranchOnHeldLoan` |
| 可写闭包不能被捕获或离开函数；接收函数值的不能借出 | `CaptureClosure`、`ReturnClosure`、`LendReentrantClosure` |

## 仍不支持

- 可写闭包再被另一个闭包捕获：`val twice = { add(); add() }`；接收函数值的可写闭包传给借用形参。两者见“重叠证明”；
- 前端按规则拒绝、本片不变：闭包存活时外部读写根变量（L0135），返回、存入字段、交给 `own` 形参或被 `move` 闭包捕获（L0137），`move` 闭包
  改写捕获，以及经捕获写字段、写 `inout` 形参、传 `inout` 实参或在可写闭包内再写可写闭包（L0135）；
- 改写类型为未约束类型参数的捕获（`var x: T? = a; val s = { x = null }`）：前端以 L0164 拒绝；`T: Copyable` 可用；
- `own` 函数形参（ADR-0054）、只在一条路径上移走的资源（ADR-0053）与递归闭包环境（ADR-0025）。

## 验收

`native_cli bound_mutating_closures`（12 例）均跑单文件与项目两个入口：期望输出含 `deinit`，同时固定析构次序与次数，含 `return`、`break`、
`continue`、`?` 离开，以及仍须拒绝的写法；十六层嵌套另设时限。验证器反例见上表。

以下旧断言随能力改变：

- `adjacent_gaps::unsupported_neighbours_fail_without_output` 移去绑定后直接调用的一例，保留再次捕获一例；
- `collection_algorithms` 的两条拒绝对照改为核对输出，改名为 `mutating_list_callback_runs_outside_the_inline_proof_and_cannot_escape`
  与 `mutating_sequence_map_lends_its_callback_through_an_ordinary_formal`；
- `generic_mutating_callback` 中递归或重复转交、保留在 helper lambda 中的转交改为核对输出，改名为
  `recursive_or_repeated_forwarding_updates_one_root` 与 `forwarded_callback_is_retained_by_a_helper_lambda`；
  `forwarded_callback_before_other_arguments_is_supported` 的三条拒绝对照改为核对输出；
- 三条 codegen 单元测试以绑定的可写闭包作为“不支持的源码”，改用再次捕获或接收函数值的可写闭包：
  `unit_object_failures_preserve_targets_and_cleanup_sibling_temporary`、`frontend_diagnostics_and_unsupported_source_do_not_write_objects`、
  `unsupported_closure_surfaces_remain_atomic_boundaries`；
- `same_offset_cleanup_facts_obey_the_real_scoped_refine_predicate` 末尾的公开 lowering 由断言拒绝改为断言成功。

`known-limitations` 的 `bound-mutating-closure` 不再复现，换成 `captured-mutating-closure`。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI。Linux 的构建、运行与析构由 PR 的 CI 验证，本机未运行；`native_cli` 全量与 `frozen_project_routes` 未运行。
前端与影子内核没有改动，未另跑其测试。

- `lang-codegen` 全部测试目标（`loan-observation-test-support`）：lib 4642 通过，5 失败，152 忽略，其余目标 6 例通过；失败的 5 条即
  [SPEC-1569](1569-v1-adjacent-gaps.md) 所列。
- `native_cli` 第一轮（closure、mutating、callback、capture、remaining\_、adjacent\_）：161 通过，6 失败，5 忽略；6 例都是上列过期的拒绝断言。
  修改后第二轮覆盖这 6 例与其他含拒绝断言的模块：325 例全部通过。`project_cli` 相关过滤 20 例通过。
- clippy、rustfmt（改动文件）、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `leaks --atExit`：102 个探针程序均为 0 泄漏。
- 1、4、8、12、16 层嵌套的检查、构建加运行 CPU 时间：2.1、2.3、2.7、4.0、5.9 秒，不是逐层翻倍。
