# 离线所有权内核的字段级 place

> **性质**：非规范候选设计 · **状态**：未启用，待评审 · **读取时机**：仅在扩展离线所有权内核的调用实参、可变 place 或字段写入时 · **唯一真源**：现行语义仍以 [Guide](../guide/README.md) 为准

本文提出离线所有权内核（`scripts/loan_kernel/rust`）如何从“只认根局部”扩展到字段级 place，使 [Guide 10](../guide/10-ownership-borrowing-drop.md) 的可变 place 封闭规则与冲突矩阵能在控制流检查（`check_flow`）中判定。只涉及离线内核与其测试宿主，不涉及生产接入，也不改变语言语义。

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

## 2. 现状

- `check_flow` 的局部只能是移动专属类别（`validate_flow_locals` 拒绝 Copyable；该校验经 `validate_flow_input` 也被清理计划、逐条诊断等入口共用）。调用 `Op::CallUnit` 的实参 `Argument { local, span }` 只指向根局部；调用内的活跃借用按根局部记录（`ownership/loan.rs` 的 `ActiveLoans`），可写性只看 `Local.mutable`。
- `check_flow` 已有带一级字段的 `Op::CallSharedFieldOwn`；宿主把成员上的 shared 实参折算成根上的 Shared 借用（`general_input/expr.rs` 的 `member_root`）。
- 独立模块 `field_reborrow` 已实现“一次调用、单个根、一级字段”的判定，根分为 `ParentLoan(mode)` 与 `LocalOwner` 两种：Inout 实参落在不可写字段或 shared 父借用上报 L0134，同一字段先后出现且至少一方独占报 L0135。它没有接入 `check_flow`，也不处理根与字段之间的重叠。
- 借用局部与借用式 `for` 的持有表（[跨语句借用](offline-kernel-persistent-borrows.md)）同样按根记录，派生借用由宿主折算到根。

## 3. 设计

按基底能力分为六步（K0–K5），依赖关系见第 4 节。可变性在前端是静态判定（根绑定不是 shared、字段为 `var`），可用性（L0131）与冲突（L0135）另由有序检查给出；本设计保持这一分工，可变性判定不看当前可用性或活跃借用，`check_call` 现有的“不可变优先于不可用”的次序不变。

### K0 根能力

`Local.mutable` 不足以区分 shared 根：`val` 局部、Own 形参与 Borrow 形参都不可替换整值，但普通 class 字段的独占访问对前两者合法、对 Borrow 形参非法（前端 `dataflow/places.rs` 与 `receiver.rs` 判断“路径的根绑定不是 shared”，`checker/loan.rs` 判断“根的 parameter_mode 不是 Borrow”）。`Local` 增加根能力 `root: Owned | Exclusive | Shared`：

- `Owned`：局部与 Own 形参，现状的全部局部；
- `Exclusive`：Inout 形参槽，入口已初始化，不析构，可整值替换与独占再借；
- `Shared`：Borrow 形参槽，入口已初始化，不析构，不能整值替换。

`Exclusive` 与 `Shared` 根都不能移出 MoveOnly 值：Guide 10 要求 Inout 退出时调用者的 place 仍完整初始化，Borrow 形参不拥有值（两者前端均报 L0133）。由**内核**拒绝：对这两类根的 `Move`、Own 实参、`Transfer`/`BindOwn`/`ReplaceFrom` 的来源一律报 L0133 对应的拒绝，不再依赖宿主拦截（宿主现有的 Inout 消费拦截保留为第二道防线）。Copyable 值不受此限制：从这两类根复制 Copyable 值（K4）不改变可用性。

### K1 调用实参的一级字段

- 首版只交付一级字段（语料中 A 类全部是一级）：`Argument` 增加 `field: Option<usize>`，指向新增的字段表 `fields: Vec<FieldDecl>`；`None` 表示整个根局部，与现状相同。保持 `Copy`，现有构造点补 `field: None`。字段表沿用 `validate_field_table`（一个声明在同一实例化类型中只占一个下标），因此同一字段不会有两个身份，重叠判定不会因宿主重复建项而失效。
- 重叠：同一根的整根与任一字段重叠，同一字段与自身重叠，不同字段不重叠（Guide 10：同一 root 下首个不同字段代表可证明不重叠的存储）。调用内活跃借用表改为按 `(local, field)` 记录，查询时检查所有重叠项，冲突矩阵不变。
- 校验覆盖所有带 `Argument` 的 Op：字段的 owner 等于根的类型，实参类型等于字段类型；Own 实参、`ReplaceFrom`、`Transfer`、`BindOwn` 的来源只能是整根（字段移出由前端以 L0132 拒绝，宿主继续报告范围外）；`BorrowOpen` 带字段时按根记入持有表（见“与持有表的关系”）。
- `CallSharedFieldOwn` 保留，不在本步并入；K1 稳定后再评估。
- 多级路径（`h.c.f`）等语料出现时再扩展；在此之前宿主对多级字段报告范围外。

### K2 字段的可写性

可写性是静态判定：

- 整根：`Local.mutable`（源码 `var` 或 Inout 形参槽）。
- 字段 `r.f`：`f` 声明为 `var`，并且
  - 根类型是普通 class：根能力不是 `Shared`（不要求根可变：`val node` 可以 `&node.next`）；
  - 根类型是内联 value/enum：根本身可变（`val point` 的 `var` 字段仍不可变）。
- 类型类别是类型的事实：`Input` 增加与 `types` 平行的 `nominal: Vec<Nominal>`（`Class | Inline | Other`），由宿主按类型事实交付；内核从根的类型推导，不在字段或实参上重复携带。
- Inout 实参落在非可写 place 上报 `LOAN_IMMUTABLE`（前端 L0134）。`field_reborrow` 保留独立入口供既有测试使用，K2 后可改为调用同一判定。

### K3 不可变 handle 上的 Inout receiver

Guide 08：普通 class 的不可变 handle 可在 owner 可独占时调用 Inout method，callee 修改的是 payload 而非 handle。`Argument` 增加 `receiver: bool`，内核校验它只出现在调用的第一个实参上、形参为 Inout、实参是整根。receiver 的可写性按 K2 的普通 class 规则判定：根类型为 class 且根能力不是 `Shared` 即可，不要求根可变；根类型不是 class 时仍要求 `Local.mutable`。显式的 `&parser`（`receiver: false`）仍按整根可变性判定，不会把 Guide 10 禁止的 `&node` 整 handle 替换放过。字段 receiver（`h.p.step()`）首版报告范围外。

K3 只改 receiver 的可写性，不实现 Guide 10 的两阶段借用：receiver 仍在调用开始时立即独占。因此实参求值期间读取 receiver 根的调用（`list.add(list.size)`、`p.step(p.count)`）依赖预约阶段，首版继续报告范围外（宿主现有的“operand touches a root reserved by the same call”正是这一边界），验收中用这两种调用形态验证。实测（主干 `3da1c9a21` 前端）：`var xs` 上的 `xs.add(xs.size)` 接受，但用户类 `inout fun step(n: Int)` 的 `p.step(p.count)` 报 L0135，与 Guide 10 两阶段规定不一致，单独记录为前端待查问题，不在本提案处理。

### K4 Copyable 局部

- 只在 `check_flow` 接纳 `TypeClass::Copyable`；清理计划、逐条诊断等共用 `validate_flow_input` 的入口继续对 Copyable 局部报告范围外。
- Copyable 局部初始化后始终可用。按形参模式区分复制与借用：
  - **复制给 Own 形参**（以及 `Move`、`Transfer` 的来源、实参表达式中的普通读取）是一次**瞬时读取**：Guide 10 规定 `own` 接收独立副本，前端不为它登记 loan。它只与此刻已生效的独占借用冲突，不进入调用内活跃借用表，不阻止之后的 `&n`；
  - **作为 Borrow 实参交付**是共享借用，按 Shared 计入活跃借用表，持续到调用结束；
  - 两者都不改变可用性；跨语句的独占访问检查（`borrows::exclusive_accesses`）不把复制当作独占访问。
- 前端实测（主干 `3da1c9a21`）：`ownin(n, &n)`（`own a: Int, inout b: Int`）接受；`inown(&n, n)` 报 L0135（独占借用之后的复制）；`valin(n, &n)`（Borrow 形参在前）报 L0135；`sh(n, n)` 接受；`borrow val x = n; bumpi(&n)` 报 L0135，`borrow val x = n; take(n)` 接受。
- 宿主一旦给某个 Copyable 局部建槽，就投影它的**所有**用法：Value 实参、调用实参表达式内的读取、以它为根的借用局部 `BorrowOpen`；遇到无法投影的用法报告范围外。只为出现在独占位置（`&`、赋值目标）的 Copyable 局部建槽，其余 Copyable 值仍不跟踪。
- 同理，K1 允许 Copyable 字段的复制以 `Shared` 加字段交付：`f(c.n, &c.n)` 前端报 L0135。宿主现在对 Value 形参的 Copyable 字段不发实参，而“operand touches a root reserved by the same call”只挡住先前实参已占用根的情况，挡不住“先复制、后 `&`”；K1 落地时一并把这类复制作为 `Shared` 字段实参发出。

### K5 字段写入

