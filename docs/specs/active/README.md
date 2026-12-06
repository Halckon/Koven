# Active Specs

> **性质**：当前变更索引 · **状态**：current · **读取时机**：查找已批准或实施中的 Goal 时 · **唯一真源**：本目录 Spec

[0570 Result 丢弃诊断](0570-result-must-use.md)为 in-progress。

[0464 Native 接口/委托与接收者测试领域](../../archive/specs/0464-native-interface-and-receiver-test-domains.md)与[0463 Ownership operation/lowering 领域](../../archive/specs/0463-ownership-operation-and-lowering-domains.md)成组本地提交、统一验证后集中push同PR #433，不改断言或准入；adapter 的单体分发函数不在本批机械搬迁范围。
[SPEC-0567 v1 双宿主验收证据首片](0567-v1-release-evidence.md)在实施。

当前72份 active：[0648 F6 `lang-codegen-kernel/inout_alias_disjointness` `inout` 独占借用不相交性与写回激活门禁双轨证明](0648-f6-codegen-inout-alias-disjointness-machine-proof.md)、[0647 F6 `lang-codegen-kernel/map_container_admission` Map 值存储、可空 Map 互斥与 NullableHandle 准入双轨证明](0647-f6-codegen-map-container-admission-machine-proof.md)、[0646 F6 `lang-codegen-kernel/decimal_buffer_bound` LLVM 十进制格式化缓冲区上界与位数计数双轨证明](0646-f6-codegen-decimal-buffer-bound-machine-proof.md)、[0645 F6 `lang-codegen-kernel/closure_capture_slots` 具体闭包捕获与环境聚合槽位匹配双轨证明](0645-f6-codegen-closure-capture-slots-machine-proof.md)、[0644 F6 `lang-codegen-kernel/named_type_identity` 命名 SSA 类型身份与索引一致性双轨证明](0644-f6-codegen-named-type-identity-machine-proof.md)、[0643 F6 `lang-codegen-kernel/callable_view_admission` `CallableView` 参数、返回与存储槽位准入双轨证明](0643-f6-codegen-callable-view-admission-machine-proof.md)、[0642 F6 `lang-codegen-kernel/deinit_signature_gate` `deinit` 析构签名与入口参数门禁双轨证明](0642-f6-codegen-deinit-signature-gate-machine-proof.md)、[0641 F6 `lang-codegen-kernel/e2_occurrence_bounds` E2 双源出现基数与键映射双射双轨证明](0641-f6-codegen-e2-occurrence-bounds-machine-proof.md)、[0640 F6 `lang-codegen-kernel/tagged_union_storage` Tagged Union 底层存储单元计数双轨证明](0640-f6-codegen-tagged-union-storage-machine-proof.md)、[0639 F6 `lang-codegen-kernel/llvm_int_width` LLVM 后端整数位宽分类双射双轨证明](0639-f6-codegen-llvm-int-width-machine-proof.md)、[0638 F6 `lang-codegen-kernel/ssa_verify_type_rules` SSA 类型校验位宽、签名返回与 Map 键门禁双轨证明](0638-f6-codegen-verify-type-rules-machine-proof.md)、[0637 F6 `lang-codegen-kernel/target_layout_align` 目标布局对齐、无符号位宽上限与字段累加双轨证明](0637-f6-codegen-layout-align-machine-proof.md)、[0636 F6 `lang-codegen-kernel/call_abi_arity` 调用 ABI 结果位次与借用槽边界双轨证明](0636-f6-codegen-call-abi-machine-proof.md)、[0635 F6 `lang-codegen-kernel/ssa_type_ownership` 聚合类型所有权格合并律双轨证明](0635-f6-codegen-type-ownership-machine-proof.md)、[0634 F6 `lang-codegen-kernel/inline_nullable_niche` 内联空指针优化与整数范围类型端点双轨证明](0634-f6-codegen-inline-nullable-machine-proof.md)、[0633 F6 `lang-cli-kernel/d10_admission_failure` 实验 D10 所有权准入失败诊断与延迟分流双轨证明](0633-f6-cli-d10-admission-failure-machine-proof.md)、[0632 F6 `lang-cli-kernel/package_component_match` 单文件包段路径组件匹配与逻辑段计数双轨证明](0632-f6-cli-package-component-machine-proof.md)、[0631 F6 `lang-cli-kernel/selector_segments_guard` 项目入口选择器点分段非空与全合法校验双轨证明](0631-f6-cli-selector-guard-machine-proof.md)、[0630 F6 `lang-cli-kernel/physical_root_overlap` 项目物理源码根对称前缀重叠判定双轨证明](0630-f6-cli-physical-root-overlap-machine-proof.md)、[0629 F6 `lang-cli-kernel/project_ko_output_guard` 项目 `.ko` 输出重入源码发现守卫双轨证明](0629-f6-cli-project-ko-guard-machine-proof.md)、[0628 F6 `lang-cli-kernel/d10_output_locator` 实验 D10 对象输出路径初始预检与规范化定位双轨证明](0628-f6-cli-d10-output-locator-machine-proof.md)、[0627 F6 `lang-cli-kernel/build_cleanup_exit_status` 构建暂存清理失败状态码升级双轨证明](0627-f6-cli-build-cleanup-status-machine-proof.md)、[0626 F6 `lang-cli-kernel/native_single_run_args` 单文件 `kovenc run` 参数形态分类双轨证明](0626-f6-cli-native-run-args-machine-proof.md)、[0625 F6 `lang-cli-kernel/native_single_build_args` 单文件 `kovenc build` 参数形态分类双轨证明](0625-f6-cli-native-build-args-machine-proof.md)、[0624 F6 `lang-cli-kernel/stage_reserve_retry` 私有构建暂存目录有界碰撞重试状态机双轨证明](0624-f6-cli-stage-reserve-retry-machine-proof.md)、[0623 F6 `lang-cli-kernel/parent_dir_fallback` 空父路径回退当前目录 `.` 与幂等长度双轨证明](0623-f6-cli-parent-dir-fallback-machine-proof.md)、[0622 F6 `lang-cli-kernel/debug_bundle_guard` macOS `.dSYM` 调试包条目校验与后缀长度双轨证明](0622-f6-cli-debug-bundle-machine-proof.md)、[0621 F6 `lang-cli-kernel/standard_register_retry` 标准源码重名避让鸽笼界与有界重试双轨证明](0621-f6-cli-standard-register-retry-machine-proof.md)、[0620 F6 `lang-cli-kernel/linker_driver_args` 宿主原生链接驱动路径与 `-lm` 标志选择双轨证明](0620-f6-cli-linker-driver-args-machine-proof.md)、[0619 F6 `lang-cli-kernel/output_preflight` 项目构建输出路径预检优先级双轨证明](0619-f6-cli-output-preflight-machine-proof.md)、[0618 F6 `lang-cli-kernel/temp_dir_retry` 运行临时目录有界碰撞重试状态机双轨证明](0618-f6-cli-temp-dir-retry-machine-proof.md)、[0617 F6 `lang-cli-kernel/source_root_segment_guard` 源码根路径段元数据校验优先级双轨证明](0617-f6-cli-root-segment-guard-machine-proof.md)、[0616 F6 `lang-cli-kernel/signal_exit_status` POSIX 信号取消退出码映射与单射性双轨证明](0616-f6-cli-signal-exit-status-machine-proof.md)、[0615 F6 `lang-cli-kernel/stderr_newline_join` 标准错误换行拼接判定与长度边界双轨证明](0615-f6-cli-stderr-join-machine-proof.md)、[0614 F6 `lang-cli-kernel/doc_param_mode` 文档 API 参数传递模式标签双射与 Schema 版本双轨证明](0614-f6-cli-doc-param-mode-machine-proof.md)、[0613 F6 `lang-cli-kernel/manifest_header` 项目清单元数据版本与源码根非空优先级校验双轨证明](0613-f6-cli-manifest-header-machine-proof.md)、[0612 F6 `lang-cli-kernel/resource_intake_policy` 跨文件资源细化准入对称性与单调用方约束双轨证明](0612-f6-cli-resource-intake-machine-proof.md)、[0611 F6 `lang-cli-kernel/experimental_d10_split` 双源码对象拆分命令参数分类与源路径去重双轨证明](0611-f6-cli-experimental-d10-split-machine-proof.md)、[0610 F6 `lang-cli-kernel/subcommand_dispatch` CLI 顶层子命令路由与实验特性门禁双轨证明](0610-f6-cli-subcommand-dispatch-machine-proof.md)、[0609 F6 `lang-cli-kernel/unit_intake_gate` 编译单元密封资源细化准入与 Display 补全门禁双轨证明](0609-f6-cli-unit-intake-gate-machine-proof.md)、[0608 F6 `lang-cli-kernel/machine_diagnostic_schema` ADR-0014 机器诊断版本与标签双射双轨证明](0608-f6-cli-machine-diag-machine-proof.md)、[0607 F6 `lang-cli-kernel/discovery_entry_filter` 项目源码发现目录项路由与根约束守卫双轨证明](0607-f6-cli-discovery-filter-machine-proof.md)、[0606 F6 `lang-cli-kernel/project_path_guard` 项目输出路径重叠/重入保护与双文件用户对判定双轨证明](0606-f6-cli-project-path-guard-machine-proof.md)、[0605 F6 `lang-cli-kernel/experimental_d10_args` 实验对象命令参数分类、输出路径守卫与退出码双轨证明](0605-f6-cli-experimental-d10-machine-proof.md)、[0604 F6 `lang-cli-kernel/unit_entry_selection` 单文件与项目编译单元入口选择多阶段优先级双轨证明](0604-f6-cli-unit-entry-selection-machine-proof.md)、[0603 F6 `lang-cli-kernel/artifact_staging` 私有 staging 归属校验与防误删清理决策双轨证明](0603-f6-cli-artifact-staging-machine-proof.md)、[0602 F6 `lang-cli-kernel/linker_outcome` 链接器取消优先与退出结果判定双轨证明](0602-f6-cli-linker-outcome-machine-proof.md)、[0601 F6 `lang-cli-kernel/build_plan_args` 单文件构建/运行参数分类与项目委派优先级双轨证明](0601-f6-cli-build-plan-args-machine-proof.md)、[0600 F6 `lang-cli-kernel/standard_root` 标准源根名称避让鸽巢上界与首个空闲后缀选择双轨证明](0600-f6-cli-standard-root-machine-proof.md)、[0599 F6 `lang-cli-kernel/bootstrap_paths` 单文件三路路径互斥与产物预检优先级双轨证明](0599-f6-cli-bootstrap-paths-machine-proof.md)、[0598 F6 `lang-cli-kernel/root_overlap` 源码根逻辑祖先严格长度递增、反自反与对称重叠双轨证明](0598-f6-cli-root-overlap-machine-proof.md)、[0597 F6 `lang-lsp/server` 同步模式能力、全量变更守卫、单元通知路由与定义响应形态双轨证明](0597-f6-lsp-server-machine-proof.md)、[0596 F6 `lang-lsp/unit_session` Overlay 生命周期门禁与已关闭文档磁盘新鲜度路由双轨证明](0596-f6-lsp-unit-session-machine-proof.md)、[0595 F6 `lang-lsp/completion` Snippet 插入决策、成员与顶层可见性门禁及补全种类映射双轨证明](0595-f6-lsp-completion-machine-proof.md)、[0594 F6 `lang-lsp/ide_features` 范围包含端点、类型格式化深度截断与声明头扫描状态机双轨证明](0594-f6-lsp-ide-features-machine-proof.md)、[0593 F6 `lang-lsp/navigation_extras` 折叠尾行裁剪、连续行注释归并与最内层表达式偏序双轨证明](0593-f6-lsp-navigation-extras-machine-proof.md)、[0592 F6 `lang-lsp/definition` 半开/右边界匹配互斥、重命名基数门禁与引用声明过滤双轨证明](0592-f6-lsp-definition-machine-proof.md)、[0591 F6 `lang-cli-kernel/doc_and_source_set` 文档导出与 source-set 参数分类及 ADR-0021 路径守卫双轨证明](0591-f6-cli-doc-source-set-machine-proof.md)、[0590 F6 `lang-cli-kernel/project_args` 项目构建/运行固定参数分类与清理状态守卫双轨证明](0590-f6-cli-project-args-machine-proof.md)、[0589 F6 `lang-cli-kernel/native_args` 单文件子进程退出码映射与清理状态守卫双轨证明](0589-f6-cli-native-args-machine-proof.md)、[0588 F6 `lang-cli-kernel/check_args` 检查子命令参数分类与退出码双射双轨证明](../../archive/specs/0588-f6-cli-check-args-machine-proof.md)、[0587 F6 `lang-cli-kernel/format_args` 格式化子命令参数分类与 `--check`/输出退出码决策双轨证明](../../archive/specs/0587-f6-cli-format-args-machine-proof.md)、[0586 F6 `lang-cli-kernel/project_manifest` 项目名字符集、Windows 盘符前缀与源码根校验双轨证明](../../archive/specs/0586-f6-cli-project-manifest-machine-proof.md)、[0585 F6 `lang-cli-kernel/run_control` 取消信号位编码、SIGKILL 升级与 PGID 保护回收门禁双轨证明](../../archive/specs/0585-f6-cli-run-control-machine-proof.md)、[0584 F6 `lang-cli-kernel/diagnostic_escape` 源码名单行转义长度上下界与严重度标签双轨证明](../../archive/specs/0584-f6-cli-diagnostic-escape-machine-proof.md)、[0583 F6 轨道 C 首片 `lang-cli-kernel/cli_args` 零 LLVM 子 Crate 拆分与全局选项/退出码双轨证明](../../archive/specs/0583-f6-cli-args-machine-proof.md)、[0576 F6 第七十四片 `lang-lsp/code_actions` 区间重叠代数、头部导入插入偏移与未使用导入整行删除边界双轨证明](../../archive/specs/0576-f6-lsp-code-actions-machine-proof.md)、[0575 F6 第七十三片 `lang-lsp/scope_query` 表达式最佳候选严格偏序、边界守卫与尖括号反向步进双轨证明](../../archive/specs/0575-f6-lsp-scope-query-machine-proof.md)、[0574 F6 第七十二片 `lang-lsp/symbols` 声明命名空间去重、外层成员 Span 偏序与符号种类双射双轨证明](../../archive/specs/0574-f6-lsp-symbols-machine-proof.md)、[0573 F6 第七十一片 `lang-lsp/source_set` ADR-0021 头部元数据优先级、路径段校验与逻辑路径结构守卫双轨证明](../../archive/specs/0573-f6-lsp-source-set-machine-proof.md)、[0572 F6 第七十片 `lang-lsp/workspace_manifest` 十六进制解码、TOML 注释裁剪与 URI 字节分类双轨证明](../../archive/specs/0572-f6-lsp-workspace-manifest-machine-proof.md)、[0571 F6 第六十九片 `lang-lsp/signature_help` 反向定界符扫描、未闭合括号恢复计数与调用前缀判定双轨证明](../../archive/specs/0571-f6-lsp-signature-help-machine-proof.md)、[0578 F6 第六十八片 `lang-lsp/diagnostic_adapter` 严重度双射、源码片段准入与关联标签路由双轨证明](../../archive/specs/0578-f6-lsp-diagnostic-adapter-machine-proof.md)、[0569 F6 第六十七片 `lang-lsp/rename` 偏移平移短路、编辑区间非重叠与切片边界双轨证明](../../archive/specs/0569-f6-lsp-rename-machine-proof.md)、[0568 F6 第六十六片 `lang-lsp/semantic_tokens` 增量 Delta 编码、差异窗口缩放与符号分类双轨证明](../../archive/specs/0568-f6-lsp-semantic-tokens-machine-proof.md)与[0577 F6 第六十五片 `lang-lsp/position_adapter` 行边界扫描、UTF-16 列步进与变更范围双轨证明](../../archive/specs/0577-f6-lsp-position-adapter-machine-proof.md)为 in-progress；[0528 DWARF `String` 调试类型与参数/局部变量信息](../../archive/specs/0528-dwarf-string-variables.md)已按 PR #505 双宿主 CI（run `46240049113`）验收归档；[0562](../../archive/specs/0562-f6-cleanup-condition-machine-proof.md)–[0566](../../archive/specs/0566-f6-declaration-index-machine-proof.md)（F6 第六十至六十四片，轨道 A 收尾，已按 PR #511 双平台 CI 与合并 `main@5d979638` 复验归档）及[0529](../../archive/specs/0529-f6-when-compound-machine-proof.md)–[0561](../../archive/specs/0561-f6-canonical-table-machine-proof.md)（F6 第二十七至五十九片，已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档，累计 64 片 / 390 定理 / 185 harness）；[0527 DWARF 函数参数与局部变量调试信息](../../archive/specs/0527-dwarf-local-variables-and-parameters.md)已按 PR #504 双宿主 CI 验收归档；[0526 F6 第二十六片 `boundary` 起始集层级、`NameContext` 停止一致性与修饰符/恢复映射双轨证明](../../archive/specs/0526-f6-boundary-machine-proof.md)、[0525 F6 第二十五片 `core` 递归守卫、逆向有效词法扫描与上下文传播双轨证明](../../archive/specs/0525-f6-core-machine-proof.md)、[0524 F6 第二十四片 `class` 分类器策略、成员上下文规则、名称/枚举边界与非法前缀双轨证明](../../archive/specs/0524-f6-class-machine-proof.md)、[0523 F6 第二十三片 `expression` 前缀运算符、`when` 条件分派、`return` 守卫、括号分组尾与字符串闭合双轨证明](../../archive/specs/0523-f6-expression-machine-proof.md)、[0522 F6 第二十二片 `operator` 非法相邻运算符、表达式/类型起始、毒化层级与中缀规则表双轨证明](../../archive/specs/0522-f6-operator-machine-proof.md)、[0521 F6 第二十一片 `declaration` 常量恢复、函数返回分派、参数模式前瞻与值参数守卫双轨证明](../../archive/specs/0521-f6-declaration-machine-proof.md)、[0520 F6 第二十片 `borrow_result` 与 `declaration_head` 借用返回、局部借用守卫与扩展接收者前瞻双轨证明](../../archive/specs/0520-f6-borrow-result-and-head-machine-proof.md)与[0519 F6 第十九片 `lambda` 块体循环分派、分号跳过、缺失闭合与 `const val` 守卫双轨证明](../../archive/specs/0519-f6-lambda-body-machine-proof.md)已随 PR #499 验收合入并归档（26 片 / 162 定理 / 71 harness）；[0518 F6 第十八片 `type_ref` 函数类型起始、扩展接收者点号停止、`proven_type_closer` 守卫与字符串毒化扫描双轨证明](../../archive/specs/0518-f6-type-ref-machine-proof.md)、[0517 F6 第十七片 `destructuring` 局部解构起始、绑定循环防重报状态机与边界初始化器守卫双轨证明](../../archive/specs/0517-f6-destructuring-machine-proof.md)、[0516 F6 第十六片 `file` 声明修饰符顺序状态机与文件头/顶层分隔符双轨证明](../../archive/specs/0516-f6-file-modifiers-machine-proof.md)与[0515 F6 第十五片 `postfix` 后缀起始、带类型调用延续、实参边界与 callee 尾逆向扫描双轨证明](../../archive/specs/0515-f6-postfix-boundary-machine-proof.md)已随 PR #496 验收合入并归档（18 片 / 121 定理 / 47 harness）；[0514 F6 第十四片 `block` 块语句分隔符、换行边界、显式 `block {` 与缺失块根扫描双轨证明](../../archive/specs/0514-f6-block-boundary-machine-proof.md)已随 PR #491 验收合入并归档（14 片 / 95 定理 / 35 harness）；[0513 F6 第十三片 `supertypes` 委托边界、`deinit` 后缀决策与 Lambda 尾扫描双轨证明](../../archive/specs/0513-f6-supertypes-boundary-machine-proof.md)已随 PR #490 验收合入并归档（13 片 / 88 定理 / 32 harness）；[0512 F6 第十二片 `WhenEntryBody` / `SelectorScanState` 换行新选择器与 `if`/`else` 平衡双轨证明](../../archive/specs/0512-f6-when-boundary-machine-proof.md)已随 PR #486 归档（合并树 12 片 / 82 定理 / 29 harness）；[0511 `lang-lsp` 显式工作区 manifest 加载与诊断源码片段上下文](0511-lsp-workspace-manifest-and-diagnostic-context.md)为 in-progress，本地单测/clippy/OpenIDEA 实测通过、待 PR CI 验收；[0510 F6 第十一片词法 owner 栈与构造双轨证明](../../archive/specs/0510-f6-lexical-owner-events-machine-proof.md)已按 PR #483 双轨 CI 验收归档；[0503 正式 CI 切换 D10 目录身份与 Scalar Owner 门禁为唯一产物锁多核执行器](../../archive/specs/0503-d10-and-scalar-multicore-ci-gate.md)已按 PR #476 正式双宿主 CI 验收归档；[0502 双宿主 `Targeted Tests` 统一启用有限调试符号（`debug=1`）与独立缓存前缀](../../archive/specs/0502-macos-limited-debug-ci.md)已按 PR #468 验收归档；[0501 收口 `editors/tree-sitter` 块与 Lambda 同行无分隔符语句漂移（TS-05 闭环）](../../archive/specs/0501-ts05-block-separator-closure.md)已随 PR #470 合入并归档；[0500 F6 第五片 Pratt 运算符优先级、结合律与非结合链检出双轨证明](../../archive/specs/0500-f6-pratt-precedence-machine-proof.md)、[0499 F6 第四片 `ElsePoisonTail` 缓存可靠与同行花括号保留双轨证明](../../archive/specs/0499-f6-adjacent-poison-machine-proof.md)、[0498 F6 第三片 `GroupOwners` 词法深度与 `terminal_owner_events` 栈平衡双轨证明](../../archive/specs/0498-f6-group-owners-machine-proof.md)与[0490 F6 首片 `angle_group_closers` 双轨机器证明（Lean 4 + Kani）与路径触发轻量 CI](../../archive/specs/0490-f6-angle-group-machine-proof.md)已按 PR #477 全量 F6 双轨 CI（10 片 / 64 定理 / 24 harness）验收归档；[0497 正式 CI `Targeted Tests` 按独立套件拆分为并行矩阵作业](../../archive/specs/0497-parallel-targeted-tests-ci.md)已按 PR #466 验收归档；[0496 正式 CI 切换 E2 Replay 与 E2 两源 Unit 为唯一产物锁多核执行器](../../archive/specs/0496-formal-e2-ci-gate-switch.md)已按 PR #465 验收归档；[0495 E2 两源 Unit CI 门禁的可撤回影子试点与双宿主 A/B 对账](../../archive/specs/0495-e2-two-source-ci-shadow-pilot.md)已按 PR #463 验收归档；[0494 F5 表面语法增量门禁脚本化校验与单测](../../archive/specs/0494-f5-syntax-gate-script.md)、[0493 F4b 完整文件 Tree-sitter 差分路径触发轻量 CI 接入](../../archive/specs/0493-f4b-tree-sitter-difftest-ci.md)、[0492 F6 第二片 `OrdinaryGroups` 栈计数不变量与 `GroupClosers::confirmed_closer` 水位单调性双轨证明](../../archive/specs/0492-f6-ordinary-groups-machine-proof.md)与[0491 Tree-sitter 剩余已知文法漂移收口（TS-01/TS-02/TS-04）](../../archive/specs/0491-tree-sitter-remaining-drift-closure.md)已按 PR #461 CI 验收归档；[0489 F2a 窄普通括号恢复原型评估与停止/反例契约见证](../../archive/specs/0489-f2a-paired-paren-recovery-prototype.md)、[0488 Tree-sitter 已知文法漂移收口（TS-03/TS-05/TS-07）](../../archive/specs/0488-tree-sitter-drift-closure.md)与[0487 F4c Formatter 往返全量 AST 投影差分扩展](../../archive/specs/0487-f4c-formatter-roundtrip-expansion.md)已随 PR #458 合入并归档；[0486 四入口统一观察适配器与恢复/边界契约矩阵（F0b）](../../archive/specs/0486-parser-observation-adapter.md)、[0485 F3c 18 级表达式运算符层级独立参考解析差分（F3c→F4a）](../../archive/specs/0485-f3c-expression-difftest.md)、[0484 F3e 声明、类族与完整文件独立参考解析差分（F3e→F4a）](../../archive/specs/0484-f3e-file-difftest.md)、[0482 独立参考词法机差分验证（F3b）](../../archive/specs/0482-lexer-reference-difftest.md)与[0481 Tree-sitter 与 Rust 完整文件差分测试首片（F4b）](../../archive/specs/0481-tree-sitter-difftest.md)已随 PR #456 / #457 合入并归档；[0480 新表面语法增量门禁接入提案与 Spec 模板（F5）](../../archive/specs/0480-surface-syntax-incremental-gate.md)已按 PR #477 F5 CI 验收归档；[0479 显式词法块 `block { ... }` 与带括号调用跨行尾 lambda 附着](../../archive/specs/0479-explicit-block-and-crossline-lambda.md)已验收归档；[0478 普通块表达式离线差分](../../archive/specs/0478-independent-block-difftest.md)与[0477 Parser 与 Formatter 往返差分首片](../../archive/specs/0477-parser-formatter-difftest.md)已随 PR #450 合入并经 PR #477 双宿主主 CI 复验归档；[0392 编译器分层复审与前端合同修复](0392-compiler-layered-review.md)为in-progress，R0–R5逐层验收，已确认问题不等于对应阶段已关闭；[0391 Codegen 测试诊断落盘与有界失败摘要](0391-codegen-test-diagnostics.md)、[0390 预置 Linux CI 工具链镜像](0390-prebuilt-ci-toolchain.md)、[0371 整数、区间与文本原语迁入细化层](../../archive/specs/0371-refine-integer-range-text.md)与[0370 lambda 体与局部 callable 迁入细化层](../../archive/specs/0370-refine-lambda-bodies.md)为in-progress；[0368 文本字节基础](0368-text-byte-foundation.md)为in-progress、合同已建立，生产实现待验；[0360 String when refinement 消费](0360-string-when-refinement.md)为in-progress、官方CI待验；[0357 String when Unit 清理事实](0357-string-when-ownership-facts.md)为in-progress，首核事实实现待CI验收；[0291](0291-readonly-map-construction.md)保持有界交付待项；[0333静态Map返回调用](0333-static-map-callers.md)为approved、未实施，原源与失败保留；[0341统一Unit管线](0341-shared-lowering-core.md)为in-progress，终态为单文件/project 共用 compilation-unit 检查和代码生成；规范启用、实现切换及通用 lowering 对账分别记账。[0455 owned pointer-like nullable when 迁入细化层](../../archive/specs/0455-refine-owned-nullable-when.md)已归档；[0389 具名函数引用、共享闭包捕获、可调用视图借用与顺序容器元素操作旧路径退役](../../archive/specs/0389-refine-known-function-shared-capture-container-element-retirement.md)已归档；[0382 Map 剩余单步操作、通用值类型与 Unit 根原语迁入细化层及旧路径退休](../../archive/specs/0382-refine-map-ops-and-primitive-retirement.md)已归档；[0356 E3 `when` 家族](../../archive/specs/0356-refine-when-family.md)三步完成并归档；[0358 E3 赋值与 `Inout`](../../archive/specs/0358-refine-assignment-inout.md)、[0359 E3 `Rc`](../../archive/specs/0359-refine-rc.md)与[0361 E3 泛型实例与 value class](../../archive/specs/0361-refine-generic-value-class.md)、[0362 E3 待交付实参](../../archive/specs/0362-refine-pending-arguments.md)、[0363 closure scope 逃逸](../../archive/specs/0363-closure-scope-escape.md)、[0364 E3 闭包家族](../../archive/specs/0364-refine-closures.md)、[0365 闭包返回来源事实](../../archive/specs/0365-closure-return-facts.md)已归档；0331有限验收已归档，最终PR交付状态见[近期交付](../README.md#近期交付)。

