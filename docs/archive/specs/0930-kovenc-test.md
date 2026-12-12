# SPEC-0930：用 `kovenc test` 运行用户项目测试

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：追溯生态 M1-S4 首版验收时 · **唯一真源**：本 Spec 的实施与验收范围

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | ECO-V1-M1-S4 |
| 所属 Phase | Phase 5 标准库与 Phase 6 原生 CLI，复用现有名称、类型和所有权阶段 |
| 规范依据 | [Guide v0.77 用户项目测试](../../guide/13-program-runtime-standard-library.md#用户项目测试) |
| 前置 ADR | [ADR-0047](../../adr/accepted/0047-project-test-roots.md) 已接受 |
| 批准依据及阻塞项 | 2026-12-12 用户明确启用，T0 至 T5 的本地验收结果见下文 |
| 影响范围 | lang-cli、lang-cli-kernel、lang-std、CLI 形式化、工具文档 |

## 目标

用户在单项目 manifest 显式声明测试根后，可从公开 CLI 列出、筛选并逐个运行测试。进程退出、超时或断言失败都能关联到具体测试和源码位置。CI 能区分通过、失败、零选中与工具错误。生态归属与最终联合验收见 [M1](../../development/ecosystem/M1.md)。

## 实施顺序与验收账本

[公开合同](../../guide/13-program-runtime-standard-library.md#用户项目测试)已启用，按表逐阶段交付，每项先运行有针对性的失败用例，再用同一用例验证实现。

| 步骤 | 实施边界 | 必须观察到的结果 | 当前状态 |
|---|---|---|---|
| T0 合同 | 接受 ADR、启用相应 Guide 并批准 Spec | Guide、ADR、Spec 状态与批准依据一致，文档门禁通过 | 已启用 |
| T1 项目输入 | 按 ADR 装载带来源角色的源码；生产模式与测试模式使用同一套路径守卫 | 新旧 manifest、空测试根、重复／嵌套／越界／符号链接、跨组同一物理文件、未知字段都有正反例；测试根下新 `.ko` 不能成为构建输出；损坏的测试源码不妨碍生产 check/build，生产 source-set 不含测试 | macOS CLI 验证通过 |
| T2 发现 | 串接 CLI 路由与完整前端检查；在所属测试根筛选有函数体的顶层候选，保留声明身份 | `--list` 和 `--filter` 覆盖排序、位置、默认包、非法签名及零选中；同名生产 argv overload 不影响零参测试的选择；列表模式无目标文件、链接或执行 | macOS CLI、Kani、Lean 验证通过 |
| T3 原生执行 | 用同一输入快照与声明身份发射，复用入口返回类型及 Display 补全；逐进程隔离、限时、捕获输出并清理 | Unit、Result 成败、abort 后其余测试继续、其他信号、超时、取消、无法启动、构建失败均有公开 CLI 用例；子进程结果与自由格式 stderr 解耦，截断标记与汇总可以机器读取 | macOS 与 Linux 实际通过进程隔离、超时、中断及清理用例 |
| T4 标准断言 | 按已批准表面添加纯 Koven 函数，限定在测试模式装载 | 先验收四个最小 API，再用完整组合复核五种等值重载、两个泛型及 MoveOnly 借用；各签名须有原生成功、失败及动态消息验收；仅依赖随编译器发行的测试断言的 import 在生产单元报未解析诊断 | macOS 同一真实进程套件覆盖全部断言 |
| T5 交付 | 更新 Architecture、验收记录与生态进度 | Linux、macOS 原生运行同一真实示例；核对人类及 JSON Lines 输出、退出码与运行后清理；记录所用 revision、目标与结果 | macOS 与 Linux 均通过同一示例的人类输出、JSON 列表和筛选运行 |

T2 须覆盖现有 CLI 路由单测、Kani harness 与 Lean F6 分发证明。T3 的输出与退出码对照同一份 fixture 验证：零测试和全部滤掉、故意写相似错误文本、写入超过限制、测试失败与 runner 错误均要能区分。验证已发出成功事件后的发射诊断仍终结为工具错误并保留未运行计数；超时事件给出时限和直接子进程状态，并区分发现前中断与执行中断。按[分层验收](../../development/testing.md)记录真实执行结果与未测项。

## 工程边界

- 发现阶段从已验证单元取出测试声明，沿用实际 `DeclarationId`、逻辑源码身份与声明 span。运行阶段必须消费同一快照中的选中身份；重新按包名和函数名做宽泛选择会把同名的生产 argv 入口误算成测试候选。
- 用户根与标准根分配独立身份，测试标准源沿用既有冲突避让。验证标准断言与项目内相似路径同时存在时的定位，并用已有双源资源准入样本检查加入测试文件后的实际可运行范围。
- 首片限定单项目，包含 workspace 或本地依赖的 manifest 按 ADR 报 operational error。后续成员测试须覆盖同成员 `internal` 可用、跨成员不可见、依赖测试不被发现和稳定模块身份。
- `@Test`、LSP 测试体验、单文件输入、并行、统一分发可执行文件与调用点跟踪均属后续独立范围。Equatable 和 Display 断言用真实原生调用验证，MoveOnly 样例在断言后仍可读取并仅析构一次。首版失败位置指向测试声明，原始进程输出可携带更精确的位置。

## 验证状态

本次启用以 main `2e2f02196` 为基线，已核对原型与开关授权。各阶段用公开 CLI、源码资产测试、路由证明和双宿主示例验收。

- 红基线：旧 CLI 在空项目的测试执行返回 unknown command（2）；实现在执行零选中时返回 no-tests（1）。
- macOS：`project_cli test_roots::` 四项通过，覆盖 12 个原生断言入口、测试/标准源逻辑路径冲突、生产隔离和模块输入拒绝。`project_cli conditional_resource::` 保留已知三源拒绝。`--bin kovenc` 的 93 项通过，包括旧 run 与新增监督路径；`run_cancellation` 两项通过。沙箱内首轮因进程可见性受限失败，以上监督与权限结果来自真实宿主复跑。
- 同一单元中让第二例在 native 发射阶段失败：stdout 保留第一例 passed 和一个 error summary（selected=3、passed=1、failed=0、not_run=2），命令退出 2。对 stderr 中用户自写内容不做状态解析。
- macOS 公开 CLI 的三例临时项目另外验证了两条宿主错误路径。在第二例写就绪文件后移走项目目录并给该原生子进程发送 SIGTERM：stdout 保留第一例 passed 和第二例 crashed(signal=15)，第三例因原工作目录消失而无法启动；stderr 指明该例，唯一汇总为 error（selected=3、passed=1、failed=1、not_run=1），退出 2 且临时目录清空。这是独立实测，未计入下表两端的 11 项。
- 路由：Kani `verify_cli_subcommand_core_commands_routed` 与 `verify_cli_subcommand_missing_and_help_exhaustive` 两项通过；F6 Lean 路由 slice 四个定理通过公理检查。
- [日志审计项目](../../../crates/lang-cli/tests/fixtures/kovenc-test/project.toml)：macOS arm64 的人类运行两例通过；JSON 列表两例，筛选 LogFile 后一例通过、一例被筛掉。相同用例已接入常规 `test_cli`，运行根目录独立于 manifest。

### 双宿主验收

测试绑定实现提交 `af0f576f4664fc818327bf3657649a64c6ac79b1`。两端均经 `kovenc` 公开入口执行同一组 11 项 `test_cli` 集成用例，均为 11 项通过、0 项失败、0 项忽略。日志审计示例在项目目录之外启动 CLI，同时核对项目内相对路径读写、列表排序、筛选计数和进程结果。

| 环境 | 实际验证 |
|---|---|
| macOS arm64，Rust 1.96.0、LLVM 21.1.8 | `cargo test --locked --offline -p lang-cli --test test_cli`，31.71 秒。工作区所有目标 `cargo check`、涉及的四个 crate 的严格 Clippy 与格式门禁通过。 |
| Linux amd64，Rust 1.96.0、LLVM 21.1.8 | 固定 CI 镜像 `sha256:b5ce8a4479579ecc57194e385f13109a52022114f0e19cab93fc426bdbb9500e`，本机 Docker 仿真、禁网、非 root、只读源码；`cargo test --offline --locked -j1 --no-default-features -p lang-cli --test test_cli -- --test-threads=1`，94.79 秒。 |

首版仅验收单项目测试。生态 M1 其余工作项和安装联合验收按各自合同跟进。托管流水线的逐项结论随提交保存在 [PR #822 的检查记录](https://github.com/Halckon/Koven/pull/822/checks)。
