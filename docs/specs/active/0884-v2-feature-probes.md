# SPEC-0884：Guide v0.54–v0.60 新能力的 conformance 探针

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 z11–z19 探针及其发布证据分母 · **唯一真源**：本批探针与分母变化

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4、6 |
| 路线图 | V2、V3 |
| 前置 Spec | [SPEC-0875](0875-v1-run-ok-release-evidence.md)、[SPEC-0877](0877-float-display.md) 至 [SPEC-0883](0883-char-code-points.md) |

用户于 2026-12-06 授权为 v0.54–v0.60 新启用能力追加 z11+ 探针，并在与 V1 发布证据冻结冲突时裁定
“扩大 V1 发布集”：更新冻结分类与分母，并为新 abort 探针补导出。

## 探针

| 探针 | 类别 | Guide / Spec |
|---|---|---|
| `z11_float_display` | run_ok | 13 / 0877 |
| `z12_stderr_write` | run_ok，stdout 与 stderr 均为 oracle | 13 / 0878 |
| `z13_math_basics` | run_ok | 13 / 0879 |
| `z14_construction_expected` | run_ok | 11 / 0880 |
| `z15_const_double` | run_ok | 05 / 0881 |
| `z16_float_integer_conversion` | run_ok | 04 / 0882 |
| `z17_float_to_int_abort` | runtime_abort `value out of range for Int` | 04、09 / 0882 |
| `z18_char_code_points` | run_ok | 04 / 0883 |
| `z19_neg_char_to_int` | compile_fail L0080 | 04 / 0883 |

正常返回探针沿语料的强 oracle 约定：计算结果在源码内与字面量比较，只打印字面量标签；浮点文本与
码点期望由 OpenJDK 25 核对。科学计数法与 `Int.MIN_VALUE` 不在 Guide 内，探针不使用。

## 发布证据

- 语料 164→173；冻结分类摘要更新为新集合；正常返回发布分母 143/286 → 150/300，新探针在补跑
  Linux sanitizer 批次前计为未覆盖。
- abort 目录增加 `z17_float_to_int_abort`（表达式 `missing.toInt()`），codegen 导出测试同步。
- 导出器新增 `Stderr`（`koven/io/path.ko`、`stderr.ko`）与 `Math`（`math.ko`）标准输入，授权与 CLI 相同，
  发布核验按候选源码逐字节比对 `path.ko`/`stderr.ko`/`math.ko`。
- run_ok 发布核验与生产者均改为使用探针的 `stderr` oracle（缺省为空）。

## 验收

- `conformance_gate.py --batch z`：19/19 能力通过，单文件与项目模式一致（kovenc debug，macOS）。
- 导出器：`KOVEN_SANITIZER_RUN_OK_ARTIFACTS` 选中 7 个新正常返回探针，14 个布局全部导出；abort 导出含 z17。
- 脚本测试：conformance、release evidence、abort/run_ok sanitizer 相关测试通过；
  `test_ci_toolchain_image` 的一项失败在基线上同样存在（环境原因），与本切片无关。
- 未运行：Linux sanitizer 批次（需 Linux x86_64 与 LLVM 21.1.8），新探针的发布覆盖待补。
