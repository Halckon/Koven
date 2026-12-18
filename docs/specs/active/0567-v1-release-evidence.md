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
矩阵与运行登记的分离是 V2 后续交付。[SPEC-0820](../../archive/specs/0820-conformance-primary-diagnostic-ranges.md)
对生产前端拒例补齐公开主诊断位置，剩余两项迁移待验。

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

## 主干 260881ea 的 Linux 归档

[主干 CI 47265260004](https://github.com/Halckon/Koven/actions/runs/47265260004) 的
[Conformance 原件 15808208800](https://github.com/Halckon/Koven/actions/runs/47265260004/artifacts/15808208800)
原 ZIP 的 SHA-256 为 `0f7c7dac42c432fc7339158e701d670fab6f9adfcb08f70f1db46324e7cdaeb7`。
绑定同一主干提交。Linux 实测 148/164 探针、2/10 完整程序。
`raii_state_machine` 和 `varint_codec` 的两种入口逐字节匹配原 oracle。
`word_count` 的两种入口均报 `L0165`。核对时同次 macOS 作业仍在排队。
相同原始程序的 Linux sanitizer 见 [SPEC-0812](../../archive/specs/0812-linux-program-sanitizer-evidence.md)。

## T1 定向观察值复算

T1 公开签名待核定：[Guide 07](../../guide/07-calls-lambdas-closures.md#callable-参数契约与调用匹配)
的 `thread` 参数表使用 `move () -> Unit`，[Guide 13](../../guide/13-program-runtime-standard-library.md#线程channel-与-move-closure)
的创建、join 和隐式 join 则使用泛型结果 `T`。线程运行时接线前需明确跨章规则，
按最终规则验收返回值转移和未显式 join 的结果析构。

原始 [worker_pipeline](../../../conformance/programs/worker_pipeline/main.ko) 继续用
[整程序 stdout 期望](../../../conformance/programs/worker_pipeline/expected.txt) 验收。
[九个独立夹具及其计划判定](../../../scripts/tests/fixtures/t1_acceptance/contract.json)
源于旧合流候选 `0cf1321b`。显式和隐式 join、最终发送端关闭使用同一资源身份的实际等待见证；
克隆发送端排空和失败 send 分别检查消息完整性及被拒绝的载荷析构。worker abort 核对原始
SIGABRT 与 stderr，三项所有权拒例按 [SPEC-0820](../../archive/specs/0820-conformance-primary-diagnostic-ranges.md)
读取唯一主诊断及路径、行列，检查范围与目标表达式相交。

用 `python3 scripts/t1_acceptance_contract.py <receipt.json>` 复算一个夹具的两种布局。
回执有 `case`、现有 `build_project_source` 生成的 `project_transform`，以及包含
`single` 和 `project` 两项的 `modes`。每项记录实际输入的 `source_sha256`、原始
`exit`、`timed_out`、`stdout_b64`、`stderr_b64`，以及需要时有序的 `witness` 事件
`{kind, resource_id}`。single 摘要对应原始文件，project 摘要对应加包头后的源码。
错用例、错布局、缺失记录、重复 JSON 键及错误状态不能通过。成功只表示这些观测值符合计划。
worker abort 由观测器直接启动两种布局各自的原生产物并记录进程信号。
stdout 沿既有 [Z1 裁决](../../proposals/v1-freeze-decisions.md) 保留自由。
宿主、编译器身份与观测来源仍按本 Spec 的正式发布证据要求核对。

本片 Python 定向测试使用合成回执，包括一个 CLI 通过/拒绝对照，没有运行线程或生成正式回执。
实际等待见证、源码正反例的双宿主执行及 Linux ASan/LSan 仍待原生接线后验收。

## V3 交接与验收表

Linux sanitizer [同次 CI job](https://github.com/Halckon/Koven/actions/runs/46340044170/job/141589780379)
的 artifact `15342428095` 中 `compiler-sha.stdout` 为完整基点。其 `acceptance.txt` 记录了
ASan 开/关及 LSan 开/关的检测控制、一个 Map fixture 和十二种 provider/入口组合。
该次基点运行早于两个 V1 程序的接入。当前分支从原始 conformance 源码和 `expected.txt`
导出 `raii_state_machine`、`varint_codec` 的四组 verified LLVM，保留原始 IR、ASan 标注 IR、
源码、期望和项目变换 SHA-256。两个程序均使用真实标准库 Result 和 Display 来源。single
以 `main.ko` 进入 rooted Unit，project 使用 `package app` 变换和 `src/app/main.ko` 对应的
`src` 根及 `app/main.ko` 逻辑路径。公开 CLI 的项目加载和入口选择由 conformance job 验证。
Rust 导出给全部 LLVM 定义添加 ASan 属性。现有 Linux 门保留检出错误的对照，分别核验
`Session.apply` 和 `Reader.next` 在两种输入下的实际 LLVM 定义中出现访存检查，并将核验过的
同一份 IR 编译、链接。
工具身份、命令和运行产物随 CI 留存。ASan 和独立 LSan 各自要求退出 0、stdout 与
`expected.txt` 逐字节相同及 stderr 为空。
完整矩阵与剩余八个程序需要后续实现以及同提交双宿主运行证据。

| 验收项 | 检查 | 实测结果 |
|---|---|---|
| 全语料双宿主包 | `python3 scripts/conformance_gate.py --require-complete --baseline conformance/baseline-aef3f4f8.tsv --compare-evidence <macos> <linux>` | 基点的两份包逐条离线复验通过，能力见上表 |
| 拒绝双方同缺与同宿主 | `python3 -m unittest scripts.tests.test_conformance_gate scripts.tests.test_conformance_audit` | 红测复现旧选样验证放行，严格模式拒绝缺项及同宿主，19 项自测通过 |
| 结构、生成物与空白检查 | `python3 scripts/check_docs.py`、`git diff --check` | 通过，重生成 Oracle 审计账本字节不变 |
| Z9 迁移 | 分离目标期望与暂时登记 | 待实施 |
| V1 程序脚本回归 | `python3 -m unittest discover -s scripts/tests -p 'test_check_native_sanitizers.py'` | macOS 24 项通过，Linux 专用 `/proc` 实测一项跳过 |
| V1 程序普通运行对照 | 基点 macOS 预览包的 `kovenc build` 与执行，single/project | 四组均退出 0，stdout 与 `expected.txt` 逐字节相同，stderr 为空 |
| V1 程序 sanitizer | `python3 scripts/check_native_sanitizers.py --linux --artifacts <new-directory>` | [PR #512 Linux x86_64 实跑](https://github.com/Halckon/Koven/actions/runs/46348861809/job/141618236689)，两程序各 single/project，ASan 与独立 LSan 共八次执行全部退出 0、stdout 符合原始期望、stderr 为空 |
| 本分支正式验收 | [PR #512 run 46348861809](https://github.com/Halckon/Koven/actions/runs/46348861809) 与独立审查 | macOS arm64 与 Linux x86_64 的 Check/Clippy 和 Targeted Tests 实跑通过，汇总 CI Passed 通过。同次 conformance 两份全语料证据离线复验一致，探针能力通过 148/164，程序通过 2/10 |

### 两个程序的 Linux 动态证据

[CI 产物 15346176537](https://github.com/Halckon/Koven/actions/runs/46348861809/artifacts/15346176537)
绑定 PR head `cb7950b8dd75fa6ee996cf1b875cd4304dbd4eb8`。
实际测试 merge `cc51d607efd7662c88df37d264cd3cb2c4cd8970` 的 tree 与 head 相同，均为
`f735632bec012e6d7cd81b4526ade0f411e6bbe7`。离线复核 Linux x86_64、LLVM 21.1.8、
四组源码与变换指纹、八次进程状态与输出，以及真实函数的插桩 IR。
`Session.apply` 在两个布局中各有 41 个 ASan 访问检查调用，`Reader.next` 各有 17 个。
本机 macOS 四组已验证 IR 导出、普通运行与带 ASan 的链接。

同次公开 CLI conformance 的 macOS artifact `15346946189` 与 Linux artifact `15345234272`
经 `--require-complete --compare-evidence` 核对完整，两种模式和两个宿主的判定一致。
独立复审确认 ASan 检查绑定到实际构建的 IR，以及 rooted Unit 与公开 CLI 两层验收的边界。

## D16 Z9 一致性矩阵分离（2026-12-17）

按 [D16 Z9](../../proposals/v1-freeze-decisions.md#z9-一致性矩阵的形态v2) 完成目标期望矩阵与临时运行登记分离，同时保持历史 v1 schema 证据包的离线复核兼容：

- **纯目标期望矩阵（v2）**：[conformance/expectations.json](../../../conformance/expectations.json) 升级为 `koven.conformance-expectations.v2`（199 个探针 + 13 个验收程序，共 212 条目），仅保留目标可观察行为（`run_ok` / `compile_fail` / `runtime_abort`）、源码哈希、公开诊断编号与主诊断范围；移除矩阵内的 `known_unimplemented`、`allowed_markers`、`baseline_marker`、`diagnostic_symbol`、`all_diagnostic_symbols` 与临时 `BE:*` 记号。
- **外置运行登记**：新增 [conformance/known_unimplemented.json](../../../conformance/known_unimplemented.json)（`koven.conformance-known-unimplemented.v1`）承接临时未实现登记（当前仅 `probes.z37_nullable_scalar_field`，路线图阻塞 `N03`）。新增 [scripts/conformance_registry.py](../../../scripts/conformance_registry.py) 负责 v2 洁净度校验、外置登记叠加与内存态历史基线回填；已登记项实际通过时仍判定 `unexpected_pass` 并阻断门禁以触发复审。
- **门禁与生成物**：[scripts/conformance_gate.py](../../../scripts/conformance_gate.py) 的 `--init-expectations` 同步写出 v2 矩阵、外置登记与重生成的 [conformance/ORACLE_AUDIT.md](../../../conformance/ORACLE_AUDIT.md)；[scripts/check_docs.py](../../../scripts/check_docs.py) 在生产仓语料检查中接入 Z9 洁净度硬门禁（`audit_conformance_expectations(...).is_z9_clean`）。
- **本机验证记录（macOS arm64）**：`audit_conformance_expectations` 报告 212 条目全部 Z9 洁净（`known_unimplemented_ids=()`、`internal_marker_ids=()`、`diagnostic_symbol_ids=()`）；`check_docs.py`、`conformance_gate.py --audit-summary` 及 `scripts/tests` 单元测试（含 `test_17_z9_v2_matrix_separation_and_external_registry_unexpected_pass` 与 `test_v1_freeze_audit`）本机通过。双宿主 CI 全语料证据包仍待远端 CI 运行补齐，本 Spec 维持 `in-progress`。