- 新增 `Op::Write(Argument)`：对 place 的一次瞬时独占访问，要求可写（K2）、根可用、与持有表无冲突，不改变可用性。
- 写入时序：调用内活跃借用表只在单次 `check_call` 中存在，而宿主在外层 `CallUnit` 之前发出嵌套操作，独立的 `Write` 看不到同一外层调用中前面实参建立的借用。首版只支持**不在任何调用实参求值之中**的语句级写入（宿主的待完成调用栈为空时）；出现在调用实参内的写入（如 `f(&c.n, if (flag) { c.n = 1; 0 } else { 0 })`）报告范围外，验收中用该形态验证。
- 宿主对 `c.count = 5` 这类 Copyable 字段写入，以及 Copyable 局部或 Inout 形参的整值写入发出它；移动专属字段的写入需要先回收旧值，属于字段级替换，不在本步（继续报告范围外）。

### 宿主继续报告范围外的写法

前端对以下根或类型有专门规则，宿主不猜测：`Box` 值 owner 与 `Rc` receiver（前端一律判为不可变）、`this` 与隐式字段名为根、借用局部或 `for` binding 为根的字段访问、多级字段、字段 receiver。

### 与持有表的关系

借用局部与借用式 `for` 的持有表仍按根记录。字段实参或字段写入落在一个被持有的根上时，按根判定冲突，只会比前端更严：`borrow val x = h.left; visit(&h.right)` 前端接受，内核拒绝。这种差异在对照中可见（内核独有拒绝），不会静默接受；前提是 Copyable 根上的借用局部按 K4 发出 `BorrowOpen`。若语料中出现，再把持有表细化到字段。

## 4. 推进路线与依赖

| 基底 | 依赖 | 覆盖 |
|---|---|---|
| K0 根能力 | 无 | Borrow 形参根的前提 |
| K1 一级字段与重叠 | K0 | A 的冲突部分 |
| K2 字段可写性 | K0、K1；Copyable 的内联 value 根还依赖 K4 | A 的 L0134 部分 |
| K3 handle receiver | K0、K2 的可写性判定 | F |
| K4 Copyable 局部 | 无（字段复制部分依赖 K1） | B |
| K5 字段写入 | K1、K2；Copyable 写入依赖 K4 | C |

每步单独交付：先写失败的内核单元测试与宿主回归，再实现；宿主回归逐例与前端 `analyze_basic_unit_ownership` 核对。

## 5. 验收

- 内核单元测试：根能力三态；字段表校验（owner 与类型不符、Own/`ReplaceFrom` 带字段被拒）；整根与字段重叠、不同字段不重叠、shared 与 shared 相容；普通 class 与内联 value 的可写性差异；receiver 标志只能在第一个实参；Copyable 复制按 Shared 计入调用内冲突且不改变可用性。
- 宿主回归（期望值逐例与前端对照）至少包括：
  - `visit(h.left, &h.right)` 接受；`visit(h.left, &h.left)`、`pk(&h.right, h)`、`pp(h, &h.right)` 报 L0135；
  - `val point` 的 `&point.x` 报 L0134；`val node` 的 `&node.next` 接受；`own held` 的 `&held.right` 接受；
  - `relay(borrow held)` 的 `&held.right` 与 `fun relay(borrow p: Parser) { p.step() }` 报 L0134；
  - `val parser` 的 Inout receiver 接受，`parser` 被移出后报 L0131；`pp(hh, &hh.right)` 报 L0135 而非 L0134；
  - `val n` 的 `&n` 报 L0134；`inown(&n, n)`、`valin(n, &n)`、`f(c.n, &c.n)`（Borrow 形参）报 L0135；`ownin(n, &n)` 与 `sh(n, n)` 接受；`borrow val x = n; bumpi(&n)` 报 L0135；`borrow val x = n; take(n)` 接受；
  - Inout 形参与 Borrow 形参根上移出 MoveOnly 值由内核拒绝（L0133），从中复制 Copyable 值接受；
  - `xs.add(xs.size)`、`p.step(p.count)` 与调用实参内的字段写入报告范围外；
  - `c.count = 5` 在 `c` 被移出后报 L0131；借用局部持有期间的字段独占访问按根拒绝。
- 变异检查：重叠改为精确相等、根能力退回布尔、忽略 `nominal`、忽略 `receiver` 校验、Copyable 复制改为空操作、Own 复制改为持续到调用结束的共享借用、Borrow 交付改为瞬时读取、放开 Exclusive 根的 MoveOnly 移出、放开调用实参内的写入，均应被测出。
- 语料：对照数增加，结论不一致与主区间不一致保持 0，没有 panic，两次运行逐字节相同。
- 形式化：[形式化验证](offline-kernel-formal-verification.md)的 Lean 模型以根局部为单位，K1 之后补充“不同字段的独占借用互不影响、整根与字段重叠”的性质，有界穷举扩展到一级字段。

## 6. 不做与未决

- 不做元素 place（D）、调用内借用结果与 two-phase（E）、部分移出（G）、多级字段与字段 receiver。
- 未决：持有表是否随后细化到字段；`field_reborrow` 与 `CallSharedFieldOwn` 是否在 K2 后并入 `check_flow` 的判定。

## 7. 评审记录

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
