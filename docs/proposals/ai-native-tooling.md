# 面向 Agent 的 Koven 工具链 · RFC v0.3

> **性质**：非规范工具链候选 · **状态**：未启用生产扩展，单文件试点结束，跨文件导航校准中 · **读取时机**：评审 Agent 开发工具、复跑诊断实验时 · **唯一真源**：本页记录候选方案，语言规则见 Guide，机器诊断见 ADR-0014

**建议把设计、公开校准和实验工具放在 Koven 仓库内。** Agent 现在即可用 `kovenc check` 判断一次编辑是否通过前端，用 LSP 查找符号，用 `kovenc run` 检验行为。单文件片段视图在 18 对指定诊断任务中未带来额外命中。日常开发沿用现有命令。跨文件导航需同时跟踪调用方和依赖文件的未保存编辑。

## v0.2 评审与修订

输入为《Koven 借鉴 MoonBit 的 AI Native 工具链提案》v0.2（2026-12-05）。其[固定提交](https://github.com/Halckon/Koven/commit/52e0ff1edaf440456c257fc5b4d05f2bae73019f)使用 Guide v0.47。初次在 [2e2f0219](https://github.com/Halckon/Koven/commit/2e2f02196b294d6320e14efc1285523d7315e70d)、Guide v0.75 重做试点。双文件校准基于 [5034c770e](https://github.com/Halckon/Koven/commit/5034c770e2608dfb5cdaea9f186006a81da8ed3f) 和 Guide v0.79。同步 [d64cd737f](https://github.com/Halckon/Koven/commit/d64cd737f062806d5a932bb386b8e128a7b99272) 后，按 Guide v0.80 补入项目测试入口。Guide v0.81 扩充了测试断言，[现行 Guide](../guide/README.md) 从 v0.90 起在 v1 测试事件中增加了 `exited`。借鉴 MoonBit 让脚本能定位语义对象与查询规则的用法，Koven 每个答案仍由对应的前端、LSP 或执行入口产生。[MoonBit Agent IDE](https://docs.moonbitlang.com/en/stable/toolchain/moonide/index.html)

| 影响判断的发现 | 本版修订 |
|---|---|
| 原比较低估现有产品。`lang-lsp --diagnostic-context` 已能在消息中附上合适的短单行主片段，关联标签已有消息、URI 和范围 | 两组都可用该模式；只把原始有序记录与主、关联片段的同轮配对计为新增呈现。[LSP 适配](../../crates/lang-lsp/src/diagnostic_adapter.rs) |
| 同一 `L0162` 可由 parser 和所有权检查发出。包装调用位置也比实际错误的实参更宽 | 给出三个可重放输入，保留原位置及标签；禁止按错误码或消息推断角色、根因链或可自动应用的编辑。[parser](../../crates/lang-frontend/src/parser/engine/borrow_result.rs) · [所有权生产者](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/borrow_result.rs) |
| v0.2 的“快照版本”容易被误用。依赖文件变化时，消费者自己的文档版本可保持相同 | 实验视图仅消费同次检查的单文件字节。项目导航沿用 source-set 和 overlay 协议；跨轮实例失效时重新检查。默认单文档允许相同或倒退版本，显式 source-set 对已打开文档严格递增。[ADR-0021](../adr/accepted/0021-lsp-explicit-source-set-protocol.md) |
| 公开测试已给出正确修复，单看编译通过会奖励改写签名 | 公开材料用于检验工具和评分器。对 Agent 的独立评测另备未展示的输入；用签名、返回行为、源码修改范围分别评分。[既有正负例](../../crates/lang-frontend/tests/ownership_borrow_origins.rs) |

## Agent 现在怎样判断一次编辑

| 开发问题 | 已有入口 | 如何使用结果 |
|---|---|---|
| 单文件或整个项目能否通过前端？ | `kovenc --message-format=json check file.ko` 或 `kovenc --message-format=json check --project project.toml` | 退出 0 为通过，1 为前端诊断，2 为用法或运行故障。stderr 上的 v1 JSONL 保留生产者的消息、区间与细节顺序。原生执行另验。[CLI](../../crates/lang-cli/src/check_command.rs) · [ADR-0014](../adr/accepted/0014-versioned-machine-diagnostics.md) |
| 定义在哪里、谁在引用、推断出的类型是什么？ | stdio `lang-lsp` 的 definition / references / hover；`kovenc source-set --project project.toml` | 把 source-set 命令输出的对象放进 LSP 的 `initializationOptions.koven.sourceSet`，可跨文件导航。查询未保存编辑时使用同一会话的 overlay。CLI 的 UTF-8 半开字节、1 基 Unicode 标量行列和 LSP 的 0 基 UTF-16 行列分别处理。[工具架构](../architecture/tooling.md) |
| 修改是否动了调用方依赖的签名？ | `kovenc doc file.ko` 的 `functions[].signature` 和参数模式 | 只读顶层普通函数的语法声明。该版本输出的 `guideVersion` 固定为 `0.45`，不能作为当前 Guide 身份或来源验证。前端检查负责判定函数体。[声明导出](../../crates/lang-cli/src/doc.rs) |
| 格式是否满足要求、返回的是哪个值？ | `kovenc format --check file.ko`；`kovenc run file.ko --entry entry` | 分别使用格式检查和有可区分输入的运行样本。仅根据返回值无法测出复制或分配。 |
| 项目测试实际运行了吗？ | `kovenc --message-format=json test --project project.toml --list`，再去掉 `--list` 执行；可加 `--filter <text>` | stdout 为 `koven.test-event` v1 JSONL，stderr 单独保留诊断。只有退出 0、末条 summary 为 `mode=run` 且 `status=passed`，并核对实际通过的测试名覆盖预期选集，才能判为这些测试通过。[项目测试合同](../guide/13-program-runtime-standard-library.md#用户项目测试) |

对[日志审计示例](../../crates/lang-cli/tests/fixtures/kovenc-test/project.toml)，列举两项时退出 0，但 `not_run=2`。用 `--filter LogFile` 只执行 `audit.testLogFile`，另一项计入 `filtered_out`。筛选未命中时，执行返回 1 和 `no-tests`；选集确定前的语言诊断也可能返回 1，但 stdout 不会产生测试事件。Agent 应结合退出状态、终结事件、逐例结果与 stderr 决定下一步。执行会运行用户项目代码，只在授权范围内进行。

### 对照预期测试名验证一次执行

[实验校验器](../../scripts/agent_test.py)从 stdin 读取同次执行的 stdout，要求调用方传入原始退出码和预先确定的完整测试名。不要从本次已通过事件反推期望集合。以下示例在仓库根目录运行可信的公开项目，stderr 仍由调用方保留。

```sh
(
  events=$(mktemp) || exit 2
  trap 'rm -f "$events"' EXIT
  code=0
  target/debug/kovenc --message-format=json test \
    --project crates/lang-cli/tests/fixtures/kovenc-test/project.toml >"$events" || code=$?
  python3 scripts/agent_test.py --exit-code "$code" audit.testEmptyLog audit.testLogFile <"$events"
)
```

校验器退出 0 只证明所列名称与本次成功事件一一对应，退出 1 表示证据不足。只校验判定所需的字段，不验证位置、耗时、捕获文本或项目版本。调用方仍需将日志和源码版本关联。即使输出里含有形似事件的文字，也只读顶层 JSONL。筛选后的单项通过可以证明该项，不能证明整个示例。用[项目回放](../../scripts/check_agent_project_tests.py)在临时副本分别验证列举、空选集、单项、全量、断言失败和选择前的语言诊断。另在临时副本把两个测试改为主动退出，验证 `exitProcess(0)` 和 Result 测试中的 `exitProcess(1)` 均记作 `exited`，套件退出 1。中断与不完整事件由[单元测试](../../scripts/tests/test_agent_test.py)覆盖。

需要定位失败时，在上述校验命令加 `--json`。退出规则不变。先读 `mode` 和 `status`，核对 `passed` 数量，再按完整测试名查看 `failures` 中的 `outcome`、退出码、信号和超时秒数。只保留顶层事件的进程证据，用户程序的捕获输出不进入报告。`aborted` 表示进程中止，不能单凭信号认定是断言失败。`crashed` 与 `timeout` 分开，超时以监督器报告为准。

| 状态 | Agent 可作的判断 |
|---|---|
| `passed` / `selection-mismatch` | 本次执行成功。仅前者完整匹配预期测试名 |
| `failed` | 查看哪些用例已失败，保留前后其他用例的独立结果 |
| `interrupted` / `error` | 查看已完成的失败项和 `not_run` 数量，不能推定其余用例失败 |
| `listed` / `no-tests` | 只列举或未选中，均不能证明运行通过 |
| `unconfirmed` | 缺少事件、计数冲突或退出码不符。回看原始 stderr 区分选择前诊断和工具故障 |

`missing` 和 `unexpected` 分别是预期名称与实际事件名称的两个方向差集。列举模式按列举事件计算，执行模式按已完成事件计算。没有事件的名称可能被筛掉，也可能尚未运行，不能用差集代替 `not_run`。

### 一条错误能说明什么

```koven
fun view(source: String, other: String): borrow String from source = other
```

任务要求保留公开签名，让调用者借用 `source`。直接负例的主位置是函数体里的 `other`，关联标签指向第一个形参声明里的 `source`。改函数体为 `source` 后检查通过。只改为 `from other` 也能通过，却改变了调用者获得的合同。

具名包装负例中，主位置覆盖整个 `view(source = other, aux = source)`，标签指向包装函数的来源形参。已选调用的实参与形参映射由前端持有，JSON 没有给出内部派生链。省掉 `from source` 时 parser 也可发出 `L0162`，主位置是空区间，没有来源标签。[Guide 的普通借用结果](../guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定) · [位置与事实断言](../../crates/lang-frontend/tests/ownership_borrow_origins.rs)

所有权检查失败后会撤回派生的返回来源。另一个闭包捕获循环局部变量的 `L0135` 用例有两个真实源码位置，验证失败且 loan/drop 为空。工具可以展示这些位置；回答“没有活跃借用”、推断析构路径或给程序打上形式化证明标签均为验收失败。LSP 恢复快照、最终前端准入、SSA verifier 和原生执行各自提供独立证据。[L0135 负控](../../crates/lang-frontend/src/ownership_checking/compilation_unit/formed_tests/iteration_local_replay.rs) · [Unit 发布边界](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow.rs)

## 分期实施与命令取舍

| 阶段 | 交付与入口 | 进入下一阶段的依据 |
|---|---|---|
| 0 · 现有能力 A | 用本提交构建的 CLI 重放真实错误、正确修复、同码多例、签名假修复和原生行为。校准脚本在下文 | 评分器能在 CLI 返回 0 时单独拒绝合同变更；负例精确到具体实例、文件和字节区间 |
| 1 · 单文件呈现 B | 本仓库 Python 实验适配。Agent 能在命令行取得同次的原始诊断和片段，不需要安装编辑器。诊断实例只在当轮有效 | 先验证片段与原记录一致，再按下文做配对。正确性持平而无可重复收益则继续用 A；若收益来自少一次查源码，保留脚本即可 |
| 2 · 有证据后才设计生产 CLI | 若 B 对多个消费者有稳定收益，优先评审 `check` 的显式呈现选项。在 renderer 用当轮 SourceMap 切片。若瓶颈是多次符号导航，再单独评审 `ide definition/references` 等薄客户端，由 LSP 完成解析 | 为具体命令立 Spec，约定输入、坐标、项目与 overlay、输出流、退出码、协议兼容和双宿主测试。类别说明命令只能回答规则问题；实例解释需绑定同次输入 |
| 3 · 按生产者补语义事实 C | 若同一种失败在 A/B 均重复，且定位到编译器实际拥有、用户看不到的关系，再由具体诊断分支提供有类型的角色与出处 | 覆盖适用形态、失败撤回、旧消费者及无该事实的反例；涉及协议破坏走 ADR，新语言语义先启用 Guide |

跨模块公共摘要要先有依赖方误判的真实样例，核对 `doc` 已有声明后再设计。只有准备时间实测成为瓶颈才试增量缓存，并测源码、依赖、配置变化的失效。用户程序证明要单列性质、支持子集、信任假设和“未知”；MCP、标准库、ABI 与多后端沿各自需求立项。

### 仓库边界与验证成本

本仓库拥有诊断生产者、渲染器、LSP 与原生 fixture。在同一个 revision 验证四者，变更可以原子评审，独立仓库目前只会增加版本对照和 fixture 同步成本。公开试点使用标准库脚本，编译器各 crate 延续现有依赖方向。

当需要接入多种 Agent 宿主、模型账户或独立发布客户端时，可把宿主适配、隐藏题库与评测编排放在独立工具仓库，锁定受测 `kovenc` 版本、二进制摘要和协议版本。语义生产者与协议回归继续随编译器交付；外部工具只经公开 CLI/LSP 访问。公开确定性回归可按改动路径进既有测试；付费模型实验按需运行，原始转录与隐藏答案由评测方保存。

## 可复跑的校准与配对

在仓库根目录构建并运行公开校准（LLVM 21.1.x 环境）。CI 的 Python 单测发现会运行协议测试；双宿主[集成脚本](../../scripts/check_integration.sh)使用同一轮构建的 `kovenc` 执行公开校准。模型配对实验单独按需运行。

```sh
cargo build --locked -p lang-cli -p lang-lsp
python3 -m unittest -v scripts.tests.test_agent_check scripts.tests.test_agent_test
python3 scripts/check_agent_pilot.py --cli target/debug/kovenc
python3 scripts/check_agent_navigation.py
python3 scripts/check_agent_project_tests.py
# 在仓库外生成一份可复现的负例
pilot_dir=$(mktemp -d)
printf '%s\n' 'fun view(source: String, other: String): borrow String from source = other' > "$pilot_dir/view.ko"
python3 scripts/agent_check.py --cli target/debug/kovenc "$pilot_dir/view.ko"
```

最后一条是单文件 B。此例预期退出 1，第一条记录的主片段为 `other`，第一个标签的片段为 `source`。stdout 供消费派生视图，stderr 保留底层检查的原始记录；多个同码按当轮原始行序对应。输入读取一次，在私有临时目录以同名文件检查。只有本次保存的字节可用于呈现，其他源的位置保留缺失状态。临时目录会增加物理路径长度；在本机 macOS 上，一个可由原生 CLI 检查的 949 字节绝对路径在镜像时超过宿主上限，B 返回运行故障 2。此时可直接使用 A。项目 manifest、依赖编辑或未保存 overlay 请用表中的生产入口。

### 2026-12-12 本地结果与决定

本地校准在 macOS arm64 上运行，使用 Rust 1.96.0、LLVM 21.1.8 和 debug 构建；下表只记录本地测量。受测 `kovenc` 的 SHA-256 为 `b06c1550d494c869bb5f197f5e2764a3db88dd2242283a0dcf4d2c676c65b3ac`。

| 检查 | 观察结果 |
|---|---|
| 初次公开校准 | 4 个负例产生 5 条诊断。A/B 退出状态和原始 stderr 字节一致，全部主位置与有序标签对应正确。两种函数体修复通过且签名一致；改写 `from` 的对照也编译通过，评分器以签名变化拒绝。两个已有原生 fixture 均输出 `other / kept / kept` 三行。 |
| LSP 实际 stdio 会话 | `--diagnostic-context`、显式 source-set、同一行含中文与非 BMP 字符。版本 5 的 `L0162` 主位置 UTF-16 列区间为 [80,85)，形参标签为 [20,26)。发送版本 4 的修正后未发布，版本 6 的修正发布空诊断。 |
| 两题可行性试验 | 两个新输入分别含两处同码、具名实参换位。每题 A/B 各一个独立会话，相同工具权限和单次提交预算，B 额外获得片段视图。两题均同成（A 2/2，B 2/2，独胜各 0）。每组首次给出的源码相同，逐题用 `doc`、`check` 及附加调用方的原生运行核验，输出分别为 `two / one`、`two`。一场路径拼写对照未对齐的预跑未计入，统一路径后重跑。 |
| 命令开销 | 具名包装题本机先预热 1 对，再交错采集 8 对新进程。A 端到端中位数 404 ms（315–457），B 为 465 ms（393–863）。这是协议校验修订后的两条完整命令耗时；样本小、区间重叠，只用于记录量级。未采集冷文件缓存、分阶段耗时、token、峰值 RSS 或分配次数。 |

本轮决定采用 A 作为日常入口，B 保留为可复跑实验。两题均一次完成，没有观察到值得扩展生产 CLI 的差异。可行性试验只限制会话可读材料，未对题库实施操作系统级隔离；每题仅一对，不能据此推断总体修复率。下一次复议以真实开发任务中重复出现的定位或检索失败为触发条件。

**正式评测登记。** 第一批建议 6 个保留任务（直接返回、具名包装、同码多实例各两个），每题每组用 3 个独立新会话，合计 18 对。运行前冻结模型标识、工具链摘要、任务版本和工具预算（每会话至多 8 次调用、3 次修复、5 分钟），交错 A/B 顺序。两组都可查相同源码、Guide、CLI 和 LSP，仅 B 多片段呈现。公开示例用于调试；隐藏输入由控制端生成，隔离其他会话、评分器和答案。

首先按题报告 A 独胜、B 独胜、同成、同败及失败原因。通过须同时满足原签名、预期来源和返回行为；零复制只按明确的源码改动范围、前端事实或有界 allocation/SSA 观测分别说明。另记错选实例数、修复轮次、token、耗时，工具成本拆出冷启动、准备、呈现和峰值 RSS。任何串错实例、擅改合同、无依据的语义说明或协议回归都阻止生产发布。B 至少在两个独立保留任务上重复减少定位错误或修复轮次，且正确性无回退、各项成本在预登记预算内，才进入生产接口评审。样本不足保留为实验。

### 追加试验 · 选择指定诊断并修复

在 [7ede83281](https://github.com/Halckon/Koven/commit/7ede83281b38f4f4b7918d157780e1f18956696e) 上冻结六个新输入，沿用上表的编译器二进制。每题三个配对，按题号和重复序号交替分配 A/B 顺序。36 个独立会话使用同一宿主模型 gpt-6.3-astra。每个会话收到源码和同一份 CLI JSONL，B 额外收到校验过的片段视图。双方都可查 Guide、CLI 与 LSP。每次要求在 300 秒、8 次工具调用内提交一次答案，不给修复反馈。

评分限定为一项可机械核对的编辑。给定原始记录序号，返回主位置起止字节、形参标签起始字节及替换表达式。只允许修改指定主区间；具名调用保留调用目标和标签顺序，仅交换两个相关实参。同码题分别指定第二条、第一条，要求另一条错误继续存在。这样能检出误修另一个同名位置，或为得到通过状态而顺手消除其余诊断的情况。

| 题型 | 输入 SHA-256 前 16 位（各三对） | 同成 | A 独胜 | B 独胜 | 同败 |
|---|---|---:|---:|---:|---:|
| 三个同型参数直接返回 | `1d7a59e14a19693d`、`8aab6f2030bc8d57` | 6 | 0 | 0 | 0 |
| 两个或三个具名实参换位 | `2d97db5a5c7fda15`、`2474d44bc3d44972` | 6 | 0 | 0 | 0 |
| 同码多实例，直接返回或包装 | `18497fb55794bfb8`、`b945069168ae0a4c` | 6 | 0 | 0 | 0 |

逐条人工核对 36 份会话答卷，每题六份答案相同。将按题去重的六个 JSON 数组与预先登记的坐标及替换表达式做程序比对，确认按答卷应用编辑所得字节与标准修复文件一致，再对六份文件各执行一次验证。六份编辑的 `doc` 签名均保持；四份单错输入通过 `check`，另两份各留下指定以外的原错误。原生验证给两至三个实参分别传入不同内容；两道同码题先在运行副本中移除仍出错的独立函数。六次 `run` 均返回指定参数的内容。公开校准补入同一份 Unicode 源码分别单修第一条和第二条的检查，重新计算剩余诊断的真实行列和字节位置，覆盖前一条变长导致后一条偏移的情况。加入这两个输入后，公开校准共 6 个负例、7 条诊断。

**阶段决定。** 两组首次定位与修复均为 18/18，未出现 B 独胜。至此结束这组单文件借用返回试点，日常检查沿用现有命令。保留 B 和公开回归，生产呈现选项与新增语义角色均未达到立项条件。若后续开发反复遇到跨文件导航问题，先以真实项目的 `source-set` 和 LSP 调用作对照。

这批任务预先提供完整诊断并指定记录序号，只衡量定位与局部编辑。会话按指令隔离，工具预算按提示给出；未独立审计每次用量，也未采集单会话 token、时延、RSS 或复制次数。单次提交无法比较多轮纠错成本。三个重复使用相同输入，独立题目数为六。结果不外推到搜索目标诊断、项目级开发或其他模型。

### 跨文件导航基线

[导航校准](../../scripts/check_agent_navigation.py)在含空格的临时目录建立两个包，由真实 `kovenc source-set --project` 导出项目，再把完整结果交给同一轮构建的 `lang-lsp`。消费者通过别名调用函数，调用前含中文、重音字符和非 BMP 字符。查询位置按 UTF-16 计算，消费者始终不变。

依次检查磁盘快照、打开依赖（版本 5）、未保存编辑（版本 7）、迟到的替换（版本 6）、关闭依赖。定义的零基行号应依次为 1、2、3、3、1。每次引用查询都必须精确包含当前定义、导入名、别名及调用点，不能残留上轮的定义。该检查接入双宿主集成脚本，复用已有构建。

这项检查覆盖固定项目的协议衔接。它没有测量 Agent 能否自主找到目标或使用 LSP 的成本。后续采集真实失败时，先区分项目导出缺源、会话版本过期、位置编码错误和符号解析缺失，再决定需要改进哪一层。

### 项目级试验 · 依赖修改后的调用方修复

在 [a8cd63ce1](https://github.com/Halckon/Koven/commit/a8cd63ce1d78817bb246685940ee38a9df388c3d) 上给两个独立会话各一份三包项目，只告知依赖 `lib.leaf` 已升级，要求找出直接受影响的调用、保持签名和分支行为。不预发诊断或文件位置。一个项目用位置实参，另一个用导入别名和具名实参并要求保留标签顺序。每个项目都含另一包的同名无参函数。两题均要求首次交卷、最多八次工具调用，按指令隔离。

两个会话都通过静态阅读定位到 `app/Wrap.ko` 两条分支的调用，排除了 `other.leaf`。共四处，均将包装函数的 `source` 传给升级后返回值所借用的首参。控制端逐处应用答案，第一处修复后只剩第二处的 `L0162`，第二处修复后项目通过检查。逐题比较调用方的 `doc` 签名并运行 `app.main`，两个项目都按顺序输出 `left`、`right`。

[导航校准](../../scripts/check_agent_navigation.py)复跑这两种调用形式，将干扰项加强为同名、相同参数列表但返回来源不同的函数及其合法调用。从库定义查询出错项目的 LSP 引用，逐项验证定义、导入、可选别名和两处调用，并核对 CLI 诊断及其形参标签。两个会话都没有依靠 LSP 解题，因此只能证明这两题可用源码解决，不能据此估计导航命令的收益。

试验借用了[已有项目](../../scripts/loan_kernel/differential_cases/wrapper-origin-project/project.toml)的分支结构。该项目本地前端检查通过，原生运行在 lowering 阶段报告 `UnsupportedNode`。上述两题改用可原生执行的 `String` 参数，运行结论只覆盖这两个派生项目。

### 同签名、同别名的跨包调用

四包项目中，`lib.leaf` 和 `vendor.leaf` 的签名及返回来源完全一致，两个调用文件都把导入命名为 `pick`。三处调用文本相同。`app.nameOf` 必须从 `source` 返回，两处分支都要修复；`other.copyOf` 必须从 `second` 返回，原调用合法。独立会话利用源码、导入关系和项目检查选对了两处，没有使用 LSP。这个样本说明全局替换有风险，不能据此断定新增 CLI 的收益。

双宿主[导航校准](../../scripts/check_agent_navigation.py)在同一会话分别查询两个定义的引用，精确核对 5 处和 4 处位置（含定义、导入名和别名）。再按 CLI 当轮主区间逐条修复，核对签名、未选调用文件 `other/Helper.ko` 的字节和原生输出。最后模拟全局替换，要求只在 `other/Helper.ko` 的调用处出现一条 `L0162`。复跑命令仍为 `python3 scripts/check_agent_navigation.py`。

### 未保存的导入变更

四包校准还从三处调用反查定义，前两处必须指向 `lib.leaf`，第三处必须指向 `vendor.leaf`。两个定义具有相同签名、返回来源和文件内坐标，因此要同时比较 URI 和区间。

另用已修复的三包具名调用项目检验导入变化。磁盘版本导入 `lib.leaf as pick`，版本 5 打开调用文件，版本 7 只把导入改成 `other.leaf as pick`。两处调用文本未变，但新函数返回值借自第二个参数。定义和引用应一起转移，调用文件收到两条精确覆盖调用表达式的 `L0162`。随后发送版本 6 的旧内容，导航结果须保持，三份文件都不得额外发布诊断。关闭调用文件后，定义和引用回到磁盘版本，各文件发布无版本号的空诊断。此实验使用显式 source-set 和全文同步，未覆盖文件监视或增量编辑。

### 两个未保存文件与诊断失效

接续上面的导入切换。保持调用文件 `app/Wrap.ko` 的内容和版本 7 不变，打开依赖 `other/Helper.ko` 的版本 7。两个版本号分别属于各自的 URI。依赖在首行加一个空行，将 `leaf` 的返回来源改为首参，同步适配其本地调用。使用 [ADR-0021](../adr/accepted/0021-lsp-explicit-source-set-protocol.md) 的显式文件集，按每次事件后的首个查询响应分隔诊断批次。

| 事件 | 两处调用的目标（零基行号） | 调用文件的诊断 |
|---|---|---|
| 切换导入，调用文件版本 7 | `other.leaf` 第 1 行 | 两条 `L0162` |
| 打开依赖版本 7 | `other.leaf` 第 2 行 | 发布空列表，清除两条错误 |
| 收到依赖旧版本 6 | 仍在第 2 行 | 所有文件均无新发布 |
| 关闭依赖，保留调用方编辑 | `other.leaf` 第 1 行 | 重新发布两条 `L0162` |
| 关闭调用文件 | `lib.leaf` 第 1 行 | 恢复磁盘状态，发布无版本号的空列表 |

Agent 应按 URI 替换已发布的诊断，即使该文件版本没变。依赖编辑可能移动定义，后续引用查询要使用新快照的坐标。校准逐次比较两个调用的定义、两个库的引用集合，以及三份文件的发布顺序、版本和诊断区间。

### 按文件接收编辑，按项目更新诊断

另一组会话保持定义和调用点的坐标不变。先用版本 7 打开调用文件和 `lib/Leaf.ko`，再把库更新到版本 9，将返回来源从首参改为第二个参数。调用文件仍是版本 7，必须收到两条 `L0162`。重复发送版本 9 的库旧内容应被忽略，不能发布诊断。

此时调用文件的版本 8 是合法更新，因为该文件上一次编辑是版本 7。交换两处调用的实参后，诊断清空。先关闭调用文件会恢复磁盘调用，库的版本 9 仍然生效，两条诊断重新出现。最后关闭库才恢复无错误状态。全程核对定义、引用和每个文件的版本。这个对照能区分文档版本与项目分析结果，即使导航位置完全不变，也需要接收依赖变化产生的诊断。

这组八个状态分别用两种初始化方式重放。显式 `sourceSet` 发送全文替换；`lang-lsp --workspace-manifest` 从 `workspaceFolders` 加载同一临时项目，并须声明增量同步。后者按 UTF-16 区间替换库的一行，在一条 `didChange` 中替换调用方的两行。两种方式各校验 24 个导航响应和 7 批诊断，共用同一组预期位置、版本和诊断。重复版本不应产生第八批。此处只验证内存编辑与关闭，未模拟保存或文件监视通知。

### 保存、关闭与外部文件变更

工作区校准通过 stdio 启动真实服务，每次收到查询响应后才执行下一次磁盘写入。所有写入都位于临时项目。调用文件保持版本 7，依赖在编辑器中的版本 9 改变借用来源。未保存时，LSP 发布两条错误，而 `kovenc check --project` 读取的磁盘项目仍然通过。把依赖写盘、发送 `didSave` 并关闭依赖后，两处错误必须保留，CLI 也应在调用文件第 4、5 行报告 `L0162`。

随后从外部恢复依赖并发送 `workspace/didChangeWatchedFiles`。依赖已关闭时，调用文件收到空诊断。重新打开依赖并引入未保存错误后，再从外部把磁盘定义下移一行。此时定义须留在编辑器中的位置，不发布替代诊断；关闭依赖后才切换到磁盘上的新位置并清空错误。测试显式发送变更通知，不覆盖编辑器宿主的文件监视器。
