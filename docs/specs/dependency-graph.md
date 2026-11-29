# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 486 份"))
subgraph Gactive["现行 active"]
  S0291["S0291<br/>非空只读 Map 构造与插入序共享存储"]
  S0333["S0333<br/>静态 Map 返回调用的双入口闭合"]
  S0341["S0341<br/>D10 统一 compilation-unit 检查与代码生成管线"]
  S0357["S0357<br/>String subject when 的 Unit 清理事实"]
  S0360["S0360<br/>String when 清理事实的 refinement 消费"]
  S0368["S0368<br/>可信文本扩展与 UTF-8 字节往返"]
  S0390["S0390<br/>预置 Linux CI 工具链镜像"]
  S0391["S0391<br/>Codegen 测试诊断落盘与有界失败摘要"]
  S0392["S0392<br/>编译器分层复审与前端合同修复"]
  S0511["S0511<br/>lang-lsp 显式工作区 manifest 加载与诊断源码片段上下文"]
  S0519["S0519<br/>F6 第十九片 lambda 块体循环分派、分号跳过、缺失闭合与 const val 守卫双轨证明"]
  S0520["S0520<br/>F6 第二十片 borrow_result 与 declaration_head 借用返回、局部借用守卫与扩展接收者前瞻双轨证明"]
  S0521["S0521<br/>F6 第二十一片 declaration 常量恢复、函数返回分派、参数模式前瞻与值参数守卫双轨证明"]
  S0522["S0522<br/>F6 第二十二片 operator 非法相邻运算符、表达式/类型起始、毒化层级与中缀规则表双轨证明"]
  S0523["S0523<br/>F6 第二十三片 expression 前缀运算符、when 条件分派、return 守卫、括号分组尾与字符串闭合双轨证明"]
  S0524["S0524<br/>F6 第二十四片 class 分类器策略、成员上下文规则、名称/枚举边界与非法前缀双轨证明"]
  S0525["S0525<br/>F6 第二十五片 core 递归守卫、逆向有效词法扫描与上下文传播双轨证明"]
  S0526["S0526<br/>F6 第二十六片 boundary 起始集层级、NameContext 停止一致性与修饰符/恢复映射双轨证明"]
  S0527["S0527<br/>DWARF 函数参数与局部变量调试信息"]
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
S0519 --> S0520
S0520 --> S0521
S0521 --> S0522
S0522 --> S0523
S0523 --> S0524
S0524 --> S0525
S0525 --> S0526
ARCH --> S0292
ARCH --> S0333
ARCH --> S0334
ARCH --> S0335
ARCH --> S0336
ARCH --> S0337
ARCH --> S0338
ARCH --> S0339
ARCH --> S0340
ARCH --> S0341
ARCH --> S0519
```

## 节点链接

| 节点 | 分区 | 文档 |
|---|---|---|
| SPEC-0291 | active | [0291-readonly-map-construction.md](active/0291-readonly-map-construction.md) |
| SPEC-0333 | active | [0333-static-map-callers.md](active/0333-static-map-callers.md) |
| SPEC-0341 | active | [0341-shared-lowering-core.md](active/0341-shared-lowering-core.md) |
| SPEC-0357 | active | [0357-string-when-ownership-facts.md](active/0357-string-when-ownership-facts.md) |
| SPEC-0360 | active | [0360-string-when-refinement.md](active/0360-string-when-refinement.md) |
| SPEC-0368 | active | [0368-text-byte-foundation.md](active/0368-text-byte-foundation.md) |
| SPEC-0390 | active | [0390-prebuilt-ci-toolchain.md](active/0390-prebuilt-ci-toolchain.md) |
| SPEC-0391 | active | [0391-codegen-test-diagnostics.md](active/0391-codegen-test-diagnostics.md) |
| SPEC-0392 | active | [0392-compiler-layered-review.md](active/0392-compiler-layered-review.md) |
| SPEC-0511 | active | [0511-lsp-workspace-manifest-and-diagnostic-context.md](active/0511-lsp-workspace-manifest-and-diagnostic-context.md) |
| SPEC-0519 | active | [0519-f6-lambda-body-machine-proof.md](active/0519-f6-lambda-body-machine-proof.md) |
| SPEC-0520 | active | [0520-f6-borrow-result-and-head-machine-proof.md](active/0520-f6-borrow-result-and-head-machine-proof.md) |
| SPEC-0521 | active | [0521-f6-declaration-machine-proof.md](active/0521-f6-declaration-machine-proof.md) |
| SPEC-0522 | active | [0522-f6-operator-machine-proof.md](active/0522-f6-operator-machine-proof.md) |
| SPEC-0523 | active | [0523-f6-expression-machine-proof.md](active/0523-f6-expression-machine-proof.md) |
| SPEC-0524 | active | [0524-f6-class-machine-proof.md](active/0524-f6-class-machine-proof.md) |
| SPEC-0525 | active | [0525-f6-core-machine-proof.md](active/0525-f6-core-machine-proof.md) |
| SPEC-0526 | active | [0526-f6-boundary-machine-proof.md](active/0526-f6-boundary-machine-proof.md) |
| SPEC-0527 | active | [0527-dwarf-local-variables-and-parameters.md](active/0527-dwarf-local-variables-and-parameters.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（486 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |
