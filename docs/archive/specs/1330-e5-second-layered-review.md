# SPEC-1330：E5 第二轮编译器分层复审

> **性质**：复审合同与验收账本 · **状态**：done · **读取时机**：追溯 E5 第二轮复审的发现与验收时 · **唯一真源**：本轮范围、发现与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-REVIEW-1330` |
| 所属 Phase | Phase 0–6 |
| 语言规范 | 现行 [Guide v0.99](../../guide/README.md) |
| 批准依据 | 2026-12-24 用户要求先收尾 SPEC-0392，再开新 Spec 继续 E5 的复审与修复 |
| 前置 Spec | [SPEC-0392](0392-compiler-layered-review.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | 按确认缺陷最小修改 frontend、codegen、CLI/LSP、标准库 |
| 语言语义变更 | 否 |

## 1. Goal

在主干 `769de5c30` 上按六个切面各完成一轮独立复审。实测确认的缺陷在本轮修复，或在 §4 写明去向。

## 2. 范围与方法

| 切面 | 范围 |
|---|---|
| r1 | Lexer、Parser、恢复、格式化器 |
| r2 | 名称解析、类型检查、流事实 |
| r3 | 所有权、借用、捕获、析构规划 |
| r4 | SSA、Refine 与兼容 lowering、LLVM、runtime |
| r5a | CLI、LSP |
| r5b | 标准库、文本、数值与 IO |

1. 复审者只读源码，用同一份 `kovenc` 跑最小探针。只有实际复现且有正确对照的问题才算发现。
2. 修复先加会失败的回归测试，再做最小改动，然后由没有参与修复的一方复核。
3. 多个修复先在本地合流验证，再合成一个 PR。

## 3. 非目标

- 不修改 Guide，不补未实现的语言能力；已明确诊断为不支持的输入不算缺陷。
- 不执行冻结候选的 R5 发布复审，不承接 SPEC-0341 的兼容路由退役。

## 4. 发现与处置

| ID | 问题 | 处置 |
|---|---|---|
| B0 | SPEC-0392 §656 初稿每次换算 LSP 位置都扫描全文，绕过 `SourceMap` 检查点 | 登记源码时记录裸 CR 标记 |
| S1 | 约 2500 项的平坦左结合链或后缀链使名称解析、最终准入线程栈溢出 | 已修：文件入口按左深高度套用 1024 层预算；1025 层以上的平坦链改报资源错误，此前约 2000 项仍能编译 |
| S2 | 格式化删除必要空格：`- -1`→`--1`、`! !b`→`!!b`、`r? .a`→`r?.a` | 已修：格式化保留分隔两个 token 所需的空格 |
| S3 | 换行后的 `::name` 被并入上一条表达式 | 已修：`::` 加入块元素边界，Lean/Kani 模型同步 |
| S4 | `(1⏎+2)`、注释邻接处格式化不幂等 | 已修：同 S2 |
| T1 | override 可收紧类型参数 bound，绕过 `Transferable` 等上界；实测 `Rc` 进入另一线程 | 已修：`signatures/members/contract.rs` 比较上界 |
| T2 | override 不比较 `borrow … from` 的种类与来源 | 已修：同上，另比较结果来源与函数类型参数模式 |
| T3 | 有主体 `when` 的整数字面量不按主体类型定型 | 已修；`-(8)` 沿用现有规则，不算字面量 |
| T4 | `x ?: return` 后读原绑定、lambda 捕获窄化形参：check 通过，构建报 MissingFact | 前者由 v1 合流分支处理；后者由 [SPEC-1334](1334-narrowed-nullable-moves.md) 修复 |
| R1 | `MutableList` 移空后析构不释放缓冲区 | 已修：`define_container_drop` 按 capacity 判断分配 |
| R2 | 容器增长越过 Int 上限不 abort，`size` 变负 | 已修：增长越界时 abort `size overflow` |
| R3 | 扩展调用被同名局部、参数或非扩展顶层函数遮蔽 | 裁定后由 [SPEC-1332](1332-extension-lookup-by-receiver.md) 修复 |
| R4 | `D(5L).n`、`f(1 + 2) ?: 0`、借用枚举载荷的 `.size`、`5 in w`（借用 View）：check 通过，构建报 UnsupportedNode | `D(5L).n` 已修；Elvis 实参由 v1 合流分支处理；其余两项由 [SPEC-1334](1334-narrowed-nullable-moves.md) 修复 |
| L1 | 旧 if/when、De Morgan、内联动作绕过加固守卫，改变 NaN、求值次数、析构时机，或产出悬垂 else 与非法代码 | 已修：删除旧实现，保留加固版；相应动作标题随之统一 |
| L2 | Flip、去括号、内联把 checked 整数算术当作无副作用或可结合 | 已修：整数算术不重结合，也不跨短路移动 |
| L3 | 去类型标注、内联、提取局部变量丢失上下文类型 | 已修：只在能证明类型不依赖上下文时提供 |
| L4 | when→if 丢穷尽性与 statement 语义；给尾 lambda 加实参名；去括号或 Flip 产生泛型调用歧义；拼接转插值注入 | 已修：改写结果重新解析，新增诊断、泛型调用或丢失注释时不提供 |
| O1 | `own this` 被条件消费时，未消费路径提前析构资源（误编译） | 已修：资源接收者只被部分路径消费时明确拒绝 |
| O2 | `Sender.send` 不检查 value 的 `Transferable` | 已修：报 L0139，`::name` 及其 `val` 别名除外 |
| O3 | 经借用返回函数得到的闭包别名不延续内层捕获借用；当前仅 check 误接受 | 已修：借用结束后才释放闭包环境 |
| O4 | 循环内新建的共享闭包捕获 Copyable 变量，跨回边写入不报冲突；当前仅 check 误接受 | 已修：回边上的新捕获参与下一轮与 `break` 出口的冲突检查 |
| O5 | `this` 作 `own` 实参时 check 以无位置的内部错误退出 | 已修：登记 `this` 的交付事实 |
| O6 | MoveOnly 变量条件自赋值、窄化后的可空 class 按值消费、条件分支内 own 方法消费 `this`：check 通过，构建报 InvalidModel | 已修自赋值、窄化后经 `return` 或 `if` 尾部返回、非资源 `this` 的合流；其余按值消费由 [SPEC-1334](1334-narrowed-nullable-moves.md) 修复，仍不支持的形状在该 Spec 登记并给出明确诊断 |
| C1 | String/`String?` 主体的 `when`，候选可经 `inout` 或赋值改写主体（误编译）；候选移走主体时前端报内部错误 | 已修：候选求值期间主体保持共享借用，冲突报 L0135 |
| C2 | MoveOnly 值类、枚举与 `T` 的 `v == eat(v)` 通过 check，构建报 InvalidModel | 已修：左侧在右侧求值期间受读取保护，冲突报 L0135 |
| C3 | MoveOnly 值类、枚举 `==` 右侧提前退出时构建报内部错误 | 由 v1 合流分支处理：`equality_operand_loan` |

L1–L4 中改写后的程序行为为实测，“动作会被提供”是静态推断，修复时须先用 LSP 动作测试坐实。
S、T、R 各项由复审者用探针复现，除 R1 由两个切面分别命中外，尚未独立复核。

用户于 2026-12-24 按建议裁定，并随 Guide v0.100 启用，依次由 [SPEC-1331](1331-when-else-ownership.md)、
[SPEC-1332](1332-extension-lookup-by-receiver.md)、[SPEC-1333](1333-moveonly-element-reads.md) 交付。裁定前的问题：

1. `when` 分支体为无 `else` 的 `if` 时，下一行 `else ->` 归 `if` 还是 `when`。
2. 扩展查找与普通名称规则冲突。Guide 02 规定词法 local 遮蔽文件级绑定、多个通配目标判歧义，
   [SPEC-0368](0368-text-byte-foundation.md) 等的验收用例据此要求遮蔽；Guide 05 的四步查找不含遮蔽与通配歧义，
   只按 receiver 筛选。例：`val trim = a.trim()` 之后再写 `a.trim()` 报 L0080；同时通配导入两个标准包时 `xs.contains(3)` 被拒。
3. `List<String>` 元素用于 `==`、拼接、插值等只读运算时报 L0136，Guide 12 未说明只读语境是否豁免。

六个切面的未查范围：真实 LSP 往返与并发、TCP/UDP 收发、线程的 TSan、多模块依赖与 `internal`、
Linux 宿主与 ASan、Compatibility 与 Refine 逐条对照、大型 Array 初始化闭包。

## 5. 验收标准

- [x] 六个切面都有结论，写明已查范围与未查部分
- [x] 每个已修缺陷有回归测试，并经独立复核
- [x] 未修缺陷写明原因与去向
- [x] 合流候选通过受影响 crate 的 fmt、clippy、定向测试与文档门禁

合并门槛：[PR #990](https://github.com/Halckon/Koven/pull/990) 最新候选的 `CI Passed`，归档时尚未取得，以该 PR 的检查记录为准。

## 6. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| B0 与 SPEC-0392 §656：frontend `--lib`（source、flow_effects、single_flow_parity）及 5 个集成目标 | 871 通过，0 失败 | macOS arm64 |
| 同上：`cargo test -p lang-lsp`；两 crate clippy；`F6WhenPrefixJumps.lean` | 421 通过，0 失败；clippy 与 Lean 通过 | Kani `verify_if_when_and_call_callee_stop_rules_exhaustive` 通过 |
| 合流候选：受影响 crate 的 clippy、fmt、文档门禁 | 通过 | — |
| 合流候选：前端全量（合流修正提交之前） | 5343 通过，1 失败 | 失败项 `k04_k06_…` 是 main 自带的过时断言，由 v1 合流分支修正；其后只跑定向目标 |
| 合流候选：`native_cli` | 1001 通过，2 失败 | 两项 `result_nullable_string_payload` 为本片引入的判空回归，已修并复测通过；其后只跑定向目标 |
| 合流候选：LSP 全量；中后端定向 | 439 通过；23 通过，均 0 失败 | lang-codegen 全量与 lang-cli 其余目标未在本地跑完，由 PR 的 CI 覆盖 |
| PR 首轮 CI（b2fd47b26） | 29 项通过；`Targeted Tests (macos-15)` 挂起后取消 | `conditional_ownership_cli` 用管道收 `leaks` 输出，macOS 15 残留进程使其等不到 EOF；已改为写文件，本机 13 通过，macOS 15 由下一轮 CI 确认 |
