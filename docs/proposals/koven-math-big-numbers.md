# `koven.math` 任意精度数值：M0 现状、原型与合同决策

> **性质**：非规范候选 · **状态**：§5 合同与 §6 决策已由 Guide v0.105 启用（2026-12-30 用户同意合入），本文其余未启用；现行规则以 [Guide 13](../guide/13-program-runtime-standard-library.md#任意精度数值-bigint-与-bigdecimal) 为准 · **读取时机**：追溯 `koven.math` 任意精度数值的合同来由与决策时 · **唯一真源**：本文的决策清单

日期 2026-12-30。依据《Koven 高精度 Math 标准库开发交接》。用户确认本线做 M0–M3 后开一个 PR，合同按建议值推进、
逐项决策随 PR 审查。

## 1. 主干核对

- 开工时 `origin/main` 为 `82d77fc2b`（与交接基线一致）；实施期间 main 前进到 `66e82127a`（只合入 PR #1013，
  把 V1 真实程序移出主仓），Guide 仍为 v0.104。
- 远端 215 个分支中没有数值、BigInt、Decimal、Int128 或 Ledger 精度相关的在途分支或 Spec；主树最大 Spec 编号 1563，
  远端分支用到 1581。为避开本机其他工作树可能占用的 1564–1589，本线取 **SPEC-1590**、Guide **v0.105**。
- 读过根 `AGENTS.md`、`crates/lang-std/AGENTS.md`、`docs/AGENTS.md`；标准源登记见 `crates/lang-cli/src/standard_sources.rs`。

## 2. 复现

主干 kovenc（Linux x86_64，调试构建）对下列文件 `kovenc check`，六个类型名逐一替换，全部报 L0080 `unresolved name`：

```kotlin
import koven.math.*

fun identity(x: BigDecimal): BigDecimal = x
```

`BigInt`、`BigInteger`、`Decimal`、`BigDecimal`、`Int128`、`UInt128` 各两处（参数与返回类型）。

## 3. 普通用户包原型

原型是一个普通用户包（数段、BigInt、BigDecimal 三个源文件加验收程序），按仓库规则临时包不入库。表示为符号加低位在前的 10^8 进制 `MutableList<Int>`；
乘法逐段提升到 `Long`，多段除法用 Knuth D，十进制除法按交接文档的 k 规则只做一次商余后舍入。

| 验收 | 结果 |
|---|---|
| 交接文档验收表（40 项，含多段除法 `500 / 133.3333` 24 位、负数舍入、k<0、恰半、跨整数进位、舍入到零、解析拒绝、除零、负 scale、scale 越界） | 40/40 一致 |
| 附件 69 条向量（SHA-256 `950fa71d…1c643`），按交接适配器规则走新库路径 | 69/69 一致（含两处除零、两处位数越界） |
| 固定种子随机对照 600 条（加减乘、商余、带 scale 除法七种模式、rescale；1–400 位） | 600/600 一致 |
| Knuth D 加回分支 | 两例（`49999999500000000000000000000000 / 500000000000000000000001` 等）命中并正确 |
| 性能（调试构建 kovenc，生成代码未优化） | 4096 位 1/3 除法、乘以 4096 位值再除回，一轮约 15 ms |

上述用例随后原样迁入标准源，作为 `native_cli math_big` 的双入口 fixture（随机对照缩为 400 条）。

## 4. 语言缺口与编译器阻断

| # | 现象 | 最小复现 | 绕路与代价 | 分类 |
|---|---|---|---|---|
| G1 | 用户包无法隐藏 value class 构造器；私有字段不删除构造参数（Guide 11） | 外部包 `BigInt(true, list)` 编译通过，得到非规范值 | 标准源沿用 `Duration`、`StringBuilder` 的受信来源构造限制：前端加一处名称加来源判定，用户调用报 L0143；用户包仍无此能力 | 未定义的语言合同（无私有构造器） |
| G2 | 标准源的 `internal` 成员对用户源可见 | 在 `big.ko` 写 `internal fun magnitudeCopy()`，用户单文件与项目都能调用 | 不用 `internal`；BigInt 到 BigDecimal 改经公开 `toBigDecimal()`，`fromParts` 多一次系数复制 | 未定义的语言合同（标准源的模块归属） |
| G3 | 非 Copyable 分量不能单独移出（L0132），只能按字段名整体解构 | `val q = pair.first` 报 L0132 | `divRem` 返回 `Pair`，调用方写 `val (first, second) = r`；借用读取 `r.first.toString()` 可用 | 现行规则，影响 API 形状 |
| G4 | 借用参数里的 `Result` 不能移出 `success`（L0133） | `fun take(r: Result<..>) = when (r) { is Ok -> r.success ... }` | 参数写 `own` | 现行规则 |
| G5 | 无运算符重载、无值类自动复制 | — | 方法调用；需要第二个 owner 时 `clone()` | 现行规则（交接已知） |
| G6 | 分配失败不可恢复 | Guide 13 Abort 合同 | 上限在分配前检查返回 LimitExceeded；真正 OOM 仍 abort | 运行时缺失 |
| G7 | LSP 单文档分析不加载任何 `koven.math` 源 | `crates/lang-lsp/src/analysis.rs` 只追加内建 Display | 既有 `abs` 与新 `BigInt` 在 LSP 里同样未解析；未在本线修复 | 既有缺口 |

未遇到需要改编译器才能实现算法的阻断；G1、G2 只影响封装。

## 5. 合同（已写入 Guide v0.105 草案）

- **包与加载**：`package koven.math`，新标准源 `koven/math/big.ko`，只在用户源导入时追加在标准源末尾；只取得新的
  big 身份（限定构造），不取得浮点、文本或可信扩展身份。须 exact 或 wildcard import。
- **类型**：`BigInt`、`BigDecimal`（move-only value class，构造器不公开，表示私有）、`RoundingMode`（enum）、`MathError`（enum，实现 Display）。
- **签名**（默认 Borrow，结果为独立 owner）：
  - `BigInt.fromLong(Long): BigInt`、`BigInt.parse(String): Result<BigInt, MathError>`
  - `BigDecimal.fromLong(Long): BigDecimal`、`BigDecimal.parse(String)`、`BigDecimal.fromParts(coefficient: BigInt, scale: Int): Result<BigDecimal, MathError>`
  - 共有：`clone()`、`signum(): Int`、`compareTo(other): Int`、`negate()`、`abs()`、`add/subtract/multiply(other): Result<T, MathError>`、`toLongExact(): Result<Long, MathError>`、`toString()`
  - `BigInt.isZero()`、`BigInt.toBigDecimal()`、`BigInt.divRem(other): Result<Pair<BigInt, BigInt>, MathError>`
  - `BigDecimal.scale()`、`unscaledValue(): BigInt`、`rescale(newScale, rounding)`、`divide(other, targetScale, rounding)`、`toPlainString()`
- **错误**：`InvalidFormat`、`DivideByZero`、`InvalidScale`、`Inexact`、`OutOfRange`、`LimitExceeded`，无载荷。
- **资源上限**：每值有效位数 ≤ 100000；scale 0–100000；除法放大后 ≤ 200000 位；分配前检查。

## 6. 待确认决策（每项为本线采用的建议）

| # | 决策 | 采用 | 理由 / 备选 |
|---|---|---|---|
| D1 | 包位置 | `koven.math`，新文件 `koven/math/big.ko` | 交接复现即 `import koven.math.*`；用户同名类型优先于 wildcard（实测）。备选 `koven.math.big` |
| D2 | 类型名 | `BigInt`、`BigDecimal`，不设 `BigInteger`/`Decimal` 别名 | 交接建议整数只留一个名称 |
| D3 | 舍入模式分量 | `Down`、`Up`、`Floor`、`Ceiling`、`HalfUp`、`HalfEven`、`Unnecessary` | 沿用 Koven 标准库 PascalCase（`NetErrorKind.TimedOut`），备选 Kotlin/Java 的 `HALF_UP` |
| D4 | 错误类型 | 独立 `MathError` enum，无载荷，实现 Display | 备选给 InvalidFormat 加字节偏移（同 `ParseError.InvalidDigit`）；后加载荷会破坏穷尽 `when` |
| D5 | 加减乘也返回 `Result` | 是（只可能 LimitExceeded） | 用户输入不得触发 abort；备选超限 abort 换取更短调用 |
| D6 | 资源上限 | 100000 位 / scale 100000 / 除法 200000 位 | 覆盖 Ledger 4096 位；舍入点在调试构建下仍是秒级以内；备选 1000000 位 |
| D7 | 构造器 | 不公开，复用 L0143 受信来源机制 | 规范化不变量只在标准源内维持 |
| D8 | `==` | value class 结构相等：`BigDecimal` 比较 scale，`1.20 != 1.2`；数值比较用 `compareTo` | 与 Java `equals` 一致且与散列一致；备选另起 Guide 规则让 `==` 按数值（需改编译器） |
| D9 | `divRem` 结果 | `Pair<BigInt, BigInt>`（`first` 商、`second` 余） | 不新增公开类型；备选专用 `QuotientRemainder(quotient, remainder)` |
| D10 | 变更位数的名称 | `rescale`（交接用名） | 备选 Java 的 `setScale` |
| D11 | 除法入口 | 只有 `divide(other, targetScale, rounding)` | 无精确除法 / MathContext；交接建议推迟 |
| D12 | `BigDecimal.toLongExact` | 有小数为 Inexact，超范围为 OutOfRange | — |
| D13 | 解析语法 | ASCII，允许 `+`、前导零；拒绝 `.1`、`1.`、指数、空白 | 交接候选；科学计数法推迟 |
| D14 | scale 只允许 ≥ 0 | 是 | 交接建议 |
| D15 | 复制命名 | `clone()` | 与 `String.clone()`、`Sender.clone()` 一致 |
| D17 | 加载方式 | 按需：用户源 `import koven.math.*` 或精确导入四个大数名称之一时才加入编译单元 | 用户 2026-12-30 选择先做按需加载；未导入的程序不付解析与检查成本，只导入 `abs` 等也不加载 |
| D16 | 版本与编号 | Guide v0.105、SPEC-1590；合并 PR 即启用 v0.105 | 合并前须用户明确同意启用 |

## 7. 未跑项

- 双宿主 CI（macOS ARM64）未跑；本机只有 Linux x86_64。
- LSP 加载未修复（G7）。
- Ledger 接入与性能对照（M4、M5）不在本线。
