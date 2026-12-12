# SPEC-0925：十个 V1 验收程序的 Linux ASan/LSan 证据

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 V1 程序 sanitizer 导出或复核 V1/V3 发布证据时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 4（sanitizer 证据），6（发布证据对账） |
| 路线图 | [V1、V3](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 | [SPEC-0567](../../specs/active/0567-v1-release-evidence.md)、[SPEC-0812](../../specs/active/0812-linux-program-sanitizer-evidence.md)、[SPEC-0857](../../specs/active/0857-map-membership.md) |
| 语言语义变更 | 无 |

## 背景

主干 `f0ac641a6` 的双宿主 conformance 已经 10/10 运行通过 V1 验收程序，但 Linux ASan/LSan 门只登记了
`raii_state_machine`、`varint_codec`、`word_count` 三个程序。其余七个（`config_parse`、`expr_eval`、
`linked_stack`、`text_log_summary`、`query_pipeline`、`dag_refcount`、`worker_pipeline`）没有 sanitizer 证据，
V1 标题要求的“ASan/LSan 干净”因此未闭合。

## 设计

1. **导出与生产共用入口规划**。原 sanitizer 导出端用测试专用的 `plan_sanitizer_entry`，只支持内建 `String`
   错误显示，`text_log_summary` 的 `main(): Result<Unit, AppError>`（用户 `Display`）无法规划。现从
   `emit_native_owned_unit_object` / `emit_native_const_owned_unit_object` 抽出
   `owned_unit_process_program` / `const_owned_unit_process_program`，由生产 object 发射与 sanitizer 导出共用，
   删除测试专用函数。sanitizer 检查的 IR 因此与 `kovenc` 实际生成的 IR 走同一条 lowering 与进程包装规划。
2. **按程序授权标准源**。导出端按程序选择 `ExportKind`：`text_log_summary` 用 `Text`，新增 `Concurrent`
   种类为 `worker_pipeline` 加载并授权 `koven/concurrent/concurrent.ko`（名称与类型两侧）。
3. **登记全部十个程序**。`scripts/check_native_sanitizers.py` 的 `CONFORMANCE_PROGRAMS` 增加七个程序及其
   ASan 见证函数；新单测要求登记集合恰为 `conformance/programs/` 下的全部十个目录。

| 程序 | ASan 见证 | 本机插桩后见证内访存检查数 |
|---|---|---:|
| `raii_state_machine` | `Session.apply` | 41 |
| `varint_codec` | `Reader.next` | 17 |
| `word_count` | `countWords` | 77 |
| `config_parse` | `Cursor.peek` | 4 |
| `expr_eval` | `Parser.peek` | 4 |
| `linked_stack` | `Stack.push` | 11 |
| `text_log_summary` | `parseRecord` | 1 |
| `query_pipeline` | `countBy` | 6 |
| `dag_refcount` | `Edge.describe` | 8 |
| `worker_pipeline` | `runImplicitJoin` | 2 |

原三个程序的检查数与 SPEC-0567 记录一致，说明共用规划没有改变它们的 IR。

## 非目标

- 不改语言语义、诊断或标准库；不扩展 UBSan（仍为 NOT COVERED）。
- 不把整个 conformance 矩阵纳入 sanitizer；V3 的整矩阵覆盖仍是后续工作。
- 本机 macOS 不作为 sanitizer 运行宿主（见验收表）。

## 验收

| 验收项 | 检查 | 结果 |
|---|---|---|
| 双宿主 10/10 运行 | 主干 CI 48731521901（`f0ac641a6`）的 macOS artifact `16496313900`、Linux artifact `16496321044` 用 `conformance_gate.py --require-complete --baseline conformance/baseline-aef3f4f8.tsv --compare-evidence` 离线复验 | `dual-host parity verified commit=f0ac641a hosts=Darwin/Linux probes_cap_passed=180/182 programs_passed=10/10` |
| 登记完整性红测 | `python3 -m unittest scripts.tests.test_check_native_sanitizers` | 改动前 `test_registers_every_v1_acceptance_program` 失败，改动后 26 项通过、1 项 Linux 专用跳过 |
| 二十种布局导出 | `KOVEN_SANITIZER_CONFORMANCE_ARTIFACTS=<dir> bash scripts/run_codegen_default_tests.sh --offline native_sanitizer_tests::conformance::v1_programs_export_verified_sanitizer_ir -- --exact --nocapture` | 通过；二十份 `raw.ll` 均为 `define i32 @main()` |
| 本机 macOS 插桩与普通运行 | LLVM 21 clang 插桩 `asan.ll`、链接 ASan；`raw.ll` 普通构建运行 | 二十种布局均插桩、链接成功，见证函数内有访存检查；普通运行退出 0、stdout 与 `expected.txt` 逐字节一致、stderr 为空。macOS 上运行 ASan 版本会挂起（原有的 `raii_state_machine` 同样如此），sanitizer 运行以 Linux 为准 |
| Linux ASan/LSan | CI `Linux native sanitizer contracts`：`python3 scripts/check_native_sanitizers.py --linux` | [PR #801 run 48768977357](https://github.com/Halckon/Koven/actions/runs/48768977357)（PR head `8e3166d84`，测试 merge `70f40627`）artifact `16515493387`（ZIP SHA-256 `ae78a917a97097cba5537f1c8482e330031d948a8411f8aa1446f26d37334aaf`）：十个程序二十种布局的 ASan 与独立 LSan 均退出 0、stdout 与 `expected.txt` 逐字节一致、stderr 为空 |
| 回归 | codegen 默认测试、`lang-cli` 测试、clippy、conformance、check_docs | codegen 默认 4112 通过、79 ignored；`lang-cli` 全部目标通过（`native_cli` 377 项；并行负载下 `text_bytes::concatenation_preserves_cleanup_for_compound_boolean_text_and_enum_when_subjects` 曾两次超过 10 秒墙钟期限被终止，单独连跑 20 次全部通过，判定为负载超时）；clippy `-D warnings`、fmt、尺寸门禁、check_docs 通过；conformance 180/182、10/10、regression 0、internal_error 0；脚本单测 1194 项仅 `test_ci_toolchain_image` 失败（main 同样失败，本机环境） |
