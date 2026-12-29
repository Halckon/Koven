# SPEC-1564：汇合后的不返回调用与枚举载荷的借用

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对不返回路径搬运哪些所有者、块内借用何时失效，或枚举载荷能否就地借出时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1523](1523-v1-accepted-source-lowering.md)、[SPEC-1563](1563-v1-place-and-temporary-operands.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

真实程序复写暴露的缺口：`kovenc check` 通过，`kovenc build` 报 `UnsupportedNode` 或 `InvalidModel`。

## 范围

| 写法 | 原因 | 现在 |
|---|---|---|
| `fail("x" + s, if (c) "a" else "b")`，`fail` 返回 `Nothing` | 跨块搬运只认字面量 `String` 的借用 | 任何本块形成的借用都连同所有者一起搬运 |
| `fail(mk().s, "a")` | 不返回的调用没有父对象的析构登记，后端视为事实缺失 | 支持；父对象随调用离开，不析构 |
| 分支内 `borrow val xs = node.items; return …`，之后用 `?` | 构建器仍记着已归还的借用 | 块提前离开时忘掉块内新借用，不限形参数目与块内句数 |
| 闭包捕获已判型的枚举，再读载荷 | 只认形参与接收者 | 只读捕获与 `move` 捕获均可遍历、取下标、`when` |
| `borrow val xs = r.success`、`borrow val s = e.item.name` | 绑定来源不接受枚举载荷 | 支持自有、借用与捕获的枚举 |
| 闭包内 `Array<T>(n) { i -> … }` | 初始化闭包没有登记为同步借出 | 支持，外层闭包可以是局部函数值 |
| `while` 内遍历判型结果的载荷；函数内另有枚举构造 | 函数落到旧降级路径 | 支持 |
| `for (line in lines()) println(line.text + "!")` | 同上 | 支持拼接、比较、`line.text.length` 与方法调用 |

第一组两项在 PR #1009 的实现上扩展：`abort_exit.rs` 放宽借用来源；只认单形参、两句分支的
`terminal_lexical_borrow.rs` 由 `lexical_borrows.rs` 取代。循环两项不涉及 E2/E3（SPEC-0341/1408/1446–1493）
的资源 carrier 或闭包传递。

## 不返回路径的搬运

校验器要求边上交付全部仍持有的 MoveOnly 值与借用。普通路径以析构作最后一次使用，活跃性自然覆盖；不返回的路径没有析构，
因此须额外搬运。借用仍持有时，它借自的所有者不可能已被消费，所以两者必须一起交付；借用已归还或所有者已移走时都不搬运。
校验器本身没有放宽。

## 路由

旧路线对下列写法必然报错，补进“只有 Refine 能降级”的列表不影响原先能编译的程序：枚举 case 构造、`is` 判型，
以及 `String` 字段作二元运算数或成员接收者。

## 仍不支持

- `for (part in xs) { when (part.text) { line -> … } }`：前端报 `ownership analysis contains deferred codegen facts`。
- `if (…) { borrow val i = h.item; borrow val j = i }`：块内为借用再起别名，普通 class 也不行；函数顶层可用。
- `borrow val e = h.e; if (e is E.A) …`：先借出枚举字段，再判型。
- `inout e: E` 判型后 `borrow val i = e.item`。
- 自有枚举的 `Copyable` 载荷：`borrow val n = r.success`（`Int`），改用 `val`。

## 验收

- `native_cli exit_joins`（4 例）与 `case_payload_borrows`（6 例），均跑单文件与项目两个入口：核对退出码、两路输出、
  临时值只求值一次、析构次序；`exitProcess` 不析构仍存活的对象。
- `abort_exit::tests`：借用存活时交付任意来源的所有者；借用已归还且所有者已移走时不交付。
- `refine_subset_tests::result_class_propagation`：四段含枚举构造的程序原先整体无法降级，现经校验走 Refine。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI。

- `native_cli` 相关过滤 320 例通过，另有 4 例本就忽略；含本片 10 例与 #1009 的 `v1_join_terminal`、`v1_borrow_try`。
- `lang-codegen --lib`（`loan-observation-test-support`）：4633 通过，5 失败。失败的
  `v1_leveldb_this_map`（3）、`v1_factory_long_display_actual_refine`、`nonempty_false_prefix_wider_neighbors_stay_outside_refine`
  在本片基点 f7426cb08 上同样失败，来自批次 30 与 #1009 合并后的路由断言，本片未改。
- `frozen_project_routes`（`--ignored`）：53 通过。
- `leaks --atExit` 抽样 16 个程序：均为 0。
- clippy、`check_docs.py`、`check_known_limitations.py` 通过。
- `check_rust_sizes.py` 未通过：`subset/callable.rs` 在基点已有 1001 行，本片未改该文件。
