# Koven Specs

[0570 Result 丢弃诊断](../archive/specs/0570-result-must-use.md)已按 PR #513 的最终双宿主 CI 验收归档。
> **性质**：变更合同索引 · **状态**：current · **读取时机**：计划、实施或验收一项具体变更时 · **唯一真源**：各 Spec 正文；本轮收尾清单与当前交付见本页，演进实施账本仅保留历史基线

- [SPEC-0940：普通借用接收者与具名 Result 清理的 Refine 路由](active/0940-ordinary-receiver-and-result-cleanup-refine.md)。

- [SPEC-0934：普通 class 的字段返回清理与 String 插值借用](active/0934-ordinary-class-return-and-string-interpolation.md)。

- [SPEC-0943：条件消费前的资源获取与可失败借用观察](active/0943-conditional-resource-observation.md)。

Spec 定义一次可独立验证的 Goal；路线图或 proposal 不会自动批准 Spec。
文档归档只关闭各 Spec 的有界合同，不代表全部语言演进或候选能力完成。

[0344 独立门户内容同步](../archive/specs/0344-site-content-sync.md)维护站点消费主仓库内容与重建通知边界。

[0346 TextMate 语境与插值恢复](../archive/specs/0346-textmate-contexts.md)已按 PR129 双宿主完整 CI 验收归档；归档 head 与合并另验。

[0351 LLVM安装等待边界](../archive/specs/0351-llvm-install-bounds.md)已完成PR双平台验收；归档提交与合并后联动另验。

[0352 CLI source-set 导出](../archive/specs/0352-source-set-export.md)已按 PR138 完整双宿主实现 CI 验收归档；最终 head 与合并后 CI 另验。

[0353 LSP 全文格式化适配](../archive/specs/0353-lsp-formatting.md)已按 PR150 双宿主实现 CI 验收归档；最终 head 与实际 main CI 另验。

## 当前入口

### Active

- [SPEC-0933：条件分支消费资源接收者及 Result 错误退出](active/0933-conditional-resource-result-propagation.md)。
- [SPEC-0929 用户程序性能基线首片](active/0929-program-performance-baseline.md)。

- [SPEC-0567 v1 双宿主验收证据首片](active/0567-v1-release-evidence.md)在实施。
- [SPEC-0818：静态 companion 函数的原生调用](active/0818-static-companion-native.md)。
- [SPEC-0858：L21 的 Unit 结果载荷](active/0858-unit-result-carrier.md)。
- [SPEC-0859：L21 的 String 错误 Result 进程入口](active/0859-result-process-entry.md)。
- [SPEC-0861：L21 的直接名义 Display 进程入口](active/0861-nominal-result-display.md)。
- [SPEC-0862：内建 Result 的原生错误传播](active/0862-result-propagation-native.md)。
- [SPEC-0863：八种整数的 Map 键](active/0863-integer-map-keys.md)。
- [SPEC-0865：结构化 value class 的 Map 键](active/0865-structural-map-keys.md)。
- [SPEC-0864：`kovenc run` 转发失败时保留子进程退出状态](active/0864-run-child-exit-forwarding.md)。
- [SPEC-0857：Map 中缀包含性检查](active/0857-map-membership.md)。
- [SPEC-0866：Result 传播 Copyable 名义错误值](active/0866-copyable-nominal-result-error.md)。
- [SPEC-0867：Result 后缀传播的标量和拥有型枚举错误](active/0867-result-propagation-payloads.md)。
- [SPEC-0868：整数 Range 的 Map 键](active/0868-integer-range-map-keys.md)。
- [SPEC-0869：浮点顺序容器与 Map 值的原生存储](active/0869-floating-container-storage.md)。
- [SPEC-0870：Map 可空标量的非终止访问](active/0870-nullable-scalar-map-values.md)。
- [SPEC-0873：Copyable 顺序容器 getOrNull](active/0873-copyable-container-get-or-null.md)。
- [SPEC-0874：顺序容器 getOrNull 的 Unit 与 Copyable 枚举](active/0874-copyable-get-or-null-unit-enum.md)。
- [SPEC-0876：顺序容器 getOrNull 下标中的 Result 传播](active/0876-result-propagation-in-container-index.md)。
- [SPEC-0892：普通泛型 class 的 MutableList 字段布局](active/0892-generic-mutable-list-field-layout.md)。
- [SPEC-0893：Char 主体的 when 原生等值匹配](active/0893-char-when.md)。
- [SPEC-0902：范围算法教程对齐双入口标准库加载](active/0902-range-tour-cli-import.md)。
- [SPEC-0903：String 与整数 checkedPlus 的同名分派](active/0903-text-checked-plus-collision.md)。
- [SPEC-0905：Result 可空标量成功值的传播](active/0905-nullable-result-success.md)。
- [SPEC-0681：Box.value 的只读前端投影](active/0681-box-value-place.md)。
- [SPEC-0682：借用容器字段的 Copyable getOrNull](active/0682-projected-copyable-get-or-null.md)。
- [SPEC-0685：自有 Box 的原生只读载荷](active/0685-box-native-payload.md)。
- [SPEC-0691：Box 载荷读取与共享借用教程](active/0691-box-payload-tour.md)。
- [SPEC-0700：包装具体错误值的可执行教程](active/0700-parse-setting-tour.md)。
- [SPEC-0727：Result 后缀传播的顺序容器成功值](active/0727-result-sequence-success.md)。
- [SPEC-0719：Inout 接收者的 MutableList 字段追加](active/0719-inout-mutable-list-field-append.md)。
- [SPEC-0722：Preview 卸载失败后的版本一致性](active/0722-preview-uninstall-consistency.md)。
- [SPEC-0731：公开 String 文本分段与十进制解析](active/0731-public-text-segmentation.md)。
- [SPEC-0732：校正 Result 入口探针的 Unit 值](active/0732-result-entry-oracle-unit.md)。
- [SPEC-0737：公开文本分段与数字记录教程](active/0737-text-records-tour.md)。
- [SPEC-0740：Result 后缀传播的 Copyable 值类成功值](active/0740-copyable-value-class-result-success.md)。
- [SPEC-0741：标准库 Result 丢弃诊断教程](active/0741-result-must-use-tour.md)。
- [SPEC-0733：Preview 管理根首次初始化失败后可重试](active/0733-preview-manager-initialization.md)。
- [SPEC-0752：Copyable 值类的浮点字段投影](active/0752-refined-floating-value-field-projection.md)。
- [SPEC-0742：Result 组合中的内联可空值类字段](active/0742-inline-nullable-value-class-result-field.md)。
- [SPEC-0745：Preview 本地版本管理生命周期证据](active/0745-preview-management-lifecycle-evidence.md)。
- [SPEC-0746：活动 Result 字符串字段的显式复制](active/0746-active-result-string-clone.md)。
- [SPEC-0749：直接读取 Result 传播后的值类字段](active/0749-direct-result-value-field-projection.md)。
- [SPEC-0750：正式 v1 发布回执要求双宿主版本管理证据](active/0750-formal-release-lifecycle-gate.md)。
- [SPEC-0751：活动 Result 错误载荷的名义 Display 插值](active/0751-active-nominal-payload-display.md)。
- [SPEC-0756：Result 后缀传播的非泛型 Copyable 枚举成功值](active/0756-copyable-enum-result-success.md)。
- [SPEC-0764：Refine 复用普通类的可空自引用字段布局](active/0764-recursive-class-refine-storage.md)。
- [SPEC-0760：Map 标量查询直接接 Elvis](active/0760-copyable-map-lookup-elvis.md)。
- [SPEC-0766：Preview 安装的归档快照路径](active/0766-preview-archive-snapshot-path.md)。
- [SPEC-0770：Preview 安装包和版本清单的失败诊断](active/0770-preview-malformed-package-diagnostics.md)。
- [SPEC-0778：Unit 的可空存储交付](active/0778-unit-nullable-storage.md)。
- [SPEC-0779：具名普通类所有者的可空借用实参](active/0779-borrowed-nullable-class-argument.md)。
- [SPEC-0781：Result 可空 Unit 成功值的传播](active/0781-nullable-unit-result-success.md)。
- [SPEC-0784：Result 构造成功字段接收裸 Unit](active/0784-result-nullable-unit-construction.md)。
- [SPEC-0785：Result 可空 String 成功值的传播](active/0785-nullable-string-result-success.md)。
- [SPEC-0788：浮点局部变量的复合赋值](active/0788-floating-local-compound-assignment.md)。
- [SPEC-0789：可空 String 的 Result 传播沿用既有错误准入](active/0789-nullable-string-result-error-identity.md)。
- [SPEC-0797：复制 Result 的可空 Unit 成功值](active/0797-copyable-nullable-unit-result.md)。
- [SPEC-0805：接通双宿主 Preview 归档离线验收](active/0805-preview-offline-verification.md)。
- [SPEC-0807：Conformance 离线回执绑定入口命令](active/0807-conformance-entry-command-evidence.md)。
- [SPEC-0808：Conformance 离线回执重建项目变换](active/0808-conformance-project-transform-evidence.md)。
- [SPEC-0809：在 Conformance 主干核验预期 Abort 输出](active/0809-conformance-abort-oracle.md)。
- [SPEC-0820：Conformance 核对前端主诊断位置](active/0820-conformance-primary-diagnostic-ranges.md)。
- [SPEC-0821：Copyable 枚举的 Map 键](active/0821-copyable-enum-map-keys.md)。
- [SPEC-0822：Result 的一层嵌套与具体泛型枚举](active/0822-nested-and-concrete-enum-result.md)。
- [SPEC-0823：含 String 载荷的枚举 Map 键](active/0823-string-enum-map-keys.md)。
- [SPEC-0824：活动 Result 字段的 Display 插值](active/0824-result-payload-display-interpolation.md)。
- [SPEC-0825：活动 Result 分支返回原载体](active/0825-active-result-carrier-return.md)。
- [SPEC-0826：枚举活动值类字段的 Display 插值](active/0826-enum-value-display-interpolation.md)。
- [SPEC-0827：含结构值类的 MoveOnly 枚举 Map 键](active/0827-move-only-enum-value-map-keys.md)。
- [SPEC-0828：读取值类中的 Copyable 枚举字段](active/0828-copyable-enum-value-class-field.md)。
- [SPEC-0829：含值类的 Copyable 枚举 Map 键](active/0829-copyable-enum-inline-value-map-keys.md)。
- [SPEC-0811：接通正式候选离线证据门禁](active/0811-offline-release-evidence.md)。
- [SPEC-0812：核对 Linux ASan/LSan 的 V1 程序归档](active/0812-linux-program-sanitizer-evidence.md)。
- [SPEC-0813：核对正式发布的 Actions 来源](active/0813-actions-release-provenance.md)。
- [SPEC-0814：Copyable value class 结构等值](active/0814-copyable-value-class-equality.md)。
- [SPEC-0815：内联可空整数等值](active/0815-inline-nullable-integer-equality.md)。
- [SPEC-0816：Result 的异成功类型传播教程](active/0816-result-propagation-tour.md)。
- [SPEC-0817：八种整数的不终止转换](active/0817-integer-convert-or-null.md)。
- [SPEC-0819：八种整数的 checked 运算](active/0819-checked-integer-arithmetic.md)。
- [SPEC-0871：V3 原始预期 Abort 探针的 sanitizer 验收](active/0871-v3-expected-abort-sanitizers.md)。
- [SPEC-0872：V3 原始正常返回探针的批量 sanitizer 验收](active/0872-v1-run-ok-probe-batches.md)。
- [SPEC-0875：v1 正常返回探针批次的发布证据](active/0875-v1-run-ok-release-evidence.md)。
- [SPEC-0891：Copyable 可空标量参数的 Elvis 原生交付](active/0891-copyable-parameter-elvis.md)。
- [SPEC-0904：顺序容器 Copyable 标量的 Elvis 回退](active/0904-copyable-get-or-null-elvis.md)。
- [SPEC-0689：Box.unbox 的所有权入口](active/0689-box-unbox-ownership.md)。
- [SPEC-0701：非空自有 Box.unbox 的原生交付](active/0701-box-unbox-ssa.md)。

