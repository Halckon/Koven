# SPEC-0797：复制 Result 的可空 Unit 成功值

> **性质**：交付合同及验收账本 · **状态**：in-progress · **读取时机**：维护 Copyable `Result<Unit?, Int>` · **唯一真源**：本片范围及验收回执

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 当前基点 | `2a251c1e86dc39c47c7be940ba6547763cb00eb0` 的 v1 合流树 |
| 历史基点 | `954692a53a36a695fb84853bf5e3fd5a12c5d961` 的 SPEC-0796 合流候选 |
| 所属 Phase | 2 和 4，消费既有 Phase 3 退出事实 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0905](0905-nullable-result-success.md)、[SPEC-0778](0778-unit-nullable-storage.md)、[SPEC-0781](0781-nullable-unit-result-success.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 合同

可信内建 `Result<Unit?, Int>` 沿现有描述符传播，Refine 仅在匹配的 `Ok` 变体接纳
该可空成功值。活动 `Ok` 复制完整的 `Unit?` 存在位，具名载体仍可继续读取。
活动 `Err` 同载体返回原值，异载体交付原 `Int` 错误，退出均沿现有清理事实析构资源。

## 验收

| 验收项 | 实际结果 |
|---|---|
| 历史 macOS 基线 | 无后缀构造通过 check，两入口的原生执行报 UnsupportedNode。加入同载体、具名源复用及异载体传播后报 L0165。24 条回执 SHA-256 为 `d467ffff9971005cfac245fdaba9e8e55f3229423d982f56e6cd1269f1bd2c0a`。 |
| 历史 macOS 候选 | 两个后缀表达式均发布精确的 `Unit?` 和 `Int` 类型以及一个 Guard 析构点。事实回执 SHA-256 为 `cc0557f33a87a510fb6b7324c946edf7a4d66119c7073e4cd4b706488cf62e01`。两入口验证成功后源复用、存在位和同／异载体中的原错误 73，异错误类型保持 L0084。24 条原生回执 SHA-256 为 `2b0682f0b1e8c663f3eae7f0d6e1a14fd46d7edc3d4514d7d6cc881274e2f7e6`。 |
| 当前 SSA | `nullable_result_propagation_reads_the_whole_wrapper_on_the_ok_edge` 核对活动 Ok 上的无 niche 可空 Unit 读取，并检查可空 Err 和同形泛型用户枚举边界。固定 Linux 的 SSA 和 LLVM 定向核验通过。 |
| 当前双入口原生 | `copyable_nullable_unit_result_propagation_keeps_presence_error_and_source` 核对三态、具名源复用、单次求值、同／异载体中的原错误及逐路清理。固定 Linux 联合候选的两入口原生用例通过。原样源码在两入口由 L0165 转为匹配预期输出。 |
| 正式 CI | 正式双宿主 CI 待验。 |
