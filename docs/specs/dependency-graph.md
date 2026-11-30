# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 496 份"))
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
  S0529["S0529<br/>F6 第二十七片 when_boundary/compound 复合选择器栈扫描、分组延续与元素动作双轨证明"]
  S0530["S0530<br/>F6 第二十八片 recovery 声明主恢复循环与 trial/recovery 类型列表闭合双轨证明"]
  S0531["S0531<br/>F6 第二十九片 lexer 模式栈、插值花括号深度、转义分类与字符字面量闭合双轨证明"]
  S0532["S0532<br/>F6 第三十片 lexer/numeric_and_words 数字下划线状态机、数值后缀、标识符字节与最长匹配符号/词表双轨证明"]
  S0533["S0533<br/>F6 第三十一片 source 行索引、换行查询、列检查点与 UTF-16 偏移双轨证明"]
  S0534["S0534<br/>F6 第三十二片 formatting 保守格式化分隔符栈、缩进与水平空白规则双轨证明"]
  S0535["S0535<br/>F6 第三十三片 diagnostic 错误码解析、单行文本校验、目录去重与排序秩双轨证明"]
  S0536["S0536<br/>F6 第三十四片 name_resolution 作用域链、插入重载与引用优先级双轨证明"]
  S0537["S0537<br/>F6 第三十五片 type_checking/argument_mapping 实参映射与参数模式兼容性双轨证明"]
  S0538["S0538<br/>F6 第三十六片 type_checking/literal_value 整数字面量幅值解码双轨证明"]
  S0539["S0539<br/>F6 第三十七片 ownership_checking/capture_rules 闭包捕获作用域、源码包含与传递能力半格双轨证明"]
  S0540["S0540<br/>F6 第三十八片 type_checking/integer_range 整数内建与范围运算派发双轨证明"]
  S0541["S0541<br/>F6 第三十九片 type_checking/constant_value 常量整数运算与字符串长度不变量双轨证明"]
  S0542["S0542<br/>F6 第四十片 ownership_checking/place_overlap 逻辑 Place 重叠与元素索引别名双轨证明"]
  S0543["S0543<br/>F6 第四十一片 type_checking/borrow_result 借用返回来源与文本存储原语签名双轨证明"]
  S0544["S0544<br/>F6 第四十二片 ownership_checking/loan_conflict 借用冲突矩阵与访问降级双轨证明"]
  S0545["S0545<br/>F6 第四十三片 type_checking/expression_use 表达式语境与 inout 存储解包双轨证明"]
  S0546["S0546<br/>F6 第四十四片 type_checking/source_authority、rc 与 string 来源授权与内建所有权模式双轨证明"]
  S0547["S0547<br/>F6 第四十五片 type_checking/flow_effects 布尔抽象代数、反向需求与流版本恢复双轨证明"]
  S0548["S0548<br/>F6 第四十六片 type_checking/nullable_when 与 control_body 域互斥与尾表达式解包双轨证明"]
  S0549["S0549<br/>F6 第四十七片 type_checking/flow_effects（when_prefix 与 syntactic_jumps）前缀扫描与语法必停双轨证明"]
  S0550["S0550<br/>F6 第四十八片 type_checking/result_source 与 declaration_frontier 载体来源准入与声明前沿双轨证明"]
  S0551["S0551<br/>F6 第四十九片 ownership_checking/handoff 与 const_handoff 交接身份门双轨证明"]
  S0552["S0552<br/>F6 第五十片 type_checking/constant_graph SCC 循环过滤与短路自环检测双轨证明"]
  S0553["S0553<br/>F6 第五十一片 ownership_checking/loop_no_carry 8 阶段生命周期状态机与锁存双轨证明"]
  S0554["S0554<br/>F6 第五十二片 ownership_checking/borrow_last_use 借用存活闭包、死绑定划分与直线表达式过滤双轨证明"]
  S0555["S0555<br/>F6 第五十三片 ownership_checking/element_index 有符号 i128 索引折叠与溢出拒绝双轨证明"]
  S0556["S0556<br/>F6 第五十四片 type_checking/range_extension 与 text_extension 宿主授权绑定与文本签名矩阵双轨证明"]
  S0557["S0557<br/>F6 第五十五片 type_checking/final_admission 与 check_ownership 入口身份门及阻断错误扫描双轨证明"]
  S0558["S0558<br/>F6 第五十六片 analysis/unit_display_completion 隐式 Display 补全身份门、资格门与调用派发过滤双轨证明"]
  S0559["S0559<br/>F6 第五十七片 type_checking/range_type_uses N1a 使用位置门禁与短路求值双轨证明"]
  S0560["S0560<br/>F6 第五十八片 analysis/unit_recovery 与 unit_basic_ownership 恢复分流及短路门禁双轨证明"]
  S0561["S0561<br/>F6 第五十九片 type_checking/canonical 规范化类型表槽位规划、后缀截断计数与索引边界双轨证明"]
  S0562["S0562<br/>F6 第六十片 ownership_checking/cleanup_condition 多路决策 DAG 代数化简、均匀折叠与分支边界双轨证明"]
  S0563["S0563<br/>F6 第六十一片 ownership_checking/callable_provenance/graph 平坦来源半格、高度界与均匀合并折叠双轨证明"]
  S0564["S0564<br/>F6 第六十二片 type_checking/constant_evaluation 逻辑二元短路、负整数字面量直通与求值步进分流双轨证明"]
  S0565["S0565<br/>F6 第六十三片 type_checking/map_iteration 与 map_iteration_validation 构造器双射、来源一致性及分量校验双轨证明"]
  S0566["S0566<br/>F6 第六十四片 declaration_index 顶层普通函数准入、函数形态投影与签名终点短路解析双轨证明"]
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
S0529 --> S0530
S0530 --> S0531
S0531 --> S0532
S0532 --> S0533
S0533 --> S0534
S0534 --> S0535
S0535 --> S0536
S0536 --> S0537
S0537 --> S0538
S0538 --> S0539
S0539 --> S0540
S0540 --> S0541
S0541 --> S0542
S0542 --> S0543
S0543 --> S0544
S0544 --> S0545
S0545 --> S0546
S0546 --> S0547
S0547 --> S0548
S0548 --> S0549
S0549 --> S0550
S0550 --> S0551
S0551 --> S0552
S0552 --> S0553
S0553 --> S0554
S0554 --> S0555
S0555 --> S0556
S0556 --> S0557
S0557 --> S0558
S0558 --> S0559
S0559 --> S0560
S0560 --> S0561
S0561 --> S0562
S0562 --> S0563
S0563 --> S0564
S0564 --> S0565
S0565 --> S0566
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
ARCH --> S0529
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
| SPEC-0529 | active | [0529-f6-when-compound-machine-proof.md](active/0529-f6-when-compound-machine-proof.md) |
| SPEC-0530 | active | [0530-f6-declaration-recovery-machine-proof.md](active/0530-f6-declaration-recovery-machine-proof.md) |
| SPEC-0531 | active | [0531-f6-lexer-modes-machine-proof.md](active/0531-f6-lexer-modes-machine-proof.md) |
| SPEC-0532 | active | [0532-f6-lexer-numeric-words-machine-proof.md](active/0532-f6-lexer-numeric-words-machine-proof.md) |
| SPEC-0533 | active | [0533-f6-source-index-machine-proof.md](active/0533-f6-source-index-machine-proof.md) |
| SPEC-0534 | active | [0534-f6-formatting-machine-proof.md](active/0534-f6-formatting-machine-proof.md) |
| SPEC-0535 | active | [0535-f6-diagnostic-machine-proof.md](active/0535-f6-diagnostic-machine-proof.md) |
| SPEC-0536 | active | [0536-f6-name-resolution-machine-proof.md](active/0536-f6-name-resolution-machine-proof.md) |
| SPEC-0537 | active | [0537-f6-argument-mapping-machine-proof.md](active/0537-f6-argument-mapping-machine-proof.md) |
| SPEC-0538 | active | [0538-f6-literal-value-machine-proof.md](active/0538-f6-literal-value-machine-proof.md) |
| SPEC-0539 | active | [0539-f6-capture-rules-machine-proof.md](active/0539-f6-capture-rules-machine-proof.md) |
| SPEC-0540 | active | [0540-f6-integer-range-machine-proof.md](active/0540-f6-integer-range-machine-proof.md) |
| SPEC-0541 | active | [0541-f6-constant-value-machine-proof.md](active/0541-f6-constant-value-machine-proof.md) |
| SPEC-0542 | active | [0542-f6-place-overlap-machine-proof.md](active/0542-f6-place-overlap-machine-proof.md) |
| SPEC-0543 | active | [0543-f6-borrow-return-machine-proof.md](active/0543-f6-borrow-return-machine-proof.md) |
| SPEC-0544 | active | [0544-f6-loan-conflict-machine-proof.md](active/0544-f6-loan-conflict-machine-proof.md) |
| SPEC-0545 | active | [0545-f6-expression-use-machine-proof.md](active/0545-f6-expression-use-machine-proof.md) |
| SPEC-0546 | active | [0546-f6-source-authority-machine-proof.md](active/0546-f6-source-authority-machine-proof.md) |
| SPEC-0547 | active | [0547-f6-flow-effects-machine-proof.md](active/0547-f6-flow-effects-machine-proof.md) |
| SPEC-0548 | active | [0548-f6-nullable-when-machine-proof.md](active/0548-f6-nullable-when-machine-proof.md) |
| SPEC-0549 | active | [0549-f6-when-prefix-jumps-machine-proof.md](active/0549-f6-when-prefix-jumps-machine-proof.md) |
| SPEC-0550 | active | [0550-f6-result-source-machine-proof.md](active/0550-f6-result-source-machine-proof.md) |
| SPEC-0551 | active | [0551-f6-handoff-gate-machine-proof.md](active/0551-f6-handoff-gate-machine-proof.md) |
| SPEC-0552 | active | [0552-f6-constant-graph-machine-proof.md](active/0552-f6-constant-graph-machine-proof.md) |
| SPEC-0553 | active | [0553-f6-loop-no-carry-machine-proof.md](active/0553-f6-loop-no-carry-machine-proof.md) |
| SPEC-0554 | active | [0554-f6-borrow-last-use-machine-proof.md](active/0554-f6-borrow-last-use-machine-proof.md) |
| SPEC-0555 | active | [0555-f6-element-index-machine-proof.md](active/0555-f6-element-index-machine-proof.md) |
| SPEC-0556 | active | [0556-f6-extension-binding-machine-proof.md](active/0556-f6-extension-binding-machine-proof.md) |
| SPEC-0557 | active | [0557-f6-final-admission-machine-proof.md](active/0557-f6-final-admission-machine-proof.md) |
| SPEC-0558 | active | [0558-f6-display-completion-machine-proof.md](active/0558-f6-display-completion-machine-proof.md) |
| SPEC-0559 | active | [0559-f6-range-type-uses-machine-proof.md](active/0559-f6-range-type-uses-machine-proof.md) |
| SPEC-0560 | active | [0560-f6-unit-recovery-machine-proof.md](active/0560-f6-unit-recovery-machine-proof.md) |
| SPEC-0561 | active | [0561-f6-canonical-table-machine-proof.md](active/0561-f6-canonical-table-machine-proof.md) |
| SPEC-0562 | active | [0562-f6-cleanup-condition-machine-proof.md](active/0562-f6-cleanup-condition-machine-proof.md) |
| SPEC-0563 | active | [0563-f6-callable-provenance-machine-proof.md](active/0563-f6-callable-provenance-machine-proof.md) |
| SPEC-0564 | active | [0564-f6-constant-evaluation-machine-proof.md](active/0564-f6-constant-evaluation-machine-proof.md) |
| SPEC-0565 | active | [0565-f6-map-iteration-machine-proof.md](active/0565-f6-map-iteration-machine-proof.md) |
| SPEC-0566 | active | [0566-f6-declaration-index-machine-proof.md](active/0566-f6-declaration-index-machine-proof.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（496 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |
