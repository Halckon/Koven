# 离线所有权内核的调用结果与两阶段 receiver

> **性质**：非规范离线工程候选 · **状态**：未启用（不涉及生产接入） · **读取时机**：仅在扩展离线所有权内核对借用调用结果、carrier 结果或方法 receiver 的投影时 · **唯一真源**：现行语义仍以 [Guide](../guide/README.md) 为准

本文是离线所有权内核（`scripts/loan_kernel/rust`）与测试宿主（`scripts/loan_kernel/phase2_replay`）第二层扩展的设计：两阶段 receiver（[Guide 10 Two-Phase Borrows](../guide/10-ownership-borrowing-drop.md)）与 carrier 结果的调用点（[Guide 12 N1a](../guide/12-collections-destructuring.md#n1a-单来源连续范围-carrier)）。只涉及离线内核与其测试宿主，不涉及生产接入，也不改变语言语义。字段级 place（[K0–K5 与后续](offline-kernel-field-places.md)）是本文的前提。

## 1. 清单：语料中因此报告范围外的函数

语料与统计口径同[字段级 place](offline-kernel-field-places.md)；以下按函数逐个取前端结论（含标准库，按 CLI 追加）。原先合称“E 类：调用内的借用结果，约 21 个”，按机制拆开后如下。

| 类 | 写法 | 宿主原因 | 前端 | 函数 |
|---|---|---|---|---|
| R 两阶段 receiver | `worker.update(worker.read())`、`worker.update(consume(worker))` | operand touches a root reserved by the same call | 接受 1，L0135 1 | 2 |
| S 保留根后的分支操作数 | `inspect(current.text, if (flag) { .. })`（普通调用：字段 Shared 保留之后，操作数内有分支） | 同上 | 接受 | 1 |
| C carrier 调用点 | `borrow val v = take(xs, 2)`、`for (x in xs.take(2))`、`for (s in take(xs, 2))` | borrow local initializer；borrowed call result outside a proven return | 全部接受 | 10 |
| B 其他借用调用 | `borrow val item = map.requireValue(1)`；`observe(view(boxed, aux))`（`Int` 结果交给 `Int?` 形参） | 同上 | 全部接受 | 3 |
| W carrier 结果函数体 | 标准库 `ranges.ko` 的 `take`、`drop`、`dropLast`（各四个重载） | function with a carrier result | 全部接受 | 12 |
| O 返回借用来源错误 | `fun nameOf(..): borrow String from source = second.name` 等 | borrowed result without a proven source | 全部拒绝 | 6 |
| U 前端不支持 | `fun get(): borrow T from this`（`q17`）、`for (.. in same(source))`（`g10`） | borrowed call result outside a proven return | L0164 | 2 |

两阶段规则的现状核实（2026-12-11，现行前端）：`p.step(p.count)`（值形参）、`p.step(p.size())`、`p.step(lookp(p))` 前端接受；`p.stepb(p.count)`（Borrow 形参，实参借用持续到被调返回）、`p.step(take(p))`、`p.step(bump(&p))` 报 L0135。均与 Guide 10 一致，此前记录的“前端与 Guide 10 两阶段规定不一致”不成立。

## 2. 现状

- 宿主在外层 `CallUnit` 之前发出实参中的嵌套操作。为了不让求值顺序的调换改变判定，后续操作数触及本调用已保留的根时，只在先前的保留全是 Shared、且该操作数对它只作 Shared 实参时投影，其余报告范围外（`verify_shared_reuse`）。Inout receiver 是 Inout 保留，因此 `p.step(lookp(p))` 报告范围外。
- 内核的 `check_call` 按实参顺序维护调用内活跃借用表：Inout receiver 一出现即生效，之后重叠的复制或 Shared 实参都与之冲突。字段复制落地时（#796），同根 Inout receiver 之后的复制由宿主报告范围外。
- 借用调用的结果只在两处投影：已证明来源的返回，以及满足前端准入子集的 Borrow 实参；借用局部的调用初值只接受源码声明、无 receiver 的被调方。carrier 结果（`View<T> from source`）不是 `CallableResultSource::Borrow`，一律报告范围外。
- 内核的借用局部（`BorrowOpen`/`BorrowUse`/`BorrowClose`）已支持整根与一级字段来源，派生借用由宿主折算到同一根与字段。

## 3. 设计

### R 两阶段 receiver

语义（Guide 10）：Inout receiver 在实参求值期间是 Reserved——允许只读访问（读取、复制、已完成的嵌套调用的 shared loan），禁止变异、新的独占借用与移出（L0135）；实参全部求值后激活，此时与仍存活的实参借用（交给被调的 Borrow 实参、Inout 实参）重叠即 L0135。普通实参位置的 `foo(&x, x.size)` 不适用。

内核：

- `CallUnit` 新增两阶段标记 `reserved_receiver: bool`：为真时第一个实参是方法的 Inout receiver，必须是整根（字段 receiver 不投影）。它与 K3 的 `Argument.receiver`（不可变 handle 的可写性）独立，可以同时成立。放在调用上而不是实参上：约束只涉及第一个实参，校验更简单；两者的改动面相当（`Op::CallUnit` 约 74 处、`Argument` 构造约 102 处，多为测试）。
- `check_call` 中，标记为两阶段的 receiver 仍按原规则检查可写性与可用性，并进入活跃借用表；之后的复制（K4 局部与字段复制）不与它冲突，Shared 与 Inout 实参照常冲突（这些借用持续到被调返回，激活时重叠）。冲突标注不变。
- 只由 `check_flow` 接纳，其余入口报告不支持（与写入、字段复制相同）。

宿主：

- Inout receiver 的根按 Shared 保留参与 `verify_shared_reuse`：实参求值中对该根只作 Shared 实参的嵌套操作照常投影（顺序调换不改变判定：读取本就先于激活）；移出、独占借用、写入与分块仍报告范围外（前端在嵌套处报 L0135，而调换后内核会在 receiver 处报不可用，主区间不同）。
- 删除 #796 的“copies a field of a root reserved by an inout receiver”，改发两阶段标记。

收益：语料 R 类前端接受的 `worker.update(worker.read())` 可判定；`worker.update(consume(worker))`（前端 L0135，嵌套移出）仍报告范围外；探针中的 `c.step(c.n)`、`p.step(lookp(p))`、`p.step(p.size())` 等可判定。S 类不在本文范围内（需要建模操作数内分支与外层调用的求值顺序）。

### C carrier 调用点

语义（Guide 12 N1a）：`View<T> from source` 交付新的内联描述符，延续 source 的根 loan；活跃的父、子、兄弟描述符与元素 loan 都保护同一根，存活期间根不可移出、drop、变异或独占访问。允许的位置：Borrow 形参与同步 Borrow 实参、表达式链、`for` source、显式 `borrow val`。

这与内核现有的借用局部持有一致（持有粒度同借用局部：整根或来源链的一级字段；字段粒度与 `for` 元素借用的交互在落地时用探针核实），内核不需要新操作：

- `borrow val v = take(xs, 2)`：投影为来源实参根（或一级字段）上的 `BorrowOpen`，与 `borrow val x = pick(h)` 相同；来源是 View 局部（`take(v, 1)`）时按派生借用继承父借用的根与字段。
- `for (x in take(xs, 2))`、`for (x in xs.take(2))`：投影为覆盖整个循环的隐藏借用，与字段来源的 `for` 相同。
- 作为 Borrow 实参立即使用：沿用现有的借用调用 Borrow 实参路径。

宿主改动：

- 结果来源识别同时接受 `CallableResultSource::Carrier`，来源取合同的唯一 source；来源为 receiver 的扩展函数（`borrow fun <T> List<T>.take(..): View<T> from this`）取 receiver 表达式。
- 借用局部调用初值放宽到标准库与导入的被调方（来源事实由前端给出，不依赖被调方的源码）。
- 前端以 L0163/L0164 拒绝的位置（普通 `val`、字段、返回到来源范围外等）继续报告范围外；宿主不复制这些准入规则。

收益：语料 C 类 10 个函数（全部前端接受；落地时用探针补负例：View 存活期间移出、变异、独占借用其根）。

### B 其他借用调用

- `map.requireValue(k)`：内建 receiver 借用调用作借用局部初值，来源为 receiver 根，同 C 的 receiver 来源。
- `observe(view(boxed, aux))`：借用结果交给可空形参。按现有 Borrow 实参路径投影，放宽“需要可空转换”的排除，前提是前端对它只作立即 Borrow 使用；落地前先用探针核实前端在哪些可空形状上报 L0162。

收益：3 个函数。已落地：可空转换只在 Copyable 结果交给其可空类型时于实参处复制（前端 `copies`），不放宽到其他可空形状；见开发计划“其他借用调用”。

### W 与 O（暂不做）

- W：12 个函数都是标准库 `ranges.ko` 的包装，函数体只转发 `take(this, count)` 或内建范围操作，前端全部接受，语料中没有负例。投影它们需要把返回 carrier 的来源证明接入现有的借用返回路径，验证价值低，排在 C 之后再评估。已落地（剩余分组 2）：见开发计划“carrier 结果函数体”。
- O：6 个前端负例是返回借用的来源证明（Guide 10 返回 origin），不是控制流冲突；其中两个（`wrapper-origin-wrong-leaf`、`wrapper-origin-wrong-branch`）已由独立的 `return_origin` 投影与 `origins` 测试覆盖。并入 `check_flow` 需要新的返回来源操作，另行设计。
- U：前端以 L0164 报告未支持，宿主报告范围外即与前端一致，不做。

## 4. 推进路线与依赖

| 步骤 | 依赖 | 覆盖 | 内核改动 |
|---|---|---|---|
| R 两阶段 receiver | 字段复制（#796） | R 1 个，及探针 | `CallUnit` 两阶段标记（已落地，见开发计划“两阶段 receiver”） |
| C carrier 调用点 | 字段持有（#795） | C 10 个 | 无（已落地，见开发计划“carrier 结果的调用点”） |
| B 其他借用调用 | C 的 receiver 来源 | B 3 个 | 无（已落地，见开发计划“其他借用调用”） |
| W carrier 函数体 | C | W 12 个 | 视来源证明而定 |

每步单独交付：先写失败的内核单元测试与宿主回归，再实现；宿主回归逐例与前端 `analyze_basic_unit_ownership` 核对；变异检查与新上下文复审后再合并。lambda 捕获（15 个）与本文独立，另行设计。

## 5. 验收

- 每步：内核与宿主全部测试、fmt、clippy、尺寸门禁、`check_docs` 通过；变异全部测出或写明无法测出的原因；新上下文复审在本步与基线上逐函数比对探针，无静默丢失。
- 语料：可对照数随每步增加，结论与主区间不一致保持 0，两次运行逐字节相同。
- 形式化：R 落地后，在字段有界穷举（`rust/tests/field_bounded_exhaustive.rs`）的字母表中加入两阶段 receiver 调用，参照模型按 Guide 10 写出 Reserved 与激活规则（已随 R 完成）。

## 6. 不做与未决

- 不做：前端 L0164 未支持的写法（U）；返回借用来源证明并入 `check_flow`（O，另行设计）；元素 place、部分移出、生产接入。
- 未决：W 是否值得投影；S 类（保留根后的分支操作数）是否随后建模求值顺序。
