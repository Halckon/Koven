# SPEC-0962：Comparable 的 Char、浮点实例与 String 排序

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护 `<T : Comparable>` 的非整数实例或 String `<`/`>`/`<=`/`>=` 时 · **唯一真源**：本有界切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（类型检查）、3（所有权 drop 规划）、4（Unit → typed SSA Refine）、5（LLVM） |
| 路线图 | L1 |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 03 运算符操作数](../../guide/03-types-generics.md) |
| 前置 Spec | SPEC-0900 |
| 语言语义变更 | 否 |

## 问题与根因

SPEC-0900 接通 `<T : Comparable>` 后，整数实例原生运行，其余均失败：

1. **Char/Float/Double 实例**：`kovenc check` 通过，`kovenc build` 报
   `UnsupportedSource ... UnsupportedNode`。Refine 的 `linear_scalar_parameters` 只把整数与 Boolean
   形参当作按 copy 读取的标量，Char/浮点实例回落 Compatibility 路径；该路径以模板类型 `T`
   判定借用形参可否 copy 读取而失败。函数体的 `linear_scalar_expression` 已接纳 Char/浮点。
2. **String**：Guide 03 表中 String 满足 Comparable，前端却不计入（实参报 L0161，直接
   `"a" < "b"` 报 L0085）；SSA 也没有 String 排序原语。

## 范围

- 前端：`String` 计入内建 Comparable 实现与 `< > <= >=` 操作数（compilation-unit 检查器与单文件旧检查器同步）。
- 所有权：String 排序沿用 `==`/`+` 已有的 String 二元操作数规划——两侧只读、不移动，临时 owner
  在 `AfterBinaryOperands` 清理。只扩大该规划的运算符适用面，不改共享借用机制。
- Refine：线性标量函数的形参准入从整数/Boolean 扩到 Char 与浮点（与函数体准入一致）；String 二元分支
  对 `< > <= >=` 产生新操作 `StringCompare`。
- SSA/LLVM：`StringCompare { operator, left, right }` 只接受两侧同型非空 String view 与四个排序运算符，结果为
  Boolean；LLVM 逐字节比较公共前缀，首个不同字节按无符号大小定序，公共前缀相同则短者在前（UTF-8
  字节字典序，等价 Unicode 标量序）。
- 浮点比较沿用现有 IEEE 754 有序谓词：含 `NaN` 的比较均为 `false`，`-0.0` 与 `0.0` 相等。

## 非目标

- `compareTo`：Guide 未定义 Comparable 的成员方法（全仓库无 `compareTo`），当前报 L0165，不实现。
- 带 `own` 形参并返回其一的泛型选择（如 `fun <T : Comparable> maxOf2(own a: T, own b: T): T`）：即使无
  bound、整数实参也报 `ownership analysis contains deferred codegen facts`，属所有权独立缺口。借用形参
  返回 `T` 报 L0133 是正确行为（Comparable 不蕴含 Copyable，v1 无多 bound）。
- 可空 String 排序、`const` 求值中的 String 排序、Guide 变更。

## 验收

| 验收项 | 定向命令 | 本地结果（macOS） |
|---|---|---|
| Char 实参：`<`/`>`/`<=`/`>=` 与 `List<T>` 计数，双入口 build+run | `cargo test -p lang-cli --test native_cli comparable_scalar_text` | 实现前红：`UnsupportedSource ... UnsupportedNode`；实现后绿 |
| Float/Double 实参：含 `NaN`、`-0.0`，双入口 | 同上 | 实现前红（同上）；实现后绿 |
| String 实参：前缀、空串、多字节 UTF-8，双入口 | 同上 | 实现前红：L0161；实现后绿 |
| 直接 String 排序：具名、字面量、借用形参、拼接临时值，双入口 | 同上 | 实现前红：L0085；实现后绿（4/4） |
| SPEC-0900 回归 | `cargo test -p lang-cli --test range_project_cli comparable_bound` | 绿（3/3） |
| 门禁 | 见 PR 描述 | 见 PR 描述 |
| 主干合并候选的双平台 CI | GitHub Actions | 待跑 |

## 复审补充（2026-12-14）

- 可空 String 排序负例：`native_cli comparable_scalar_text::nullable_string_ordering_is_rejected`，直接比较报
  L0085、作 `<T : Comparable>` 实参报 L0161。
- verifier 负例：`ssa::string_operation_tests::order_contract`，`StringCompare` 只接受两个同型非空 String view、
  四个排序运算符与 Boolean 结果；可空 view、相等运算符、非 Boolean 结果均报 OperationContract。
- 本片浮点比较是 IEEE 754 有序谓词（`NaN` 比较为 false、`-0.0 == 0.0`），与集合排序（S3/F5）要求的全序
  （`NaN` 最后、`-0.0 < +0.0`）是两套合同，互不替代。