- PR #477 的 F5/F6 [SPEC-0504–0509](../archive/specs/README.md)已按实现提交的双宿主 CI 和独立证明作业验收归档。

- [Active 合同](active/README.md)：当前本树191份；[0678 F6 `lang-codegen-kernel/loan_mutation_contract` `LoanMutate`/`LoanReplace` 互斥、`SharedReborrow` 字符串 Niche 与 `Consume`/`Drop` 契约双轨证明](active/0678-f6-codegen-loan-mutation-contract-machine-proof.md)、[0677 F6 `lang-codegen-kernel/container_access_contract` 顺序容器长度、元素投影独占限制与可变替换契约双轨证明](active/0677-f6-codegen-container-access-contract-machine-proof.md)、[0676 F6 `lang-codegen-kernel/integer_fits_bound` 整数位宽适配无溢出边界、位运算宽度与 `Int` 规范宽度双轨证明](active/0676-f6-codegen-integer-fits-bound-machine-proof.md)、[0675 F6 `lang-codegen-kernel/closure_escape_gate` 闭包逃逸写入覆写/单调性、结果类型上界与投影 Place 门禁双轨证明](active/0675-f6-codegen-closure-escape-gate-machine-proof.md)、[0674 F6 `lang-codegen-kernel/exclusive_loan_conflict` 独占 Place 借用冲突、可空借用分支优先级与回写守卫双轨证明](active/0674-f6-codegen-exclusive-loan-conflict-machine-proof.md)、[0673 F6 `lang-codegen-kernel/ownership_consume_gate` 值消费错误优先级、线性跨块 live-in 支配与退出借用保留双轨证明](active/0673-f6-codegen-ownership-consume-gate-machine-proof.md)、[0672 F6 `lang-codegen-kernel/rhs_join_gate` RHS 局部所有权汇合签名、菱形拓扑与终结序列双轨证明](active/0672-f6-codegen-rhs-join-gate-machine-proof.md)、[0671 F6 `lang-codegen-kernel/nested_carrier_gate` 嵌套封闭载体签名、调用洁净度与三分支完备门禁双轨证明](active/0671-f6-codegen-nested-carrier-gate-machine-proof.md)、[0670 F6 `lang-codegen-kernel/invariant_loop_phase` 不变游标循环四块拓扑与退役阶段状态机双轨证明](active/0670-f6-codegen-invariant-loop-phase-machine-proof.md)、[0669 F6 `lang-codegen-kernel/provider_lease_gate` Map 游标租约校验、入口定义可用性与不动点预算双轨证明](active/0669-f6-codegen-provider-lease-gate-machine-proof.md)、[0668 F6 `lang-codegen-kernel/function_header_gate` 函数头、非返回约束与非空边证明封闭性门禁双轨证明](active/0668-f6-codegen-function-header-gate-machine-proof.md)、[0667 F6 `lang-codegen-kernel/abi_boundary_binding` KovenNative 返回终结符与调用参数角色绑定双轨证明](active/0667-f6-codegen-abi-boundary-binding-machine-proof.md)、[0666 F6 `lang-codegen-kernel/text_op_contract` 字符串字面量、标量转串与字符串二元视图契约双轨证明](active/0666-f6-codegen-text-op-contract-machine-proof.md)、[0665 F6 `lang-codegen-kernel/storage_op_contract` 存储交换、元素交换与可空借用存在性契约双轨证明](active/0665-f6-codegen-storage-op-contract-machine-proof.md)、[0664 F6 `lang-codegen-kernel/scalar_op_contract` 浮点、比较、二元与检查算术操作契约双轨证明](active/0664-f6-codegen-scalar-op-contract-machine-proof.md)、[0663 F6 `lang-codegen-kernel/runtime_drop_glue_gate` LLVM 运行时析构胶水类型分类与 `free` 依赖双轨证明](active/0663-f6-codegen-runtime-drop-glue-machine-proof.md)、[0662 F6 `lang-codegen-kernel/scoped_worker_gate` 作用域可调用包打包形态与 Worker 签名头准入双轨证明](active/0662-f6-codegen-scoped-worker-gate-machine-proof.md)、[0661 F6 `lang-codegen-kernel/borrow_return_gate` `BorrowReturn` 预检优先级与借用调用参数门禁双轨证明](active/0661-f6-codegen-borrow-return-gate-machine-proof.md)、[0660 F6 `lang-codegen-kernel/closure_root_take_gate` 闭包 `RootPlaceTake` 就绪优先级与共享捕获准入双轨证明](active/0660-f6-codegen-closure-root-take-machine-proof.md)、[0659 F6 `lang-codegen-kernel/root_exchange_gate` 根交换精确来源、字段交换冲突与操作数不相交双轨证明](active/0659-f6-codegen-root-exchange-gate-machine-proof.md)、[0658 F6 `lang-codegen-kernel/receiver_field_gate` 接收者字段读取、堆字段借用预检与交换来源双轨证明](active/0658-f6-codegen-receiver-field-gate-machine-proof.md)、[0657 F6 `lang-codegen-kernel/element_swap_gate` 元素投影提供者、借用冲突与 `ProjectedSwap` 准入双轨证明](active/0657-f6-codegen-element-swap-gate-machine-proof.md)、[0656 F6 `lang-codegen-kernel/reborrow_end_gate` 借用结束优先级裁决与唯一来源等价性双轨证明](active/0656-f6-codegen-reborrow-end-gate-machine-proof.md)、[0655 F6 `lang-codegen-kernel/direct_field_disjoint` 直接字段/元素不相交性与常量取反折叠双轨证明](active/0655-f6-codegen-direct-field-disjoint-machine-proof.md)、[0654 F6 `lang-codegen-kernel/string_ownership_operand` String 视图操作数可用性与独占借用冲突双轨证明](../archive/specs/0654-f6-codegen-string-ownership-operand-machine-proof.md)、[0653 F6 `lang-codegen-kernel/range_view_admission` `RangeView` 嵌入槽位禁用与源列表准入双轨证明](../archive/specs/0653-f6-codegen-range-view-admission-machine-proof.md)、[0652 F6 `lang-codegen-kernel/ssa_aggregate_union_gate` SSA 聚合与标签联合所有权推导双轨证明](../archive/specs/0652-f6-codegen-ssa-aggregate-union-gate-machine-proof.md)、[0651 F6 `lang-codegen-kernel/carry_column_dedup` Carry 列与单前沿槽位复用/追加双轨证明](../archive/specs/0651-f6-codegen-carry-column-dedup-machine-proof.md)、[0650 F6 `lang-codegen-kernel/dominance_order_gate` SSA 定义先于使用与 CFG 支配关系裁决双轨证明](../archive/specs/0650-f6-codegen-dominance-order-gate-machine-proof.md)、[0649 F6 `lang-codegen-kernel/scoped_effect_gate` 作用域可调用包单退出门禁与无环遍历双轨证明](../archive/specs/0649-f6-codegen-scoped-effect-gate-machine-proof.md)、[0648 F6 `lang-codegen-kernel/inout_alias_disjointness` `inout` 独占借用不相交性与写回激活门禁双轨证明](../archive/specs/0648-f6-codegen-inout-alias-disjointness-machine-proof.md)、[0647 F6 `lang-codegen-kernel/map_container_admission` Map 值存储、可空 Map 互斥与 NullableHandle 准入双轨证明](../archive/specs/0647-f6-codegen-map-container-admission-machine-proof.md)、[0646 F6 `lang-codegen-kernel/decimal_buffer_bound` LLVM 十进制格式化缓冲区上界与位数计数双轨证明](../archive/specs/0646-f6-codegen-decimal-buffer-bound-machine-proof.md)、[0645 F6 `lang-codegen-kernel/closure_capture_slots` 具体闭包捕获与环境聚合槽位匹配双轨证明](../archive/specs/0645-f6-codegen-closure-capture-slots-machine-proof.md)、[0644 F6 `lang-codegen-kernel/named_type_identity` 命名 SSA 类型身份与索引一致性双轨证明](../archive/specs/0644-f6-codegen-named-type-identity-machine-proof.md)、[0643 F6 `lang-codegen-kernel/callable_view_admission` `CallableView` 参数、返回与存储槽位准入双轨证明](../archive/specs/0643-f6-codegen-callable-view-admission-machine-proof.md)、[0642 F6 `lang-codegen-kernel/deinit_signature_gate` `deinit` 析构签名与入口参数门禁双轨证明](../archive/specs/0642-f6-codegen-deinit-signature-gate-machine-proof.md)、[0641 F6 `lang-codegen-kernel/e2_occurrence_bounds` E2 双源出现基数与键映射双射双轨证明](../archive/specs/0641-f6-codegen-e2-occurrence-bounds-machine-proof.md)、[0640 F6 `lang-codegen-kernel/tagged_union_storage` Tagged Union 底层存储单元计数双轨证明](../archive/specs/0640-f6-codegen-tagged-union-storage-machine-proof.md)、[0639 F6 `lang-codegen-kernel/llvm_int_width` LLVM 后端整数位宽分类双射双轨证明](../archive/specs/0639-f6-codegen-llvm-int-width-machine-proof.md)、[0638 F6 `lang-codegen-kernel/ssa_verify_type_rules` SSA 类型校验位宽、签名返回与 Map 键门禁双轨证明](../archive/specs/0638-f6-codegen-verify-type-rules-machine-proof.md)、[0637 F6 `lang-codegen-kernel/target_layout_align` 目标布局对齐、无符号位宽上限与字段累加双轨证明](../archive/specs/0637-f6-codegen-layout-align-machine-proof.md)、[0636 F6 `lang-codegen-kernel/call_abi_arity` 调用 ABI 结果位次与借用槽边界双轨证明](../archive/specs/0636-f6-codegen-call-abi-machine-proof.md)、[0635 F6 `lang-codegen-kernel/ssa_type_ownership` 聚合类型所有权格合并律双轨证明](../archive/specs/0635-f6-codegen-type-ownership-machine-proof.md)、[0634 F6 `lang-codegen-kernel/inline_nullable_niche` 内联空指针优化与整数范围类型端点双轨证明](../archive/specs/0634-f6-codegen-inline-nullable-machine-proof.md)、[0633 F6 `lang-cli-kernel/d10_admission_failure` 实验 D10 所有权准入失败诊断与延迟分流双轨证明](../archive/specs/0633-f6-cli-d10-admission-failure-machine-proof.md)、[0632 F6 `lang-cli-kernel/package_component_match` 单文件包段路径组件匹配与逻辑段计数双轨证明](../archive/specs/0632-f6-cli-package-component-machine-proof.md)、[0631 F6 `lang-cli-kernel/selector_segments_guard` 项目入口选择器点分段非空与全合法校验双轨证明](../archive/specs/0631-f6-cli-selector-guard-machine-proof.md)、[0630 F6 `lang-cli-kernel/physical_root_overlap` 项目物理源码根对称前缀重叠判定双轨证明](../archive/specs/0630-f6-cli-physical-root-overlap-machine-proof.md)、[0629 F6 `lang-cli-kernel/project_ko_output_guard` 项目 `.ko` 输出重入源码发现守卫双轨证明](../archive/specs/0629-f6-cli-project-ko-guard-machine-proof.md)、[0628 F6 `lang-cli-kernel/d10_output_locator` 实验 D10 对象输出路径初始预检与规范化定位双轨证明](../archive/specs/0628-f6-cli-d10-output-locator-machine-proof.md)、[0627 F6 `lang-cli-kernel/build_cleanup_exit_status` 构建暂存清理失败状态码升级双轨证明](../archive/specs/0627-f6-cli-build-cleanup-status-machine-proof.md)、[0626 F6 `lang-cli-kernel/native_single_run_args` 单文件 `kovenc run` 参数形态分类双轨证明](../archive/specs/0626-f6-cli-native-run-args-machine-proof.md)、[0625 F6 `lang-cli-kernel/native_single_build_args` 单文件 `kovenc build` 参数形态分类双轨证明](../archive/specs/0625-f6-cli-native-build-args-machine-proof.md)、[0624 F6 `lang-cli-kernel/stage_reserve_retry` 私有构建暂存目录有界碰撞重试状态机双轨证明](../archive/specs/0624-f6-cli-stage-reserve-retry-machine-proof.md)、[0623 F6 `lang-cli-kernel/parent_dir_fallback` 空父路径回退当前目录 `.` 与幂等长度双轨证明](../archive/specs/0623-f6-cli-parent-dir-fallback-machine-proof.md)、[0622 F6 `lang-cli-kernel/debug_bundle_guard` macOS `.dSYM` 调试包条目校验与后缀长度双轨证明](../archive/specs/0622-f6-cli-debug-bundle-machine-proof.md)、[0621 F6 `lang-cli-kernel/standard_register_retry` 标准源码重名避让鸽笼界与有界重试双轨证明](../archive/specs/0621-f6-cli-standard-register-retry-machine-proof.md)、[0620 F6 `lang-cli-kernel/linker_driver_args` 宿主原生链接驱动路径与 `-lm` 标志选择双轨证明](../archive/specs/0620-f6-cli-linker-driver-args-machine-proof.md)、[0619 F6 `lang-cli-kernel/output_preflight` 项目构建输出路径预检优先级双轨证明](../archive/specs/0619-f6-cli-output-preflight-machine-proof.md)、[0618 F6 `lang-cli-kernel/temp_dir_retry` 运行临时目录有界碰撞重试状态机双轨证明](../archive/specs/0618-f6-cli-temp-dir-retry-machine-proof.md)、[0617 F6 `lang-cli-kernel/source_root_segment_guard` 源码根路径段元数据校验优先级双轨证明](../archive/specs/0617-f6-cli-root-segment-guard-machine-proof.md)、[0616 F6 `lang-cli-kernel/signal_exit_status` POSIX 信号取消退出码映射与单射性双轨证明](../archive/specs/0616-f6-cli-signal-exit-status-machine-proof.md)、[0615 F6 `lang-cli-kernel/stderr_newline_join` 标准错误换行拼接判定与长度边界双轨证明](../archive/specs/0615-f6-cli-stderr-join-machine-proof.md)、[0614 F6 `lang-cli-kernel/doc_param_mode` 文档 API 参数传递模式标签双射与 Schema 版本双轨证明](../archive/specs/0614-f6-cli-doc-param-mode-machine-proof.md)、[0613 F6 `lang-cli-kernel/manifest_header` 项目清单元数据版本与源码根非空优先级校验双轨证明](../archive/specs/0613-f6-cli-manifest-header-machine-proof.md)、[0612 F6 `lang-cli-kernel/resource_intake_policy` 跨文件资源细化准入对称性与单调用方约束双轨证明](../archive/specs/0612-f6-cli-resource-intake-machine-proof.md)、[0611 F6 `lang-cli-kernel/experimental_d10_split` 双源码对象拆分命令参数分类与源路径去重双轨证明](../archive/specs/0611-f6-cli-experimental-d10-split-machine-proof.md)、[0610 F6 `lang-cli-kernel/subcommand_dispatch` CLI 顶层子命令路由与实验特性门禁双轨证明](../archive/specs/0610-f6-cli-subcommand-dispatch-machine-proof.md)、[0609 F6 `lang-cli-kernel/unit_intake_gate` 编译单元密封资源细化准入与 Display 补全门禁双轨证明](../archive/specs/0609-f6-cli-unit-intake-gate-machine-proof.md)、[0608 F6 `lang-cli-kernel/machine_diagnostic_schema` ADR-0014 机器诊断版本与标签双射双轨证明](../archive/specs/0608-f6-cli-machine-diag-machine-proof.md)、[0607 F6 `lang-cli-kernel/discovery_entry_filter` 项目源码发现目录项路由与根约束守卫双轨证明](../archive/specs/0607-f6-cli-discovery-filter-machine-proof.md)、[0606 F6 `lang-cli-kernel/project_path_guard` 项目输出路径重叠/重入保护与双文件用户对判定双轨证明](../archive/specs/0606-f6-cli-project-path-guard-machine-proof.md)、[0605 F6 `lang-cli-kernel/experimental_d10_args` 实验对象命令参数分类、输出路径守卫与退出码双轨证明](../archive/specs/0605-f6-cli-experimental-d10-machine-proof.md)、[0604 F6 `lang-cli-kernel/unit_entry_selection` 单文件与项目编译单元入口选择多阶段优先级双轨证明](../archive/specs/0604-f6-cli-unit-entry-selection-machine-proof.md)、[0603 F6 `lang-cli-kernel/artifact_staging` 私有 staging 归属校验与防误删清理决策双轨证明](../archive/specs/0603-f6-cli-artifact-staging-machine-proof.md)、[0602 F6 `lang-cli-kernel/linker_outcome` 链接器取消优先与退出结果判定双轨证明](../archive/specs/0602-f6-cli-linker-outcome-machine-proof.md)、[0601 F6 `lang-cli-kernel/build_plan_args` 单文件构建/运行参数分类与项目委派优先级双轨证明](../archive/specs/0601-f6-cli-build-plan-args-machine-proof.md)、[0600 F6 `lang-cli-kernel/standard_root` 标准源根名称避让鸽巢上界与首个空闲后缀选择双轨证明](../archive/specs/0600-f6-cli-standard-root-machine-proof.md)、[0599 F6 `lang-cli-kernel/bootstrap_paths` 单文件三路路径互斥与产物预检优先级双轨证明](../archive/specs/0599-f6-cli-bootstrap-paths-machine-proof.md)、[0598 F6 `lang-cli-kernel/root_overlap` 源码根逻辑祖先严格长度递增、反自反与对称重叠双轨证明](../archive/specs/0598-f6-cli-root-overlap-machine-proof.md)、[0597 F6 `lang-lsp/server` 同步模式能力、全量变更守卫、单元通知路由与定义响应形态双轨证明](../archive/specs/0597-f6-lsp-server-machine-proof.md)、[0596 F6 `lang-lsp/unit_session` Overlay 生命周期门禁与已关闭文档磁盘新鲜度路由双轨证明](../archive/specs/0596-f6-lsp-unit-session-machine-proof.md)、[0595 F6 `lang-lsp/completion` Snippet 插入决策、成员与顶层可见性门禁及补全种类映射双轨证明](../archive/specs/0595-f6-lsp-completion-machine-proof.md)、[0594 F6 `lang-lsp/ide_features` 范围包含端点、类型格式化深度截断与声明头扫描状态机双轨证明](../archive/specs/0594-f6-lsp-ide-features-machine-proof.md)、[0593 F6 `lang-lsp/navigation_extras` 折叠尾行裁剪、连续行注释归并与最内层表达式偏序双轨证明](../archive/specs/0593-f6-lsp-navigation-extras-machine-proof.md)、[0592 F6 `lang-lsp/definition` 半开/右边界匹配互斥、重命名基数门禁与引用声明过滤双轨证明](../archive/specs/0592-f6-lsp-definition-machine-proof.md)、[0591 F6 `lang-cli-kernel/doc_and_source_set` 文档导出与 source-set 参数分类及 ADR-0021 路径守卫双轨证明](../archive/specs/0591-f6-cli-doc-source-set-machine-proof.md)、[0590 F6 `lang-cli-kernel/project_args` 项目构建/运行固定参数分类与清理状态守卫双轨证明](../archive/specs/0590-f6-cli-project-args-machine-proof.md)、[0589 F6 `lang-cli-kernel/native_args` 单文件子进程退出码映射与清理状态守卫双轨证明](../archive/specs/0589-f6-cli-native-args-machine-proof.md)、[0588 F6 `lang-cli-kernel/check_args` 检查子命令参数分类与退出码双射双轨证明](../archive/specs/0588-f6-cli-check-args-machine-proof.md)、[0587 F6 `lang-cli-kernel/format_args` 格式化子命令参数分类与 `--check`/输出退出码决策双轨证明](../archive/specs/0587-f6-cli-format-args-machine-proof.md)、[0586 F6 `lang-cli-kernel/project_manifest` 项目名字符集、Windows 盘符前缀与源码根校验双轨证明](../archive/specs/0586-f6-cli-project-manifest-machine-proof.md)、[0585 F6 `lang-cli-kernel/run_control` 取消信号位编码、SIGKILL 升级与 PGID 保护回收门禁双轨证明](../archive/specs/0585-f6-cli-run-control-machine-proof.md)、[0584 F6 `lang-cli-kernel/diagnostic_escape` 源码名单行转义长度上下界与严重度标签双轨证明](../archive/specs/0584-f6-cli-diagnostic-escape-machine-proof.md)与[0583 F6 轨道 C 首片 `lang-cli-kernel/cli_args` 零 LLVM 子 Crate 拆分与全局选项/退出码双轨证明](../archive/specs/0583-f6-cli-args-machine-proof.md)、[0576 F6 第七十四片 `lang-lsp/code_actions` 区间重叠代数、头部导入插入偏移与未使用导入整行删除边界双轨证明](../archive/specs/0576-f6-lsp-code-actions-machine-proof.md)、[0575 F6 第七十三片 `lang-lsp/scope_query` 表达式最佳候选严格偏序、边界守卫与尖括号反向步进双轨证明](../archive/specs/0575-f6-lsp-scope-query-machine-proof.md)、[0574 F6 第七十二片 `lang-lsp/symbols` 声明命名空间去重、外层成员 Span 偏序与符号种类双射双轨证明](../archive/specs/0574-f6-lsp-symbols-machine-proof.md)、[0573 F6 第七十一片 `lang-lsp/source_set` ADR-0021 头部元数据优先级、路径段校验与逻辑路径结构守卫双轨证明](../archive/specs/0573-f6-lsp-source-set-machine-proof.md)、[0572 F6 第七十片 `lang-lsp/workspace_manifest` 十六进制解码、TOML 注释裁剪与 URI 字节分类双轨证明](../archive/specs/0572-f6-lsp-workspace-manifest-machine-proof.md)、[0571 F6 第六十九片 `lang-lsp/signature_help` 反向定界符扫描、未闭合括号恢复计数与调用前缀判定双轨证明](../archive/specs/0571-f6-lsp-signature-help-machine-proof.md)、[0578 F6 第六十八片 `lang-lsp/diagnostic_adapter` 严重度双射、源码片段准入与关联标签路由双轨证明](../archive/specs/0578-f6-lsp-diagnostic-adapter-machine-proof.md)、[0569 F6 第六十七片 `lang-lsp/rename` 偏移平移短路、编辑区间非重叠与切片边界双轨证明](../archive/specs/0569-f6-lsp-rename-machine-proof.md)、[0568 F6 第六十六片 `lang-lsp/semantic_tokens` 增量 Delta 编码、差异窗口缩放与符号分类双轨证明](../archive/specs/0568-f6-lsp-semantic-tokens-machine-proof.md)与[0577 F6 第六十五片 `lang-lsp/position_adapter` 行边界扫描、UTF-16 列步进与变更范围双轨证明](../archive/specs/0577-f6-lsp-position-adapter-machine-proof.md)为 in-progress；[0528 DWARF `String` 调试类型与参数/局部变量信息](../archive/specs/0528-dwarf-string-variables.md)已按 PR #505 双宿主 CI（run `46240049113`）验收归档；[0562](../archive/specs/0562-f6-cleanup-condition-machine-proof.md)–[0566](../archive/specs/0566-f6-declaration-index-machine-proof.md)（F6 第六十至六十四片，随 PR #511 验收归档）与[0529](../archive/specs/0529-f6-when-compound-machine-proof.md)–[0561](../archive/specs/0561-f6-canonical-table-machine-proof.md)（F6 第二十七至五十九片，已合入 `main` 并随 PR #511 批量归档，累计 64 片 / 390 定理 / 185 harness）；[0527 DWARF 函数参数与局部变量调试信息](../archive/specs/0527-dwarf-local-variables-and-parameters.md)已按 PR #504 双宿主 CI 验收归档；[0526 F6 第二十六片 `boundary` 起始集层级、`NameContext` 停止一致性与修饰符/恢复映射双轨证明](../archive/specs/0526-f6-boundary-machine-proof.md)、[0525](../archive/specs/0525-f6-core-machine-proof.md)、[0524](../archive/specs/0524-f6-class-machine-proof.md)、[0523](../archive/specs/0523-f6-expression-machine-proof.md)、[0522](../archive/specs/0522-f6-operator-machine-proof.md)、[0521](../archive/specs/0521-f6-declaration-machine-proof.md)、[0520](../archive/specs/0520-f6-borrow-result-and-head-machine-proof.md)与[0519 F6 第十九片 `lambda` 块体循环分派、分号跳过、缺失闭合与 `const val` 守卫双轨证明](../archive/specs/0519-f6-lambda-body-machine-proof.md)（F6 第十九至二十六片）已随 PR #499 验收合入并归档；[0518](../archive/specs/0518-f6-type-ref-machine-proof.md)、[0517](../archive/specs/0517-f6-destructuring-machine-proof.md)、[0516](../archive/specs/0516-f6-file-modifiers-machine-proof.md)与[0515](../archive/specs/0515-f6-postfix-boundary-machine-proof.md)（F6 第十五至十八片）已随 PR #496 验收合入并归档；[0514 F6 第十四片 `block` 块语句分隔符、换行边界、显式 `block {` 与缺失块根扫描双轨证明](../archive/specs/0514-f6-block-boundary-machine-proof.md)已随 PR #491 验收合入并归档；[0513 F6 第十三片 `supertypes` 委托边界、`deinit` 后缀决策与 Lambda 尾扫描双轨证明](../archive/specs/0513-f6-supertypes-boundary-machine-proof.md)已随 PR #490 验收合入并归档；[0512 F6 第十二片 `WhenEntryBody` / `SelectorScanState` 换行新选择器与 `if`/`else` 平衡双轨证明](../archive/specs/0512-f6-when-boundary-machine-proof.md)已随 PR #486 归档；[0511 `lang-lsp` 显式工作区 manifest 加载与诊断源码片段上下文](active/0511-lsp-workspace-manifest-and-diagnostic-context.md)为 in-progress；[0510 F6 第十一片词法 owner 栈与构造双轨证明](../archive/specs/0510-f6-lexical-owner-events-machine-proof.md)已按 PR #483 双轨 CI 验收归档；[0503 正式 CI 切换 D10 目录身份与 Scalar Owner 门禁为唯一产物锁多核执行器](../archive/specs/0503-d10-and-scalar-multicore-ci-gate.md)已按 PR #476 正式双宿主 CI 验收归档；[0502 双宿主 `Targeted Tests` 统一启用有限调试符号（`debug=1`）与独立缓存前缀](../archive/specs/0502-macos-limited-debug-ci.md)已按 PR #468 双宿主正式 `ci.yml`（run `45628362539`）验收并归档；[0501 收口 `editors/tree-sitter` 块与 Lambda 同行无分隔符语句漂移（TS-05 闭环）](../archive/specs/0501-ts05-block-separator-closure.md)已随 PR #470 合入并归档；[0500 F6 第五片 Pratt 运算符优先级、结合律与非结合链检出双轨证明](../archive/specs/0500-f6-pratt-precedence-machine-proof.md)、[0499 F6 第四片 `ElsePoisonTail` 缓存可靠与同行花括号保留双轨证明](../archive/specs/0499-f6-adjacent-poison-machine-proof.md)、[0498 F6 第三片 `GroupOwners` 词法深度与 `terminal_owner_events` 栈平衡双轨证明](../archive/specs/0498-f6-group-owners-machine-proof.md)与[0490 F6 首片 `angle_group_closers` 双轨机器证明（Lean 4 + Kani）与路径触发轻量 CI](../archive/specs/0490-f6-angle-group-machine-proof.md)已按 PR #477 全量 F6 双轨 CI（10 片 / 64 定理 / 24 harness）验收归档；[0497 正式 CI `Targeted Tests` 按独立套件拆分为并行矩阵作业](../archive/specs/0497-parallel-targeted-tests-ci.md)已按 PR #466 双宿主正式 `ci.yml`（run `45611921974`）验收并归档；[0496 正式 CI 切换 E2 Replay 与 E2 两源 Unit 为唯一产物锁多核执行器](../archive/specs/0496-formal-e2-ci-gate-switch.md)已按 PR #465 双宿主正式 `ci.yml`（run `45582820903`）验收并归档；[0495 E2 两源 Unit CI 门禁的可撤回影子试点与双宿主 A/B 对账](../archive/specs/0495-e2-two-source-ci-shadow-pilot.md)已按 PR #463 双宿主冷/热 A/B 与 8 项 P2 审阅修复验收并归档；[0494 F5 表面语法增量门禁脚本化校验与单测](../archive/specs/0494-f5-syntax-gate-script.md)、[0493 F4b 完整文件 Tree-sitter 差分路径触发轻量 CI 接入](../archive/specs/0493-f4b-tree-sitter-difftest-ci.md)、[0492 F6 第二片 `OrdinaryGroups` 栈计数不变量与 `GroupClosers::confirmed_closer` 水位单调性双轨证明](../archive/specs/0492-f6-ordinary-groups-machine-proof.md)与[0491 Tree-sitter 剩余已知文法漂移收口（TS-01/TS-02/TS-04）](../archive/specs/0491-tree-sitter-remaining-drift-closure.md)已按 PR #461 CI 全绿验收并归档；[0489 F2a 窄普通括号恢复原型评估与停止/反例契约见证](../archive/specs/0489-f2a-paired-paren-recovery-prototype.md)、[0488 Tree-sitter 已知文法漂移收口（TS-03/TS-05/TS-07）](../archive/specs/0488-tree-sitter-drift-closure.md)与[0487 F4c Formatter 往返全量 AST 投影差分扩展](../archive/specs/0487-f4c-formatter-roundtrip-expansion.md)已随 PR #458 合入并归档；[0486 四入口统一观察适配器与恢复/边界契约矩阵（F0b）](../archive/specs/0486-parser-observation-adapter.md)、[0485 F3c 18 级表达式运算符层级独立参考解析差分（F3c→F4a）](../archive/specs/0485-f3c-expression-difftest.md)、[0484 F3e 声明、类族与完整文件独立参考解析差分（F3e→F4a）](../archive/specs/0484-f3e-file-difftest.md)、[0482 独立参考词法机差分验证（F3b）](../archive/specs/0482-lexer-reference-difftest.md)与[0481 Tree-sitter 与 Rust 完整文件差分测试首片（F4b）](../archive/specs/0481-tree-sitter-difftest.md)已随 PR #456 / #457 合入并归档；[0480 新表面语法增量门禁接入提案与 Spec 模板（F5）](../archive/specs/0480-surface-syntax-incremental-gate.md)已按 PR #477 F5 CI 验收归档；[0479 显式词法块 `block { ... }` 与带括号调用跨行尾 lambda 附着](../archive/specs/0479-explicit-block-and-crossline-lambda.md)已验收归档；[0478 普通块表达式离线差分](../archive/specs/0478-independent-block-difftest.md)与[0477 Parser 与 Formatter 往返差分首片](../archive/specs/0477-parser-formatter-difftest.md)已随 PR #450 合入并经 PR #477 双宿主主 CI 复验归档；[0392 编译器分层复审与前端合同修复](active/0392-compiler-layered-review.md)已启动，阶段与发现按实证结项；[0380 deinit 析构体、多层字段借用、通用 Box 载荷与 MoveOnly 接收者迁入细化层](../archive/specs/0380-refine-deinit-nested-fields-and-box-payloads.md)、[0379 MoveOnly 局部可变重赋值与 MoveOnly 枚举 when 迁入细化层](../archive/specs/0379-refine-reassignment-and-move-enum-when.md)、[0378 复合 class 字段、通用 Rc 负载与智能窄化接收者迁入细化层](../archive/specs/0378-refine-class-fields-rc-and-null-views.md)、[0377 Box、递归装箱枚举与 Map 核心操作迁入细化层](../archive/specs/0377-refine-box-map.md)、[0376 顺序容器 for 遍历与运行时长度构造迁入细化层](../archive/specs/0376-refine-container-for-generate.md)、[0375 顺序容器迁入细化层](../archive/specs/0375-refine-sequential-containers.md)、[0374 所有权原语与 const val 物化迁入细化层](../archive/specs/0374-refine-ownership-primitives-const.md)、[0373 局部解构与整数区间 for 迁入细化层](../archive/specs/0373-refine-destructuring-range-for.md)、[0372 泛型 class 与泛型 Copyable enum 迁入细化层](../archive/specs/0372-refine-generic-class-enum.md)、[0371 整数、区间与文本原语迁入细化层](../archive/specs/0371-refine-integer-range-text.md)与[0370 lambda 体与局部 callable 迁入细化层](../archive/specs/0370-refine-lambda-bodies.md)为in-progress；[0368 文本字节基础](active/0368-text-byte-foundation.md)为in-progress、生产实现待验；[0360 String when refinement 消费](active/0360-string-when-refinement.md)为in-progress、官方CI待验；[0357 String when Unit 清理事实](active/0357-string-when-ownership-facts.md)为in-progress、CI待验；[0356 E3 `when` 家族](../archive/specs/0356-refine-when-family.md)已完成三步并归档；[0358 E3 赋值与 `Inout`](../archive/specs/0358-refine-assignment-inout.md)、[0359 E3 `Rc`](../archive/specs/0359-refine-rc.md)与[0361 E3 泛型实例与 value class](../archive/specs/0361-refine-generic-value-class.md)、[0362 E3 待交付实参](../archive/specs/0362-refine-pending-arguments.md)、[0363 closure scope 逃逸](../archive/specs/0363-closure-scope-escape.md)、[0364 E3 闭包家族](../archive/specs/0364-refine-closures.md)、[0365 闭包返回来源事实](../archive/specs/0365-closure-return-facts.md)已归档；[0291](active/0291-readonly-map-construction.md)保留有界交付待项；[0333静态Map调用](active/0333-static-map-callers.md)为approved、未实施；[0341统一Unit管线](active/0341-shared-lowering-core.md)为in-progress，按 Guide v0.46 推进单文件/project 共用 compilation-unit 检查和代码生成；helper 抽取只作迁移步骤，能力差异与通用 lowering 对账仍开放。Map双分量借用遍历已按[0331有限合同](../archive/specs/0331-map-borrowed-iteration.md)验收归档，原调用/ABI前置分别保留。
- owned source单条件Continue与Return已分别由0312/0314有界验收；更宽控制流保持独立边界。
- [当前实现边界](../architecture/README.md)：Map 的代表场景、证据层级与未评估组合见 [Map 场景矩阵](../architecture/map-native-execution.md#编号场景与保留边界)。

### 本轮 M2B 实用化收尾

2026-10-14 从 actual-main `16b4464f4d012eb4813e264b480de4198520aeee`
（tree `45ab7de3c9dee1996a108ff9d3d1b748e7c84621`（对应提交 [`16b4464f4d`](https://github.com/Halckon/Koven/commit/16b4464f4d012eb4813e264b480de4198520aeee)））冻结的三片现已完成有界交付。
最终整合输入为 actual-main `b43a475b46c677295254f77d640051dd8edae828`
（tree `57a237d13b1deeab0d5d82ff7bf84800828e2a29`（对应提交 [`b43a475b46`](https://github.com/Halckon/Koven/commit/b43a475b46c677295254f77d640051dd8edae828)））。以下只关闭本轮有限清单，
不表示广义 M2B、v1 标准库或全部 Guide 能力完成，也不自动批准后继语义或 Spec。

- [x] single 普通 Borrow 非泛型 value-class 只读方法：[0316](../archive/specs/0316-single-readonly-value-methods.md)已完成真实红测、有界修复、归档及 main 交付。首片限 owned Int/Boolean 结果；unit 直接字段由0309既有支持，不算新增能力。
- [x] 范围绑定函数内的 `&&`/`||`：[0317](../archive/specs/0317-range-normal-short-circuit.md)已完成同根词法 scope、已建立描述符后的单层正常短路，并与0316只读 receiver 联合验收；归档及 main 交付完成。
- [x] return operand 内 Map 最后使用：[0318](../archive/specs/0318-map-return-operand-last-use.md)已完成 temporary Array<Int>、单 Map、单条件 Return 与互补 Fallthrough、owned Int 的有界提前清理，保留原 CallReturn ASAP 点；归档及 main 交付完成。
- [x] 最终代表联合验收：上述精确 main 的 [CI38547506105](https://github.com/Halckon/Koven/actions/runs/38547506105) attempt 1 完整 success，reuse=false，15 jobs 实际成功、1 个 PR 专属 marker 合法 skipped；双宿主逐名555 codegen、50 CLI、22 frontend通过，双 preview 包摘要/manifest/成员与每宿主12条独立安装命令已核验。各入口及正反例范围仍以对应合同和下表为限。
- [x] 已知边界有明确去向：下表将当前拒绝与本轮延期分开记录；“已决定延期”只关闭范围决定，不表示功能已实现。未评估、未运行、失败、filtered、ignored 不计通过，代表场景不等于全部笛卡尔积。

联合验收包含 single、unit basic/constant 及0317适用的 provider 正逆序。0318的
[cardinality fixture](../../crates/lang-codegen/tests/fixtures/map-return-last-use-0318/cardinality.ko)
仅由[三个 native 测试入口](../../crates/lang-codegen/src/native/unit_map_operand_last_use_tests.rs)分别执行；
没有同 fixture 的公开 CLI 验收。50 CLI 是范围/只读方法代表，不向 Map fixture 或所有组合外推。
独立 SSA oracle 核 owner/loan 身份、清理次序和正常回边；stdout 不当动态释放计数。
0317三轮历史云验收误跑 counted 的[更正](../archive/specs/0317-range-normal-short-circuit.md#6-云验收范围更正2026-10-14)
已由[PR99](https://github.com/Halckon/Koven/pull/99)合入；原日志和原计数保留，不伪造扣减后验收。
0318云端555名单精确排除该1项，远端 CI 额外执行的 counted 单列，不混入555；macOS既有 LLDB ignored 不计通过。

#### 保留边界与去向

下列拒例均来自正常源码，测试锁定真实诊断及对应 Span；只描述列出的入口与组合。
指向固定提交的 Single 链接记录历史边界，不表示现行 Unit 仍走该实现。
这些实现扩展尚无新编号合同，须另立有界 Spec 后实施，不因本清单取得实施授权。

| 保留范围 | 当前拒绝点与测试 | 去向/理由 |
|---|---|---|
| 0316 single 的 own/Inout、泛型或普通 class receiver、非 Int/Boolean owned 结果 | [readonly_receiver](https://github.com/Halckon/Koven/blob/8207b21266dc1228e0ee6d912ae27f4f010ac6af/crates/lang-codegen/src/ssa/lower_frontend/field_replace.rs) `admitted`；[边界测试](https://github.com/Halckon/Koven/blob/8207b21266dc1228e0ee6d912ae27f4f010ac6af/crates/lang-codegen/src/ssa/single_readonly_method_tests.rs) `readonly_keeps_receiver_and_result_boundaries` 锁调用处 `UnsupportedNode` | 延期；不同 receiver/返回 ABI 不从本片继承 |
| 0316 single 的借用返回别名、字段/nullable/iteration receiver 与 this.String 字段操作 | 同一 receiver/view gate；同份边界测试的 borrow-result、grouped-field、nullable、iteration、String-field 各例锁调用或 `this.text` | 延期；需独立派生 loan/CFG 与字段合同，不能按同类型猜来源 |
| 0317 嵌套/hidden CFG、binding 前后、多根、新 binding、循环/lambda/control exit | [borrow_result_support.rs](../../crates/lang-codegen/src/ssa/borrow_result_support.rs) `short_circuit::allows`/`normal_tree`；[边界测试](../../crates/lang-codegen/src/ssa/range_lowering_tests/local_short_circuit_boundary.rs) `nested_and_hidden_cfg`、`scope_and_roots`、`loop_lambda_and_control_exit` 对应 `range_short_circuit_boundary_*` | 延期；当前仅既有同根词法 scope 内的单层正常表达式，不泛化 NLL/CFG |
| 0317 own MoveOnly/Inout 调用、receiver 效果、外层实参或 RHS 新 range metadata | 同份短路边界测试 `owning_and_inout_calls`、`receiver_effects`、`range_creation_and_aliases`、`outer_call_effects_and_new_metadata_prefix`；`call_allowed`/整树准入保持 `UnsupportedNode` | 延期；新条件交付/metadata 需单独证明。Nothing/借用结果非法例另锁 frontend `L0085`/`L0164`，不冒充 backend gate |
| 0318 新 ASAP 分支的 List、owned/Borrow Array、两个 Map 或 Boolean 返回 | [map_loop_owner.rs](https://github.com/Halckon/Koven/blob/8207b21266dc1228e0ee6d912ae27f4f010ac6af/crates/lang-codegen/src/ssa/lower_frontend/map_loop_owner.rs) 的 provider/source/type/phi 候选门；[边界测试](../../crates/lang-codegen/src/ssa/lower_frontend_map_operand_last_use_tests.rs) `extended_provider_and_result_shapes_are_rejected`、`two_maps_and_borrowed_array_are_rejected`（均带 `map_operand_last_use_` 前缀）锁 `UnsupportedNode(cache)` | 延期；仅限制新提前清理分支，不撤回旧普通 Return 已支持的 provider/多 Map 场景 |
| 0318 相同 guard 但 call 在 operand 外、operand 内 checked 算术 Abort | [carrier.rs](https://github.com/Halckon/Koven/blob/8207b21266dc1228e0ee6d912ae27f4f010ac6af/crates/lang-codegen/src/ssa/lower_frontend/map_loop_owner/carrier.rs) 活动 Return 身份及完整 start→drop→Return CFG；同份测试 `same_guard_outside_return_is_rejected` / `checked_operand_abort_path_is_rejected` 分别锁 `UnsupportedNode(cache)` / `MissingFact(cache)` | 延期；前者真实 P3 候选不能替代活动身份，后者 Abort 路径不满足全部后继到达 Return；不延迟 ASAP 或放松 gate |
| 直接 owned nullable remove 返回、独立 nullable factory、外围 Resource、多/混合退出 | [Return controls](../../crates/lang-codegen/src/ssa/lower_frontend_map_return_controls_tests.rs) 与上述 operand tests 的 `map_operand_last_use_no_map_nullable_control` 保留独立拒例；分别锁 cache、factory 声明或 outer 的原诊断 | 延期；前两者非一般 nullable 工厂/返回能力，Resource 去掉 Map 仍拒；各自需独立 owner/退出证明 |

更广处置仍从[Map矩阵](../architecture/map-native-execution.md#编号场景与保留边界)、
[范围能力门](../architecture/range-local-control-flow.md)与[普通借用后继](../architecture/synchronous-borrow-result-arguments.md)查询。
广义 CFG/NLL、Inout 来源、N1b、Option、consume、通用 Clone、条件/多来源及借用存储/逃逸不捆入本轮；
它们不是上述代表拒例的全域推论。需要 Guide 变化的候选须另形成版本并取得明确启用确认。
List/Map 尚未选定的高层基础 API、forEach/map/filter 与 file IO 留后续 v1 独立里程碑，
尚未据此建立新 Spec；已有顺序迭代及 take/drop/dropLast 不重新列待做，原有 draft/candidate 状态不变。
后继A的[0319 最终类型消费准入](../archive/specs/0319-final-type-admission-diagnostics.md)已按实现head双宿主物理CI有界验收归档，并经归档head CI后合入main；
随后B [0320 Enum case Borrow实参分类](../archive/specs/0320-enum-case-borrow-categories.md)已由PR102交付；
C [0321 List MoveOnly交付记账](../archive/specs/0321-mutable-list-element-delivery.md)已按实现head双宿主CI有限归档，
原p38的single/project、basic/constant普通源码矩阵通过，归档head CI及main交付仍待。
A/B/C三个核心缺陷仅按各自合同有界闭合，不表示整份review或v1全部完成；Resource/deinit、新出口、
通用循环和其他容器/API仍按原能力边界及独立后继处理。

### 生态安装切片

- [0345 本地 preview 版本管理](../archive/specs/0345-preview-version-manager.md)：M1-S8 本地包首片已验收归档，不依赖 v0.46；三个示范程序联合验收仍待后继。

### 近期交付

- [SPEC-0483](../archive/specs/0483-f3d-reference-difftest.md)：F3d 与 SPEC-0479 独立参考解析差分的组合矩阵和负对照已通过双宿主 CI，验收见 PR #455。

- [0451–0453 批次有界交付](../archive/specs/0453-lang-codegen-remaining-leaf-and-llvm-shells-batch-retirement.md#5-修订验收与有界收尾)：用户批准保留34个职责模块，原全部删除/固定文件数目标未达成、不再作为本次验收条件；代码 `4de26bdc` 的 PR CI 43617727147 已全绿。归档 head 检查及合并另验，不关闭整个 E3。

- [0454 直线标量默认路由](../archive/specs/0454-refine-untriggered-linear-scalars.md)：最终代码 `81864b03` 的 [PR #424 CI](https://github.com/Halckon/Koven/actions/runs/43605797887) 已通过双宿主及 Preview 独立消费验收，按用户授权有界归档；归档 head CI 与实际合并另验，不表示整个 E3 完成。

- [0331 Map双分量借用遍历](../archive/specs/0331-map-borrowed-iteration.md)：H `7c38bcf3` 完成冻结普通联合门、完整[PR119实现CI](https://github.com/Halckon/Koven/actions/runs/39217973375)与三产物独审；原失败/独立调用与ABI前置及Mac partial保留。此为最小归档，归档头CI与正常merge/main状态另验，不称已合并。

- [0329](../archive/specs/0329-integer-range-iteration.md)：[PR115实现CI](https://github.com/Halckon/Koven/actions/runs/38878529450/attempts/1)双host37exact各1通过，15实际success/1路径skip、非复用；Linux校准pass/macOS partial，归档head CI/main待验。
- [0328](../archive/specs/0328-integer-range-values.md)：[PR114实现CI](https://github.com/Halckon/Koven/actions/runs/38861894139/attempts/1)15实际success、1路径skip、非复用；双host36exact各1通过，Holder校准正确检出，macOS partial限制保留；归档head CI/main待验。

- [0326](../archive/specs/0326-closed-control-branch-join.md)：[PR112联合CI](https://github.com/Halckon/Koven/actions/runs/38838072417/attempts/1)15实际success、1路径skip、非复用，双host39exact各1通过；封闭join有界归档，声明终止性后继仍由作者跟踪，归档head CI/main待验。

- [0325](../archive/specs/0325-simple-variable-assignment-types.md)：[PR111实施CI](https://github.com/Halckon/Koven/actions/runs/38834828940/attempts/1)15实际success、1路径skip、非复用，双host21exact各1通过；仅简单变量赋值与readonly义务；归档head CI通过并由PR111合入main `aa42bdc5`，main CI另核。

- [0324](../archive/specs/0324-final-admission-user-messages.md)：[PR109整合CI](https://github.com/Halckon/Koven/actions/runs/38734960861/attempts/1)15实际success、1范围skip、非复用，双宿主20精确目标逐项通过；只改用户措辞并保留0323修复，归档head CI/main交付待核。

- [0323](../archive/specs/0323-final-admission-static-recovery.md)：[PR108实现CI](https://github.com/Halckon/Koven/actions/runs/38714525342/attempts/1)15实际success、1范围skip、非复用，双宿主15精确目标逐项通过；仅静态角色诊断恢复，已由PR108正常合入actual main `1409ff85`，main CI另行核验。

- [0321](../archive/specs/0321-mutable-list-element-delivery.md)：[PR105实现CI](https://github.com/Halckon/Koven/actions/runs/38692676541/attempts/1)15个job成功、Tree-sitter范围skip，非复用；新增9目标两宿主逐名通过，独立consumer各12命令/清理通过。归档head CI、合并授权及main交付待；旧环境失败保留。

- [0322](../archive/specs/0322-preview-libxml2-host-compatibility.md)：[PR106实现CI](https://github.com/Halckon/Koven/actions/runs/38677370915/attempts/1)16/16成功；仅固定两修订，真实Ubuntu `.10→.9` 差hash及双宿主各12命令/清理通过。已由[PR106](https://github.com/Halckon/Koven/pull/106)合入main `29657994`，[main CI](https://github.com/Halckon/Koven/actions/runs/38688635054/attempts/1)通过；不表示反方向实跑或来源认证。

- [0320 Enum case Borrow实参分类](../archive/specs/0320-enum-case-borrow-categories.md)：[PR102实现CI](https://github.com/Halckon/Koven/actions/runs/38605435497/attempts/1)在实际head `7a305bd7`通过完整物理CI；双宿主新FE5逐名验收，本地46普通目标与CI-only设施分账，保留原红史；已作有界归档并由[PR102](https://github.com/Halckon/Koven/pull/102)合入main `7c348e70`；旧main环境失败记录保留，不追写为成功。

- [0319 最终类型消费准入](../archive/specs/0319-final-type-admission-diagnostics.md)：[PR101实现CI](https://github.com/Halckon/Koven/actions/runs/38588845331/attempts/1)在实际head `5f12af1d` / base `18865460` 16/16 jobs成功、reuse=false；双宿主新final target各13/13，check/clippy/组合及双preview通过后有界归档。保留[首次CI](https://github.com/Halckon/Koven/actions/runs/38587442021)的103/104选择数失败及targeted skipped、本地诊断/常量回归/格式失败；[归档head CI](https://github.com/Halckon/Koven/actions/runs/38592462711)合法复用该实现证据后通过，PR101已合入实际main `a0f5f8ac`；[main CI](https://github.com/Halckon/Koven/actions/runs/38592817579/attempts/1)已成功，15个job实际执行成功，1个PR-only证据job按条件跳过。

- [0318 Map return operand 最后使用](../archive/specs/0318-map-return-operand-last-use.md)：[实现CI a2](https://github.com/Halckon/Koven/actions/runs/38541560041/attempts/2)在head `f89d466c` / base `878801a3` 双宿主555 codegen、50 CLI、22 frontend与preview验收通过；7前置继承a1、8项a2实际执行，a1基础设施取消保留；[归档CI](https://github.com/Halckon/Koven/actions/runs/38545555262)成功，[PR98](https://github.com/Halckon/Koven/pull/98)合为main `10e41fb6`。其[main CI38546079533](https://github.com/Halckon/Koven/actions/runs/38546079533)仍为 cancelled：15个实际 jobs 成功，仅 PR marker 占位被 main 并发取消；后续 `b43a475b` 的完整 success 见上方联合验收，不倒写前一 run。

- [0317 同根范围正常短路](../archive/specs/0317-range-normal-short-circuit.md)：[新base物理CI](https://github.com/Halckon/Koven/actions/runs/38535052886)在base `3661d682` / head `5445f38b` 双宿主逐名429 codegen、50 CLI、22 frontend及preview独立安装通过，已按有界合同归档；[PR97](https://github.com/Halckon/Koven/pull/97)归档head已验收并合为main `878801a3`，[main CI](https://github.com/Halckon/Koven/actions/runs/38539127724)成功。旧baseCI38531927614仅保留历史证据。云端三轮 counted 误执行与[PR99更正](https://github.com/Halckon/Koven/pull/99)已随main `b43a475b`交付，不将原302/429整批称为合规普通云验收。

- [0316 single value-class 只读方法](../archive/specs/0316-single-readonly-value-methods.md)：[实现CI](https://github.com/Halckon/Koven/actions/runs/38528485581)双宿主逐名核验本片52、共享70、CLI4与frontend22项通过；[PR96](https://github.com/Halckon/Koven/pull/96)按有界合同归档，原失败/receiver来源边界保留；已合为main `3661d682`，[main CI38532630912](https://github.com/Halckon/Koven/actions/runs/38532630912)成功。

以下0308–0315于2026-10-14按 GitHub 的 merged 状态、精确归档 head 与各自 merge SHA 的 run 重新核对。
归档 CI 与 actual-main push CI 均已成功；实现物理测试、归档复用和 main 执行仍是不同证据层。
这里只同步当前交付，不改写历史 Spec 中当时的失败、待验说明或未覆盖范围。

- [0315 范围绑定 Int 比较](../archive/specs/0315-range-int-comparisons.md)：[实现CI](https://github.com/Halckon/Koven/actions/runs/38506286229)双宿主562项逐名通过，CLI漏选修正与首轮失败保留；[归档CI](https://github.com/Halckon/Koven/actions/runs/38508400029)成功，[PR94](https://github.com/Halckon/Koven/pull/94)合为main `16b4464f`，[main CI](https://github.com/Halckon/Koven/actions/runs/38513548543)成功。

- [0314 owned Sequential source 条件 return](../archive/specs/0314-owned-source-conditional-return.md)：[实现CI](https://github.com/Halckon/Koven/actions/runs/38501870863)双宿主117新增与241共享去重目标逐名通过（交集27），独立preview安装链通过后有界归档；[归档CI](https://github.com/Halckon/Koven/actions/runs/38503977044)成功，[PR93](https://github.com/Halckon/Koven/pull/93)合为main `cedbe73e`，[main CI](https://github.com/Halckon/Koven/actions/runs/38505478388)成功。

- [0313 single Map 条件 return](../archive/specs/0313-single-map-conditional-return.md)：[实现CI](https://github.com/Halckon/Koven/actions/runs/38483423039)双宿主230联合目标逐名通过后有界归档；Return无phi incoming，owned-source Return旧拒由0314独立修复；[归档CI](https://github.com/Halckon/Koven/actions/runs/38485667518)成功，[PR92](https://github.com/Halckon/Koven/pull/92)合为main `934b6590`，[main CI](https://github.com/Halckon/Koven/actions/runs/38487002306)成功。

- [0312 owned Sequential source 条件 continue](../archive/specs/0312-owned-source-conditional-continue.md)：[实现CI](https://github.com/Halckon/Koven/actions/runs/38433956651)双宿主32项新增及3项改名旧回归有界验收，保留单owner单loop、fresh独立实例及原失败边界；[归档CI](https://github.com/Halckon/Koven/actions/runs/38437528988)成功，[PR91](https://github.com/Halckon/Koven/pull/91)合为main `51f30090`，[main CI](https://github.com/Halckon/Koven/actions/runs/38482002922)成功。

- [0311 single Map 条件 continue](../archive/specs/0311-single-map-conditional-continue.md)：[实现CI](https://github.com/Halckon/Koven/actions/runs/38420920418)双宿主24项逐名有界验收，保留source范围修订、原红测与隔离纠正；[归档CI](https://github.com/Halckon/Koven/actions/runs/38425132312)成功，[PR90](https://github.com/Halckon/Koven/pull/90)合为main `8e0ce49d`，[main CI](https://github.com/Halckon/Koven/actions/runs/38426712468)成功。

- [0310 single Map 条件 break](../archive/specs/0310-single-map-conditional-break.md)：[实现CI](https://github.com/Halckon/Koven/actions/runs/38407747517)双宿主13项逐名有界验收，保留unit dead与扩展退出/seed边界；[归档CI](https://github.com/Halckon/Koven/actions/runs/38411919960)成功，[PR89](https://github.com/Halckon/Koven/pull/89)合为main `614a7a7f`，[main CI](https://github.com/Halckon/Koven/actions/runs/38412890083)成功。

- [0309 普通 Borrow value-class 字段](../archive/specs/0309-borrow-value-class-fields.md)：[实现CI](https://github.com/Halckon/Koven/actions/runs/38397786167)双宿主有界验收，保留字段读取、同步child loan与相邻拒绝边界；[归档CI](https://github.com/Halckon/Koven/actions/runs/38401678053)成功，[PR88](https://github.com/Halckon/Koven/pull/88)合为main `162e8e5d`，[main CI](https://github.com/Halckon/Koven/actions/runs/38402505848)成功。

- [0308 普通泛型 String 回归](../archive/specs/0308-generic-string-consumer-regression.md)：[实现CI](https://github.com/Halckon/Koven/actions/runs/38390525995)双宿主有界验收，生产零改、本地stub误执行纠正保留；[归档CI](https://github.com/Halckon/Koven/actions/runs/38394071178)成功，[PR87](https://github.com/Halckon/Koven/pull/87)合为main `cf7f8ede`，[main CI](https://github.com/Halckon/Koven/actions/runs/38396607970)成功。

- [0307 同步 Borrow 实参消费](../archive/specs/0307-synchronous-borrow-result-arguments.md)：[PR85](https://github.com/Halckon/Koven/pull/85) 已有界归档并合入 main `557e3684`；[actual-main CI](https://github.com/Halckon/Koven/actions/runs/38382922981) 成功，首轮失败保留。
- [0306 混合 Value 借用返回](../archive/specs/0306-mixed-value-borrow-result.md)：[PR84](https://github.com/Halckon/Koven/pull/84) 已合入 main `967bf98e`，[actual-main CI](https://github.com/Halckon/Koven/actions/runs/38368833991) 成功；首轮失败保留，M2B 后继开放。
- [0305 多 Borrow 参数](../archive/specs/0305-multi-parameter-borrow-result.md)、[0304 库存声明](../archive/specs/0304-spec-archive-inventory.md)：已完成各自有界交付；历史追溯从 [Archive](../archive/README.md) 进入。
- 0297/0300/0299/0298 首片均已合入并通过各自 actual-main CI：[PR78](https://github.com/Halckon/Koven/pull/78) / [38228159089](https://github.com/Halckon/Koven/actions/runs/38228159089)、[PR79](https://github.com/Halckon/Koven/pull/79) / [38259510177](https://github.com/Halckon/Koven/actions/runs/38259510177)、[PR80](https://github.com/Halckon/Koven/pull/80) / [38275520368](https://github.com/Halckon/Koven/actions/runs/38275520368)、[PR81](https://github.com/Halckon/Koven/pull/81) / [38327500616](https://github.com/Halckon/Koven/actions/runs/38327500616)。广义范围未随首片关闭。

### 候选与导航

- [v0.43 广义后继](drafts/v0.43/README.md#0298首片之外的开放后继)：0298 更广表达式/控制流/循环仍为候选；0292 consume 保持原 draft。
- [v0.44 候选](drafts/v0.44/README.md)：0291 已重基为 active，版本目录只保留阶段路由；[Proposals](../proposals/README.md) 不自动批准实施，P2 预算继续延期。
- [v0.46 候选](drafts/v0.46/README.md)：当前无草案；[0350 E3 细化层与 nullable 试点](../archive/specs/0350-ownership-refinement-nullable-pilot.md)已验收归档。
- [演进历史基线](evolution-status.md) / [工程方法](../development/README.md)：前者保留历史检查点，当前交付只在本节维护。
- [冻结库存](inventory.md)：active/archive 的独立声明与漏项检测，不由目录扫描自动生成。
- [依赖图](dependency-graph.md) / [SVG](dependency-graph.svg)：由 `scripts/gen_spec_dag.py` 生成拓扑，不承载验收状态。

## 版本与历史导航

- [v0.43 首片与后继合同](drafts/v0.43/README.md)
- [v0.44 候选合同](drafts/v0.44/README.md)
- [v0.46 候选合同](drafts/v0.46/README.md)
- [v0.79 候选合同](drafts/v0.79/README.md)（语义前置未启用）

- [v0.40](drafts/v0.40/README.md)：v0.40 已继承的三项规则实施入口；v0.41引入并由现行版本继承的 move literal 澄清由 SPEC-0279 验收
- [v0.36](drafts/v0.36/README.md)：常量 Phase 2/3/4 已完成
- [v0.37](drafts/v0.37/README.md)：0179/0211/0212 已归档；0182本机补强证据按需从archive追溯
- [完成 Spec Archive](../archive/specs/README.md)：595 份 `done`/`superseded`，只在追溯时读取
- [Proposals](../proposals/README.md)：尚未启用的候选，不因本批归档取得规范地位

## PR439 有界收口

SPEC-0466–0476按代码4d3f9068的[精确PR CI43728630323](https://github.com/Halckon/Koven/actions/runs/43728630323)验收归档，active21→10/archive432→443；历史超限21→2，退休19根。用户批准剩余file_parent与sibling_shared_loans后续治理，不改两例外，不宣称E3或188路径正文审计完成。归档头CI及普通合并身份从[PR439](https://github.com/Halckon/Koven/pull/439)追溯；归档不等于此刻已合并。

## 生命周期

```text
draft → approved → in-progress → done
  │                                  └→ archive/specs/
  └─ blocked 时保持 draft
```

- 编号在 active、drafts 和 archive 间全局唯一且不复用
- 前置 Spec 必须 `done`、前置 ADR 必须 `accepted`、语义 Guide 必须已启用，才能进入 active
- `done` 前逐条记录验收及实际命令；未执行、失败、filtered、ignored 与后继修复分别留证
- 状态迁移、路径迁移、索引与冻结 inventory 同批更新；原验收历史不重写
- 一个 Spec 只定义一个 Goal；长期架构理由写 ADR，完整语义链接 Guide

新建草案使用 [TEMPLATE.md](TEMPLATE.md)，放入 `drafts/` 或对应未启用版本子目录。

- [0347 本地 Kovenlings](../archive/specs/0347-local-kovenlings.md)：基于 v0.45 已验收能力的两道本地练习；双宿主真实验收已通过并归档。

- [0348 API 声明索引](../archive/specs/0348-api-documentation.md)：v0.45 解析器导出与既有教程示例验证首片。

[0366 文本与同步 IO 规范启用](../archive/specs/0366-text-io-guide.md)记录 v0.47 完整迁移，不能作为生产能力完成证据。

[0367 String 长度不变量](../archive/specs/0367-string-length-invariant.md)已完成创建边界验收并归档；公开文本 API 仍待后继交付。
