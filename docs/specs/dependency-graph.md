# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 550 份"))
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
  S0589["S0589<br/>F6 lang-cli-kernel/native_args 单文件子进程退出码映射与清理状态守卫双轨证明"]
  S0590["S0590<br/>F6 lang-cli-kernel/project_args 项目构建/运行固定参数分类与清理状态守卫双轨证明"]
  S0591["S0591<br/>F6 lang-cli-kernel/doc_and_source_set 文档导出与 source-set 参数分类及 ADR-0021 路径守卫双轨证明"]
  S0592["S0592<br/>F6 lang-lsp/definition 半开/右边界匹配互斥、重命名基数门禁与引用声明过滤双轨证明"]
  S0593["S0593<br/>F6 lang-lsp/navigation_extras 折叠尾行裁剪、连续行注释归并与最内层表达式偏序双轨证明"]
  S0594["S0594<br/>F6 lang-lsp/ide_features 范围包含端点、类型格式化深度截断与声明头扫描状态机双轨证明"]
  S0595["S0595<br/>F6 lang-lsp/completion Snippet 插入决策、成员与顶层可见性门禁及补全种类映射双轨证明"]
  S0596["S0596<br/>F6 lang-lsp/unit_session Overlay 生命周期门禁与已关闭文档磁盘新鲜度路由双轨证明"]
  S0597["S0597<br/>F6 lang-lsp/server 同步模式能力、全量变更守卫、单元通知路由与定义响应形态双轨证明"]
  S0598["S0598<br/>F6 lang-cli-kernel/root_overlap 源码根逻辑祖先严格长度递增、反自反与对称重叠双轨证明"]
  S0599["S0599<br/>F6 lang-cli-kernel/bootstrap_paths 单文件三路路径互斥与产物预检优先级双轨证明"]
  S0600["S0600<br/>F6 lang-cli-kernel/standard_root 标准源根名称避让鸽巢上界与首个空闲后缀选择双轨证明"]
  S0601["S0601<br/>F6 lang-cli-kernel/build_plan_args 单文件构建/运行参数分类与项目委派优先级双轨证明"]
  S0602["S0602<br/>F6 lang-cli-kernel/linker_outcome 链接器取消优先与退出结果判定双轨证明"]
  S0603["S0603<br/>F6 lang-cli-kernel/artifact_staging 私有 staging 归属校验与防误删清理决策双轨证明"]
  S0604["S0604<br/>F6 lang-cli-kernel/unit_entry_selection 单文件与项目编译单元入口选择多阶段优先级双轨证明"]
  S0605["S0605<br/>F6 lang-cli-kernel/experimental_d10_args 实验对象命令参数分类、输出路径守卫与退出码双轨证明"]
  S0606["S0606<br/>F6 lang-cli-kernel/project_path_guard 项目输出路径重叠/重入保护与双文件用户对判定双轨证明"]
  S0607["S0607<br/>F6 lang-cli-kernel/discovery_entry_filter 项目源码发现目录项路由与根约束守卫双轨证明"]
  S0608["S0608<br/>F6 lang-cli-kernel/machine_diagnostic_schema ADR-0014 机器诊断版本与标签双射双轨证明"]
  S0609["S0609<br/>F6 lang-cli-kernel/unit_intake_gate 编译单元密封资源细化准入与 Display 补全门禁双轨证明"]
  S0610["S0610<br/>F6 lang-cli-kernel/subcommand_dispatch CLI 顶层子命令路由与实验特性门禁双轨证明"]
  S0611["S0611<br/>F6 lang-cli-kernel/experimental_d10_split 双源码对象拆分命令参数分类与源路径去重双轨证明"]
  S0612["S0612<br/>F6 lang-cli-kernel/resource_intake_policy 跨文件资源细化准入对称性与单调用方约束双轨证明"]
  S0613["S0613<br/>F6 lang-cli-kernel/manifest_header 项目清单元数据版本与源码根非空优先级校验双轨证明"]
  S0614["S0614<br/>F6 lang-cli-kernel/doc_param_mode 文档 API 参数传递模式标签双射与 Schema 版本双轨证明"]
  S0615["S0615<br/>F6 lang-cli-kernel/stderr_newline_join 标准错误换行拼接判定与长度边界双轨证明"]
  S0616["S0616<br/>F6 lang-cli-kernel/signal_exit_status POSIX 信号取消退出码映射与单射性双轨证明"]
  S0617["S0617<br/>F6 lang-cli-kernel/source_root_segment_guard 源码根路径段元数据校验优先级双轨证明"]
  S0618["S0618<br/>F6 lang-cli-kernel/temp_dir_retry 运行临时目录有界碰撞重试状态机双轨证明"]
  S0619["S0619<br/>F6 lang-cli-kernel/output_preflight 项目构建输出路径预检优先级双轨证明"]
  S0620["S0620<br/>F6 lang-cli-kernel/linker_driver_args 宿主原生链接驱动路径与 -lm 标志选择双轨证明"]
  S0621["S0621<br/>F6 lang-cli-kernel/standard_register_retry 标准源码重名避让鸽笼界与有界重试双轨证明"]
  S0622["S0622<br/>F6 lang-cli-kernel/debug_bundle_guard macOS .dSYM 调试包条目校验与后缀长度双轨证明"]
  S0623["S0623<br/>F6 lang-cli-kernel/parent_dir_fallback 空父路径回退当前目录 . 与幂等长度双轨证明"]
  S0624["S0624<br/>F6 lang-cli-kernel/stage_reserve_retry 私有构建暂存目录有界碰撞重试状态机双轨证明"]
  S0625["S0625<br/>F6 lang-cli-kernel/native_single_build_args 单文件 kovenc build 参数形态分类双轨证明"]
  S0626["S0626<br/>F6 lang-cli-kernel/native_single_run_args 单文件 kovenc run 参数形态分类双轨证明"]
  S0627["S0627<br/>F6 lang-cli-kernel/build_cleanup_exit_status 构建暂存清理失败状态码升级双轨证明"]
  S0628["S0628<br/>F6 lang-cli-kernel/d10_output_locator 实验 D10 对象输出路径初始预检与规范化定位双轨证明"]
  S0629["S0629<br/>F6 lang-cli-kernel/project_ko_output_guard 项目 .ko 输出重入源码发现守卫双轨证明"]
  S0630["S0630<br/>F6 lang-cli-kernel/physical_root_overlap 项目物理源码根对称前缀重叠判定双轨证明"]
  S0631["S0631<br/>F6 lang-cli-kernel/selector_segments_guard 项目入口选择器点分段非空与全合法校验双轨证明"]
  S0632["S0632<br/>F6 lang-cli-kernel/package_component_match 单文件包段路径组件匹配与逻辑段计数双轨证明"]
  S0633["S0633<br/>F6 lang-cli-kernel/d10_admission_failure 实验 D10 所有权准入失败诊断与延迟分流双轨证明"]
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
S0589 --> S0590
S0590 --> S0591
S0591 --> S0598
S0592 --> S0593
S0593 --> S0594
S0594 --> S0595
S0595 --> S0596
S0596 --> S0597
S0598 --> S0599
S0599 --> S0600
S0600 --> S0601
S0601 --> S0602
S0602 --> S0603
S0603 --> S0604
S0604 --> S0605
S0605 --> S0606
S0606 --> S0607
S0607 --> S0608
S0608 --> S0609
S0609 --> S0610
S0610 --> S0611
S0611 --> S0612
S0612 --> S0613
S0613 --> S0614
S0614 --> S0615
S0615 --> S0616
S0616 --> S0617
S0617 --> S0618
S0618 --> S0619
S0619 --> S0620
S0620 --> S0621
S0621 --> S0622
S0622 --> S0623
S0623 --> S0624
S0624 --> S0625
S0625 --> S0626
S0626 --> S0627
S0627 --> S0628
S0628 --> S0629
S0629 --> S0630
S0630 --> S0631
S0631 --> S0632
S0632 --> S0633
S0633 --> S0634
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
ARCH --> S0589
ARCH --> S0592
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
| SPEC-0589 | active | [0589-f6-cli-native-args-machine-proof.md](active/0589-f6-cli-native-args-machine-proof.md) |
| SPEC-0590 | active | [0590-f6-cli-project-args-machine-proof.md](active/0590-f6-cli-project-args-machine-proof.md) |
| SPEC-0591 | active | [0591-f6-cli-doc-source-set-machine-proof.md](active/0591-f6-cli-doc-source-set-machine-proof.md) |
| SPEC-0592 | active | [0592-f6-lsp-definition-machine-proof.md](active/0592-f6-lsp-definition-machine-proof.md) |
| SPEC-0593 | active | [0593-f6-lsp-navigation-extras-machine-proof.md](active/0593-f6-lsp-navigation-extras-machine-proof.md) |
| SPEC-0594 | active | [0594-f6-lsp-ide-features-machine-proof.md](active/0594-f6-lsp-ide-features-machine-proof.md) |
| SPEC-0595 | active | [0595-f6-lsp-completion-machine-proof.md](active/0595-f6-lsp-completion-machine-proof.md) |
| SPEC-0596 | active | [0596-f6-lsp-unit-session-machine-proof.md](active/0596-f6-lsp-unit-session-machine-proof.md) |
| SPEC-0597 | active | [0597-f6-lsp-server-machine-proof.md](active/0597-f6-lsp-server-machine-proof.md) |
| SPEC-0598 | active | [0598-f6-cli-root-overlap-machine-proof.md](active/0598-f6-cli-root-overlap-machine-proof.md) |
| SPEC-0599 | active | [0599-f6-cli-bootstrap-paths-machine-proof.md](active/0599-f6-cli-bootstrap-paths-machine-proof.md) |
| SPEC-0600 | active | [0600-f6-cli-standard-root-machine-proof.md](active/0600-f6-cli-standard-root-machine-proof.md) |
| SPEC-0601 | active | [0601-f6-cli-build-plan-args-machine-proof.md](active/0601-f6-cli-build-plan-args-machine-proof.md) |
| SPEC-0602 | active | [0602-f6-cli-linker-outcome-machine-proof.md](active/0602-f6-cli-linker-outcome-machine-proof.md) |
| SPEC-0603 | active | [0603-f6-cli-artifact-staging-machine-proof.md](active/0603-f6-cli-artifact-staging-machine-proof.md) |
| SPEC-0604 | active | [0604-f6-cli-unit-entry-selection-machine-proof.md](active/0604-f6-cli-unit-entry-selection-machine-proof.md) |
| SPEC-0605 | active | [0605-f6-cli-experimental-d10-machine-proof.md](active/0605-f6-cli-experimental-d10-machine-proof.md) |
| SPEC-0606 | active | [0606-f6-cli-project-path-guard-machine-proof.md](active/0606-f6-cli-project-path-guard-machine-proof.md) |
| SPEC-0607 | active | [0607-f6-cli-discovery-filter-machine-proof.md](active/0607-f6-cli-discovery-filter-machine-proof.md) |
| SPEC-0608 | active | [0608-f6-cli-machine-diag-machine-proof.md](active/0608-f6-cli-machine-diag-machine-proof.md) |
| SPEC-0609 | active | [0609-f6-cli-unit-intake-gate-machine-proof.md](active/0609-f6-cli-unit-intake-gate-machine-proof.md) |
| SPEC-0610 | active | [0610-f6-cli-subcommand-dispatch-machine-proof.md](active/0610-f6-cli-subcommand-dispatch-machine-proof.md) |
| SPEC-0611 | active | [0611-f6-cli-experimental-d10-split-machine-proof.md](active/0611-f6-cli-experimental-d10-split-machine-proof.md) |
| SPEC-0612 | active | [0612-f6-cli-resource-intake-machine-proof.md](active/0612-f6-cli-resource-intake-machine-proof.md) |
| SPEC-0613 | active | [0613-f6-cli-manifest-header-machine-proof.md](active/0613-f6-cli-manifest-header-machine-proof.md) |
| SPEC-0614 | active | [0614-f6-cli-doc-param-mode-machine-proof.md](active/0614-f6-cli-doc-param-mode-machine-proof.md) |
| SPEC-0615 | active | [0615-f6-cli-stderr-join-machine-proof.md](active/0615-f6-cli-stderr-join-machine-proof.md) |
| SPEC-0616 | active | [0616-f6-cli-signal-exit-status-machine-proof.md](active/0616-f6-cli-signal-exit-status-machine-proof.md) |
| SPEC-0617 | active | [0617-f6-cli-root-segment-guard-machine-proof.md](active/0617-f6-cli-root-segment-guard-machine-proof.md) |
| SPEC-0618 | active | [0618-f6-cli-temp-dir-retry-machine-proof.md](active/0618-f6-cli-temp-dir-retry-machine-proof.md) |
| SPEC-0619 | active | [0619-f6-cli-output-preflight-machine-proof.md](active/0619-f6-cli-output-preflight-machine-proof.md) |
| SPEC-0620 | active | [0620-f6-cli-linker-driver-args-machine-proof.md](active/0620-f6-cli-linker-driver-args-machine-proof.md) |
| SPEC-0621 | active | [0621-f6-cli-standard-register-retry-machine-proof.md](active/0621-f6-cli-standard-register-retry-machine-proof.md) |
| SPEC-0622 | active | [0622-f6-cli-debug-bundle-machine-proof.md](active/0622-f6-cli-debug-bundle-machine-proof.md) |
| SPEC-0623 | active | [0623-f6-cli-parent-dir-fallback-machine-proof.md](active/0623-f6-cli-parent-dir-fallback-machine-proof.md) |
| SPEC-0624 | active | [0624-f6-cli-stage-reserve-retry-machine-proof.md](active/0624-f6-cli-stage-reserve-retry-machine-proof.md) |
| SPEC-0625 | active | [0625-f6-cli-native-build-args-machine-proof.md](active/0625-f6-cli-native-build-args-machine-proof.md) |
| SPEC-0626 | active | [0626-f6-cli-native-run-args-machine-proof.md](active/0626-f6-cli-native-run-args-machine-proof.md) |
| SPEC-0627 | active | [0627-f6-cli-build-cleanup-status-machine-proof.md](active/0627-f6-cli-build-cleanup-status-machine-proof.md) |
| SPEC-0628 | active | [0628-f6-cli-d10-output-locator-machine-proof.md](active/0628-f6-cli-d10-output-locator-machine-proof.md) |
| SPEC-0629 | active | [0629-f6-cli-project-ko-guard-machine-proof.md](active/0629-f6-cli-project-ko-guard-machine-proof.md) |
| SPEC-0630 | active | [0630-f6-cli-physical-root-overlap-machine-proof.md](active/0630-f6-cli-physical-root-overlap-machine-proof.md) |
| SPEC-0631 | active | [0631-f6-cli-selector-guard-machine-proof.md](active/0631-f6-cli-selector-guard-machine-proof.md) |
| SPEC-0632 | active | [0632-f6-cli-package-component-machine-proof.md](active/0632-f6-cli-package-component-machine-proof.md) |
| SPEC-0633 | active | [0633-f6-cli-d10-admission-failure-machine-proof.md](active/0633-f6-cli-d10-admission-failure-machine-proof.md) |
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
| 已完成 Spec（550 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |
