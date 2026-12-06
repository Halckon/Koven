# SPEC-0879：基础数学 koven.math

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 koven.math 的声明、原语与原生降级 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4、5 |
| 路线图 | [L6b](../../roadmap/by-stage.md#p4-文本与-io) |
| 语言规范 | [Guide 13 基础数学](../../guide/13-program-runtime-standard-library.md#基础数学-kovenmath) |
| 启用账本 | [v0.56](../../archive/migrations/v0.56-enablement.md) |

`koven/math/math.ko` 以 Koven 源码声明全部重载。整数 `abs`/`checkedAbs`/`min`/`max`
完全由 Koven 实现：`-x` 沿既有溢出 abort，`checkedAbs` 复用 `checkedMinus`。浮点操作经只对该
标准源身份授权的宿主原语进入 SSA 既有的 `FloatArithmetic`，新增一元 `Abs`、`Sqrt`、`Floor`、`Ceil`、
`RoundHalfEven` 与二元 `Minimum`、`Maximum`，分别降为 LLVM `fabs`、`sqrt`、`floor`、`ceil`、`roundeven`、
`minimum`、`maximum` 内建函数，按操作数位宽计算。不新增依赖。

## 非目标

`pow`、`absoluteValue`、`sign` 等扩展形式成员；三角、指数与对数；`koven.time`；随机数。
`PI`/`E`：Guide 05 的 `const val` 只接受 Boolean、整数、Char 与 String，对齐 Kotlin 的 `const val PI: Double`
需要先放宽常量类型，待用户裁定。

## 验收

- 单文件与项目入口：每个重载的普通值，整数 `MIN_VALUE` 上 `abs` abort 而 `checkedAbs` 返回 null；
  浮点 NaN、`±0.0`、`±Infinity`、`x.5` 半数取偶，输出与 OpenJDK `kotlin.math` 等价对照逐字节一致。
- 用户源码不能调用数学原语；同名用户冒充标准源时不获授权。
- SSA verifier 拒绝位宽或元数不符的浮点运算。

### 本地回执

2026-12-06，macOS arm64，分支 `feature/spec-0879-math`：

- 失败先行：`native_cli math::` 在实现前以 L0148（`koven.math` 未加载）失败。
- 对照：`fixtures/math-0879/cases.stdout` 由 OpenJDK 25 `java.lang.Math`（abs、min、max、sqrt、floor、ceil、rint）生成，
  33 行覆盖每个重载、NaN、`±0.0`、`±Infinity`、半数取偶与 `MIN_VALUE` 的 `checkedAbs`；单文件与项目入口逐字节一致。
- `abs` 的 Int/Long `MIN_VALUE` 经 `kovenc run` 以 134 abort，abort 前的输出保留。
- 授权：普通用户文件与冒充 `koven/math/math.ko`、`package koven.math` 的项目源调用原语均得 L0164。
- 前端数学原语签名单元测试、SSA verifier 一元/二元元数断言、kovenc 单元 82/82、D10 审计、
  `native_cli -- io_ math:: float_display` 12/12；workspace clippy `-D warnings`、fmt、尺寸门禁、check_docs 通过。

未在本机运行：Linux x86_64 原生与 sanitizer（CI）；完整 codegen lib 与 frontend 全量。

实现说明：数学原语并入既有标准源原语族（新增 `Math` 变体）以复用调用描述与 Refine 准入路径，
避免改动 E3 Refine 的多处准入判定。按用户同意，原 `TextPrimitiveKind`/`TextOperandType`/`IntrinsicCallable::Text`
更名为 `StandardPrimitiveKind`/`PrimitiveOperandType`/`IntrinsicCallable::Primitive`；`text_primitive.rs` 文件名
（F6 工作流路径触发）与描述访问器 `text_primitive()`（E3 准入判定）保持原名。F6 Lean 模型中的同名类型属形式化
轨道，不在本片修改。
