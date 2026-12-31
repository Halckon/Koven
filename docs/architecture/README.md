# Koven 架构

> **性质**：当前实现事实入口 · **状态**：current · **读取时机**：定位编译阶段、数据流或实现页面时 · **唯一真源**：代码、测试与本索引导航的页面

Architecture 只描述当前仓库已经落地的结构，不保存决策历史或未来计划。长期理由见
[ADR](../adr/README.md)，未启用方向见 [Proposals](../proposals/README.md)。

资源用户析构的类型/所有权/SSA/native 有界事实见 [deinit 与资源生命周期](resource-deinit.md)。
普通 Unit 如何验证并发布索引字段借用见 [索引借用返回](indexed-borrow-return-admission.md)。

## 当前流水线

```text
.ko 源码 → Source/Span → Lexer → Parser/AST → 名称/类型事实 → 所有权事实
         → typed SSA → LLVM IR → object → linker → 本机可执行文件
```

八个 workspace member 保持单向依赖：frontend 提供语言事实（并以影子模式调用零依赖的 `lang-frontend-kernel`），codegen 消费事实并封装 LLVM（共用无 LLVM 的 `lang-codegen-kernel`），
CLI 编排构建/链接/运行并复用无 LLVM 的 `lang-cli-kernel` 纯内核，LSP 复用 frontend，lang-std 提供 Koven 标准库源码。

[性能采样工具](../../bench/README.md)以独立进程调用 CLI 的 check、build 和生成的可执行文件，输入与预期输出绑定到同一套语料。本地可用独立的 `check-v1` 协议只测单文件检查的墙时和 CPU 时间。Linux 的首启和热跑由[小型启动器](../../scripts/bench_linux.c)派生子进程并读取 wait4 统计，隔离 Python 采样器自身的内存高水位。[证据工具](../../scripts/bench_evidence.py)按手动作业的身份转存原包，并从原始执行记录复算描述统计。

## 当前成熟度

| 领域 | 当前事实 |
|---|---|
| Source、Lexer、Parser | 确定性词法、完整文件组合、表达式/声明/block/lambda/class-family 与恢复路径已接入 |
| 名称与类型 | 单文件及 compilation-unit package/import、名义/泛型/interface、call/member/container 等事实已接入 |
| 所有权 | move/loan/drop/capture、结构移动、容器 element place、跨文件所有权与 validated gate 已接入 |
| SSA / LLVM | owner-aware typed SSA、标量/聚合/容器/closure/String/Rc/nullable/receiver、[安全调用 `?.`](../archive/specs/0931-safe-member.md) 首片与多文件 native 路径已接入；[普通借用接收者及具名 Result 清理](../archive/specs/0940-ordinary-receiver-and-result-cleanup-refine.md)复用现有 Unit 证明和 Refine 发射；宿主支持 AArch64 macOS 和 x86_64 Linux + glibc |
| 标准库 | Koven prelude、`error`、`println(String)`、`Pair`、内建 `Result`/`Ok`/`Err`（`koven/core/result.ko`）、String 与 Rc 核心路径、[`koven.io.File`](../archive/specs/0926-file-io.md) 便利读写已接入；[范围 carrier](range-carrier.md) 的 List/View 顶层及可信 receiver take/drop/dropLast 已接通 |
| 工具 | 单文件/本地 project build/run、JSON Lines 诊断、LSP、formatter、TextMate 与 Tree-sitter 已接入 |

CI 的四处 LLVM setup 调用有10分钟总时限；Linux下载采用有限网络重试，APT索引更新错误直接失败。见 [SPEC-0351](../archive/specs/0351-llvm-install-bounds.md) 的边界与验收。

## 规范覆盖边界

本地整合已包含 SPEC-0229–0234、0236 的代码或文档切片；各自的实际验证与遗留缺口见
[演进实施账本](../specs/evolution-status.md)。[String.clone](string-clone.md) 已有单/多文件
类型、所有权、SSA 与 Linux native 定向证据。builtin 文本类型仍是 MoveOnly String。
调用处 Borrow marker 已移除；`borrow(...)` 按普通调用解析，旧 `f(borrow x)` 进入诊断恢复。
位宽移位屏蔽已有 [整数位运算](integer-operations.md) 定向证据。owned root replace / swap
已有 [原子置换专页](root-ownership-primitives.md)记录的全链路验收。SPEC-0246 的
[一级字段 replace](direct-field-replace.md)已与[资源 deinit](resource-deinit.md)完成最终整合验收，
PR #13 的 head `c5507a5` 双宿主 CI 通过并合入 main `efc52b6`；精确交付链见
[演进实施账本](../specs/evolution-status.md#最终交付核验2026-10-02)，原有界支持范围不扩大。

## 按实现领域读取

| 修改内容 | 页面 |
|---|---|
| workspace、crate 边界、编译流水线 | [流水线与 Workspace](pipeline-and-workspace.md) |
| Source、Span、Lexer、Parser、AST | [Source 与语法前端](source-and-syntax.md) |
| 名称解析、类型签名和 typed facts | [名称与类型](names-and-types.md) |
| loan、move、capture、drop facts | [所有权](ownership.md)、[Unit owner transport 观察](unit-owner-transport.md)、[受限 Choice value](unit-choice-transport.md)、[While body 与输入边界](unit-loop-owner-transport.md)、[不变输入循环边界](unit-invariant-loop-owner.md) |
| 多根写入、私有 token 与清理证据 | [多根私有证据](unit-loop-root-evidence.md) |
| 多根 false 出口后的实际消费 | [受限消费前缀](unit-loop-root-suffix.md) |
| 计数控制的实际审计与桥接body | [counter 尾部](unit-loop-counter-audit.md)、[独立body消费](control-bridge-body.md)、[成员SSA receipt](control-chain-ssa-members.md)、[嵌套内层body](nested-owner-normal-body.md)、[入口concat](nested-owner-initial-concat.md) |
| 父循环前的标量分支入口 | [D10 独立入口基例](d10-scalar-owner-entry.md) |
| 普通 loan acquisition、cleanup 投影与覆盖边界 | [Loan 实际动作源](unit-loan-action-source.md) |
| 循环内有限 no-carry 借用及真实关闭 | [循环内 no-carry](loop-no-carry.md) |
| 循环内双臂分别闭合与后端收据 | [双臂 no-carry](loop-arm-no-carry.md) |
| 单 wrapper 正常 live 出口覆盖 | [Forward 出口区域](unit-loan-forward-exit.md) |
| wrapper真实live-source交付、Partial因果引用与旧事实投影 | [Wrapper来源交付](unit-loan-forward-source.md) |
| 只读 `borrow var` 游标：换绑、结束点、影子与归根 lowering | [只读游标](readonly-borrow-cursors.md) |
| receiver 预留、激活、this 身份与直接 SSA/native 消费 | [Receiver 两阶段借用](receiver-borrows.md) |
| 同轮 Complete2 的有界生产身份核验与真实 on/off | [Receiver production receipts](receiver-production-receipts.md) |
| 普通 Borrow 参数的精确 caller 路由与 Complete3 生产核验 | [Named loan production receipts](named-loan-production-receipts.md) |
| 单/双临时 String caller 的精确路由与非空 Complete1 核验 | [Temporary loan production receipts](temporary-loan-production-receipts.md) |
| unit planning、typed SSA、LLVM、runtime | [SSA、Codegen 与 Runtime](ssa-codegen-runtime.md)、[中立 lowering 支撑](lowering-support.md) |
| 所有权细化层、子集分流与 inline nullable 表示 | [所有权细化层](ownership-refinement.md)、[E3 当前对账](ownership-refinement-status.md)、[终态差距快照](ownership-refinement-gaps.md)、[生命周期事实审计](ownership-lifetime-audit.md)、[索引后复制字段读取](indexed-copy-field-read.md) |
| D10/E2/E3 退役阻塞和暂留证据 | [Unit 管线退役阻塞账本](unit-retirement-blockers.md)、[D10 剩余核销清单](unit-retirement-d10-checklist.md)、[D10 R03/R04 实测证据](unit-retirement-d10-r03-r04-evidence.md)、[D10 闭包与旧入口证据](unit-retirement-d10-evidence.md)、[E2 借用交接证据](unit-retirement-e2-evidence.md) |
| D10 R01–R04 固定历史迁移 | [D10 R01–R04 历史迁移证据](unit-retirement-d10-r01-r04-history.md) |
| D10 R01 同根转发剩余实际路由 | [R01 实测](unit-retirement-d10-r01-residual-evidence.md) |
| D10 R07 原样 Project 与三 main 路由诊断 | [D10 R07 实测证据](unit-retirement-d10-r07-evidence.md) |
| D10 三 main 定向部分迁移 | [D10 R03/R04 调用方实测](unit-retirement-d10-driver-evidence.md) |
| D10 R03/R05/R06 与 R09 后继定向实际核销 | [D10 新批实测证据](unit-retirement-d10-r03-r09-evidence.md) |
| D10 R05 全源实际首拒及旧结构迁移边界 | [D10 R05/R14 实测](unit-retirement-d10-r05-full-evidence.md) |
| D10 R05/R06 原样邻控路由诊断 | [D10 R05/R06 实测证据](unit-retirement-d10-r05-r06-evidence.md) |
| N1a 连续范围的类型、来源与阶段能力门 | [范围 carrier](range-carrier.md) |
| `koven.algorithms` 只读集合算法的标准源、转发形状与 native 边界 | [只读集合算法](collection-algorithms.md) |
| 普通借用结果的短期同步实参消费与source终止 | [同步Borrow实参](synchronous-borrow-result-arguments.md)、[Range 内联借用来源](inline-range-borrow-result-sources.md) |
| 普通多参数唯一来源 Borrow 返回与调用分流 | [多参数借用返回](multi-parameter-borrow-results.md) |
| 通用 Map 的所有权、哈希表、析构与 native 边界 | [Map 原生执行](map-native-execution.md) |
| Map 双分量插入序借用遍历的来源、退出与 staging 边界 | [Map 借用遍历](map-borrowed-iteration.md) |
| owned Map删除结果的非消费proof、调用运输与storage边界 | [owned Map结果借用](map-owned-result-borrow.md) |
| single 外层非Resource Map正常耗尽的phi/carrier与边界 | [Map loop owner运输](map-loop-owner-carry.md) |
| Map receiver清理身份、key return与Group临时值 | [Map调用前缀](map-call-prefixes.md) |
| borrowed closure owned 交付与 known-clean 值证明 | [Closure 逃逸检查](borrowed-closure-escape.md) |
| 所有权内核投影与影子对照（ADR-0048） | [所有权内核影子对照](ownership-kernel-shadow.md) |
| 同步 Borrow 容器生成与 callable 当前捕获证明 | [Borrowed generator](borrowed-container-generation.md) |
| lambda expected 类型与临时 owned capture 清理 | [move literal 前端事实](expected-move-literals.md) |
| 泛型 helper 的 Function canonical 只读替换 | [Callable 类型替换](canonical-callable-specialization.md) |
| callable 当前来源与正常 pointer factory 返回 | [Callable 来源事实](callable-provenance.md) |
| helper 具体实例身份、冻结 call 路由与源码 ABI | [Callable 实例与冻结路由](callable-instance-plans.md)、[源码 ABI](callable-source-abi.md) |
| 整数具名位运算与 inv 的 const / typed / native 链路 | [整数位运算](integer-operations.md) |
| String 创建上限、前端诊断与运行时失败入口 | [String 长度](string-length.md) |
| `koven.concurrent` 名称、`Thread<T>` 身份与 thread/join 前端检查 | [线程表面](concurrent-threads.md) |
| String clone 的 intrinsic / loan / 独立 owner 全链路 | [String clone](string-clone.md) |
| Guide 示例当前覆盖与 PR #6 审计更正 | [Guide 验证与更正](guide-conformance.md) |
| Diagnostic、fixture、矩阵与压力测试 | [诊断与测试](diagnostics-and-tests.md) |
| CLI、project、LSP、formatter、编辑器 grammar | [工具链](tooling.md)、[项目工具与编译器交付](project-driver.md) |

`preview_manager.py` 将带原文件名的快照放入独立暂存目录，供 checksum 及解包对账，见 [SPEC-0766](../archive/specs/0766-preview-archive-snapshot-path.md)。
`preview_manager.py` 在管理锁内先移出卸载版本，再清理残余文件。清理失败的成功回执保留残留路径，见 [SPEC-0722](../archive/specs/0722-preview-uninstall-consistency.md)。
管理器 CLI 为损坏归档和非对象已安装清单提供稳定诊断，见 [SPEC-0770](../archive/specs/0770-preview-malformed-package-diagnostics.md)。

`check_release_evidence.py` 核对 Preview、双宿主 Conformance 与 Linux sanitizer 的本地候选身份。
完整能力模式从候选 Git blob 读取语料，用已锁定的双宿主账本字节复算原始行为。严格程序模式按 [SPEC-0812](../archive/specs/0812-linux-program-sanitizer-evidence.md) 复核 Linux ASan/LSan 的原始布局与 ZIP。
使用方式和退出条件见 [正式候选离线证据门禁](../archive/specs/0811-offline-release-evidence.md)。
`check_release_actions.py` 将离线回执与同一个 GitHub run attempt 的成功步骤及七份原始归档对账，见 [SPEC-0813](../archive/specs/0813-actions-release-provenance.md)。

- [Unit 根替换后 Break](unit-replace-break-owner.md)、[共同出口 Replace 返回](unit-replace-return-owner.md)：真实替换的双 catalog、独立出口与严格 B 尾句 carrier，不提供一般 phi
- [开放 loop owner 终止端](unit-open-loop-owner.md)：统一 Break/live 与 Return/delivered 产品，独立 P/Q Return 与旧接口投影
- [Unit 不变循环输入后缀](unit-invariant-loop-suffix.md)：正常或裸 Break While 退出路径的真实输入 Move/Bind/Drop
- [Owned root 原子所有权置换](root-ownership-primitives.md)：replace / swap 的正常 commit、SSA 与 native 边界
- [Owned local 一级字段 replace](direct-field-replace.md)：独立 field facts、显式字段交换与有界直接验证

- [范围绑定与有界局部控制流](range-local-control-flow.md)：新描述符的Int比较与同根scope-proven statement-if
- [Unit 容器存储](unit-container-storage.md)：列表式物化、container-only 零大小布局与 void ABI 边界

- [顺序迭代事实与provider](finite-sequential-iteration.md)：只读schema、有限presence、资源元素与路径关联provenance

## 独立门户内容边界

教程源码与执行合同继续由 `docs/tutorials/` 及真实 CLI 门禁维护。独立门户消费指定 Git 版本的
教程、Guide 和路线图，不进入 Rust workspace。`.github/workflows/notify-site.yml` 在成功 main CI、
版本 tag 或手动事件后发送可配置的重建通知；未配置目标仓库和 secret 时明确失败。专用 secret 已通过手动通知、跨仓重建与 Pages 发布验证；成功 main CI 自动通知及站点构建、Pages 发布链路也已实际通过。
交付范围与验收见 [SPEC-0344](../archive/specs/0344-site-content-sync.md)。

本地 [Kovenlings 首片](../tutorials/kovenlings/README.md)提供可变 place 与默认 Borrow 两题，
复用教程执行器校验失败起点、答案和学习者副本；已接入 bounded composition 门禁。

- [受限正常回边当前 owner](unit-normal-header-owner.md)：有限 H 方程、Boolean/Int 控制与真实 Return 消费。
