# SPEC-1591：标准源按需加载

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：实现或核对标准源的加载条件时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-CLI-1591` |
| 所属 Phase | 编译单元组装（CLI） |
| 语言规范 | [Guide v0.105](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-30 Feick：PR #1018 合入后“再开发其他标准源改按需加载的功能”；候选与依赖见 [SPEC-1590 §7](1590-koven-math-big-numbers.md) |
| 前置 Spec | [SPEC-1590](1590-koven-math-big-numbers.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-cli` 标准源登记 |
| 语言语义变更 | 否 |

## 1. Goal

未引用某个标准 package 的程序，不再为它解析、检查和降低标准源；所有合法程序的结果与诊断不变。

## 2. 修前事实

main `d9f7e20e5`：除 `koven/math/big.ko`（SPEC-1590 起按需）外，每个编译单元无条件追加 16 份标准源约 2900 行，
其中 `net.ko` 1132 行、`text.ko` 403 行、`transforms.ko` 318 行、`file.ko` 305 行。

## 3. 范围

- 常驻：内建环境 `core/result.ko`、`core/pair.ko`、前端追加的 Display、`builtin/members.ko`，以及 `algorithms/ranges.ko`
  （范围原语与 `take`/`drop`）和 `algorithms/transforms.ko`：无需 import 的 `in`／`!in` 成员关系降低为它的私有
  `containsElement`，初版把它改成按需后 13 项成员关系用例在构建期报 UnsupportedNode，因此保持常驻。测试模式另加 `test/assert.ko`。`println` 是内建函数，不依赖 `io/stdout.ko`。
- 按需（以 package 为单位）：`koven.text`、`koven.io`（path、stdout、stderr、file 四份同包源一起）、`koven.math`（math.ko）、
  `koven.concurrent`、`koven.net`、`koven.system`、`koven.algorithms`（iteration）、`koven.time`。
  用户源任一处出现 token 序列 `koven . <package>` 即追加：覆盖 import（含 wildcard、精确、别名）、`package` 头与
  不经 import 的绝对限定名（如 `koven.math.abs(-3)`）。注释、字符串与 `mykoven.io` 等不算。
- 标准源之间的依赖按静态表补全：net 带 time，time 带 math；big 带 text。测试核对表与各标准源的实际引用一致。
- big 源沿用 SPEC-1590 的导入规则；追加顺序与各源的授权不变。

## 4. 非目标

- 按名称（而非 package）细分加载；LSP 单文档分析加载标准源（既有缺口）。
- 改变任何标准源内容、授权或 Guide 合同。

## 5. 验收标准

- [x] 标准源登记 35 项：`cargo test -p lang-cli --bin kovenc -- standard_sources unit_build`（1 项既有 ignore）。
  含 9 种写法的按需判定（无引用、注释与字符串、`koven.io` 精确导入、不导入的 `koven.math.abs`、net 带 time 与 math、
  time 带 math、BigInt 带 text 与 math、algorithms（iteration）/concurrent/system、`mykoven.io` 不算），以及依赖表与源码一致。
  原有全部源的登记、身份与避让测试改经测试专用的“追加全部源”入口，断言不变。
- [x] 全量 `native_cli`（Linux x86_64，调试构建）：1509 通过、7 项既有 ignore。12 项失败均为环境：9 项沙箱内核
  不支持 IPv6（`os error 97`），3 项 `final_debug_artifacts` 因本机 `LLVM_SYS_211_PREFIX` 指向的包装目录没有
  `llvm-dwarfdump`，不设该变量复跑 5/5 通过。初版把 transforms 改为按需时另有 13 项成员关系用例失败，
  已改为常驻并复测通过。
- [x] 离线 phase2 宿主标准源次序：`cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test general_standard` 5/5。
- [x] 编译耗时前后对比：同机空闲、调试构建 kovenc，主干 `d9f7e20e5` 与本分支交替各 8 轮取中位数（秒）：

  | 程序 | main check | 本分支 check | main build | 本分支 build |
  |---|---|---|---|---|
  | 只有 `println` | 1.254 | 0.133 | 1.284 | 0.169 |
  | `import koven.text.*` | 1.266 | 0.259 | 1.294 | 0.323 |
  | `import koven.io.*` | 1.242 | 0.271 | 1.281 | 0.315 |
  | `import koven.net.*`（带 time、math） | 1.242 | 0.679 | 1.296 | 0.712 |
  | `import koven.math.*` 并用 BigInt | 1.970 | 0.742 | 2.249 | 0.936 |
- [x] PR CI：以本 PR 最终运行为准，合入由用户决定。
