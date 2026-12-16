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
| 未 import `koven.math` 时 `2.0.pow(2.0)` 不可见；import 后四重载按实参类型选择 | `crates/lang-frontend/tests/type_math_pow.rs`（真实 math 源，exact/wildcard import；字面量与局部 receiver 选 `Int`/`Double`/`Float` 重载）；CLI 未 import 报 L0165（`native_cli/math.rs` 负例） | 通过 |
| 普通值：`2.0.pow(10)` 为 `1024.0`，`2.0f.pow(3)` 为 `8.0`，`4.0.pow(0.5)` 为 `2.0` | `native_cli/math.rs::pow_extensions_follow_c_annex_f_on_both_entries`（单文件与项目两入口；另含 `4.0f.pow(0.5f)`=2.0、`2.0.pow(-1074)`=4.9E-324） | 通过（macOS） |
| 特殊值：`NaN.pow(0)`=1、`1.0.pow(NaN)`=1、`(-1.0).pow(+∞)`=1、`(-8.0).pow(1.0/3.0)` 为 NaN、`0.0.pow(-1)`=+∞、`(-0.0).pow(-1)`=-∞、`(-2.0).pow(3)`=-8 | 同上（另含 `(-1.0).pow(-∞)`=1、`NaN.toFloat().pow(0)`=1） | 通过（macOS；Linux 未运行） |
| `Float.pow(Int)` 大奇数指数保持符号：`(-1.0f).pow(16777217)` 为 `-1.0` | 同上 | 通过 |
| 用户同名顶层 `pow` 按 Guide 13 的普通 overload set 规则共存或冲突；`Int` receiver 无 `pow`（`2.pow(3)` 报未解析成员） | `type_math_pow.rs` 与 `native_cli/math.rs::pow_extension_negative_cases_report_stable_codes`：`Int` receiver 报 L0080，`Float` 配 `Double` 实参报 L0123；同名顶层 `pow` 按普通名字规则——exact import 报 L0150，wildcard import 被文件绑定遮蔽（与普通函数 `abs` 相同，L0084/L0165） | 通过（Guide 13 “共存或冲突”；原验收行措辞“共存”已按 Guide 校正） |
| 定向门禁：`cargo test -p lang-frontend`、`native_cli` 过滤 `math`、`standard_sources`、`check_docs` | 见下方“实现记录” | 通过（kovenc bin 中 run_control 11 项环境失败，见下） |

### 实现记录（2026-12-16，分支 `feature/spec-0974-impl`，基点 13cb01c49，未合 main）

- 第 1 步结论：标量 receiver 在调用侧已可用；阻塞点在扩展体内。refine 子集的 `this` 只接受 nominal receiver，
  可信扩展的合成 Borrow `this` 被拒后整函数回落旧路由，旧路由不支持原语调用与数值转换（`mathDoublePow(this, x)`、
  `this * n.toDouble()` 报 UnsupportedNode）。修复：`refine/subset/tagged.rs` 与 `refine/build/tagged.rs` 在无
  nominal receiver 时把 `this` 当具名形参（只有 Copyable 时按值读取），未新增能力；回归用例为
  `ssa/trusted_extension_tests.rs` 的浮点标量 receiver 用例。
- 原语 `mathDoublePow`/`mathFloatPow` 登记在 `processExit` 之后，既有标准符号编号不变；Kani 原语覆盖 33→35（Kani 未运行）。
- `ssa/model.rs` 1000→1002 行，登记有界例外（`scripts/rust-size-policy.json`）。
- 验证（macOS，`-j 4`）：`cargo fmt --all --check` 通过；`cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --all-targets -D warnings`
  通过；`cargo test -p lang-frontend --no-fail-fast` 全部通过；`lang-codegen --lib` 过滤 `trusted_extension_tests`、
  `verify_operation::scalar`、`refine`、`native_sanitizer_tests::conformance` 544 通过；`native_cli` 过滤
  `math`/`trusted_extension`/`algorithms`/`text` 72 通过（与另两个 cargo 任务并行时出现子程序超时，`--test-threads 4` 重跑通过）；
  `cargo test -p lang-cli --bin kovenc` 91 通过，`run_control` 11 项进程/信号用例失败（未改该代码，关沙箱仍失败，未在基线复现确认）；
  `check_rust_sizes.py --base origin/main` 通过；`check_docs.py` 通过；`conformance_gate.py` probes 181/182（1 项 known_unimplemented）、programs 10/10、regression 0。
- 未运行：Linux 平台、Kani、`scripts/loan_kernel/phase2_replay`（已同步其 math 授权）、`lang-lsp`、`native_cli` 全量。

## 用户裁定（2026-12-15）

1. **`Float.pow` 的计算路径**：采纳。`Float.pow(Float)` 用 `powf`；`Float.pow(Int)` 先把 `this` 与 `n` 转为 `Double` 计算再收窄回 `Float`，
   Guide 13 注明这是“`Float` 不经 `Double` 中转”约定的例外。
2. **与 Kotlin/JVM 的偏离**：采纳。特殊值按 C（`1.0.pow(NaN)` 与 `(-1.0).pow(±∞)` 为 `1`），Guide 13 注明与 Kotlin/JVM 不同。

## 非目标

`absoluteValue`、`sign`、`roundToInt`/`roundToLong`、三角/指数/对数函数、`PI`/`E`；`koven.time` 全部成员（见提案 §9 推迟原因）。
