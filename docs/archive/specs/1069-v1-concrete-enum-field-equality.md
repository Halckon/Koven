# SPEC-1069：值类中已具现枚举字段的等值上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查值类等值比较与泛型调用的一致性时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463`，复用 `789c2fef4` |
| 所属 Phase | 2、4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md)、[Guide 11](../../guide/11-copyability-layout-construction.md) |

## 范围

接续 SPEC-1055。Copyable 值类字段为已闭合的泛型枚举，载荷均为整数、Boolean 或 Char 时，
核对直接等值、泛型上界与调用实参的一致性。复用现有具现、能力查询和载荷限制，
区分外层值类的 Copyable 资格与枚举实际字段类型。保留 Hashable、Map 键和公开 ABI。
嵌套枚举、值类载荷、可空名义字段和未具现的模板分开跟踪。

## 验收

先复现直接比较成功而泛型调用报 L0161，再核对两个入口中相等、不等、不同变体、
实际类型参数和多字段的结果。用不可判等或现有载荷布局不支持的对照防止扩大准入。
检查签名和函数体采用相同边界，原有 Map 与浮点拒例不回退。

### 验收记录

- [签名和实参](../../../crates/lang-frontend/tests/type_map/generic_value_keys.rs)在基点分别报 L0161，
  直接比较相同的闭合字段则能运行。等值上界复用泛型枚举的实际类型参数替换，并逐个检查标量载荷。
  顶层仍限 Copyable 值类，Map 键与 Hashable 继续沿用原判定。
- [双入口原生测试](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs)核查 Long 高位、
  Boolean 载荷、变体、正负零及外层字段。Int 和 Long 两组直接与泛型程序在单文件和项目入口共
  16 次检查及运行均符合预期，全部 8 次运行都只输出 `ok`。
- 定向 `type_map` 45 项、`multifile_type_capability_graph` 15 项、原生相等比较与能力 17 项通过。
  独立复核补测八种整数、Char 与 Boolean、重复兄弟字段、外层具现实参及可空浮点兄弟字段。
  原本拒绝的 Map、Hashable 与含 String 兄弟的泛型调用仍各报 L0161。未运行本地全量测试。
