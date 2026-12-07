# SPEC-0781：Result 可空 Unit 成功值的传播

> **性质**：交付合同及验收账本 · **状态**：in-progress · **读取时机**：维护 `Result<Unit?, String>` 的后缀传播 · **唯一真源**：本片范围及验收回执

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `1cf33b49a8585f36ddabf872f1e3796e2060ef80` 的 v1 合流候选 |
| 所属 Phase | 2，经既有 Phase 3、4 和原生入口核验 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0905](0905-nullable-result-success.md)、[SPEC-0778](0778-unit-nullable-storage.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 合同

N08 的专用 descriptor 接受内建 `Result<Unit?, String>` 的成功载荷。`Unit?` 的现有存储保留
成功分支的存在位。`Ok(null)` 和 `Ok` 的有值 `Unit` 均继续执行。`Err` 沿既有普通返回规则交付
原错误。同载体返回原载体，异载体使用相同 `String` 错误身份重新构造 `Err`，随后执行原退出析构。
`Result<Unit?, Int>` 的 Copyable 载体布局和传播见 [SPEC-0797](0797-copyable-nullable-unit-result.md)。
裸 `Unit` 到 nullable 构造字段的交付独立验收。

## 验收

| 验收项 | 实际结果 |
|---|---|
| 冻结基线 | 同样的非空、空和 `Err` 可直接构造并观察。只加入 `val payload = produce(mode)?` 后，同载体与显式 `Unit?` 局部的异载体均在该表达式报 L0165。macOS 双入口 48 条记录 SHA-256 为 `70af0ab8ce1a31799467db1cbc6a393c7874ff85f3c448ec33cfc380cd85f61c`。 |
| Phase 2、3 | 在同一 validated compilation unit 查询两个后缀表达式。各发布精确的 `Unit?` 成功类型和 `String` 错误类型，同载体与异载体身份符合声明。每个 `ControlTransfer` 仅登记一个原作用域 Guard 析构。事实回执 SHA-256 为 `9a50347cd6fa8302b4e7fa282b92c73f18651b80274e9eedbe3e569755bb6177`。 |
| macOS 原生 | `nullable_unit_result_propagation_preserves_three_states_and_cleans_up` 通过，两个公开入口均核对了同载体与异载体的三个结果、操作数单次求值、正常继续动作和各路径一次 Guard 析构。Err 路径跳过继续动作，保留 `original error`。定向日志 SHA-256 为 `934e5d0b7ccd7eaebde822ecbfe0666ca4a50e8fcf841ee6ce85b942a997fa2b`。 |
| 正反对照 | 与冻结基线同源的 macOS 双入口 48 条回执 SHA-256 为 `11e3b63d8047d4a9140fcaee7f5fa1f4a492f87867e1d724d73ca8bc7cab6f81`。两种载体和清理样本的 check、build、run 均通过。原 Copyable 载体与 L0084、L0085 负例保留原诊断。固定 Linux 待联合验收。 |
| 组合边界 | 原 0778 `result-unit.ko` 两入口现已通过 check，原生首败为 `MissingFact`。从该输入移除 `?` 仍复现。仅声明生产者的 `val unit: Unit? = effect()`，原直接 `Ok(produce(ok)?)` 的两入口即输出 `source / present / left failed`。构造对照 SHA-256 为 `45e9fcb33bc036ff8e625773d2b8037944fccc843227dd8d3dcb8020c1c0ec15`。 |
| 正式 CI | 正式双宿主 CI 待验。 |

## 当前候选验证

当前固定 Linux 的同源样例在基线两入口报 L0165。修复后两入口原生回归通过，核对三态、
作用域清理和同／异载体原错误。将错误类型改为 Int 的独立传播对照两入口保持 L0165。