[0332 Rc nullable while 回归修复](../../archive/specs/0332-rc-nullable-while-regression.md)已由PR118正常合并为main `a2a7e4b6`，main CI另验；额外Rc边界由[v0.44后继](../drafts/v0.44/README.md)独立承接。

[0329整数 Range owned 值 for](../../archive/specs/0329-integer-range-iteration.md)
已按PR115实现CI双host37exact有界归档；归档head CI/main待验。

[0328整数 Range 普通值](../../archive/specs/0328-integer-range-values.md)
已按PR114实现CI双host36exact有界归档；归档head CI/main待验。
数值for已由0329有限归档；一般nullable及旧borrow全函数Binary边界仍由0328作者认领，见[v0.44后继](../drafts/v0.44/README.md)。

[0327显式checked整数转换](../../archive/specs/0327-checked-integer-conversions.md)
已按PR113实施CI双host30exact有界归档；归档head CI/main交付仍待。

[0326封闭分支类型合并](../../archive/specs/0326-closed-control-branch-join.md)
已按合B后联合CI双host39exact有界归档；归档head CI/main交付待验。

[0325简单变量赋值](../../archive/specs/0325-simple-variable-assignment-types.md)已按双host21exact与CI有界归档，
归档head CI通过并由PR111正常合入main `aa42bdc5`；main CI另行核验。

