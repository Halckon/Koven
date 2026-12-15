# 离线所有权内核的闭包捕获

> **性质**：非规范离线工程候选 · **状态**：未启用（不涉及生产接入） · **读取时机**：仅在扩展离线所有权内核对 lambda 捕获、闭包局部或闭包逃逸的投影时 · **唯一真源**：现行语义仍以 [Guide](../guide/README.md) 为准

本文是离线所有权内核（`scripts/loan_kernel/rust`）与测试宿主（`scripts/loan_kernel/phase2_replay`）对 lambda 捕获的扩展设计，依据 [Guide 07 Closure Capture](../guide/07-calls-lambdas-closures.md#closure-capture-与跨线程转移) 与 [Guide 10](../guide/10-ownership-borrowing-drop.md)。只涉及离线内核与其测试宿主，不涉及生产接入，也不改变语言语义。[字段级 place](offline-kernel-field-places.md) 与[调用结果](offline-kernel-call-results.md)是本文的前提。

## 1. 清单：语料中因此报告范围外的函数

语料与统计口径同[字段级 place](offline-kernel-field-places.md)；宿主原因为“lambda captures a tracked value / owns move-only values / borrows exclusively”，共 18 个，前端结论逐个取自同一单元上的 `analyze_basic_unit_ownership`（2026-12-11）。

| 类 | 写法 | 前端 | 函数 |
|---|---|---|---|
| I 立即实参 | `apply({ v -> sum = sum + v }, sum)`、`each(xs) { sum = sum + it }`、`runTwice({ x = x + 1 })`、`Array<UByte>(n, { i -> textByteAt(source, i) })` | 接受 5，L0135 1 | 6 |
| M move 闭包 | `move { s == "x" }` 作返回值、`thread(move { tx.send(..) })`、`move { a + old }` 绑定后调用；`move { inspect(item) }` 捕获 Borrow 形参 | 接受 4，L0138 2 | 6 |
| L 闭包局部 | `val action = { show(holder.text) }; action(); action()`；`val borrowed = { .. }; run(borrowed)`；`return borrowed` | 接受 2，L0137 1 | 3 |
| Y lambda 体自身 | 体内自己的移动专属局部（`{ val source = make(); observe(source) }`），体内对自身 `inout` 形参的独占使用 | 接受 3 | 3 |

I、M、L 三类的困难在捕获本身；Y 类没有捕获或捕获无关，困难在 lambda 体作为独立的被调方要单独分析。

## 2. 前端事实

### 捕获事实

前端的捕获分析（`ownership_checking/compilation_unit/capture.rs`）只用名称解析、类型与 AST：

- 捕获集合：lambda 内解析到 lambda 外局部、形参、`for`/解构绑定的自由名称引用，按符号去重；无前缀字段引用规范化为 `this` 捕获。
- mode：有 `move` 前缀为 Owned，否则为 Shared。effect：Shared 为 Borrow；Owned 按类型为 Copy（Copyable）或 Move（移动专属）。
- 权限：Shared 捕获在 lambda 体内被直接赋值（`assignment_demands`）时为 Exclusive，即 mutating closure。

这些事实只在分析成功时随产物导出（`product.rs` 中 `successful` 为假时 `captures` 为空），而前端拒绝的函数恰是对照的重点，因此宿主不能读产物，需按同样规则自行推出；测试中在前端接受的函数上，把宿主推出的捕获与产物的 `captures_of` 逐项比对，防止规则漂移。

### loan 的持有与结束（实测）

以下为同一单元上的前端结论，`h: Res` 为移动专属类，`x` 为 `var Int`，`run(f: () -> Unit)`、`keep(own f: () -> Unit)`：

1. 立即实参：loan 持续到调用返回，与同一调用的其他实参按调用内冲突判定。`run({ look(h) }); eat(h)` 接受；`withr({ look(h) }, h)`（Borrow 形参）接受；`withe({ look(h) }, h)`（Own）、`withi({ look(h) }, &h)`、`apply({ v -> x = x + v }, x)`、`two({ x = x + 1 }, { pi(x) })` 报 L0135，主区间在后一个实参。
2. 共享闭包局部：持有到最后一次使用。`val a = { look(h) }; a(); eat(h)` 接受，`eat(h); a()` 报 L0135；未使用即结束；`if` 中使用后照常结束。在 `for`/`while` 内使用则持有到作用域结束（`for (..) { a() }; eat(h)` 报 L0135），与借用局部相同（`borrow val t = h; for (..) { look(t) }; eat(h)` 同样报 L0135）。捕获期间读 `h` 接受；`var h` 时 `bump(&h)` 报 L0135。
3. mutating 闭包局部：持有到最后一次使用，期间读写 `x` 报 L0135（`pi(x); a()`、`x = 5; a()`）；**在循环内使用后，循环结束即释放**（`for (..) { a() }; pi(x)` 接受），与共享闭包局部不同。
4. 闭包值的移动与嵌套：`val b = a` 之后持有随 `b`；被另一闭包捕获（`val b = { a() }`）时持有到作用域结束（`b(); eat(h)` 报 L0135）；`var` 闭包局部被重新赋值即释放。
5. 逃逸：共享或 mutating 闭包 `return`、交给 Own 形参（`keep(a)`、`keep({ look(h) })`）、写入字段或被 move 闭包捕获报 L0137。
6. 字段引用捕获整根：`{ look(h.r) }` 存活期间 `h.n = 3` 报 L0135。
7. 体内：移出捕获值报 L0133（`run({ eat(h) })`、`run({ val q = h })`）；捕获 `inout` 形参后赋值报 L0135；捕获本函数局部 `var`（Copyable 或具体类）后赋值接受；捕获借用局部报 L0164。
8. move 闭包：Copy 为快照，源仍可读写（`val a = move { pi(n) }; n = 4; a()` 接受）；Move 移出源（之后读 L0131）；从 Borrow/Inout 形参移动专属值报 L0138。move 闭包可绑定、返回、交给 Own 形参。

### 与 Guide 的核对

Guide 07 规定闭包 loan“持续到该 closure 值的 ASAP drop point”，即按 owned 值的 ASAP 规则结束；Guide 10 的 ASAP 规则在 loop 上是“仍可能在后续迭代使用的 owner 保持 live，只有离开 loop 的边……可以析构”。借用局部则不同：Guide 10 明确普通借用结果的终止“不能以 owned ASAP 推定”，保守持有到作用域结束有依据。据此：

- mutating 闭包局部在循环结束释放（第 3 条）与 Guide 一致。
- 共享闭包局部在循环内使用后持有到作用域结束、并以 L0135 拒绝（第 2 条），比 Guide 更严：前端按借用局部处理了它。共享捕获的权限弱于独占捕获，没有理由活得更久。记为前端待查项，不写进内核。
- 被另一闭包捕获时持有到作用域结束（第 4 条）属于 Guide 10 写明不做的“完整跨闭包 NLL 证明”，前端保守有依据。

## 3. 设计

### 内核：独占借用局部（L0）

`BorrowOpen` 增加独占标记。独占持有期间，与之重叠的一切访问都冲突：除现有的排他访问（移动、替换、Own 与 Inout 实参、关闭存储、字段写入）外，还包括读取（Shared 实参、Copyable 的复制）与在重叠 place 上开启借用局部；独占与共享持有互相冲突。开启独占持有要求根可写（本函数的可变局部）。只由 `check_flow` 接纳，与两阶段 receiver 的门控方式相同。有界穷举的字母表加入独占持有，参照模型按第 2 节第 2、3 条写出。

内核不增加“逃逸”事件：逃逸位置由宿主报告范围外（见下）。

### 宿主：立即实参（L1）

- lambda 直接作调用实参、对应形参为 Borrow 时，每个捕获在 lambda 的实参位置投影为一个调用操作数：共享捕获为根上的 Shared 实参，mutating 捕获为根上的 Inout 实参；调用返回后不保留。第 2 节第 1 条的冲突由现有的 `check_call` 判定，不改内核。被调方为源码声明的函数，或参数模式已知的内建操作（容器与 `Array` 的 initializer）。
- move 闭包在形成处：Copy 捕获为读取，Move 捕获为 `Move`；源为借用形参时报告范围外（前端 L0138）。move 闭包值没有 loan，可交给任意模式的形参或作返回值。
- 形参为 Own（L0137）、mutating 捕获的是 `inout` 形参或字段（前端 L0135）、捕获借用局部（L0164）、`this` 捕获，均报告范围外。

### 宿主：闭包局部（L2，依赖 L0）

- `val a = { .. }`（无 `move`、有捕获）作为一个持有者：在 lambda 末尾对每个捕获的根开启一个共享或独占持有；`a()` 与把 `a` 作 Borrow 实参都对它的全部持有发 `BorrowUse`；关闭点沿用借用局部的最后使用规则，共享持有在循环内使用时持有到作用域结束。
- 闭包持有的终止统一按 Guide 的 ASAP 规则：最后一次使用之后结束，在循环内使用时于离开循环的边结束，共享与 mutating 相同（与借用局部的“循环内使用则持有到作用域结束”不同，不能直接复用借用局部的关闭点）。共享闭包局部在循环内使用的写法，前端比 Guide 更严（第 2 节“与 Guide 的核对”），宿主以单独的原因报告范围外，不计入对照。
- 闭包局部的移动、被另一闭包捕获、`var` 闭包局部，以及逃逸位置（`return a`、`keep(a)`、字段写入）报告范围外；后者由借用局部已有的“交出借用局部”处理自然得到。

### 宿主：捕获推导与体内检查（L1、L2 共用）

- 捕获集合、mode、effect 与独占按第 2 节“捕获事实”推出；只接受直接名称的赋值目标，其余赋值形状报告范围外。
- lambda 体不投影到外层的 Input，但须保证体内对捕获值的非法使用不被静默接受：在体内把捕获名视为借用值试投影，凡移出（L0133）或对共享捕获的独占使用都报告范围外；体内自己的移动专属局部与独占位置沿用现有的范围外处理（Y 类留待 L3）。

### lambda 体（L3）

Guide 07 把 lambda 作为 callable：捕获是它的绑定，`return` 退出最近的 lambda。前端也这样检查（`checker/closure.rs::check_lambda`）：外层只处理捕获的形成与 loan，lambda 体从空状态起按独立的 callable 检查一次；lambda 形参按函数类型的形参模式建立，共享捕获登记为不可拥有（体内移出报 L0133），全部捕获登记为不可变捕获（体内对捕获根的独占使用报 L0135）。L3 对齐这一结构：lambda 体投影成单独的 Input，外层 Input 保持 L1、L2 的投影不变。

- **判定的合并**：一个函数的结论是外层与各 lambda 体 Input 的合并：任一范围外则整个函数范围外；否则任一拒绝即拒绝，主区间取最靠前者（前端按源码次序报告，实测一致）。宿主的 `Projection` 不再直接暴露单个 Input，只经合并判定取用，避免调用方只检查外层而漏掉体内的拒绝。
- **体内 Input**：lambda 形参按函数类型的形参模式建槽（与具名函数形参相同，含隐式 `it`），末尾的表达式语句是结果值，`return` 是普通的返回边。体内的嵌套 lambda 在体的 Builder 中按 L1、L2 处理，自然得到“从紧邻的外层环境捕获”（Guide 07）。

分两步：

- **L3a**：不捕获跟踪值的 lambda（外层看不到任何跟踪槽）。体内自己的局部与形参由体的 Input 判定，取代原先“体内有移动专属值或写入即范围外”的处理；对 lambda 外符号的赋值与独占借用、字段等其他形状的赋值目标报告范围外。
- **L3b**：捕获跟踪值的 lambda。捕获按绑定建槽：共享捕获为不可变 `Root::Shared`，mutating 捕获为可变 Copyable `Root::Owned`，move 捕获为不可变 `Root::Owned`；取代 L1、L2 对体内捕获使用的试投影。体内对捕获根的独占使用（除 mutating 捕获自身的直接赋值）前端一律报 L0135，内核对 mutating 捕获的 `&x` 会接受，因此保留 L1 的独占位置闸门，只针对捕获根。move closure 体内移出移动专属捕获：Guide 只规定 borrowed closure 不能移出捕获，对 move closure（可被多次调用）未作规定，前端接受；按规范未定义报告范围外，记为待查项。

## 4. 推进路线与依赖

| 步骤 | 依赖 | 覆盖上限 | 内核改动 |
|---|---|---|---|
| L1 立即实参与 move 闭包 | 无 | I 6，M 4–6 | 无（已落地，见开发计划“闭包捕获的立即实参与 move 闭包”） |
| L0 独占借用局部 | 无 | 内核单元测试与有界穷举 | `BorrowOpen` 独占标记（已落地，见开发计划“独占借用局部”） |
| L2 闭包局部 | L0、L1 | L 2–3 | 无（已落地，见开发计划“闭包局部”） |
| L3a 不捕获跟踪值的 lambda 体 | L1、L2 | Y 3 | 无（单独的 Input；已落地，见开发计划“lambda 体”） |
| L3b 捕获跟踪值的 lambda 体 | L3a | 取代 L1、L2 的体内试投影 | 无（已落地，见开发计划“捕获的 lambda 体”） |

“覆盖上限”指这些函数不再因 lambda 报告范围外；其中较大的函数（如 `query_pipeline`、`worker_pipeline` 的 `main`）可能仍有其他原因。M 类的两个 L0138 视借用形参移出的处理而定，可能保持范围外。

每步单独交付：先写失败的内核单元测试与宿主回归，再实现；宿主回归逐例与前端核对；变异检查与新上下文复审后再合并。

## 5. 验收

- 每步：内核与宿主全部测试、fmt、clippy、尺寸门禁、`check_docs` 通过；变异全部测出或写明无法测出的原因；新上下文复审在本步与基线上逐函数比对探针，无静默丢失。
- 捕获推导：在前端接受的回归与探针上，宿主推出的捕获集合、mode、effect 与独占和前端产物逐项一致。
- 语料：可对照数随每步增加，结论与主区间不一致保持 0，两次运行逐字节相同。
- 形式化：L0 落地时，有界穷举加入独占持有。

## 6. 不做与未决

- 不做：内核的逃逸事件。L0137 与借用结果的 L0163 是同一份“持有者不得活过所在 callable”的合同，若以后建模，应为两者统一设计，而不是为闭包单设；当前位置前端已结构化拒绝，语料收益接近 0。另不做 `this` 捕获、闭包局部的移动与嵌套闭包、`var` 闭包局部、跨线程交付（`Transferable`，L0139）与生产接入。
- 前端待查：共享闭包局部在循环内使用后持有到作用域结束（`val a = { look(h) }; for (..) { a() }; eat(h)` 报 L0135），比 Guide 07/10 更严，见第 2 节“与 Guide 的核对”。
