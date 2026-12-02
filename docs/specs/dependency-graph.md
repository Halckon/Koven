# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 534 份"))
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
  S0568["S0568<br/>F6 第六十六片 lang-lsp/semantic_tokens 增量 Delta 编码、差异窗口缩放与符号分类双轨证明"]
  S0569["S0569<br/>F6 第六十七片 lang-lsp/rename 偏移平移短路、编辑区间非重叠与切片边界双轨证明"]
  S0570["S0570<br/>Result 丢弃诊断"]
  S0571["S0571<br/>F6 第六十九片 lang-lsp/signature_help 反向定界符扫描、未闭合括号恢复计数与调用前缀判定双轨证明"]
  S0572["S0572<br/>F6 第七十片 lang-lsp/workspace_manifest 十六进制解码、TOML 注释裁剪与 URI 字节分类双轨证明"]
  S0573["S0573<br/>F6 第七十一片 lang-lsp/source_set ADR-0021 头部元数据优先级、路径段校验与逻辑路径结构守卫双轨证明"]
  S0574["S0574<br/>F6 第七十二片 lang-lsp/symbols 声明命名空间去重、外层成员 Span 偏序与符号种类双射双轨证明"]
  S0575["S0575<br/>F6 第七十三片 lang-lsp/scope_query 表达式最佳候选严格偏序、边界守卫与尖括号反向步进双轨证明"]
  S0576["S0576<br/>F6 第七十四片 lang-lsp/code_actions 区间重叠代数、头部导入插入偏移与未使用导入整行删除边界双轨证明"]
  S0577["S0577<br/>F6 第六十五片 lang-lsp/position_adapter 行边界扫描、UTF-16 列步进与变更范围双轨证明"]
  S0578["S0578<br/>F6 第六十八片 lang-lsp/diagnostic_adapter 严重度双射、源码片段准入与关联标签路由双轨证明"]
  S0583["S0583<br/>F6 轨道 C 首片 lang-cli-kernel/cli_args 零 LLVM 子 Crate 拆分与全局选项/退出码双轨证明"]
  S0584["S0584<br/>F6 lang-cli-kernel/diagnostic_escape 源码名单行转义长度上下界与严重度标签双轨证明"]
  S0585["S0585<br/>F6 lang-cli-kernel/run_control 取消信号位编码、SIGKILL 升级与 PGID 保护回收门禁双轨证明"]
  S0586["S0586<br/>F6 lang-cli-kernel/project_manifest 项目名字符集、Windows 盘符前缀与源码根校验双轨证明"]
  S0587["S0587<br/>F6 lang-cli-kernel/format_args 格式化子命令参数分类与 --check/输出退出码决策双轨证明"]
  S0588["S0588<br/>F6 lang-cli-kernel/check_args 检查子命令参数分类与退出码双射双轨证明"]
  S0589["S0589<br/>F6 lang-cli-kernel/native_args 单文件子进程退出码映射与清理状态守卫双轨证明"]
  S0590["S0590<br/>F6 lang-cli-kernel/project_args 项目构建/运行固定参数分类与清理状态守卫双轨证明"]
  S0591["S0591<br/>F6 lang-cli-kernel/doc_and_source_set 文档导出与 source-set 参数分类及 ADR-0021 路径守卫双轨证明"]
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
S0568 --> S0569
S0569 --> S0578
S0571 --> S0572
S0572 --> S0573
S0573 --> S0574
S0574 --> S0575
S0575 --> S0576
S0577 --> S0568
S0578 --> S0571
S0583 --> S0584
S0584 --> S0585
S0585 --> S0586
S0586 --> S0587
S0587 --> S0588
S0588 --> S0589
S0589 --> S0590
S0590 --> S0591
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
ARCH --> S0577
ARCH --> S0583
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
| SPEC-0568 | active | [0568-f6-lsp-semantic-tokens-machine-proof.md](active/0568-f6-lsp-semantic-tokens-machine-proof.md) |
| SPEC-0569 | active | [0569-f6-lsp-rename-machine-proof.md](active/0569-f6-lsp-rename-machine-proof.md) |
| SPEC-0570 | active | [0570-result-must-use.md](active/0570-result-must-use.md) |
| SPEC-0571 | active | [0571-f6-lsp-signature-help-machine-proof.md](active/0571-f6-lsp-signature-help-machine-proof.md) |
| SPEC-0572 | active | [0572-f6-lsp-workspace-manifest-machine-proof.md](active/0572-f6-lsp-workspace-manifest-machine-proof.md) |
| SPEC-0573 | active | [0573-f6-lsp-source-set-machine-proof.md](active/0573-f6-lsp-source-set-machine-proof.md) |
| SPEC-0574 | active | [0574-f6-lsp-symbols-machine-proof.md](active/0574-f6-lsp-symbols-machine-proof.md) |
| SPEC-0575 | active | [0575-f6-lsp-scope-query-machine-proof.md](active/0575-f6-lsp-scope-query-machine-proof.md) |
| SPEC-0576 | active | [0576-f6-lsp-code-actions-machine-proof.md](active/0576-f6-lsp-code-actions-machine-proof.md) |
| SPEC-0577 | active | [0577-f6-lsp-position-adapter-machine-proof.md](active/0577-f6-lsp-position-adapter-machine-proof.md) |
| SPEC-0578 | active | [0578-f6-lsp-diagnostic-adapter-machine-proof.md](active/0578-f6-lsp-diagnostic-adapter-machine-proof.md) |
| SPEC-0583 | active | [0583-f6-cli-args-machine-proof.md](active/0583-f6-cli-args-machine-proof.md) |
| SPEC-0584 | active | [0584-f6-cli-diagnostic-escape-machine-proof.md](active/0584-f6-cli-diagnostic-escape-machine-proof.md) |
| SPEC-0585 | active | [0585-f6-cli-run-control-machine-proof.md](active/0585-f6-cli-run-control-machine-proof.md) |
| SPEC-0586 | active | [0586-f6-cli-project-manifest-machine-proof.md](active/0586-f6-cli-project-manifest-machine-proof.md) |
| SPEC-0587 | active | [0587-f6-cli-format-args-machine-proof.md](active/0587-f6-cli-format-args-machine-proof.md) |
| SPEC-0588 | active | [0588-f6-cli-check-args-machine-proof.md](active/0588-f6-cli-check-args-machine-proof.md) |
| SPEC-0589 | active | [0589-f6-cli-native-args-machine-proof.md](active/0589-f6-cli-native-args-machine-proof.md) |
| SPEC-0590 | active | [0590-f6-cli-project-args-machine-proof.md](active/0590-f6-cli-project-args-machine-proof.md) |
| SPEC-0591 | active | [0591-f6-cli-doc-source-set-machine-proof.md](active/0591-f6-cli-doc-source-set-machine-proof.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（534 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |
