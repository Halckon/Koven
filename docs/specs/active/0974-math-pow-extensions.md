# SPEC-0974：koven.math 的 pow 可信扩展（E8 部分）

> **性质**：交付合同和验收账本 · **状态**：approved · **读取时机**：实现或维护 `koven.math` 的 `Double`/`Float` `pow` 扩展或标量 receiver 可信扩展时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | approved |
| 所属 Phase | 5（可信标准源 `.ko` 与 runtime 入口）；2（math 源的可信扩展授权、标量 receiver 查找与重载选择）；4（`pow` 原语 lowering） |
| 语言规范 | [Guide 13 基础数学 `koven.math`](../../guide/13-program-runtime-standard-library.md#基础数学-kovenmath)与 [Guide 05 可信扩展声明](../../guide/05-declarations-callables.md#可信扩展声明)（v0.92，[启用账本](../../archive/migrations/v0.92-enablement.md)） |
| 路线图 | L6b，Z2 |
| 前置 | [SPEC-0966](0966-trusted-extensions.md) 可信扩展声明；[SPEC-0879](0879-basic-math.md) 基础数学 |

## 用户裁定（2026-12-15）

[提案 §9 第二次补充裁定](../../proposals/v1-undefined-surfaces.md#9-裁定结果2026-12-14)：四个 `pow` 重载作为 `koven.math` 可信扩展函数，
须显式 import；语义取 Kotlin 对应函数，NaN、∞ 与特殊值按 IEEE/C `pow`；Guide 已有 Float/Double 数学合同沿用；
实施前先补 native 测试确认标量 receiver 的可信扩展能跑通。`absoluteValue`、`sign` 与 `koven.time` 推迟到扩展属性开放后。

## 范围

| 声明（`package koven.math`） | 合同（以 Guide 13 为准） |
|---|---|
| `borrow fun Double.pow(x: Double): Double` | C11 附录 F `pow` |
| `borrow fun Double.pow(n: Int): Double` | 等于以 `n` 精确值为指数的 `Double` `pow`（`Int` 到 `Double` 精确） |
| `borrow fun Float.pow(x: Float): Float` | `Float` 结果；特殊值同上 |
| `borrow fun Float.pow(n: Int): Float` | `n` 按精确整数参与，奇偶性不因转换改变 |

不 abort；普通值不保证正确舍入与跨平台逐位一致。

## 可行性证据（2026-12-15，已构建 kovenc，未运行 cargo）

- 可信 String 扩展在字面量临时 receiver 上 native 正确（`"hello".startsWith("he")`、`"abc".byteLength()`）；细化层
  `is_extension_call` 只看 `trusted_extension`/`range_extension`，不区分 receiver 类型。
- 标量 receiver 无法在不重建的前提下直接探测（现无标量扩展，用户源码声明报 L0176），列为实施第 1 步。
- `f(2)` / `f(2.0)` 在 `f(x: Double)` 与 `f(n: Int)` 重载间无歧义（整数字面量不定型为 `Double`）。

## 设计与实现落点

1. **先失败测试**：`crates/lang-codegen/src/ssa/trusted_extension_tests.rs` 补一例 `Double`/`Int` 字面量与局部 receiver 的可信扩展直接调用；
   `crates/lang-cli/tests/native_cli/math.rs` 补 `2.0.pow(10)`、`x.pow(0.5)` 的 native 运行。若标量 receiver 在 refine 被拒，先在
   `ssa/refine/subset/callable/arguments.rs` 的扩展 receiver 准入中补 Copyable 标量临时值，再继续。
2. **lang-std**：`crates/lang-std/koven/math/math.ko` 追加四个 `borrow fun` 扩展，转发到新宿主原语 `mathDoublePow`、`mathFloatPow`
   （`Float.pow(Int)` 以 `Double` 计算后收窄，见下文用户裁定 1）。
3. **lang-cli**：`crates/lang-cli/src/standard_sources.rs` 对 math 源在 `authorize_math_source` 外追加 `authorize_range_extension_source`
   （与 `transforms.ko`、`iteration.ko` 相同的可信扩展身份，不新增授权种类）；`standard_sources/trusted_extension_tests.rs` 补身份用例。
4. **lang-frontend**：`type_checking/text_primitive.rs` 的 math 原语表增加 `Pow`（Double/Float）；可信扩展 receiver 集合已含 `Float`/`Double`，不改准入。
5. **lang-codegen**：`FloatOperator` 增加 `Pow`，`llvm/adapter/instruction/scalar.rs` 映射到 `llvm.pow`（链接 libm `pow`/`powf`）；
   verifier/render 同步。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 未 import `koven.math` 时 `2.0.pow(2.0)` 不可见；import 后四重载按实参类型选择 | `crates/lang-frontend/tests/type_trusted_extension.rs` 或新增 `type_math_pow.rs` | 待实现 |
| 普通值：`2.0.pow(10)` 为 `1024.0`，`2.0f.pow(3)` 为 `8.0`，`4.0.pow(0.5)` 为 `2.0` | `crates/lang-cli/tests/native_cli/math.rs` | 待实现 |
| 特殊值：`NaN.pow(0)`=1、`1.0.pow(NaN)`=1、`(-1.0).pow(+∞)`=1、`(-8.0).pow(1.0/3.0)` 为 NaN、`0.0.pow(-1)`=+∞、`(-0.0).pow(-1)`=-∞、`(-2.0).pow(3)`=-8 | 同上 | 待实现 |
| `Float.pow(Int)` 大奇数指数保持符号：`(-1.0f).pow(16777217)` 为 `-1.0` | 同上 | 待实现 |
| 用户同名顶层 `pow` 与扩展共存；`Int` receiver 无 `pow`（`2.pow(3)` 报未解析成员） | 前端测试 | 待实现 |
| 定向门禁：`cargo test -p lang-frontend`、`native_cli` 过滤 `math`、`standard_sources`、`check_docs` | 实现时记录 | 待实现 |

## 用户裁定（2026-12-15）

1. **`Float.pow` 的计算路径**：采纳。`Float.pow(Float)` 用 `powf`；`Float.pow(Int)` 先把 `this` 与 `n` 转为 `Double` 计算再收窄回 `Float`，
   Guide 13 注明这是“`Float` 不经 `Double` 中转”约定的例外。
2. **与 Kotlin/JVM 的偏离**：采纳。特殊值按 C（`1.0.pow(NaN)` 与 `(-1.0).pow(±∞)` 为 `1`），Guide 13 注明与 Kotlin/JVM 不同。

## 非目标

`absoluteValue`、`sign`、`roundToInt`/`roundToLong`、三角/指数/对数函数、`PI`/`E`；`koven.time` 全部成员（见提案 §9 推迟原因）。
