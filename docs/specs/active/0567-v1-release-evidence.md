# SPEC-0567：v1 双宿主验收证据首片

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：复用 v1 验收矩阵证据或安排剩余阻塞项时 · **唯一真源**：本片范围与离线验收记录；语义及范围分别以 Guide 和 Roadmap 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `5d9796386b09a5a513270e3e1a468f542920c33d` |
| 所属 Phase | Phase 6 证据对账，使用 Phase 2–4 的可观察失败 |
| 路线图 | [V1/V2，V3 交接](../../roadmap/by-stage.md#p5-验收与发布) |
| 兼容性审阅 | [D16 Z9](../../proposals/v1-freeze-decisions.md#z9-一致性矩阵的形态v2) |
| 语言语义变更 | 无 |

## 范围与验收

用现有双宿主 CI 产物建立当前主干基线。离线验证先按当前语料及历史 TSV 重算单包
比较结果，再对账两份包的编译器提交、条目集合、比较结果和成功 stdout。
`--require-complete` 要求每份包包括账本中的所有探针和程序。双包比较还要求宿主系统不同。
单包及双包的定向排查仍可使用选样证据。发布验收另核 GitHub run 的完整提交、实际宿主架构与工具身份；
证据包内短 SHA 只作为一致性检查。能力缺口、V3 清理证明及正式安装验收各自另行计数。

D16 Z9 有三个迁移待项。已知未实现移到矩阵外的运行登记，矩阵记录目标 stdout 或诊断退出；
历史和临时 `BE:*` 仅在基线、兼容比较及实现侧诊断记录中使用；目标诊断记录公开编号和源码位置，
内部诊断符号映射留给检查器。切换时验证既有目标输出、源码哈希、负向诊断和历史防回归口径，
并证明一个已登记缺口真正能运行时仍触发复审。当前首片保持 v1 证据格式及旧期望兼容；
矩阵与运行登记的分离是 V2 后续交付，Z9 尚未验收。

## 基点实测与归属

复用 [主干 CI 46340044170 attempt 1](https://github.com/Halckon/Koven/actions/runs/46340044170/attempts/1)，
证据包由 GitHub 的 `workflow_run.head_sha` 绑定完整基点，包内编译器提交均为 `5d979638`。
两个宿主、两种模式的结果一致。探针通过 148/164（127 个运行、18 个前端拒绝、3 个预期 abort），
验收程序通过 2/10（`raii_state_machine` 和 `varint_codec`）。两种模式均无内部错误、
错误输出或基线回归。P2 固定 A 组为 62/74（门槛 70），B 组的 7 个登记拒绝全部符合预期。

| 宿主 | Targeted Tests | Conformance artifact ID | 产出二进制 SHA-256 |
|---|---|---|---|
| macOS arm64（`macos-15`） | [141589780406](https://github.com/Halckon/Koven/actions/runs/46340044170/job/141589780406) | `15342932760` | `35f9ca3b8259c3995684c1b48058734a90c827d8a61f25437cdd4590c973a487` |
| Linux x86_64（`ubuntu-26.04`） | [141589780379](https://github.com/Halckon/Koven/actions/runs/46340044170/job/141589780379) | `15342596550` | `64d75ced122189d38773ce5558546aeabe77c8dcf1397181f04c71a9effe01e4` |

表内是回归比较器从真实 stderr 识别的首次阻断阶段，四种宿主/入口组合的记号一致。
BE wrapper 以内部 lowering 失败阶段为准。当前可见的首次阻断用于排定处理顺序；
剩余依赖按[机器期望](../../../conformance/expectations.json)保留，逐个修复后重新观察。
负责线标注交接方向，当前代码工作按路线图中的活动分支办理。

| 探针 | 首次观测失败 | 首轮交接 | 登记的路线图阻塞 |
|---|---|---|---|
| `p15_elvis` / `p25b_linked_recursive` | Phase 4 SSA `UnsupportedNode` | Nullable / E2、E3 | N03 |
| `p16_result_q` | Phase 2 最终准入 `L0165`，`?` 未解析 | Result | N08 |
| `p21_box_enum` | Phase 2 最终准入 `L0165`，成员类型未解析 | Box projection / E2、E3 | N07、L7 |
| `p27_thread` | Phase 2 名称 `L0080` | 受限并发 | T1、N04 |
| `p28_companion` | Phase 4 native object `UnsupportedSource` | 静态调用 / E2、E3 | N06 |
| `p35_value_eq` | Phase 4 SSA `UnsupportedNode` | 值语义协议 | L1 |
| `p40_nested_generic_class` | Phase 4 SSA `UnsupportedNode` | 赋值 / E2、E3 | N01 |
| `p42_lambda_mutate` | Phase 4 SSA `UnsupportedNode` | 闭包 ABI / E2、E3 | S1 |
| `q03_fn_ref` | Phase 2 最终准入 `L0165`，重载选择未解析 | 闭包 ABI / E2、E3 | N04 |
| `q08_enum_string_payload` | Phase 4 SSA `UnsupportedNode` | enum 匹配 / E2、E3 | N02、L7 |
| `s02_pair_builtin` | Phase 2 名称 `L0080` | Maps 初值与 Pair | S6 |
| `s03_to_pair` | Phase 2 最终准入 `L0165`，调用类型未解析 | Maps 初值与 Pair | S6 |
| `z06_text_lines_split` | Phase 2 精确导入 `L0148` | 文本 | L5 |
| `z07_io_path_join` | Phase 2 精确导入 `L0148` | 同步 I/O | L6 |
| `z10_main_result_ok` | Phase 2 名称 `L0080`，`Ok(Unit)` 中 `Unit` 未解析 | Result 进程入口 | L21 |

| 验收程序 | 首次观测失败 | 首轮交接 | 登记的路线图阻塞 |
|---|---|---|---|
| `config_parse` | Phase 2 最终准入 `L0165`，`?` 未解析 | Result | N02、N08、L1、L2 |
| `dag_refcount` | Phase 2 最终准入 `L0165`，`boxed.value` 未解析 | Box projection / E2、E3 | N02、N07、L1、L2、L7 |
| `expr_eval` | Phase 2 最终准入 `L0165`，`?` 未解析 | Result | N02、N05、N07、N08、L1、L2、L7 |
| `linked_stack` | Phase 2 操作数类型 `L0085`，`rest!!` 的 nullable 检查 | Nullable / E2、E3 | N01、N03、N07、L1、L2、L7 |
| `query_pipeline` | Phase 2 值语义约束 `L0161`，Map 键 Hashable | 值语义协议 | N04、N05、N06、L1、L2、L3b、L11、S1 |
| `text_log_summary` | Phase 2 精确导入 `L0148` | 文本 | L1、L2、L5、L21、N08 |
| `word_count` | Phase 2 最终准入 `L0165`，`in counts` 调用未解析 | Map 操作与值语义协议 | N02、N03、L1、L2 |
| `worker_pipeline` | Phase 2 名称 `L0080`，`thread` 未解析 | 受限并发 | T1、N04、L1、L2 |

GitHub 报告原始 artifact 保留至 2026-12-03 10:18 SGT。本片不将原始日志或编译器二进制入库。
在分支 HEAD 上复用包执行离线验证，未重跑编译器。

## V3 交接与验收表

Linux sanitizer [同次 CI job](https://github.com/Halckon/Koven/actions/runs/46340044170/job/141589780379)
的 artifact `15342428095` 中 `compiler-sha.stdout` 为完整基点。其 `acceptance.txt` 记录了
ASan 开/关及 LSan 开/关的检测控制、一个 Map fixture 和十二种 provider/入口组合。
两个已可运行的 V1 程序尚未接入 sanitizer。首片后续应以真实 conformance 源码和 stdout
为输入，复用现有真实 IR 导出及 Linux ASan/LSan 装配，对每个程序分别用 single/project
两个入口生成原始及 ASan 标注 IR，记录源码、project 变换、IR 及工具身份。
保留现有能检出错误的对照，四个程序/入口组合分别核退出 0、stdout 逐字节相同及 stderr 为空。
完整矩阵与剩余八个程序需要后续实现以及同提交双宿主运行证据。

| 验收项 | 检查 | 实测结果 |
|---|---|---|
| 全语料双宿主包 | `python3 scripts/conformance_gate.py --require-complete --baseline conformance/baseline-aef3f4f8.tsv --compare-evidence <macos> <linux>` | 基点的两份包逐条离线复验通过，能力见上表 |
| 拒绝双方同缺与同宿主 | `python3 -m unittest scripts.tests.test_conformance_gate scripts.tests.test_conformance_audit` | 红测复现旧选样验证放行，严格模式拒绝缺项及同宿主，19 项自测通过 |
| 结构、生成物与空白检查 | `python3 scripts/check_docs.py`、`git diff --check` | 通过，重生成 Oracle 审计账本字节不变 |
| Z9 迁移 | 分离目标期望与暂时登记 | 待实施 |
| V1 程序 sanitizer | Linux 两程序两模式 ASan/LSan | 待实施与运行 |
| 本分支正式验收 | 分支精确 head CI 与独立审查 | 待核 |
