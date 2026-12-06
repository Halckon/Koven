# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 595 份"))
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
  S0567["S0567<br/>v1 双宿主验收证据首片"]
  S0570["S0570<br/>Result 丢弃诊断"]
  S0634["S0634<br/>F6 lang-codegen-kernel/inline_nullable_niche 内联空指针优化与整数范围类型端点双轨证明"]
  S0635["S0635<br/>F6 lang-codegen-kernel/ssa_type_ownership 聚合类型所有权格合并律双轨证明"]
  S0636["S0636<br/>F6 lang-codegen-kernel/call_abi_arity 调用 ABI 结果位次与借用槽边界双轨证明"]
  S0637["S0637<br/>F6 lang-codegen-kernel/target_layout_align 目标布局对齐、无符号位宽上限与字段累加双轨证明"]
  S0638["S0638<br/>F6 lang-codegen-kernel/ssa_verify_type_rules SSA 类型校验位宽、签名返回与 Map 键门禁双轨证明"]
  S0639["S0639<br/>F6 lang-codegen-kernel/llvm_int_width LLVM 后端整数位宽分类双射双轨证明"]
  S0640["S0640<br/>F6 lang-codegen-kernel/tagged_union_storage Tagged Union 底层存储单元计数双轨证明"]
  S0641["S0641<br/>F6 lang-codegen-kernel/e2_occurrence_bounds E2 双源出现基数与键映射双射双轨证明"]
  S0642["S0642<br/>F6 lang-codegen-kernel/deinit_signature_gate deinit 析构签名与入口参数门禁双轨证明"]
  S0643["S0643<br/>F6 lang-codegen-kernel/callable_view_admission CallableView 参数、返回与存储槽位准入双轨证明"]
  S0644["S0644<br/>F6 lang-codegen-kernel/named_type_identity 命名 SSA 类型身份与索引一致性双轨证明"]
  S0645["S0645<br/>F6 lang-codegen-kernel/closure_capture_slots 具体闭包捕获与环境聚合槽位匹配双轨证明"]
  S0646["S0646<br/>F6 lang-codegen-kernel/decimal_buffer_bound LLVM 十进制格式化缓冲区上界与位数计数双轨证明"]
  S0647["S0647<br/>F6 lang-codegen-kernel/map_container_admission Map 值存储、可空 Map 互斥与 NullableHandle 准入双轨证明"]
  S0648["S0648<br/>F6 lang-codegen-kernel/inout_alias_disjointness inout 独占借用不相交性与写回激活门禁双轨证明"]
  S0649["S0649<br/>F6 lang-codegen-kernel/scoped_effect_gate 作用域可调用包单退出门禁与无环遍历双轨证明"]
  S0650["S0650<br/>F6 lang-codegen-kernel/dominance_order_gate SSA 定义先于使用与 CFG 支配关系裁决双轨证明"]
  S0651["S0651<br/>F6 lang-codegen-kernel/carry_column_dedup Carry 列与单前沿槽位复用/追加双轨证明"]
  S0652["S0652<br/>F6 lang-codegen-kernel/ssa_aggregate_union_gate SSA 聚合与标签联合所有权推导双轨证明"]
  S0653["S0653<br/>F6 lang-codegen-kernel/range_view_admission RangeView 嵌入槽位禁用与源列表准入双轨证明"]
  S0654["S0654<br/>F6 lang-codegen-kernel/string_ownership_operand String 视图操作数可用性与独占借用冲突双轨证明"]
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
S0634 --> S0635
S0635 --> S0636
S0636 --> S0637
S0637 --> S0638
S0638 --> S0639
S0639 --> S0640
S0640 --> S0641
S0641 --> S0642
S0642 --> S0643
S0643 --> S0644
S0644 --> S0645
S0645 --> S0646
S0646 --> S0647
S0647 --> S0648
S0648 --> S0649
S0649 --> S0650
S0650 --> S0651
S0651 --> S0652
S0652 --> S0653
S0653 --> S0654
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
ARCH --> S0570
ARCH --> S0634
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
| SPEC-0567 | active | [0567-v1-release-evidence.md](active/0567-v1-release-evidence.md) |
| SPEC-0570 | active | [0570-result-must-use.md](active/0570-result-must-use.md) |
| SPEC-0634 | active | [0634-f6-codegen-inline-nullable-machine-proof.md](active/0634-f6-codegen-inline-nullable-machine-proof.md) |
| SPEC-0635 | active | [0635-f6-codegen-type-ownership-machine-proof.md](active/0635-f6-codegen-type-ownership-machine-proof.md) |
| SPEC-0636 | active | [0636-f6-codegen-call-abi-machine-proof.md](active/0636-f6-codegen-call-abi-machine-proof.md) |
| SPEC-0637 | active | [0637-f6-codegen-layout-align-machine-proof.md](active/0637-f6-codegen-layout-align-machine-proof.md) |
| SPEC-0638 | active | [0638-f6-codegen-verify-type-rules-machine-proof.md](active/0638-f6-codegen-verify-type-rules-machine-proof.md) |
| SPEC-0639 | active | [0639-f6-codegen-llvm-int-width-machine-proof.md](active/0639-f6-codegen-llvm-int-width-machine-proof.md) |
| SPEC-0640 | active | [0640-f6-codegen-tagged-union-storage-machine-proof.md](active/0640-f6-codegen-tagged-union-storage-machine-proof.md) |
| SPEC-0641 | active | [0641-f6-codegen-e2-occurrence-bounds-machine-proof.md](active/0641-f6-codegen-e2-occurrence-bounds-machine-proof.md) |
| SPEC-0642 | active | [0642-f6-codegen-deinit-signature-gate-machine-proof.md](active/0642-f6-codegen-deinit-signature-gate-machine-proof.md) |
| SPEC-0643 | active | [0643-f6-codegen-callable-view-admission-machine-proof.md](active/0643-f6-codegen-callable-view-admission-machine-proof.md) |
| SPEC-0644 | active | [0644-f6-codegen-named-type-identity-machine-proof.md](active/0644-f6-codegen-named-type-identity-machine-proof.md) |
| SPEC-0645 | active | [0645-f6-codegen-closure-capture-slots-machine-proof.md](active/0645-f6-codegen-closure-capture-slots-machine-proof.md) |
| SPEC-0646 | active | [0646-f6-codegen-decimal-buffer-bound-machine-proof.md](active/0646-f6-codegen-decimal-buffer-bound-machine-proof.md) |
| SPEC-0647 | active | [0647-f6-codegen-map-container-admission-machine-proof.md](active/0647-f6-codegen-map-container-admission-machine-proof.md) |
| SPEC-0648 | active | [0648-f6-codegen-inout-alias-disjointness-machine-proof.md](active/0648-f6-codegen-inout-alias-disjointness-machine-proof.md) |
| SPEC-0649 | active | [0649-f6-codegen-scoped-effect-gate-machine-proof.md](active/0649-f6-codegen-scoped-effect-gate-machine-proof.md) |
| SPEC-0650 | active | [0650-f6-codegen-dominance-order-gate-machine-proof.md](active/0650-f6-codegen-dominance-order-gate-machine-proof.md) |
| SPEC-0651 | active | [0651-f6-codegen-carry-column-dedup-machine-proof.md](active/0651-f6-codegen-carry-column-dedup-machine-proof.md) |
| SPEC-0652 | active | [0652-f6-codegen-ssa-aggregate-union-gate-machine-proof.md](active/0652-f6-codegen-ssa-aggregate-union-gate-machine-proof.md) |
| SPEC-0653 | active | [0653-f6-codegen-range-view-admission-machine-proof.md](active/0653-f6-codegen-range-view-admission-machine-proof.md) |
| SPEC-0654 | active | [0654-f6-codegen-string-ownership-operand-machine-proof.md](active/0654-f6-codegen-string-ownership-operand-machine-proof.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（595 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |
