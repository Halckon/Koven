# SPEC-1108：直接携带浮点数的 Copyable 枚举判等

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对枚举的浮点载荷比较时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@358a87e98c80d3ba9fb307a77144d32d4c8d3e9e`，接续 `18e7674f96045b7ba3692a28e0d45461d0af1175` |
| 所属 Phase | 2、4，原生验收覆盖 5 |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 规范 | [值语义能力](../../guide/03-types-generics.md#值语义能力)、[枚举](../../guide/08-class-family-members.md)、[Copyable](../../guide/11-copyability-layout-construction.md) |

## 范围

非泛型 Copyable 枚举作为比较根时，直接携带的 `Float`、`Double` 可参与 `==`、`!=` 和
`<T: Equatable>` 调用。复用现有比较计划，在两个变体标签均匹配后，按声明顺序读取活动字段。
其他载荷沿用 [SPEC-1091](../../archive/specs/1091-v1-enum-equatable-bounds.md) 的上界检查。
不改变 Hashable、Map 键、表示或调用 ABI，不扩展泛型枚举、内嵌枚举、MoveOnly 或重复布局。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 签名、实参与键限制 | [type_map](../../../crates/lang-frontend/tests/type_map/generic_enum_keys.rs)、`multifile_type_capability_graph` | 基线的纯浮点和混合载荷枚举共报 4 处 L0161。修复后分别通过 51、15 项，含 16 处上界及键诊断的位置核对。 |
| 比较计划与 IEEE 比较 | `lang-codegen` 的 [enum_equality](../../../crates/lang-codegen/src/ssa/unit_lower_aggregate_tests/enum_equality.rs) 与 `nullable_float_equality_` | 基线直接比较报 UnsupportedNode。修复后 3 项通过，核对两个标签守卫、`fcmp oeq float`、`fcmp oeq double` 及可空浮点回归。 |
| 正负零、NaN、变体和布局边界 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) 与 `equality_capability` | 21 项通过，783 项未选用。单文件和项目入口的直接比较及泛型调用均按预期运行。重复子布局、内嵌浮点枚举、过深子枚举与直接浮点并存及 MoveOnly 对照仍在构建时报 UnsupportedNode。 |
| 单文件和项目运行对照 | `kovenc check`、`kovenc run` | 两种位宽各自的具体比较在基线通过检查、运行报 UnsupportedNode，去掉比较的 Float 对照可运行。修复后纯浮点、与浮点值类及整数子枚举混合的原例均通过。Hashable 和 Map 的 4 处 L0161、普通类载荷比较的 L0085 保留。 |
| 标准库泛型调用 | 两入口 `List.contains`、`indexOf`，跨文件 `kovenc test --project` | 基线的集合操作和 `assertEqualValues` 分别报 4、2 处 L0161。修复后集合操作在两个入口均输出 `found`，断言测试 1 项通过。 |

本机 macOS arm64、LLVM 21.1.8，定向测试使用单线程。未运行本地全量或 Linux 门禁。

独立复核对照两种浮点宽度、无穷值、NaN、同一枚举中的不同子枚举以及重复的值类字段。
带副作用的左右操作数在两个入口均按顺序各求值一次。泛型、嵌套、重复布局和 MoveOnly
等 13 组未覆盖组合仍在上界检查时报 L0161，具体比较的原生构建仍报 UnsupportedNode。

[教程的泛型判等示例](../../tutorials/koven-tour.md#equatable-bound)保留实测值的内联值类，
增加直接携带 Double 的估计值。相同的零用于不同变体时仍不相等，NaN 与自身也不相等。
源码 SHA-256 前缀 `2a0ae945f5ca`，在 `6cec3a71d` 的 macOS 预览包上两种入口都报 L0161。
合流后两种入口的检查、构建、直接执行与 run 均通过，末行同为 `true false false`。
`check_tutorial.py --example equatable-bound` 与教程、已知限制的 17 项脚本测试通过。
