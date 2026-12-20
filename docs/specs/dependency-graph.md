# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 898 份"))
subgraph Gactive["现行 active"]
  S0291["S0291<br/>非空只读 Map 构造与插入序共享存储"]
  S0341["S0341<br/>D10 统一 compilation-unit 检查与代码生成管线"]
  S0357["S0357<br/>String subject when 的 Unit 清理事实"]
  S0360["S0360<br/>String when 清理事实的 refinement 消费"]
  S0392["S0392<br/>编译器分层复审与前端合同修复"]
  S0567["S0567<br/>v1 双宿主验收证据首片"]
  S0750["S0750<br/>正式 v1 发布回执要求双宿主版本管理证据"]
  S0805["S0805<br/>接通双宿主 Preview 归档离线验收"]
  S0927["S0927<br/>NET0 socket owner、release token 与平台适配层"]
  S0935["S0935<br/>MoveOnly enum 的消费式匹配"]
  S1031["S1031<br/>NET3 已连接 UDP 与区间读写"]
  S1032["S1032<br/>NET3 主机名解析"]
  S1033["S1033<br/>NET3 带 scope 的 IPv6 地址"]
  S1034["S1034<br/>NET3 socket 超时运行时"]
  S1044["S1044<br/>NET3 剩余超时重载"]
  S1045["S1045<br/>NET3 主机名解析超时"]
  S1078["S1078<br/>V2 持有借用与字段前缀的移出判定"]
  S1080["S1080<br/>V2 选择闭包的捕获来源与借用结束"]
  S1088["S1088<br/>V2 字段复制与后续嵌套实参的次序"]
  S1089["S1089<br/>V2 整根替换时右值错误的诊断次序"]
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
S0567 --> S0805
S0927 --> S1031
S0927 --> S1032
S0927 --> S1033
S0927 --> S1034
S1031 --> S1033
S1031 --> S1034
S1031 --> S1044
S1032 --> S1033
S1032 --> S1044
S1032 --> S1045
S1034 --> S1044
S1034 --> S1045
S1044 --> S1045
S1078 --> S1088
S1078 --> S1089
ARCH --> S0292
ARCH --> S0334
ARCH --> S0335
ARCH --> S0336
ARCH --> S0337
ARCH --> S0338
ARCH --> S0339
ARCH --> S0340
ARCH --> S0341
ARCH --> S0750
ARCH --> S0805
ARCH --> S1031
ARCH --> S1032
ARCH --> S1033
ARCH --> S1034
ARCH --> S1078
ARCH --> S1080
ARCH --> S1088
```

## 节点链接

| 节点 | 分区 | 文档 |
|---|---|---|
| SPEC-0291 | active | [0291-readonly-map-construction.md](active/0291-readonly-map-construction.md) |
| SPEC-0341 | active | [0341-shared-lowering-core.md](active/0341-shared-lowering-core.md) |
| SPEC-0357 | active | [0357-string-when-ownership-facts.md](active/0357-string-when-ownership-facts.md) |
| SPEC-0360 | active | [0360-string-when-refinement.md](active/0360-string-when-refinement.md) |
| SPEC-0392 | active | [0392-compiler-layered-review.md](active/0392-compiler-layered-review.md) |
| SPEC-0567 | active | [0567-v1-release-evidence.md](active/0567-v1-release-evidence.md) |
| SPEC-0750 | active | [0750-formal-release-lifecycle-gate.md](active/0750-formal-release-lifecycle-gate.md) |
| SPEC-0805 | active | [0805-preview-offline-verification.md](active/0805-preview-offline-verification.md) |
| SPEC-0927 | active | [0927-net0-socket-owner-adapter.md](active/0927-net0-socket-owner-adapter.md) |
| SPEC-0935 | active | [0935-enum-payload-consume.md](active/0935-enum-payload-consume.md) |
| SPEC-1031 | active | [1031-net3-udp-connect-range-write.md](active/1031-net3-udp-connect-range-write.md) |
| SPEC-1032 | active | [1032-net3-host-resolution.md](active/1032-net3-host-resolution.md) |
| SPEC-1033 | active | [1033-net3-scoped-ipv6.md](active/1033-net3-scoped-ipv6.md) |
| SPEC-1034 | active | [1034-net3-timeouts-runtime.md](active/1034-net3-timeouts-runtime.md) |
| SPEC-1044 | active | [1044-net3-remaining-timeouts.md](active/1044-net3-remaining-timeouts.md) |
| SPEC-1045 | active | [1045-net3-resolve-timeout.md](active/1045-net3-resolve-timeout.md) |
| SPEC-1078 | active | [1078-v2-held-field-prefix.md](active/1078-v2-held-field-prefix.md) |
| SPEC-1080 | active | [1080-v2-selected-capture.md](active/1080-v2-selected-capture.md) |
| SPEC-1088 | active | [1088-v2-field-copy-order.md](active/1088-v2-field-copy-order.md) |
| SPEC-1089 | active | [1089-v2-assignment-evaluation.md](active/1089-v2-assignment-evaluation.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（898 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |
