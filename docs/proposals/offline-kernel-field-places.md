# 离线所有权内核的字段级 place

> **性质**：非规范离线工程候选 · **状态**：未启用（不涉及生产接入）；离线内核中 K0–K5 已落地（#783、#784、#788、#790、#791、#793），持有表已细化到字段 · **读取时机**：仅在扩展离线所有权内核的调用实参、可变 place 或字段写入时 · **唯一真源**：现行语义仍以 [Guide](../guide/README.md) 为准

本文提出离线所有权内核（`scripts/loan_kernel/rust`）如何从“只认根局部”扩展到字段级 place，使 [Guide 10](../guide/10-ownership-borrowing-drop.md) 的可变 place 封闭规则与冲突矩阵能在控制流检查（`check_flow`）中判定。只涉及离线内核与其测试宿主，不涉及生产接入，也不改变语言语义。

K0–K5 各节已按落地实现改写，实现细节与验收数据以[开发计划](offline-kernel-development-plan.md)的对应各节为准。

## 1. 清单：语料中因此报告范围外的函数

数据来自 `projection_coverage` 在主干 `3da1c9a21` 上的结果（2,488 个函数中 929 个可对照）。下表把五类相关原因共 36 个函数按所需能力归类：

| 类别 | 典型写法 | 函数数 | 所需能力 | 本文范围 |
|---|---|---:|---|---|
| A 字段独占实参 | `visit(h.left, &h.right)`、`replace(&b.s, "new")`、`mutatePair(&pair.left, &pair.right)`、Inout/Borrow 形参 `held` 的 `&held.right` | 8 | 实参带字段路径；前缀重叠冲突；字段可写性 | 是（K1、K2） |
| F 不可变 handle 上的 Inout receiver | `val parser = Parser(..); parser.parseAll()` | 5 | 普通 class handle 的 payload 独占不要求绑定可变（Guide 08） | 是（K3） |
| B Copyable 局部的独占借用 | `var n = 1; bump(&n)`、`val number = 1; replace(&number, 2)` | 3 | 内核接纳 Copyable 局部，只参与可变性与冲突 | 是（K4） |
| C 写入字段或 Copyable 形参 | `c.count = 5`、`fun bump(inout x: Int) { x = x + 1 }` | 2 | 字段写入是一次瞬时独占访问 | 是（K5） |
| D 元素 place | `xs[0] = 10`、`inspectPair(list[0], list[0])`、`Array` 写入 | 5 | 元素身份与容器重分配（Guide 12 仍 deferred） | 否 |
| E 同一调用内的借用结果与 two-phase | `observe(view(s), view(s))`、`worker.update(worker.read())` | 9 | 调用内借用结果的持有、two-phase receiver | 否，另议 |
| G 部分移出 | `take(pair.first)`、`holders[0].payload` | 4 | 前端以 L0132、L0136 拒绝，宿主已报告范围外 | 否 |

本文覆盖 A、F、B、C，共 18 个函数，其中 A 类中以 Borrow 形参为根的一例预期仍由内核拒绝（L0134）。D、E、G 依赖的规则不同，不在本文范围。

## 2. 提案时的现状

以下是主干 `3da1c9a21`（K0 之前）的状态，保留作为设计的出发点。

- `check_flow` 的局部只能是移动专属类别（`validate_flow_locals` 拒绝 Copyable；该校验经 `validate_flow_input` 也被清理计划、逐条诊断等入口共用）。调用 `Op::CallUnit` 的实参 `Argument { local, span }` 只指向根局部；调用内的活跃借用按根局部记录（`ownership/loan.rs` 的 `ActiveLoans`），可写性只看 `Local.mutable`。
- `check_flow` 已有带一级字段的 `Op::CallSharedFieldOwn`；宿主把成员上的 shared 实参折算成根上的 Shared 借用（`general_input/expr.rs` 的 `member_root`）。
- 独立模块 `field_reborrow` 已实现“一次调用、单个根、一级字段”的判定，根分为 `ParentLoan(mode)` 与 `LocalOwner` 两种：Inout 实参落在不可写字段或 shared 父借用上报 L0134，同一字段先后出现且至少一方独占报 L0135。它没有接入 `check_flow`，也不处理根与字段之间的重叠。
- 借用局部与借用式 `for` 的持有表（[跨语句借用](offline-kernel-persistent-borrows.md)）同样按根记录，派生借用由宿主折算到根。

## 3. 设计

按基底能力分为六步（K0–K5），依赖关系与状态见第 4 节。可变性在前端是静态判定（根绑定不是 shared、字段为 `var`），可用性（L0131）与冲突（L0135）另由有序检查给出；本设计保持这一分工，可变性判定不看当前可用性或活跃借用，`check_call` 现有的“不可变优先于不可用”的次序不变。

### K0 根能力（已落地，#783）

`Local.mutable` 不足以区分 shared 根：`val` 局部、Own 形参与 Borrow 形参都不可替换整值，但普通 class 字段的独占访问对前两者合法、对 Borrow 形参非法（前端 `dataflow/places.rs` 与 `receiver.rs` 判断“路径的根绑定不是 shared”，`checker/loan.rs` 判断“根的 parameter_mode 不是 Borrow”）。`Local` 增加根能力 `root: Root::{Owned, Exclusive, Shared}`：

- `Owned`：局部与 Own 形参；
- `Exclusive`：Inout 形参槽，须可变，入口已初始化，不析构，可整值替换与独占再借；
- `Shared`：Borrow 形参槽（含省略模式），须不可变，入口已初始化，不析构，不能整值替换。

能力与可变性的组合由所有入口共用的结构校验检查。`Exclusive` 与 `Shared` 根都不能移出 MoveOnly 值：Guide 10 要求 Inout 退出时调用者的 place 仍完整初始化，Borrow 形参不拥有值（两者前端均报 L0133）。由**内核**拒绝：对这两类根的 `Move`、Own 实参、`Transfer`/`BindOwn`/`ReplaceFrom` 的来源一律报 `MOVE_BORROWED`，被拒绝的移出视为未发生；清理计划、逐条诊断等其余入口对这两类根报告不支持。宿主把 MoveOnly 的 Inout 形参槽标为 `Exclusive`（原有的移出拦截保留为第二道防线），K2 起把 Borrow 形参跟踪为 `Shared` 根。Copyable 值不受此限制：从这两类根复制 Copyable 值（K4）不改变可用性。

### K1 调用实参的一级字段（已落地，#784）

- 首版只交付一级字段（语料中 A 类全部是一级）：`Argument` 增加 `field: Option<FieldPlace>`，`FieldPlace { field: Field { owner, ty, span }, access }`（`access` 见 K2）；`None` 表示整个根局部，与原先相同。`Argument` 保持 `Copy`，现有构造点补 `field: None`。
- 字段身份随实参携带，不另设 `Input.fields` 表：结构校验收集全部字段实参，按 `validate_field_table`（允许完全相同的行）保证同一声明在同一所属类型中只有一个身份，效果与字段表相同，重叠判定不会因宿主重复建项而失效，也免去改动 `Input` 的全部构造点。
- 重叠：同一根的整根与任一字段重叠，同一字段与自身重叠，不同字段不重叠（Guide 10：同一 root 下首个不同字段代表可证明不重叠的存储）。调用内活跃借用表按（根, 字段声明区间）记录，查询时检查所有重叠项，冲突矩阵不变。
- 校验：字段只出现在 `CallUnit` 的 Shared 与 Inout 实参上，所属类型须是根的类型，形参取字段类型；Own 实参、`ReplaceFrom` 来源、`BorrowOpen` 来源与 `CallSharedFieldOwn` 实参带字段一律无效（字段移出由前端以 L0132 拒绝，宿主继续报告范围外）。与原设计不同，`BorrowOpen` 当时不接收字段，借用局部由宿主折算到根；K5 之后细化到字段（见“与持有表的关系”）。
- 宿主只对根类型在本文件主构造器中声明的字段投影，其余形状沿用原有处理。Borrow 字段实参的诊断区间从字段名开始，使 L0131 与前端对齐；代价是 L0135 中前端标在整个成员表达式、内核标在字段名，双方都拒绝，主区间差异可见。
- `CallSharedFieldOwn` 保留，未并入。
- 多级路径（`h.c.f`）等语料出现时再扩展；在此之前宿主对多级字段报告范围外。

### K2 字段的可写性（已落地，#788）

可写性是静态判定：

- 整根：`Local.mutable`（源码 `var` 或 Inout 形参槽）。
- 字段 `r.f`：`f` 声明为 `var`，并且
  - 根类型是普通 class：根能力不是 `Shared`（不要求根可变：`val node` 可以 `&node.next`）；
  - 根类型是内联 value/enum：根本身可变（`val point` 的 `var` 字段仍不可变）。
- 可写规则随字段交付：`FieldPlace.access` 取 `FieldAccess::{ReadOnly, Payload, Inline}`，分别对应 `val` 字段、普通 class 的 `var` 字段与其余类型的 `var` 字段。原设计中与 `types` 平行的 `Input.nominal` 表没有采用：规则是字段声明及其所属 classifier 的事实，随字段携带即可沿用 `validate_field_table` 的附加标志，校验同一声明在一份输入中只有一种规则，也免去改动 `Input` 的全部构造点。代价是内核不能独立核对类别，由宿主按声明交付。
- Inout 实参落在非可写 place 上报 `LOAN_IMMUTABLE`（前端 L0134）。Borrow 形参（含省略模式）作为 `Shared` 根接入：移出报 `MOVE_BORROWED`（L0133），整根与字段的独占借用报 `LOAN_IMMUTABLE`。`field_reborrow` 保留独立入口供既有测试使用。

### K3 不可变 handle 上的 Inout receiver（已落地，#790）

Guide 08：普通 class 的不可变 handle 可在 owner 可独占时调用 Inout method，callee 修改的是 payload 而非 handle。沿用 K2 不设 `nominal` 表的做法，`Argument` 增加 `receiver: bool`，标出**普通 class handle 的 Inout receiver**：类别由宿主按 receiver 表达式（智能转换后）的类型判定后交付（前端 `is_mutable_receiver_place`），内核校验标志只出现在 `CallUnit` 的第一个实参上、形参为 Inout、实参是整根，`ReplaceFrom` 与 `BorrowOpen` 的来源不带标志。带标志时只要求根能力不是 `Shared`，不要求根可变；不带标志的整根仍按 `Local.mutable` 判定，内联 value 的 receiver 与显式的 `&parser` 因此仍不可写，不会把 Guide 10 禁止的 `&node` 整 handle 替换放过。标志只改可写性，可用性与借用冲突不变。字段 receiver（`h.p.step()`）首版报告范围外。

K3 只改 receiver 的可写性，不实现 Guide 10 的两阶段借用：receiver 仍在调用开始时立即独占。实参是读取 receiver 根的调用（`p.skip(p.peek())`，前端接受）时依赖预约阶段，由宿主的“operand touches a root reserved by the same call”报告范围外。实参是 receiver 根的字段（`p.step(p.count)`）时按 K1 的字段实参投影：前端报 L0135，内核报冲突，双方都拒绝，主区间差异即 K1 所记。实测（主干 `3da1c9a21` 前端）：`var xs` 上的 `xs.add(xs.size)` 接受，用户类 `inout fun step(n: Int)` 的 `p.step(p.count)` 报 L0135。后经核实，这里的 `n: Int` 是 Borrow 形参，实参借用持续到被调返回，激活时与 receiver 重叠，报 L0135 符合 Guide 10；“前端不一致”的记录不成立（见[调用结果提案](offline-kernel-call-results.md) §1）。两阶段 receiver 随后落地（开发计划“两阶段 receiver”），`p.skip(p.peek())` 由内核判定。

### K4 Copyable 局部（已落地，#791）

- 只在 `check_flow` 接纳 `TypeClass::Copyable`；清理计划、逐条诊断等共用 `validate_flow_input` 的入口继续对 Copyable 局部报告范围外。
- Copyable 局部初始化后始终可用。对 Copyable place 的使用只分两种，按形参模式区分，**两者都不改变可用性**：
  - **复制**：交给 Own 形参（Value 实参），作 `Move`、`Transfer` 的来源，或在实参表达式中被普通读取。Guide 10 规定 `own` 接收独立副本，前端不为它登记 loan，因此复制是一次**瞬时读取**：只与此刻已生效的独占借用冲突，不进入调用内活跃借用表，不阻止之后的 `&n`；
  - **共享借用**：作为 Borrow 实参交付，或建立借用局部 `borrow val x = n`。在调用内按 Shared 计入活跃借用表，持续到调用结束；借用局部持有到最后一次使用。
- 跨语句的独占访问检查（`borrows::exclusive_accesses`）不把复制当作独占访问。
- 前端实测（主干 `3da1c9a21`）与上述区分一致：复制在前 `ownin(n, &n)`（`own a: Int, inout b: Int`）接受，独占借用之后复制 `inown(&n, n)` 报 L0135；共享借用在前 `valin(n, &n)` 报 L0135，两个共享借用 `sh(n, n)` 接受；借用局部持有期间 `bumpi(&n)` 报 L0135，复制 `take(n)` 接受。
- 宿主一旦给某个 Copyable 局部建槽，就投影它的**所有**用法：复制、共享借用与以它为根的借用局部 `BorrowOpen`；遇到无法投影的用法报告范围外。只为出现在独占位置（带 `&` 的实参、用户方法的 Inout receiver）的 Copyable 局部与形参建槽，赋值目标不单独触发建槽，其余 Copyable 值仍不跟踪；Copyable 跟踪槽允许复合赋值（整值写入）。
- lambda 体不逐项投影：体内有独占位置，或引用外层 `var` Copyable 局部的 lambda 报告范围外。落地复审发现，这两种 lambda 在主干上会被静默接受：体内只涉及 Copyable 值的借用错误（`{ var n = 1; two(&n, &n) }`）被整体跳过，共享捕获 `var n` 后在闭包存活期间写入 `n` 也看不到。
- 字段同理。Copyable 字段的共享借用已随 K1 作为 `Shared` 字段实参投影（`valin(c.n, &c.n)` 双方都拒绝）。Copyable 字段的复制目前不发实参：复制在独占借用之前（`ownin(c.n, &c.n)`）双方接受；在同根的独占借用之后，宿主以“operand touches a root reserved by the same call”报告范围外，同一字段（`inown(&c.n, c.n)`，前端 L0135）和不同字段（`inown(&c.n, c.m)`，前端接受）都是如此。K4 首版未实现字段复制；随后落地：Copyable 字段的值实参投影为带字段的 Own 实参，按瞬时读取判定，只与同一调用中已生效、重叠的 Inout 冲突（见开发计划“Copyable 字段的复制”）。同根的 Inout receiver 之后的字段复制（`c.step(c.n)`）随两阶段 receiver 落地由内核判定。
- 已知可见差异（双方都拒绝）：借用局部持有期间对不可变根 `&n`，前端报 L0134，内核先报借用局部冲突（移动专属值原本如此）；共享成员实参与同一调用中先前的独占借用冲突时，主区间差异同 K1。

### K5 字段写入（已落地，#793）

- 新增 `Op::Write(Argument)`：对 Copyable place（根的一级字段，或 Copyable 根整值）的一次瞬时独占访问，不改变可用性。判定次序同前端：先可写性（字段规则同 K2 的 Inout 字段实参，整值按根可变性；L0134），再与持有中借用局部的冲突（L0135），最后根可用（L0131）。只由 `check_flow` 检查。
- 写入时序：调用内活跃借用表只在单次 `check_call` 中存在，而宿主在外层 `CallUnit` 之前发出嵌套操作，独立的 `Write` 看不到同一外层调用中前面实参建立的借用。首版只支持**不在任何调用实参求值之中**的写入（宿主的待完成调用栈为空时）；出现在调用实参内的写入报告范围外。
- 宿主对跟踪槽一级 Copyable 字段的赋值与复合赋值、Copyable 跟踪槽的整值赋值发出它。赋值目标与字段赋值目标的根也是 K4 的独占位置，其中的 Copyable 局部与形参建槽，`fun f(x: Int) { x = 1 }`（L0134）、借用局部持有期间写 `var n`（L0135）因此可判定。
- 继续报告范围外：移动专属字段的写入（须回收旧值，属于字段级替换）；多级字段；右值为借用局部。落地时根上存在以字段开启的借用局部的字段写入也报告范围外，持有表细化到字段后改由内核判定（见“与持有表的关系”）。
- 已知可见差异（双方都拒绝）：右值读取已移出的根（`take(c); c.n = c.n`）时，前端标在右值的读取，内核按最小区间标在写入目标；循环中写入与移出的组合，主区间差异同既有循环诊断。

### 宿主继续报告范围外的写法

前端对以下根或类型有专门规则，宿主不猜测：`Box` 值 owner 与 `Rc` receiver（前端一律判为不可变）、`this` 与隐式字段名为根、借用局部或 `for` binding 为根的字段访问、多级字段、字段 receiver。

### 与持有表的关系

K5 之前，借用局部与借用式 `for` 的持有表按根记录，字段访问落在被持有的根上时按根判定冲突，只会比前端更严（`borrow val x = h.left; visit(&h.right)` 前端接受，内核拒绝）。K5 之后持有表细化到字段：`BorrowOpen` 的来源可以带一级字段，持有表记录根与字段，排他访问（Inout 字段实参与字段写入）也带字段，重叠规则同 K1（整根与任一字段重叠，同一字段与自身重叠）。宿主取来源链的第一级字段（`h.left.id` 记 `h.left`），借用调用取来源实参的链（`pickr(h.left)`），派生借用沿用父借用的字段；字段解析不出时按整根。Copyable 来源的 `for`（含移动专属根的 Copyable 字段 `c.rg`）是复制，不开启借用。

## 4. 推进路线与依赖

| 基底 | 依赖 | 覆盖 | 状态 |
|---|---|---|---|
| K0 根能力 | 无 | Borrow 形参根的前提 | 已落地（#783） |
| K1 一级字段与重叠 | K0 | A 的冲突部分 | 已落地（#784） |
| K2 字段可写性 | K0、K1；Copyable 的内联 value 根还依赖 K4 | A 的 L0134 部分 | 已落地（#788） |
| K3 handle receiver | K0、K2 的可写性判定 | F | 已落地（#790） |
| K4 Copyable 局部 | 无（字段复制部分依赖 K1） | B | 已落地（#791；字段复制随后落地） |
| K5 字段写入 | K1、K2；Copyable 写入依赖 K4 | C | 已落地（#793） |

每步单独交付：先写失败的内核单元测试与宿主回归，再实现；宿主回归逐例与前端 `analyze_basic_unit_ownership` 核对；变异检查与新上下文复审后再合并。

## 5. 验收

已落地的 K0–K5 的验收记录（测试、变异、复审与语料数字）见开发计划各节。语料可对照数：K0 前 929（本文统计时）→ K2 后 1519 → K4 后 1526 → K5 后 1551，结论与主区间不一致均为 0。

- 形式化：[形式化验证](offline-kernel-formal-verification.md)的 Lean 模型以根局部为单位，补充“不同字段的独占借用互不影响、整根与字段重叠”的性质仍待补。Rust 有界穷举已扩展到一级字段（`rust/tests/field_bounded_exhaustive.rs`，见开发计划“一级字段的有界穷举”）。

## 6. 不做与未决

- 不做元素 place（D）、调用内借用结果与 two-phase（E，另见[调用结果提案](offline-kernel-call-results.md)）、部分移出（G）、多级字段与字段 receiver。
- 未决：`field_reborrow` 与 `CallSharedFieldOwn` 是否并入 `check_flow` 的判定（K2 落地后仍保留独立入口）；是否为借用局部来源上的 Copyable 局部建槽；移动专属字段的写入（字段级替换）。

## 7. 评审记录

以下为提案阶段的评审记录，保留原文；其中“`nominal` 表”与“字段表”两项在落地时改为随字段携带（见 K1、K2），K4 关于复制的处理以第三轮为准。

新上下文评审（只读，对照 Guide 10、Guide 08、内核与前端源码，并用主干 `3da1c9a21` 的 `kovenc` 实测探针）结论为“需修改后合入”，以下各条已在本稿中处理：

| 评审意见 | 处理 |
|---|---|
| Borrow 形参根用 `mutable: false` 表示，与 `val`、Own 形参无法区分，K2/K3 会接受 `&held.right` 与 Borrow 根上的 `p.step()`（静默丢失） | 新增 K0 三态根能力；K2/K3 改为“根能力不是 Shared” |
| Copyable 复制与读取在前端是持续到调用结束的 shared 访问；当作空操作会漏掉 `h(&n, n)`、`f(c.n, &c.n)`，当作独占会误拒 `borrow val x = n; take(n)` | K4 写明按 Shared 计入调用内冲突、不计入跨语句独占访问，并要求完整投影 Copyable 局部的用法 |
| 可变性混入了可用性与冲突，会改变诊断码与优先级 | 可变性改为静态判定，可用性与冲突走现有路径 |
| place 树没有唯一性校验，`ReplaceFrom` 等 Op 可借字段移出 | 首版收窄为一级字段并复用字段表身份；所有带 `Argument` 的 Op 校验字段合法性 |
| 放开 `validate_flow_locals` 会波及清理计划等入口 | 只在 `check_flow` 接纳 Copyable |
| `owner_inline` 与 `payload` 内核无法核对 | 改为按类型的 `nominal` 表与可校验的 `receiver` 标志 |
| 宿主范围边界未写全（Box、Rc、`this`、借用局部根等） | 新增“宿主继续报告范围外的写法” |
| 现状遗漏 `CallSharedFieldOwn`；多级 place 与两级穷举过度设计；依赖表遗漏 | 补入现状；首版只做一级；依赖表补 K0 与 K4 依赖 |

第二轮（外部审阅，基于 head `b089ecf`，静态）提出 4 项 P2，核实与处理如下：

| 审阅意见 | 核实 | 处理 |
|---|---|---|
| K4 把复制给 Own 形参也当作持续到调用结束的共享借用，会误拒 `f(n, &n)` | 前端实测 `ownin(n, &n)` 接受，`inown(&n, n)`、`valin(n, &n)` 报 L0135 | K4 按形参模式区分瞬时读取与共享借用 |
| K3 未说明依赖两阶段借用的 receiver 调用 | Guide 10 规定两阶段；前端对 `xs.add(xs.size)` 接受，对 `p.step(p.count)` 报 L0135（与 Guide 不一致，另行记录） | 首版把实参触及 receiver 根的调用排除在范围外，并纳入验收 |
| K0 只禁止从 Shared 根移出，Exclusive 根的 MoveOnly 移出由宿主拦截 | 内核接受 Own 交付并清空槽位，属实 | 改由内核对两类根拒绝 MoveOnly 移出，保留 Copyable 复制 |
| K5 的 `Write` 看不到同一外层调用中前面实参的借用 | 宿主先发嵌套操作再发外层 `CallUnit`，属实 | 首版只支持语句级写入，调用实参内的写入报告范围外 |

第一轮评审核实为正确的部分：重叠判定与 Guide 10 一致；Borrow 根上 `&held.right` 报 L0134；普通 class 与内联 value 的可写性区分；持有表按根只会更严；第 1 节的分类与算术自洽（数字未由评审重跑）。

第三轮（K0–K2 落地后的修订）：

| 意见 | 处理 |
|---|---|
| 提案仍把独立字段表与 `Input.nominal` 写成实现设计，落地用的是 `FieldPlace` 携带字段与访问规则 | 状态改为“K0–K2 已落地 / K3–K5 候选”；K0–K2 按落地实现改写，K3 改为随标志交付类别 |
| K4 的复制与共享借用表述不统一：K4 正文区分瞬时读取与共享借用，K1 的字段条目把 Borrow 实参称作“复制”，验收与第一轮记录仍写“复制按 Shared 计入” | K4 统一为“复制（瞬时读取）/共享借用（持续到调用结束）”两类，按形参模式区分；字段条目、验收与变异清单改用同一表述 |
| K3 预期 `p.step(p.count)` 报告范围外 | 实测按 K1 字段实参投影、双方都拒绝；只有实参为调用（`p.skip(p.peek())`）时报告范围外 |
