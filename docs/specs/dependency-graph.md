# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 1195 份"))
subgraph Gactive["现行 active"]
  S0341["S0341<br/>D10 统一 compilation-unit 检查与代码生成管线"]
  S1043["S1043<br/>单个 Int 快照闭包的同步一跳移交与可观察原生验收"]
  S1408["S1408<br/>C1 可空资源局部条件消费至词法清理"]
  S1409["S1409<br/>M1 第四窗口与 K02 收益复核"]
  S1410["S1410<br/>K02 直线样本与范围反例清单"]
  S1411["S1411<br/>K03 连续独占调用的结束身份"]
  S1412["S1412<br/>K04 分支重初始化与逐路径清理"]
  S1413["S1413<br/>源码包身份与独立锁定合同"]
  S1414["S1414<br/>独立项目工具复用同套编译器"]
  S1415["S1415<br/>双工具候选归档离线校验"]
  S1417["S1417<br/>K02 直线操作独立等价验证"]
  S1418["S1418<br/>按构建根解析依赖和原子更新锁文件"]
  S1419["S1419<br/>固定 Git 快照和可复用源码缓存"]
  S1420["S1420<br/>源码包索引和发布身份离线核验"]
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
S1410 --> S1417
S1413 --> S1418
S1418 --> S1419
S1418 --> S1420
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
ARCH --> S1409
ARCH --> S1410
ARCH --> S1411
ARCH --> S1412
ARCH --> S1413
ARCH --> S1414
ARCH --> S1415
```

## 节点链接

| 节点 | 分区 | 文档 |
|---|---|---|
| SPEC-0341 | active | [0341-shared-lowering-core.md](active/0341-shared-lowering-core.md) |
| SPEC-1043 | active | [1043-scoped-owned-int-snapshot-relay.md](active/1043-scoped-owned-int-snapshot-relay.md) |
| SPEC-1408 | active | [1408-c1-nullable-lexical-resource.md](active/1408-c1-nullable-lexical-resource.md) |
| SPEC-1409 | active | [1409-m1-k02-window-four.md](active/1409-m1-k02-window-four.md) |
| SPEC-1410 | active | [1410-k02-eligibility.md](active/1410-k02-eligibility.md) |
| SPEC-1411 | active | [1411-k03-consecutive-inout.md](active/1411-k03-consecutive-inout.md) |
| SPEC-1412 | active | [1412-k04-branch-reinit.md](active/1412-k04-branch-reinit.md) |
| SPEC-1413 | active | [1413-package-resolution-contract.md](active/1413-package-resolution-contract.md) |
| SPEC-1414 | active | [1414-koven-project-driver.md](active/1414-koven-project-driver.md) |
| SPEC-1415 | active | [1415-dual-tool-preview-contract.md](active/1415-dual-tool-preview-contract.md) |
| SPEC-1417 | active | [1417-k02-independent-equivalence.md](active/1417-k02-independent-equivalence.md) |
| SPEC-1418 | active | [1418-offline-package-resolver.md](active/1418-offline-package-resolver.md) |
| SPEC-1419 | active | [1419-pinned-git-snapshot.md](active/1419-pinned-git-snapshot.md) |
| SPEC-1420 | active | [1420-offline-registry-source-index.md](active/1420-offline-registry-source-index.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（1195 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |
