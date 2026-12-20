# SPEC-1090：名义构造中的可空 Unit 字段

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查顺序集合的 Unit 下标结果交付给可空字段及读取时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `fix/spec-1090`，`main@358a87e98` 与本地合流 `adfde4315` |
| 所属 Phase | 4、5 |
| 路线图 | [N03、S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 11](../../guide/11-copyability-layout-construction.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

复现 #929 反馈的 `Holder(xs[0])` 与 `h.item == null`。分别核对普通类和值类主构造器对
`Unit?` 字段的交付及读取，并检查普通类同型字段的后续赋值。复用已有 typed 构造参数、字段位置、所有权和可空表示，
保留无证明的拒绝。不改语言语义、ABI 或运行时。
[已有集合写入](../../archive/specs/1072-v1-nullable-unit-element-writes.md)中的 `insertAt` 复用正例并补越界验证。

## 验收

单文件和项目两入口分别检查和运行。覆盖原例、直接与分组下标、空与存在、索引求值一次、
越界时中止后续副作用，区分构造与读取失败。

## 复现与修复

- PR #929 的 `c423cd9c1`（编译器 SHA-256 前缀 `ceccd47da44f`）用相同源码分别走单文件和项目入口。
  原始普通类程序的检查成功，运行分别以 2、1 退出，报 UnsupportedNode。
  插入样例则在两个入口报告 InvalidModel / MissingFact，合流 SPEC-1072 后已经通过。
- 修复前的缩减例使用本轮冻结编译器（SHA-256 前缀 `e2c53f8f6962`）。
  普通类原例、去掉字段读取、只构造 `Holder(null)` 均通过 `check`，
  `run` 报 `UnsupportedNode`。[字段布局](../../../crates/lang-codegen/src/ssa/unit_plan/runtime_layout.rs)
  在核对具体字段描述后允许直接 `Unit?`，沿用 [ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md)
  的存在位与零大小载荷。值类 `Holder(null)` 单独读取也报 `UnsupportedNode`，
  [值类字段读取](../../../crates/lang-codegen/src/ssa/refine/subset/field/value_class.rs)
  在既有可空字段投影约束内允许 `Unit?`。
- 值类去掉读取、改用显式 `Holder<Unit>(xs[0])` 的普通泛型类，以及泛型类字段赋值
  `h.item = xs[0]` 在基线均可独立触发 `InvalidModel / MissingFact`。
  普通类、值类主构造和已有字段赋值复用 `required_element`。先按原顺序完成表达式，
  仅在正常返回的裸 Unit 需要存储时物化该值，随后由既有 `adapt` 按目标类型包装。
  构造参数映射、交付、提前终止与清理沿用原路径。

| 验收项 | 命令或过滤器 | 本地结果 |
|---|---|---|
| 双入口构造、读取、赋值、插入 | `cargo test --locked -j2 -p lang-cli --test native_cli -- nullable_unit_constructor nullable_unit_element_insert` | 修复前构造相关 4 项失败，插入 2 项通过。修复后 6 项通过，合流增加逆序具名参数与字段快照回归后 7 项均通过。后续实参改写来源时，先前读取的存在位不变。单文件及 `package app` 项目均先检查再运行。构造和赋值越界均以 134 中止，后续字段与语句未执行。插入先求位置、再读来源，二者都越界时先报告来源。 |
| 两份原始程序 | `kovenc check <file>`、`kovenc run <file>`、`kovenc check --project project.toml`、`kovenc run --project project.toml --entry main` | 两份各 4 次均为 0。原例只输出一次 `source`，插入依次输出 `source`、`position`、`index`、`after`。 |
| 缩减与边界 | 同上四条命令，按两入口复测 | 普通类与值类的只构造、空值读取，以及泛型普通类的构造与赋值均正常运行。普通类只构造空值与值类原例同样通过。写只读字段仍报 L0134。裸 Unit 字段、值类构造临时值直接投影和普通类直接可空枚举字段均通过检查，运行仍报 `UnsupportedNode`，单文件退出 2、项目退出 1。 |
| [SSA 与 LLVM](../../../crates/lang-codegen/src/ssa/refine_subset_tests/routing/nullable_scalar_field.rs) | `nullable_unit_constructor_wraps_the_completed_read_before_storing_the_field` | 合流版通过。普通类和值类均在下标读取后生成 NullableWrap，包装结果直接进入 AggregateConstruct，通过验证并渲染 LLVM。 |
| 差量 | `rustfmt --edition 2024 --check --config skip_children=true`（变更 Rust 文件）、`git diff --check` | 通过。此切片未运行全量测试及跨宿主门禁。 |
