# SPEC-1043：单个 Int 快照闭包的同步一跳移交与可观察原生验收

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：评审 CB-03 一跳候选及合入条件 · **唯一真源**：本实施切片的范围和验收，语言语义仍以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P4-1043` |
| 所属 Phase | Phase 4（消费现有 Phase 3 来源及清理证据） |
| 语言规范 | 起草基线 [Guide v0.96](../../archive/guides/v0.96/README.md)：[调用与闭包](../../archive/guides/v0.96/07-calls-lambdas-closures.md)、[插值](../../archive/guides/v0.96/04-expressions-operators.md)、[程序输出](../../archive/guides/v0.96/13-program-runtime-standard-library.md)；交付仍以合并候选的[现行 Guide](../../guide/README.md)为准。 |
| 批准依据 | 2026-12-19 11:09 SGT 用户「同意」：批准 CB-03 单不可变 Int 快照、原样一次同步转发、终点调用及析构各一次的有界实现合同；不改变 Guide 或公开 ABI |
| 前置 Spec | [SPEC-0364](../../archive/specs/0364-refine-closures.md)（现行 Borrow 交付边界，不授权 owning 转发）；[SPEC-0649](../../archive/specs/0649-f6-codegen-scoped-effect-gate-machine-proof.md)、[SPEC-0662](../../archive/specs/0662-f6-codegen-scoped-worker-gate-machine-proof.md)（既有局部门禁，不证明本组合） |
| 关联 ADR | [ADR-0009](../../adr/accepted/0009-concrete-closure-internal-abi.md)、[ADR-0034 §4.1](../../adr/accepted/0034-refine-closures-and-callable-views.md#41-内部同步直调用的封闭-owning-例外) |
| 阻塞项 | [ADR-0049](../../adr/accepted/0049-scoped-owned-int-snapshot-relay.md) 已接受；正式 CI 与本批交付验收尚未完成 |
| 影响范围 | `lang-frontend`、`lang-codegen`、原生/CLI 定向回归 |
| 语言语义变更 | 否：不改 Guide、语法、公开 ABI 或可用类型；仅验证既有语义的一种内部实现 |

## 1. Goal

让通过现行语义检查的一个具名 `move () -> Unit`，以不可变、运行时产生的一个 `Int` 值作
Owned+Copy 快照，经唯一直接同步 relay 移交到唯一终端，由终端调用并析构恰好一次。用回调内
`println("${snapshot}")` 的输出核验捕获值实际经过了这个边，而不是由调用方打印原值。

## 2. 背景与已裁决的架构边界

现行 ADR 的封闭 owning 例外写的是直达接收者在同一作用域调用并析构；不允许借转发延长原栈槽
寿命。ADR-0049 已接受一个严格的内部子形：第一接收者只能把同一 owner 通过唯一非尾同步实参
移交给已认证的终端，最外层调用回到原 caller 后才能结束原始 backing。不能把它解释成现行
ADR 已授权的普通转发。除此局部扩展外，原有边界均保留。Guide
无需启用新版本。本合同不把这一内部切片扩大为新语言语义或公开 ABI。

## 3. 范围与需求

- 核对同一源限定的捕获形成、不可变 Int 真初始化、唯一源 Move、实际调用目标、形参位置、
  relay 和终端各自唯一直接入口；拒绝地址获取、别名转移或多个 ingress。不能按同型或名称猜槽。
- 原 caller 只建立一份原始 backing；relay 只消费同一 carrier 转交，不打包、不调用、不析构、不结束
  backing；终端只调用、析构各一次；两跳均非尾，回到原 caller 后原槽寿命才结束。
- 除已有只读快照外，本片只认确切捕获 Int 的单值内建插值、一次编译器绑定的 `PrintString`。
  源码需绑定真实根、唯一 Shared String 形参及真实临时值清理。SSA 独立重验同一捕获字段 /
  Read、Int 格式化、空字面量、一次追加、释放片段、最终 owner 的共享借用/打印/结束/释放、
  最后结束捕获 loan 并正常 Unit return；其他指令、额外效果、错槽和错 loan 一律拒绝。
- 保留原有直接 owning、无捕获薄调用与一般所有权校验；不授权旁路或可恢复展开。既有进程
  fatal 路径不承诺正常析构。
- 非目标：多槽、多跳、任意调用/输出、计算插值、独占捕获、可变快照、MoveOnly 载荷、重绑定、
  逃逸、字段/容器存储、返回、跨线程或复杂 CFG；不包含 #917 N09、#919 z37、Socket/Linux fd，
  不把其他 E2/E3 清单项纳入本 Goal，不改变 v1.0 门槛。

## 4. 验收与当前证据

- 已观察：在 `dd519fc3` 基线上，本地诊断 `3f5db0e7` 走普通 Unit、标准 SSA 所有权验证后，
  得到真实单块插值 thunk，现行 effect gate 仍以 `UnsupportedNode` 拒绝。只是核对待签发形状，
  不等于开启了生产路径。独立的源码/布局对照不代替真实入口验收。
- 已实测合流实现：`25ae188b67cdd305451e3d09a91500b8031ed964`（tree
  `786bdba58fd5e7e2971eb922138b83412e12a4a1`，基线 `dd519fc3`）单构建 5/5。CB-03 的 3 项
  分别为：`owned_scalar_snapshot_observation_prints_only_from_the_actual_relay_thunk` 的
  UnitSource 单文件原生仅由回调输出 `-37\n`，真实图的错误打印 loan/最终 owner 被拒；
  `owned_scalar_snapshot_observation_refuses_other_print_shapes` 拒绝额外输出、前缀与计算输入；
  `scalar_relay_uses_same_carrier_from_real_ingress_through_terminal` 实测同载体源/终端结构和
  原生，并保留误用拒绝。另 2 项为 CB-02 与 LP 的双入口交界，不作为 CB-03 Project 证据。
- 已实测 Project：复用同一实现头 `25ae188b` 的同批 `kovenc`，原样源码 SHA-256
  `5cd4b14d4c08db4004fc99e0912805f59d8308345d58da44db16de24b16d8baf`。
  Project `build` 退出 0、输出流为空；实际可执行文件退出 0、stdout 精确为 `-37\n`、stderr 为空。
  这是一份同构建产物的原始 Project 验证，不是重编、额外 CI 或通用 Project 覆盖。
- 生产验证器负控：`58382685bd7d` 本地新增测试 1/1。真实源码 lowering 后先通过
  `verify_program`；只互换实际终端的调用与析构顺序，验证器在 relay 函数上报告
  scoped owning 契约错误。此验收不是测试 fixture helper 的重复结果，也不替代最终 CI。
- CI 对账（2026-12-19）：远端 `250cda8b` 的 Linux/macOS Clippy 与 Targeted Tests 及独立
  F6 通过；Code CI 因 macOS D10/E2 与 Preview Independent Consumer 被取消，总门禁未过。
  此状态仅属该候选，不是当前文档提交或未来合并候选的验收证据。
- 审阅修正：`a8e48e7e2` 本地前端 5/5、SSA 3/3 与两 crate Clippy 通过。包括无关重载不阻断合法转发、重复 owning 入口拒绝，以及多源独立转发对照；这不是远端 CI。
- 待签收：按最新候选核验适用 CI/正式证据，并更新验收账本。未运行、失败、
  取消与历史结果不作为新候选通过。实施合同已获准，候选尚未合入。

## 5. 架构裁决状态

2026-12-19 用户明确接受 [ADR-0049](../../adr/accepted/0049-scoped-owned-int-snapshot-relay.md)，
不把转交解释成原直调用合同的隐含特例。随后单独批准本 Spec；不改 Guide、oracle 或路线图。
