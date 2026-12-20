# SPEC-1082：共享可空普通类形参的 when 分支读取

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：核对 null 分支、非空借用和外层所有权时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463`，复用 `2ffd9d101` |
| 所属 Phase | 3、4、5 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

稳定的共享普通类形参 `x: Item?` 已能以 `if` 判空后共享读取，普通类临时值与自有形参
也可用于已有的 `when`。本片接通共享形参在 `when (x) { null -> ...; else -> ... }` 中
判空和非空分支同步借用，核对直接字段投影与将值交给只读函数的行为。仅复用当前的存在位和分支事实。
保留 move、inout、间接别名及不能证明非空时的原有边界。

## 验收

使用原始程序做单文件、项目检查与原生运行。覆盖空值、存在值、调用处传入临时与具名持有者、
表达式体和语句位置，核对读取后还能再使用调用方的持有者。验证未选分支不求值、借用不变为取出，
带析构的类仅由根持有者清理一次。对照自有形参、已有 `if`、括号包裹和前端拒绝。

## 实现与复验

- [主体准入](../../../crates/lang-codegen/src/ssa/refine/nullable_when.rs)复用 `if` 已有的
  `borrowed_nullable_class_inner`，核对形参身份、共享权限及实际普通类类型。
  `NullableLoanBranch` 沿原形参槽判空。非空子借用供同步调用的 `Observe` 实参使用，
  也供[直接字段读取](../../../crates/lang-codegen/src/ssa/refine/subset/nullable_when.rs)使用。
  字段读取限于已通过 Copyable 投影检查的本次名称引用及其透明括号，离开分支即结束子借用。
  未修改前端规则、SSA 指令或 LLVM ABI。
- macOS arm64 以 `cargo build --offline --locked -j2 -p lang-cli` 构建基点和修复版。
  21 份原程序在两个版本各做 42 次单文件及项目检查，全部通过。10 份共享形参程序原生运行
  均从两个入口的 UnsupportedNode 转为成功，包含表达式体、显式返回、局部初始化和具名实参。
  另 10 份 `if`、自有形参、临时主体等对照输出逐字节不变。剩余 1 份以自有可空局部为
  主体直接读取字段的程序仍报 UnsupportedNode，留在本片范围外。
- [共享与独占形参对照](../../../crates/lang-codegen/src/ssa/lower_frontend_tests.rs)
  保留原始输入，检查空分支与非空分支的借用来源、只读调用、字段和结束位置。
  [原生回归](../../../crates/lang-codegen/src/native_nullable_when_tests/borrowed_results.rs)
  中临时值在打印 `temporary` 前析构，具名根在第二次读取并打印 `again` 后析构。
  同一源码以 `kovenc check`、`kovenc run` 和对应的 `--project` 入口实测，输出一致。
  另验显式 `borrow` 形参、语句中插值读取、连续两个 `when` 及多层括号。
  含上述原生回归在内，共 7 份补充程序在两个入口检查、运行均成功。
- 对照修复前后的六组输入，两个入口均保留原有拒绝。传入 own 形参报 L0133，
  在空臂读取、改读另一形参、合流后无证明读取和向非空 inout 传入原可空槽报 L0084。
  直接以 `borrow val` 别名为主体仍通过检查并在原生构建时报告 UnsupportedNode。
- 合流后补跑 `nullable_when_borrowed_class_subject`、`borrowed_nullable_class_when`、
  `nullable_when_out_of_slice_sources`、`nullable_when_inout_class_subject` 四项均通过。
  独立复核另核对同类型双根的嵌套分支和后续实参提前退出，读取与逆序清理符合预期。
