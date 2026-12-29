# SPEC-1566：借用别名、载荷借用与 `when` 候选名称

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对块内借用别名、借用后判型、`inout` 枚举判型，或哪些名称能作 `String` 的 `when` 候选时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1564](1564-v1-exit-joins-and-case-payloads.md)、[SPEC-1523](1523-v1-accepted-source-lowering.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)；不改语言语义 |

SPEC-1564 留下的 5 种写法：`kovenc check` 通过，`kovenc build` 失败。

## 范围

| 写法 | 原因 | 现在 |
|---|---|---|
| `for (p in xs) { when (p.text) { l -> … } }`，`l` 为循环变量、解构量或自有形参 | 前后端只认借用形参与未登记的 `val` 作候选 | 任何可读的 `String` 名称都可作候选；`inout` 除外 |
| `if (c) { borrow val i = h.item; borrow val j = i }` | 选路线前的检查只认整体别名，且要求来源是字段链 | 子借用随父借用准入，可取整体、字段或载荷 |
| `borrow val e = h.e; if (e is E.A) { borrow val i = e.item }` | 同上 | 支持，也可再取 `i.name` |
| `inout e: E` 判型后 `borrow val i = e.item` | 判型只认共享借用的枚举 | 每次判型、读取各再借出一次，随即归还 |
| `borrow val n = r.success`（`Int`） | 载荷借用只认 MoveOnly 载荷 | 借出不看可复制性；移出仍只限 MoveOnly |

## 规则

- 子借用只在父借用的存续期内再借出，不带来新的来源，因此准入只核对“父绑定先声明、两者都是借用存储”；
  父绑定由自己的准入判断。SSA 验证器与所有权影子内核都没有放宽。
- `inout` 枚举的再借用不跨语句持有：读出标记或载荷后立即归还，之后仍可整体替换。

## 仍不支持

以下写法前端接受，原生生成报 `UnsupportedNode`；前两条在 `build` 报 `ownership analysis contains deferred codegen facts`：

- 字段作 `when` 候选：`when (p.text) { l.text -> … }`，先写 `val t = l.text`；
- `inout s: String` 作 `when` 候选；
- 块内绑定方法返回的借用：`if (c) { borrow val i = h.it(); println(i.name) }`；
- 块内经 `Map` 别名取借用：`borrow val j = m; borrow val v = j.requireValue("a")`；
- 全部载荷可复制的枚举以 `borrow` 或 `inout` 传入后 `borrow val n = e.n`，改用 `val`；
- 闭包捕获已判型的 `inout` 枚举。

`for (h in hs) { borrow val i = h.item; borrow val j = i }` 与闭包捕获 `borrow val` 由前端以 L0164 拒绝，本片不变。

## 验收

`native_cli borrow_aliases`（6 例，均跑两个原生入口）：上表每项一例，含 `?`、`break`、提前返回、析构次序与只求值一次；
反例核对别名存续时替换来源仍报 L0135。三条断言旧拒绝的内部用例改为正例。

## 本地实测

macOS arm64；两片合并实测，只选相关用例，其余交给 PR 的 CI；Linux 与 `frozen_project_routes` 未运行。

- `lang-frontend` 全部测试目标：5003 通过，1 失败，31 忽略（原有）。失败的 `result_rhs_complement_keeps_adjacent_rejections`
  在基点 `382b9b483` 上同样失败：程序仍被拒绝，只是诊断从 L0113 变成 L0165。
- `lang-codegen --lib`（`loan-observation-test-support`）：4632 通过，6 失败。其中 1 条是断言旧拒绝的
  `owned_pointer_capture_does_not_guess_storage_from_the_function_type`，改正后所在模块 129 例通过，全量未再重跑；其余 5 条即
  [SPEC-1564](1564-v1-exit-joins-and-case-payloads.md) 所列，基点同样失败。
- `native_cli` 相关过滤 877 例、`project_cli` 相关过滤 83 例、`borrow_cursor_cli` 11 例通过，忽略 9 例（原有）。
- `phase2_replay` 971 例、clippy、`cargo fmt --check`、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `borrow_aliases` 5 个正例的 `leaks --atExit`：0 泄漏。