[0324用户诊断措辞](../../archive/specs/0324-final-admission-user-messages.md)已按整合head双宿主20精确目标与CI有限归档，归档head CI/main交付待核。

[0323 最终准入静态角色恢复](../../archive/specs/0323-final-admission-static-recovery.md)已按PR108实现head双宿主15精确目标与CI有限归档，已由PR108正常合入actual main `1409ff85`；main CI另行核验。

0321已按实现head双宿主CI有限归档，归档head CI及main交付待，见[近期交付](../README.md#近期交付)。

0322已按实现head有限验收归档并由PR106合入actual main `29657994`；main CI另行跟踪，见[近期交付](../README.md#近期交付)。

[0320 Enum case Borrow实参分类](../../archive/specs/0320-enum-case-borrow-categories.md)已按PR102实现head双宿主物理CI有界归档并合入actual main `7c348e70`；[main CI](https://github.com/Halckon/Koven/actions/runs/38656839732)另行跟踪。

[0319 最终类型消费准入](../../archive/specs/0319-final-type-admission-diagnostics.md)已按PR101实现head双宿主物理CI有界归档；归档head CI已通过、PR101已合入main，[main CI](https://github.com/Halckon/Koven/actions/runs/38592817579/attempts/1)已成功（15实际成功、1 PR-only证据job跳过），当前交付见[近期交付](../README.md#近期交付)。

0316–0318已按各自有界合同归档并合入main；当前交付与CI状态见[近期交付](../README.md#近期交付)。

0308–0318及0307的当前归档、PR合并与main CI状态统一见[近期交付](../README.md#近期交付)；
本页不再维护重复的待验清单。原验收、失败与非目标仍保留在各历史Spec中。
本轮有限三片完成清单、联合证据范围与延期去向见[本轮 M2B 实用化收尾](../README.md#本轮-m2b-实用化收尾)。

[0306 混合 Value 参数的唯一来源借用返回](../../archive/specs/0306-mixed-value-borrow-result.md)已按PR84修复后完整物理CI及双宿主各15项正常/10项verifier测试有界归档；首失败保留，已由[PR84](https://github.com/Halckon/Koven/pull/84)合为actual-main `967bf98e`，其[main CI](https://github.com/Halckon/Koven/actions/runs/38368833991)成功；普通同步Borrow实参由0307关闭，其他M2B后继继续开放。

[0305 多Borrow参数的唯一来源直接返回](../../archive/specs/0305-multi-parameter-borrow-result.md)已按PR83首次物理CI及双宿主34项普通测试有界归档；最终归档head复用已验收并由[PR83](https://github.com/Halckon/Koven/pull/83)合入main `bfdb00bd`；[main CI](https://github.com/Halckon/Koven/actions/runs/38350665268)已成功，其余M2B后继开放。

[0304 Spec 归档库存声明化](../../archive/specs/0304-spec-archive-inventory.md)已按PR82首次物理CI 16/16 jobs成功归档；严格声明、docs每次门禁与原代码证据边界保持，已由[PR82](https://github.com/Halckon/Koven/pull/82)合入main `f7a4d15c`，[main CI](https://github.com/Halckon/Koven/actions/runs/38338171407)成功。

[0298 范围绑定与有界局部控制流](../../archive/specs/0298-range-binding-local-control-flow.md)已按PR81修复后实现head双宿主52/8/14/35逐目标证据及完整CI有界归档；只关闭Int ==/<与同根词法if首片，[广义后继](../drafts/v0.43/README.md#0298首片之外的开放后继)继续开放；已由[PR81](https://github.com/Halckon/Koven/pull/81)合入main `b63ec6a1`，[main CI](https://github.com/Halckon/Koven/actions/runs/38327500616)成功。

[0299 owned Map删除结果的非消费借用](../../archive/specs/0299-owned-map-result-borrow.md)已按PR80实现head双宿主各23项新增测试及完整CI有界归档，仅关闭冻结首片；嵌套调用等广义后继保持开放；已由[PR80](https://github.com/Halckon/Koven/pull/80)合入main `4eb38d74`，[main CI](https://github.com/Halckon/Koven/actions/runs/38275520368)成功。

[0300 single Map-for条件清理运输](../../archive/specs/0300-single-map-loop-owner-carry.md)已按PR79实现head双宿主各19项新增测试及完整CI有界归档；只覆盖正常耗尽；已由[PR79](https://github.com/Halckon/Koven/pull/79)合入main `08c6b8dc`，[main CI](https://github.com/Halckon/Koven/actions/runs/38259510177)成功。

[0297 Map key return清理](../../archive/specs/0297-map-key-return-cleanup.md)已按PR78精确实现head双宿主各42项新增测试及完整CI有界归档；已由[PR78](https://github.com/Halckon/Koven/pull/78)合入main `003f1299`，[main CI](https://github.com/Halckon/Koven/actions/runs/38228159089)成功。

[SPEC-0303](../../archive/specs/0303-development-document-ownership.md)已按PR77有界归档并合入main `289a8ad9`；合并后CI [38219409371](https://github.com/Halckon/Koven/actions/runs/38219409371)已成功。

[0302证据保留](../../archive/specs/0302-evidence-retention.md)已按[PR76](https://github.com/Halckon/Koven/pull/76)有界归档并合入main `8ef058f6`，[main CI](https://github.com/Halckon/Koven/actions/runs/38191208630)成功。

0296 owned nullable具名/临时结果cleanup已按[PR75](https://github.com/Halckon/Koven/pull/75)实现head
双宿主每host55项codegen与25项Map frontend有界验收归档，已合为main `8c6907c2`；
actual-main CI [38150175528](https://github.com/Halckon/Koven/actions/runs/38150175528)已成功。
[0296原账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/owned-null-cleanup-0296/delivery.json)保留当时检查点，
[最新整合记录](../../archive/migrations/pr72-74-followup-audit.md#基线与交付)不扩大single for或普通nullable工厂边界。

0295 两遍 argv Map 词频应用已按 [PR74](https://github.com/Halckon/Koven/pull/74) 实现 head
双宿主各 40 条公开命令及通用回归有界归档；已合为main `e168c485`，actual-main CI成功，见[最终核对](../../archive/migrations/pr72-74-followup-audit.md)。
[原交付账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/map-word-frequency-0295/delivery.json)保留当时检查点；只关闭 M3B K-H 应用 Goal。

0294 的 Map.put key/value return 有界修复已按 [PR73](https://github.com/Halckon/Koven/pull/73)
实现 head 双宿主 CI 归档；已合为main `4321e99e`，actual-main CI成功，见[最终核对](../../archive/migrations/pr72-74-followup-audit.md)。
[原交付账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/map-put-return-0294/delivery.json)保留当时检查点；不扩大一般 CFG 或 loop 退出。

0289 的 N1a 有界 Goal 已按 [PR72](https://github.com/Halckon/Koven/pull/72) 实现 head
双宿主直接证据验收归档；最终归档 head CI 已通过并合为 `3f976798`，actual main CI 已成功，见
[交付账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/range-carrier-0289/delivery.json)。归档不扩展既有 CFG
能力门，也不启用 consume、通用 Clone 或 N1b。

0290（PR69 交付回归修复）已按 [PR71](https://github.com/Halckon/Koven/pull/71) 实现 head 双宿主 CI 验收归档；最终归档 head、合并 `6667635` 与 actual main CI 已验证，见[交付账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/pr69-repair-0290/delivery.json)。0289 的实现验收与最终交付独立记录。

0293（PR 普通文档追加提交复用真实代码 CI）已按 [PR #70](https://github.com/Halckon/Koven/pull/70) 首轮真实完整 CI 与追加文档复用验收归档至 `docs/archive/specs/0293-pr-code-ci-reuse.md`；已合并为 `56af80b`，合并后 main CI 单独跟踪。

0288（Map 键值容器原生执行基础：SSA 原语、LLVM IR 代码生成与 Native Runtime 哈希表）已按双宿主 CI 与 Linux ASan/LSan Map 证据验收归档至 `docs/archive/specs/0288-map-native-execution.md` 并通过 PR #69 合入 main。

0287（M2B 通用借用合同冻结与 Map 键值容器类型系统基础）已按前端类型系统与规范验收归档至 `docs/archive/specs/0287-m2b-and-map-type-system.md`。

0286（编译单元局部解构 SSA Lowering 与原生执行）已按双宿主实现验收归档至 `docs/archive/specs/0286-unit-local-destructuring.md`。

0285（`MutableList.insertAt` 元素指定索引插入与向后平移扩容）已按双宿主实现验收归档至 `docs/archive/specs/0285-mutable-list-insert-at.md`。

0284（`MutableList.removeFirst` 头部元素快速移出与队列弹出）已按双宿主实现验收归档至 `docs/archive/specs/0284-mutable-list-remove-first.md`。

0283（`MutableList.removeLast` 尾部元素快速移出与生命周期交付）已按双宿主实现验收归档至 `docs/archive/specs/0283-mutable-list-remove-last.md` 并通过 PR #62 合入 main。

0282（`MutableList.removeAt` 索引元素移出与剩余元素前移压缩）已按双宿主实现验收归档至 `docs/archive/specs/0282-mutable-list-remove-at.md` 并通过 PR #61 合入 main。

0281（`MutableList.clear` 逆序元素清理与缓冲区复用）已按双宿主实现验收归档至 `docs/archive/specs/0281-mutable-list-clear.md` 并通过 PR #60 合入 main。

0280（`MutableList.add` 顺序追加与动态扩容）已按双宿主实现验收归档至 `docs/archive/specs/0280-mutable-list-add.md` 并通过 PR #59 合入 main。

0279按[PR57](https://github.com/Halckon/Koven/pull/57)双宿主实现验收与用户限定范围归档；最终归档head/merge/main待交付，见[账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/runtime-constructor-0279/delivery.json)。

0278按[PR56](https://github.com/Halckon/Koven/pull/56)双宿主实现验收归档；最终归档head、merge及actual main CI已闭环，见[交付账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/closure-escape-0278/delivery.json)。

0277按[PR55](https://github.com/Halckon/Koven/pull/55)双宿主实现验收归档，最终归档head及actual main已闭环，见[交付账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/p2-linux-0277-delivery.json)。

0269 的 M4b 有界资源程序首片已验收归档；实现审阅与双宿主原始证据见
[交付证据](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/generated-owners-0269-delivery.json)，
最终归档 head、merge 与 main CI 交付记录见 [PR48](https://github.com/Halckon/Koven/pull/48)。

0276已按[PR54](https://github.com/Halckon/Koven/pull/54)归档并合并为18b89e5；最终head必需14job成功、编辑器合法skip，actual main实际15/15成功，见[交付闭环账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/generic-body-0276-delivery.json)。

0275已由[PR53](https://github.com/Halckon/Koven/pull/53)合并为2be6406；最终归档CI37252410423必需14job成功、编辑器合法skip，main CI37253329605实际15/15成功。双宿主新增测试命中、完整词频/preview原始证据与source身份见[交付闭环账本](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/generic-containers-0275-delivery.json)。

0274已按[PR52](https://github.com/Halckon/Koven/pull/52)双宿主实现证据归档；最终归档head cdb9cba的CI37247799491已15/15成功，并合并为c5c4a8d。

0272已由[PR51](https://github.com/Halckon/Koven/pull/51)合并；0275从PR52最新main独立分支启动。main push CI37248672159已15/15成功，0275生产实施前置已确认。

0273 已按 PR50 最终归档双宿主 CI 通过并合并。

0271 已按双宿主最终归档 CI 通过，并经 [PR49](https://github.com/Halckon/Koven/pull/49) 合并。
0270单文件局部MoveOnly绑定交接已按双宿主实现证据归档，
交付见[PR47](https://github.com/Halckon/Koven/pull/47)。

0268已按双宿主实现证据归档，交付记录见[PR46](https://github.com/Halckon/Koven/pull/46)。
0263/0264/0265 已分别完成 M1A A2–A4 有界验收归档；
0266 检测接线与0267编辑器修复已分别通过PR44/PR45合并。0268补齐unit native for与完整应用实现验收。
0182、0255–0261按用户授权的本机恢复验收完成本地归档，
实际结果与未覆盖范围见[本机恢复账本](../../archive/development/recovery-local-delivery.md)。
[0262教程补齐](../../archive/specs/0262-current-tutorial-plan-coverage.md)已随PR38交付并具备精确head双宿主证据。
0266/PR44完成Linux ASan/LSan有界接线，不表示macOS动态检测或UBSan完成。
当时状态见[固定基线核对](../../archive/development/documentation-status-sync.md)；当前状态由本目录合同维护，旧Spec正文保留交付时快照。
原P2成本证据/预算接受仍延期，不能从归档或CI成功推定全部治理验收完成。

- [演进实施账本](../evolution-status.md)：语言能力与独立缺口
- [完成 Spec Archive](../../archive/specs/README.md)：只按需追溯原验收

- [0369 CLI 最终调试产物](../../archive/specs/0369-final-debug-artifacts.md)：实现已合入 main，本机 macOS 定向与真实 LLDB 断点验收通过并归档；部分发布失败例外保留为后续独立议题。
