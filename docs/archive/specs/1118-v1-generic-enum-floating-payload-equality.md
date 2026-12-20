# SPEC-1118：闭合泛型 Copyable 枚举的直接浮点载荷判等

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对泛型枚举的浮点载荷比较时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@aaefbdff1` |
| 所属 Phase | 2、4，原生验收覆盖 5 |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 规范 | [值语义能力](../../guide/03-types-generics.md#值语义能力)、[枚举](../../guide/08-class-family-members.md)、[Copyable](../../guide/11-copyability-layout-construction.md) |

## 范围

已闭合的泛型 Copyable 枚举作为比较根时（如 `Sample<Float, Double>`、`Response<Long, Double>`、`Response<Double, Cause>`），直接携带的 `Float`、`Double` 载荷可参与 `==`、`!=` 与 `<T: Equatable>` 约束调用。复用 [SPEC-1108](../../archive/specs/1108-v1-enum-floating-payload-equality.md) 的 IEEE-754 有序浮点比较（`fcmp oeq float` / `fcmp oeq double`，正负零相等，NaN 与自身不等），在两变体标签匹配后按声明顺序读取活动载荷。不扩大 `Hashable` / `Map` 键范围（继续报 `L0161`），不改变 MoveOnly 枚举或内嵌枚举载荷边界。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 签名、实参与键限制 | [generic_enum_keys](../../../crates/lang-frontend/tests/type_map/generic_enum_keys.rs) | 9 项通过，验证闭合泛型浮点枚举满足 `Equatable` 上界且继续被 `Hashable`/`Map` 键以 `L0161` 拒绝。 |
| 比较计划与 IEEE 比较 | `lang-codegen` 的 [enum_equality](../../../crates/lang-codegen/src/ssa/unit_lower_aggregate_tests/enum_equality.rs) 与 `nullable_float_equality_` | 4 项通过，核对闭合泛型双位宽浮点载荷生成 `fcmp oeq float` 与 `fcmp oeq double`。 |
| 正负零、NaN 与泛型调用 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) | 19 项通过，单文件与项目双入口验证正负零相等、NaN 自反为假、跨变体不等及 `List.contains` / `<T: Equatable>`。 |
| 格式与静态检查 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-frontend -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 0 警告通过；全部修改文件 ≤ 1000 行（最大 561 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
