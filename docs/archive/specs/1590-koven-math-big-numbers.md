# SPEC-1590：`koven.math` 的任意精度数值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：实现或核对 `BigInt`、`BigDecimal` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-STD-1590` |
| 所属 Phase | Phase 2–5 |
| 语言规范 | [Guide v0.105](../../guide/README.md)，[Guide 13 任意精度数值](../../guide/13-program-runtime-standard-library.md#任意精度数值-bigint-与-bigdecimal) |
| 批准依据 | 2026-12-30 Feick 交付高精度 Math 交接文档，并确认本线做 M0 至 M3 后开 PR；公共合同按交接建议值起草，2026-12-30 22:30 SGT 用户同意 CI 通过（或仅 macOS 取消）即合入，以此启用 v0.105 |
| 前置 Spec | 无 |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-std` 新标准源 `koven/math/big.ko`；`lang-cli` 标准源登记；`lang-frontend` 构造来源限定；`lang-codegen` 标准图登记 |
| 语言语义变更 | 是：标准库合同新增，无语法、关键字与诊断码变化 |

## 1. Goal

业务程序 `import koven.math.*` 后，可用 `BigInt` 精确计算任意位整数，用 `BigDecimal` 精确加减乘并按调用者给定的
位数与舍入模式做除法和变更位数，失败以 `MathError` 结构化返回。

## 2. 修前事实

基线 main `66e82127a`、Guide v0.104：`import koven.math.*` 后 `BigInt`、`BigInteger`、`Decimal`、`BigDecimal`、
`Int128`、`UInt128` 均报 L0080。最大整数为 64 位，Ledger 复写只能用十亿分之一的 `Long` 定点与分段运算绕路。

## 3. 范围

- 新标准源 `crates/lang-std/koven/math/big.ko`（`package koven.math`），纯 Koven 实现：符号加低位在前的 10^8 进制
  `MutableList<Int>` 数段，零只有一种表示，非零最高段非零；乘法逐段提升到 `Long` 并逐步进位；多段除法用
  Knuth D（规范化、商估计、加回），单段除数走快路径。
- 公开 `BigInt`、`BigDecimal`、`RoundingMode`、`MathError` 及 Guide 13 表列的成员；资源上限为每值 100000 位有效
  数字、scale 0 至 100000、除法放大后 200000 位，超限在分配结果前返回 `LimitExceeded`。
- CLI 单文件与项目两条入口在编译单元的用户源含 `import koven.math.*` 或精确导入 `BigInt`、`BigDecimal`、
  `RoundingMode`、`MathError` 之一时，在标准源末尾追加该源（按词法 token 判定，注释与字符串不算），否则不加载；
  既有标准源位置不变。该源只取得新的 big 身份，不取得浮点、文本或可信扩展身份。
- 前端只允许授权的 big 源构造 `BigInt`、`BigDecimal`，用户源与冒充同包同路径的用户文件报 L0143（沿用
  `Duration`、`StringBuilder` 的既有机制）。

## 4. 非目标

- 运算符、`MathContext` 有效数字、科学计数法、`stripTrailingZeros`、浮点转换、原生 128 位整数。
- 可恢复的分配失败：分配失败仍按 Abort 合同终止。
- LSP 单文档分析加载 `koven.math`（既有缺口，见 §6）。
- Ledger 接入（M4）与性能对照（M5），由 Koven-Benchmarks 线完成。

## 5. 验收标准

- [x] 交接文档验收表 40 项（含多段除法、负数舍入、k 为负的放大分母路径、恰半、跨整数进位、舍入到零、
  解析拒绝、除零、负 scale 与 scale 超限）在单文件与项目两条入口逐字节一致：
  `cargo test -p lang-cli --test native_cli math_big`（`fixtures/math-big-1590/cases.ko`，另含 Knuth D 加回两例、
  Long 边界、上限与错误文本）。
- [x] PR #1018 审查的两项上限修复：`2 − ε`、`ε − 2`、`2 + (−ε)`、`−ε + 2`（ε = 10^-100000）返回 LimitExceeded，
  `1 − ε` 恰好合法；100000 位除以 1 且 targetScale 100000 在放大前返回 LimitExceeded；商位数临界时超限与合法各一例。
  分配前返回无法从输出观察，由代码路径保证（放大前按位数判断）。
- [x] 附件 69 条向量（`ledger-weighted-ratio-69.tsv`，SHA-256 `950fa71d…1c643`）按交接适配器规则走新库路径，
  69/69 一致，含两处除零与两处位数越界：`fixtures/math-big-1590/ratio69.ko`。
- [x] 固定种子 20261230 的 400 条随机对照（加减乘、商余、带 scale 除法七种模式、rescale；位数 1 至 400、
  10^8 段边界）与 Python 整数绝对值商余恢复符号的期望一致：`fixtures/math-big-1590/random.ko`。
- [x] 用户直接构造 `BigInt`、`BigDecimal` 报 L0143；读取私有系数报 L0080；项目内冒充 `koven/math/big.ko` 的用户
  文件构造报 L0143。
- [x] 标准源登记与身份：`cargo test -p lang-cli --bin kovenc -- standard_sources unit_build` 33 项通过（1 项既有 ignore），
  含按需判定：无导入、只导入 `abs`、注释与字符串里的导入不追加；wildcard、别名精确导入、`RoundingMode` 精确导入
  追加；项目中一份用户源导入即追加，冒充 `koven/math/big.ko` 的用户源不取得 big 身份。复审补充：精确导入的名称后
  仍接 `.`（`koven.math.BigInt.Helper`、`koven.math.BigInt.*`）与子包通配 `koven.math.sub.*` 不追加；用户在
  `koven.math.BigInt` 下的子包经精确与通配导入照常解析运行（`native_cli math_big`）。
- [x] 按需加载的双入口：未导入或只导入 `abs` 时大数名称报 L0080；精确导入 `BigInt` 与 `abs` 时两条入口输出一致。
- [x] 既有 `koven.math` 用例不变：`native_cli math` 共 19 项（含 math_big 7 项、math 6 项、time_and_math_props 6 项）通过。
- [x] PR #1018 合并候选的 CI：按用户条件，全绿或仅 macOS 作业取消时合入；实际结论见 PR #1018 的最终运行。

## 6. 记录与限制

- 标准源中的 `internal` 成员对用户源可见（标准源与用户源同一编译单元）；本源不使用 `internal`，`BigInt` 到
  `BigDecimal` 经公开 `toBigDecimal()` 与 `BigDecimal` 内部的同类私有解构完成。
- LSP 单文档分析只追加内建 Display，不加载任何 `koven.math` 源；既有 `abs` 与新 `BigInt` 同样报未解析，属既有缺口。
- 本机 Linux x86_64、调试构建 kovenc：4096 位的 1/3 除法、与 4096 位值相乘再除回，一轮约 15 ms。
- 按需加载的编译耗时（同机空闲、调试构建 kovenc、单行程序、交替各 8 轮取中位数）：未导入时 `check` 1.227 秒
  （主干）对 1.248 秒（本分支），`build` 1.259 对 1.274 秒，差别在波动内；导入 `koven.math.*` 时本分支 `check`
  1.985 秒、`build` 2.038 秒，主干同一程序（未加载本源）为 1.252、1.283 秒。

## 7. 后续项：其余标准源的按需加载

用户 2026-12-30 要求记为后续项，本 Spec 不改其他源。按需机制（`lang-cli` 的 `standard_sources/demand.rs`）
落地后，评估下列常驻源改为同一机制：

| 候选 | 行数 | 触发导入 | 需先确认的依赖 |
|---|---|---|---|
| `koven/net/net.ko` | 1132 | `koven.net` | 自身 `import koven.time.Duration`，触发 net 须同时加载 time |
| `koven/io/file.ko` | 305 | `koven.io` 的 File、Directory 等 | 与 `io/path.ko`、`io/stdout.ko`、`io/stderr.ko` 同包，须按名称而非包判定 |
| `koven/time/time.ko` | 126 | `koven.time` | 自身 `import koven.math.round`，触发 time 须同时加载 math |
| `koven/concurrent/concurrent.ko` | 12 | `koven.concurrent` | 名称授权（`authorize_concurrent_source`）随源走 |
| `koven/math/math.ko` | 116 | `koven.math` 的原有函数 | 被 time 依赖 |
| `koven/system/system.ko` | 10 | `koven.system` | 无 |
| `koven/algorithms/transforms.ko`、`iteration.ko` | 318、190 | 须核对是否属于内建环境的成员查找 | 若是内建成员，必须常驻 |
| `koven/text/text.ko` | 403 | `koven.text` | big 与 io 也读它；须核对 `buildString`、`StringBuilder` 是否有隐式使用 |

须常驻的核心：内建环境（`Result`、`Pair`、内建 Display、`builtin/members.ko`、`ranges.ko`）不经 import 即可用，
`println` 等经 `io/stdout.ko`、`io/stderr.ko`。依赖闭包须在标准源之间传递计算（当前判定只看用户源的导入，
big 源自身的 `import koven.text.*` 由常驻 text 满足）。LSP 单文档分析另有缺口，须同步处理。
