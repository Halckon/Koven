# SPEC-1060：浮点与码点转换的可恢复回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空内建转换和 Elvis 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463`，复用 `fa75f9949` |
| 所属 Phase | 4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 09](../../guide/09-nullability-errors.md) |

## 范围

将已定义的 Float、Double 到四种整数的 `toXxxOrNull()` 以及 Int 到 Char 的 `toCharOrNull()`
直接用作 Elvis 左侧。沿用现有类型检查所绑定的内建操作，保持显式中间变量的求值与失败语义。

## 验收

按同源单文件与项目比对零值、截断、非有限数、越界、Unicode 标量和代理区。
接收者只求值一次，缺失才求值回退。保留不支持的成员、实参及回退行为边界。
不引入新的转换、语言规则或运行时表示。

### 转换与短路

- [前端操作描述符](../../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/integer.rs)
  已校验接收者、转换目标、结果类型与临时值身份。细化层沿用这些信息，
  避免在已有可空结果上再次要求接收者和目标都为整数。
- [原生回归](../../../crates/lang-cli/tests/native_cli/nullable_elvis.rs)在基点均可通过检查，
  原生构建时单文件退出 2、项目退出 1。修复后两入口均只求值一次。
  负零和向零截断不回退，NaN、无穷和溢出会回退。码点 0 与 0x10FFFF 正常返回，
  代理区、负数和高于上限的整数才调用回退。
- Float、Double 分别转换到 Int、Long、UInt、ULong。每种输入检查七个数，
  直接使用 Elvis 和先绑定再回退的结果在两个入口均相同。
- Float 到 Byte、Double 到 Short、Long 到 Char 和整数到 Float 的 OrNull 写法
  仍按 L0080 拒绝。四条诊断在两个入口的输出与基点逐字节一致。包括原整数回退、
  标准转换及受检运算的 `native_cli` 定向测试共 29 项通过。

### SSA 与 LLVM

复用[已有分支断言](../../../crates/lang-codegen/src/ssa/unit_lower_nullable_tests.rs)，
以 [Double 到 Int、Float 到 ULong、Int 到 Char](../../../crates/lang-codegen/src/ssa/checked_integer_conversion_tests.rs)
三个输入核对执行边。只有存在边提取载荷，只有缺失边调用一次回退。
新回归与原整数回归均通过，包含 SSA verifier 与 LLVM 生成。未运行本地全量测试。

独立复核还对四重括号下的码点边界作双入口验证，六次读取仅两次进入回退。多余参数保留 L0121，inout 与移出型回退保留原生拒绝。Clippy 与格式检查通过。
