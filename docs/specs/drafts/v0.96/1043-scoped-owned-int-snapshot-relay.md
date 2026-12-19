# SPEC-1043：单个 Int 快照闭包的同步一跳移交与可观察原生验收

> **性质**：待批准的实现合同草案 · **状态**：draft · **读取时机**：评审 CB-03 一跳候选及合入条件 · **唯一真源**：本草案的候选切片范围，不是现行规范

| 字段 | 值 |
|---|---|
| 状态 | draft |
| Goal ID | `KOV-P4-1043` |
| 所属 Phase | Phase 4（消费现有 Phase 3 来源及清理证据） |
| 语言规范 | [Guide v0.96](../../../guide/README.md)：[调用与闭包](../../../guide/07-calls-lambdas-closures.md)、[插值](../../../guide/04-expressions-operators.md)、[程序输出](../../../guide/13-program-runtime-standard-library.md) |
| 批准依据 | 待确认；本地实现评估、开启 draft PR 或测试通过均不等于批准 |
| 前置 Spec | [SPEC-0364](../../../archive/specs/0364-refine-closures.md)（现行 Borrow 交付边界，不授权 owning 转发）；[SPEC-0649](../../../archive/specs/0649-f6-codegen-scoped-effect-gate-machine-proof.md)、[SPEC-0662](../../../archive/specs/0662-f6-codegen-scoped-worker-gate-machine-proof.md)（既有局部门禁，不证明本组合） |
| 关联 ADR | [ADR-0009](../../../adr/accepted/0009-concrete-closure-internal-abi.md)、[ADR-0034 §4.1](../../../adr/accepted/0034-refine-closures-and-callable-views.md#41-内部同步直调用的封闭-owning-例外) |
| 阻塞项 | [ADR-0049](../../../adr/proposed/0049-scoped-owned-int-snapshot-relay.md) 待接受；实施 Spec 须单独批准，之前不得当作现行能力或合并 |
| 影响范围 | `lang-frontend`、`lang-codegen`、原生/CLI 定向回归 |
| 语言语义变更 | 否：不改 Guide、语法、公开 ABI 或可用类型；仅验证既有语义的一种内部实现 |

## 1. Goal

让通过现行语义检查的一个具名 `move () -> Unit`，以不可变、运行时产生的一个 `Int` 值作
Owned+Copy 快照，经唯一直接同步 relay 移交到唯一终端，由终端调用并析构恰好一次。用回调内
`println("${snapshot}")` 的输出核验捕获值实际经过了这个边，而不是由调用方打印原值。

## 2. 背景与待裁决边界

现行 ADR 的封闭 owning 例外写的是直达接收者在同一作用域调用并析构；不允许借转发延长原栈槽
寿命。本草案请裁决一个严格的内部子形：第一接收者只能把同一 owner 通过唯一非尾同步实参
移交给已认证的终端，最外层调用回到原 caller 后才能结束原始 backing。不能把它解释成现行
ADR 已授权的普通转发；若认定它扩大已接受的物理合同，须先有明确的 ADR 扩展决定。Guide
无需启用新版本。草案只供现有本地/PR 评估，不把这一实现变成发布承诺。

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
- 待签收：完成内部 ABI 裁决、按最新候选核验适用 CI/正式证据，并更新验收账本。未运行、失败、
  取消与历史结果不作为新候选通过。当前未经批准、未启用、未合入。

## 5. 架构裁决状态

2026-12-19 已选择保留此候选并先补窄 ADR，不把转交解释成现行直调用的隐含特例。
[ADR-0049](../../../adr/proposed/0049-scoped-owned-int-snapshot-relay.md) 仍为 proposed；
架构记录的接受与实施 Spec 的批准分别记录。未获明确批准前保持 draft，
不改 accepted ADR、Guide、oracle 或路线图。
