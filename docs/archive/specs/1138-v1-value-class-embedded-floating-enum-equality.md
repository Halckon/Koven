# SPEC-1138：值类嵌套直接浮点 Copyable 枚举字段判等

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对值类中内嵌浮点枚举字段的等值比较时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@aaefbdff1`，接续 SPEC-1118 (`3523cc8b1`) |
| 所属 Phase | 2、4，原生验收覆盖 5 |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 规范 | [值语义能力](../../guide/03-types-generics.md#值语义能力)、[值类](../../guide/08-class-family-members.md)、[Copyable](../../guide/11-copyability-layout-construction.md) |

## 范围

Copyable `value class` 持有的直接浮点 Copyable 枚举字段（非泛型 `E`、闭合泛型 `E<Float>` / `E<Double>` 以及可空形态 `E?` / `E<Float>?`）可参与 `==`、`!=` 与 `<T: Equatable>` 上界。后端在值类/可空字段展开到内联枚举时允许直接浮点载荷走 IEEE-754 有序比较，同时保持枚举嵌套枚举（enum-in-enum）直接浮点载荷与 `Hashable` / `Map` 键（`L0161`）边界不变。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 签名、实参与键限制 | `lang-frontend` 的 [type_map](../../../crates/lang-frontend/tests/type_map/generic_value_keys.rs) 全套件 | 53 项通过，验证值类内嵌非泛型/闭合泛型/可空浮点枚举字段满足 `Equatable` 且被 `Hashable`/`Map` 键以 `L0161` 拒绝。 |
| 比较计划与 IEEE 比较 | `lang-codegen` 的 [enum_equality](../../../crates/lang-codegen/src/ssa/unit_lower_aggregate_tests/enum_equality.rs) 与 `nullable_float_equality_` | 5 项通过，核对值类字段与可空字段下的直接浮点枚举均生成 `fcmp oeq float` / `fcmp oeq double`。 |
| 正负零、NaN 与集合调用 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) | 20 项通过，单文件与项目双入口验证值类内嵌非泛型/泛型/可空浮点枚举的正负零、NaN、null/空变体及 `List.contains`。 |
| 格式与静态检查 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-frontend -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 0 警告通过；全部修改文件 ≤ 1000 行（最大 594 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
