# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 1222 份"))
subgraph Gactive["现行 active"]
  S0341["S0341<br/>D10 统一 compilation-unit 检查与代码生成管线"]
  S1043["S1043<br/>单个 Int 快照闭包的同步一跳移交与可观察原生验收"]
  S1408["S1408<br/>C1 可空资源局部条件消费至词法清理"]
  S1433["S1433<br/>CB-01/CB-02 预绑定选择回调的重复 Map 同步调用"]
  S1434["S1434<br/>LP-01 两个不变外层 owner 与 fresh carrier 的裸 Break"]
  S1435["S1435<br/>LP-01 两个不变外层 owner 的 common-tail Borrow 与 guarded Continue"]
  S1436["S1436<br/>Held 循环内两个独立 Shared print 的反序短借用"]
  S1437["S1437<br/>CF-01 外层普通 guard 的互补资源退出"]
  S1438["S1438<br/>LP-01 两个不变外层 owner 与 fresh carrier 的裸 Return"]
end
subgraph Gdrafts_v043["v0.43（draft）"]
  S0292["S0292<br/>链内立即消费序列与 owned 结果"]
end
subgraph Gdrafts_v044["v0.44（draft）"]
  S0334["S0334<br/>String nullable 表示与 Map 组合 ABI 前置"]
  S0335["S0335<br/>Map Borrow 结果的 caller continuation 证明"]
  S0336["S0336<br/>Single 函数值的 owned Map 结果交付"]
  S0337["S0337<br/>Single Map 条件结果与重绑 owner 运输"]
  S0338["S0338<br/>Never 条件的普通求值与 provider 不获取"]
  S0339["S0339<br/>Unit 值实参与待决调用求值"]
  S0340["S0340<br/>名义类型 nullable retest view 的普通读取"]
end
S0341 --> S1433
S0341 --> S1434
S0341 --> S1435
S0341 --> S1436
S0341 --> S1438
S1408 --> S1437
ARCH --> S0292
ARCH --> S0334
ARCH --> S0335
ARCH --> S0336
ARCH --> S0337
ARCH --> S0338
ARCH --> S0339
ARCH --> S0340
ARCH --> S0341
ARCH --> S1043
ARCH --> S1408
ARCH --> S1433
ARCH --> S1437
ARCH --> S1438
```

## 节点链接

| 节点 | 分区 | 文档 |
|---|---|---|
| SPEC-0341 | active | [0341-shared-lowering-core.md](active/0341-shared-lowering-core.md) |
| SPEC-1043 | active | [1043-scoped-owned-int-snapshot-relay.md](active/1043-scoped-owned-int-snapshot-relay.md) |
| SPEC-1408 | active | [1408-c1-nullable-lexical-resource.md](active/1408-c1-nullable-lexical-resource.md) |
| SPEC-1433 | active | [1433-cb-retained-map-choice.md](active/1433-cb-retained-map-choice.md) |
| SPEC-1434 | active | [1434-lp01-two-invariant-outer-break.md](active/1434-lp01-two-invariant-outer-break.md) |
| SPEC-1435 | active | [1435-lp01-two-invariant-outer-common-borrow.md](active/1435-lp01-two-invariant-outer-common-borrow.md) |
| SPEC-1436 | active | [1436-held-loop-reversed-shared-prints.md](active/1436-held-loop-reversed-shared-prints.md) |
| SPEC-1437 | active | [1437-cf-guarded-complementary-resource.md](active/1437-cf-guarded-complementary-resource.md) |
| SPEC-1438 | active | [1438-lp01-two-invariant-outer-return.md](active/1438-lp01-two-invariant-outer-return.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（1222 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |
