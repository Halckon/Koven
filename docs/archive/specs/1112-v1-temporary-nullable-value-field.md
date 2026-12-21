# SPEC-1112：临时可复制值类的可空字段读取

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查临时值类的字段判空与投影时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `fix/spec-1112`，`main@c53c941a1` |
| 所属 Phase | 4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 08](../../guide/08-class-family-members.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 11](../../guide/11-copyability-layout-construction.md)、[Guide 12](../../guide/12-collections-destructuring.md)、[ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md) |

## 范围

[SPEC-1090](../../archive/specs/1090-nullable-unit-constructor-fields.md) 已支持具名值类的 `Unit?` 字段。
本片接通直接构造和无接收者普通函数自有返回的临时 Copyable 值类，读取其 `Unit?` 与同形可空标量字段。
只消费已有构造、字段身份、复制资格与内联可空布局，按源码顺序求值一次，保留越界检查与存在位。
不放开 MoveOnly、可写投影、借用来源或其他布局，不改变语言、ABI 及运行时。

## 实现

[字段准入](../../../crates/lang-codegen/src/ssa/refine/subset/field.rs)原先只在普通类的临时字段路径检查构造，
该路径要求父对象有一条清理记录。可复制值类没有这项析构义务，其构造也无法通过具名字段的普通表达式检查。
[值类准入](../../../crates/lang-codegen/src/ssa/refine/subset/field/value_class.rs)现在核对临时值类别、构造或普通调用的自有返回、
分组前后的具体类型、值类复制资格及字段符号。复用已有实参交付和聚合投影，从构造结果读取完整字段。

若外层局部或返回值需要可空类型，接收者内其他实参的 `null` 仍应保留各自的字段类型。
[投影生成](../../../crates/lang-codegen/src/ssa/refine/build/value.rs)求值调用接收者时暂时移除外层可空期望，
随后恢复该期望，避免把另一字段的 `Boolean?` 空值误作投影结果的 `Int?`。

## 验收

本机 macOS arm64，冻结基线编译器 SHA-256 前缀为 `f5851f731ef7`。
两入口指单文件及同源 `package app` 项目，分别运行 `kovenc check` 与 `kovenc run`。

| 验收项 | 命令或过滤器 | 本地结果 |
|---|---|---|
| 基线与对照 | `Holder(println("source")).item == null` | 基线两入口检查成功，运行报 UnsupportedNode，分别退出 2 和 1。具名读取、普通类和直接 `Int?` 判空均成功。修复后原例和对照均通过，原例只输出一次 `source` 和 `after`。 |
| [投影与判空](../../../crates/lang-codegen/src/ssa/refine_subset_tests/routing/nullable_scalar_field.rs) | `cargo test --locked --offline -p lang-codegen --lib -- nullable_scalar_field nullable_nominal_field floating_value_class_fields result_success_value_class_direct_field` | 初次四项回归中三项失败，MoveOnly 负例通过。首版修复后新增与相邻共 19 项通过。 |
| 异型字段 | `val number = Pair(42, null).number` | 首版 `39e00ce74e39` 只调整准入，在原可运行的两个不同可空标量字段上触发 InvalidModel。另有显式 `return Packet(null, println("source")).item` 的同形复现。 |
| 运行时 | `Holder(xs[index()]).item` | 两入口正常时依次输出 `source`、`index`、`after`。下标 1 访问长度 1 的列表时均输出前两项，越界中止，退出 134。 |
| 差量 | `cargo test --locked --offline -p lang-codegen --lib -- nullable_scalar_field nullable_nominal_field floating_value_class_fields result_success_value_class_direct_field`、`cargo fmt --check`、`cargo clippy --locked --offline -p lang-codegen --lib --tests -- -D warnings` | 合流至 `main@aaefbdff1` 后 20 项单元测试、格式与 Clippy 均通过，修改文件均不超过 1000 行。 |
