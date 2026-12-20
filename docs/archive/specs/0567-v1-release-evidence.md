# SPEC-0567：v1 双宿主验收证据首片

> **性质**：交付合同 · **状态**：done · **读取时机**：复用 v1 验收矩阵证据或安排剩余阻塞项时 · **唯一真源**：本片范围与离线验收记录；语义及范围分别以 Guide 和 Roadmap 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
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

基点上 D16 Z9 有三个迁移待项。已知未实现移到矩阵外的运行登记，矩阵记录目标 stdout 或诊断退出；
历史和临时 `BE:*` 仅在基线、兼容比较及实现侧诊断记录中使用；目标诊断记录公开编号和源码位置，
内部诊断符号映射留给检查器。切换时验证既有目标输出、源码哈希、负向诊断和历史防回归口径，
并证明一个已登记缺口真正能运行时仍触发复审。初版保留了 v1 证据格式及旧期望兼容。
[SPEC-0820](../../archive/specs/0820-conformance-primary-diagnostic-ranges.md)
对生产前端拒例补齐公开主诊断位置。另外两项迁移及双宿主验收见下文。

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

[Guide 07 的调用表](../../guide/07-calls-lambdas-closures.md#callable-参数契约与调用匹配)
与 [Guide 13](../../guide/13-program-runtime-standard-library.md#线程channel-与-move-closure)
已按 v0.64 统一为泛型任务结果。用带析构的 Payload 验证显式 join 把结果交给调用者，
隐式 join 结束后由线程句柄负责清理结果。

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

最初的 Python 测试只使用合成回执。现有 `check_t1_processes.py` 先构建每个布局，再由
观察进程直接运行原生产物。它检查进程结果，实际等待与宿主身份单独核对。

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
这次基点仅覆盖两个程序。后续完整矩阵和程序的同提交证据见[主干联合核验](#主干-c073a0695-联合核验)。

| 验收项 | 检查 | 实测结果 |
|---|---|---|
| 全语料双宿主包 | `python3 scripts/conformance_gate.py --require-complete --baseline conformance/baseline-aef3f4f8.tsv --compare-evidence <macos> <linux>` | 基点的两份包逐条离线复验通过，能力见上表 |
| 拒绝双方同缺与同宿主 | `python3 -m unittest scripts.tests.test_conformance_gate scripts.tests.test_conformance_audit` | 红测复现旧选样验证放行，严格模式拒绝缺项及同宿主，19 项自测通过 |
| 结构、生成物与空白检查 | `python3 scripts/check_docs.py`、`git diff --check` | 通过，重生成 Oracle 审计账本字节不变 |
| Z9 迁移 | 分离目标期望与暂时登记 | 初版未实施，2026-12-17 完成分离 |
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
- **外置运行登记**：新增 [conformance/known_unimplemented.json](../../../conformance/known_unimplemented.json)（`koven.conformance-known-unimplemented.v1`）承接临时未实现登记（分离时仅有 `probes.z37_nullable_scalar_field`，路线图阻塞 `N03`）。新增 [scripts/conformance_registry.py](../../../scripts/conformance_registry.py) 负责 v2 洁净度校验、外置登记叠加与内存态历史基线回填；已登记项实际通过时仍判定 `unexpected_pass` 并阻断门禁以触发复审。
- **门禁与生成物**：[scripts/conformance_gate.py](../../../scripts/conformance_gate.py) 的 `--init-expectations` 同步写出 v2 矩阵、外置登记与重生成的 [conformance/ORACLE_AUDIT.md](../../../conformance/ORACLE_AUDIT.md)；[scripts/check_docs.py](../../../scripts/check_docs.py) 在生产仓语料检查中接入 Z9 洁净度硬门禁（`audit_conformance_expectations(...).is_z9_clean`）。
- **本机验证记录（macOS arm64）**：`audit_conformance_expectations` 报告 212 条目全部 Z9 洁净（`known_unimplemented_ids=()`、`internal_marker_ids=()`、`diagnostic_symbol_ids=()`）；`check_docs.py`、`conformance_gate.py --audit-summary` 及 `scripts/tests` 单元测试（含 `test_17_z9_v2_matrix_separation_and_external_registry_unexpected_pass` 与 `test_v1_freeze_audit`）本机通过。当时待补的双宿主完整证据包见下一节。

## 主干 c073a0695 联合核验

验证对象为 [主干 CI 50457319380 attempt 1](https://github.com/Halckon/Koven/actions/runs/50457319380/attempts/1)，源码 `c073a06954da56174d26c2ce40f44c3f9e2bc463`，
tree `9a37ab427dbf234f43151dff522d6c4ba1ebb49d`。本次重读原件，没有重跑该提交的 CI。
回执仅对这一份源码及冻结语料有效。

| 检查 | 输入与实际结果 |
|---|---|
| 双宿主完整性 | `conformance_gate.py --require-complete --baseline conformance/baseline-aef3f4f8.tsv --compare-evidence` 对 [macOS arm64](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690725) 的 `17298971505` 与 [Linux x86_64](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690827) 的 `17299741150` 通过。单文件和项目各 199/199 探针、13/13 程序，模式差异、内部错误、基线回归、错误输出与已知未实现均为 0。 |
| V2 目标行为 | 171 项正常返回、24 项前端拒绝、4 项预期中止。Guide 01–13 各有正反例，P2 固定组 A 74/74、B 6/6。外置未实现登记为空，包含 z37 在内的当前语料已兑现目标。 |
| V3 正常返回 | Linux 原始包 `17299082626`，SHA-256 `98fe99dafd1b961826f12053d97770ed67e5932618e9806a29212aeef3ce317c`。探针 171 × 2、验收程序 13 × 2 的 ASan/LSan 回执均通过。 |
| V3 异常出口 | 4 × 2 个布局的普通与 ASan 产物按预期收到 SIGABRT，逐项核对 stderr。异常终止不进行 LSan 退出检查。前端拒例不生成原生产物。 |
| 安装和版本管理 | 同次双宿主 Preview 包与独立安装回执各 12 条命令通过，两个宿主均取得安装前后管理列表的摘要，见 [0750](../../archive/specs/0750-formal-release-lifecycle-gate.md) 与 [0805](../../archive/specs/0805-preview-offline-verification.md)。 |

原核验器把普通程序入口限定在返回 Unit，遇到 `text_log_summary`、`text_pipeline_v2` 和
`net_listener_lifecycle` 的 Result 包装器即拒绝原包。现在按冻结程序名选定入口合同，复用探针的
Result 标签、错误输出与退出状态校验，对原始、标记、插桩三份 IR 分别核对。替换入口、载荷布局
或错误状态的反例仍被拒绝。`python3 -m unittest scripts.tests.test_check_release_evidence
scripts.tests.test_v1_run_ok_probe_sanitizers scripts.tests.test_check_abort_sanitizers
scripts.tests.test_t1_acceptance_contract` 共 58 项通过。覆盖 Unit 调用和零退出、Result 的内外层类型、
格式化函数、两个清理点及状态返回。三份 IR 一致时仍按语料检查错误类型。

按[候选联合验收](../../development/preview-candidate.md#6-正式候选联合验收)运行
`check_release_actions.py --repository Halckon/Koven --run-id 50457319380 --attempt 1`，
将 `--source-commit` 设为上述完整提交，并启用 `--require-v1-capabilities`、
`--require-v1-program-sanitizers`、`--require-v1-probe-sanitizers`、`--require-v1-abort-sanitizers`。
退出 0，回执 SHA-256 为 `34197afbbe5efcd51600e546ce1f52f979ac8f03ffeb13f499b5a2276cfee3bd`。
其中内容与独立离线 `check_release_evidence.py` 的结果相同。核验器修改在本次工作树执行，
双宿主构建和运行来自上述基点。本结果不涵盖新分支构建、T1 专项等待见证或正式发行操作。

## T1 进程结果复核

基点上，带析构的线程返回值因未规划任务闭包的资源清理，构建以 `UnsupportedNode` 失败。
现在只对可信跨线程调用已经派发、实参交付完成且确实进入的同源闭包补充该计划。
未派发的普通资源闭包保持原拒绝。夹具补齐 `koven.concurrent` 导入、abort 的结果类型及
重复 join 的字符串输出上下文，保留既有期望。未修改 `worker_pipeline` 原程序。

macOS arm64 的 `native_cli thread_native::` 6 项通过，另验证原始 worker_pipeline 和
拒绝发送时的资源清理。`python3 scripts/check_t1_processes.py --cli <kovenc>` 对
九个夹具逐个构建单文件和项目，共 18 项符合期望。五组正常返回、三组所有权拒例和一组
worker abort，后者两次直接观察到 SIGABRT，均精确核对错误消息和源位置。
`check_tutorial.py` 选择 `safe-call`、`thread-channel`、`file-io` 三项通过。
新增夹具没有本地 Linux 或 ASan/LSan 结果。

### T1 等待见证

在 macOS arm64、LLVM 21.1.8 上以现有并发导出器获取三组夹具的单文件和项目 IR。
对每个输入分别运行 CLI 产物、原始 IR 产物和仓外插桩副本，18 次均退出 0，stdout 逐字节相同，
stderr 为空。原始 IR 的 pthread 调用保留。以下观测只来自测试副本。

| 夹具 | 线程进入等待时的观测 |
|---|---|
| `explicit_join` 与 `implicit_join` | 暂缓任务结束，分别在直接 join 与句柄析构路径观测调用线程处于等待态，栈帧对应 `_pthread_join`。用同一 handle、启动包和结果身份核对任务放行、返回与析构。 |
| `last_sender` | 同一 channel 的队列为空且仍有一个发送端，接收线程已阻塞于 `_pthread_cond_wait`。释放最后一个发送端并广播后，接收端返回 null。 |

每个进程的观察顺序和资源身份均经 `t1_acceptance_contract.py` 复算。移除等待与错配身份的
两组反例共 12 个布局均以 79 退出，另有一例故意缺失握手由看门狗超时回收。
输入为当前[夹具](../../../scripts/tests/fixtures/t1_acceptance/contract.json)及标准项目变换。
实验身份清单 SHA-256 为 `aa4e8c095f661198c754c0c966d798fc3442c80557770251958b1c0229da47a5`。
测试插桩没有进入产品或默认 CI。以上未验证 Linux 等待状态，也不构成正式发行回执。

## PR #929 同树复核

首片的双宿主基线、完整语料对账和 Z9 迁移已经验收。另对
[CI 50574651166 第一次运行](https://github.com/Halckon/Koven/actions/runs/50574651166/attempts/1)
执行上文的四项严格检查。源码 `6cec3a71d82054a28d139c077fefdae309afaefb`
和合并候选 `13d31bce6c9b8684e423165687a9d0e03bb5e26d`
对应同一棵树 `4e771f4ff3d1387b56a200fc304defb2d1014268`。
联合回执 SHA-256 为 `c250e6db65b28b3cf1e90e7e1ba06c9bc7332761acb56460f17656c17b7e97ca`。

| 原件 | 复核结果 |
|---|---|
| [macOS arm64](https://github.com/Halckon/Koven/actions/runs/50574651166/job/156055054910) 包 `17346313631`、[Linux x86_64](https://github.com/Halckon/Koven/actions/runs/50574651166/job/156055054908) 包 `17345588641` | 单文件和项目两入口的 199 个探针、13 个程序全部满足预期。 |
| Linux 动态检测包 `17346189209` | 171 个正常返回探针和 13 个程序分别覆盖 342、26 个布局。4 个预期中止探针的 8 个布局均收到 SIGABRT，中止路径不做 LSan 退出扫描。 |
| 两宿主 Preview 包及独立安装回执 | 各 12 条命令通过，核对安装前后版本列表及归档内编译器摘要。 |

提取两份已核验的编译器复跑 [T1 进程检查](../../../scripts/check_t1_processes.py)，
各 9 份夹具、18 次进程观察符合合同。另对 [Unit 下标构造、插入和越界](../../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs)
的 6 份样例和 [SPEC-1051](1051-nullable-string-when.md) 的 3 份原始字符串匹配样例逐一检查和运行。
两个入口各自核对退出码、输出和越界消息，两个编译器合计 72 次调用符合预期。
macOS 为原生复测，Linux 专项在 ARM64 Linux 虚拟机中经 Rosetta 执行 x86_64 包。

上述专项只核对进程结果。上一节的 macOS 等待见证来自当时的工作树，本次只离线复算了
三份等待回执。Linux 等待见证、更新的开发提交与正式发行均未据此验收。
