# SPEC-0965：所有权影子对照的 CI 零分歧门禁

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护影子对照门禁或其语料时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改 CI 与检查脚本 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意按建议顺序先做 CI 门禁 |
| 前置 Spec | [SPEC-0960](0960-ownership-kernel-shadow.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

每个 PR 都在仓库全部用户 `.ko` 上运行影子对照，要求前端与内核零分歧，使后续改动前端或内核时不会悄悄引入分歧。

## 2. 范围

1. `scripts/check_ownership_shadow.py`：
   - 语料：对 git 跟踪的 `.ko`（排除 `crates/lang-std/` 标准库源码）在 `KOVEN_OWNERSHIP_SHADOW=1` 下运行 `kovenc check`，并行执行、按路径顺序汇总。
   - 失败条件：任何分歧（静默丢失、内核更严、区间不同、内核失败）；进程崩溃（信号、退出码 101 或 panic 文本）；报告摘要不认识，或计数与逐条行不符；整个语料没有对照到任何函数。
   - 只计数不失败：范围外、前端不支持、未对照、无报告。
2. CI：`ci.yml` 的 Targeted Tests 作业在已知限制检查之后增加一步，仅 Linux 运行（对照只依赖纯判定，与宿主无关），超时 15 分钟。
3. 脚本单元测试 `scripts/tests/test_check_ownership_shadow.py`，由 docs 作业的 `unittest discover` 执行。

## 3. 非目标

- 不改变影子对照的判定、报告格式或开关语义。
- 不要求缩小范围外数量；不把门禁扩展到 macOS。

## 4. 验收

- [x] 单元测试覆盖：解析摘要与四类分歧、未对照与无报告的区分、计数不符与格式不认识时报错、分歧与崩溃失败、零函数失败、开关值恰为 `1`、语料排除标准库并排序。
- [x] 变异：不核对计数、不判崩溃、不要求对照到函数、不打开开关，四项均被单元测试捕获。
- [x] 在 SPEC-0960 head `447c8e63b` 构建的 kovenc 上全仓实跑通过。
- [x] Architecture 页登记门禁。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `python3 -m unittest scripts.tests.test_check_ownership_shadow` | 10 passed | — |
| 四项变异 | 全部被捕获 | 第一次写的“不判崩溃”变异因 `or` 优先级未改变行为，改为整体恒假后被捕获 |
| `python3 scripts/check_ownership_shadow.py --cli <447c8e63b 的 kovenc>` | files=789、functions=2273、agree=2255、out_of_scope=18、frontend_unsupported=0、not_compared=116、no_report=21、分歧 0 | 串行 175 秒，并行 42 秒，两次汇总相同 |
| `python3 -m unittest discover -s scripts/tests` | 1273 项：1 项失败 | `test_ci_toolchain_image` 的 `test_bad_rust_payload_cannot_be_extracted_or_executed` 在不含本改动的 `447c8e63b` 上同样失败（依赖 CI 工具链镜像环境），与本切片无关 |
| `python3 scripts/check_docs.py` | 通过 | — |
