# SPEC-1592：收窄 case 载荷作 Elvis 左侧与 `borrow val` 来源

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 enum 载荷在 Elvis 与借用绑定中的析构规划和降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 3–4 |
| 规范 | [Guide 10 enum payload 的消费式匹配](../../guide/10-ownership-borrowing-drop.md#enum-payload-的消费式匹配)、[Guide 09 Elvis](../../guide/09-nullability-errors.md#elvis-运算符-)；不改语言语义 |
| 批准依据 | 2026-12-30 Feick 交付文件 I/O 交接文档，要求另开线开发文件 I/O；交接 F1、F2 为现行规范内的编译器问题，单独立项修复 |
| 影响范围 | `lang-frontend` 析构规划；`lang-codegen` Refine 的 Elvis 准入与构建 |

文件 I/O 交接的两个直接例符合现行 Guide，`kovenc check` 或 `kovenc build` 却以内部错误结束。

| 编号 | 写法 | 原先 | 现在 |
|---|---|---|---|
| F1 | `when (line) { is Ok -> println(line.success ?: "eof") }`，`line` 为自有局部 | check 两入口退出 2：`ownership analysis contains deferred codegen facts` | 两入口检查、构建、运行 |
| F2 | 借用形参 `result` 的 `is Err` 分支里 `borrow val e = result.error`，再读 `e.operation` | check 通过，build 报 `UnsupportedNode` | 两入口构建、运行（main `5fad120a` 已修，本片只加回归） |

## 根因

**F1**：Elvis 左侧是字段投影时，前端统一归为 `BorrowedProjection`。析构规划对它只按读取求值左侧，并登记
`ResourceLifetime` 延后事实以免发布部分移动，于是校验门把整个单元拒为未完成。但 Guide 10 规定，以消费方式使用
收窄 case 的单层 MoveOnly 载荷时整体消费 subject；所有权检查已按此判定。规划现在识别这一形态：左侧按消费求值，
subject 在求值左侧时取走（SPEC-0935 的取出路径），两条后继都不再持有它，不存在部分移动的合流，也就无需延后。
普通字段与借用 subject 的分类不变，仍分别报 L0132、L0133。

Refine 原先只接受左侧是具名可空所有者或调用临时值的 MoveOnly 汇合。新增 `case_payload_join`：位置与汇合条件沿用
具名所有者汇合的检查，左侧须是 `owned_case_payload` 认可的载荷投影。构建时先以既有的载荷取出得到可空值，空边释放
已证明为空的包装后求值右侧，非空边以 `NullableTake` 移出内层；前端不为这个可空值规划清理。

**F2**：Refine 准入 `borrow val` 时只认 class 与值类的字段链，借用枚举的 case 载荷落到兼容降级路径，后者不支持
带 subject 的 `when`。在 `d9f7e20e5` 上复现；变基到 main `5fad120a` 时，main 的 Refine 已把借用 case 载荷纳入
`binding_place` 与 `clone_field_loan`（与 SPEC-1395 的直接读取同一借用），F2 两入口已能运行，因此本片不再改动这部分，
只保留两入口回归，防止回退。

## 不变

- 借用形参的载荷作 Elvis 左侧仍报 L0133；普通字段作 Elvis 左侧仍报 L0132。
- 不改 verifier，不把借用改为复制；载荷取出与 case 借用都使用既有 SSA 操作。

## 验收

`native_cli enum_payload_elvis_borrow`（4 例，正例均跑单文件与项目两个入口）：

- 自有 subject 的可空载荷作 Elvis 实参与 `val` 初始化（含括号），同一 case 的资源载荷在取出处析构，空边求值右侧；
- `Result<String?, _>` 的 Ok 载荷在循环内的 `when` 分支直接作 Elvis 实参；
- 借用枚举在 `when` 分支与 `if (is)` 收窄后以 `borrow val` 命名载荷，载荷只在调用方 owner 的作用域末析构一次；
- 借用 subject、普通字段的 Elvis 两入口各报一条 L0133、L0132。

## 本地实测

Linux x86_64，debug `kovenc`，基于 main `5fad120a`（变基后重跑）：

| 项 | 结果 |
|---|---|
| 交接 `check_io.py --require-fixed`（单文件、项目） | 通过：18 项现行合同、line-bound/line-direct 各 3 次、borrow-field/borrow-local 各 1 次 |
| `cargo test -p lang-cli --test native_cli enum_payload_elvis_borrow` | 4/4 |
| valgrind `--leak-check=full`：上述正例与交接 F1、F2 程序 | 0 错误，退出时 0 字节在用 |

macOS ARM64 交给 PR 的 CI。
