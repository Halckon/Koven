# Active Specs

> **性质**：当前变更索引 · **状态**：current · **读取时机**：查找已批准或实施中的 Goal 时 · **唯一真源**：本目录 Spec

[SPEC-0963：L11 泛型资源轨道核对与 p27_thread 语料勘误](0963-l11-p27-reconcile.md)。

[SPEC-0964：owned Elvis 作调用实参、在循环体内与读取收窄局部的回退](0964-elvis-value-delivery.md)。

[SPEC-0961：字段投影 receiver 与元素字段实参的内部错误](0961-element-place-internal-errors.md)。

[SPEC-0962：Comparable 的 Char、浮点实例与 String 排序](0962-comparable-char-float-string.md)。

[SPEC-0953：Linux ASan/LSan 覆盖全部 run_ok probe](0953-sanitizer-all-run-ok.md)。

[SPEC-0954：可空标量主体的 when 与调用临时值的 `?.` 接收者](0954-nullable-when-and-temporary-safe-member.md)。

[SPEC-0951：泛型 class 的 companion 泛型工厂原生构建](0951-generic-companion-factory.md)。

[SPEC-0945：Result 活动 String? 载荷的直接判空](0945-result-nullable-string-payload-test.md)。

[SPEC-0943：可失败资源观察后的条件消费](0943-conditional-resource-observation.md)。

[SPEC-0946：普通类的可空标量字段布局](0946-nullable-scalar-class-field.md)。

[SPEC-0940：普通借用接收者与具名 Result 清理的 Refine 路由](0940-ordinary-receiver-and-result-cleanup-refine.md)。

[SPEC-0934：普通 class 的字段返回清理与 String 插值借用](0934-ordinary-class-return-and-string-interpolation.md)。

[SPEC-0933：条件分支消费资源接收者及 Result 错误退出](0933-conditional-resource-result-propagation.md)。

[SPEC-0932：MoveOnly Result 传播与借用 class 字段实参的 Refine 支持](0932-refine-result-class-and-field-reborrow.md)。

[0464 Native 接口/委托与接收者测试领域](../../archive/specs/0464-native-interface-and-receiver-test-domains.md)与[0463 Ownership operation/lowering 领域](../../archive/specs/0463-ownership-operation-and-lowering-domains.md)成组本地提交、统一验证后集中push同PR #433，不改断言或准入；adapter 的单体分发函数不在本批机械搬迁范围。
[SPEC-0567 v1 双宿主验收证据首片](0567-v1-release-evidence.md)在实施。
[SPEC-0818：静态 companion 函数的原生调用](0818-static-companion-native.md)。
[SPEC-0858：L21 的 Unit 结果载荷](0858-unit-result-carrier.md)。
[SPEC-0859：L21 的 String 错误 Result 进程入口](0859-result-process-entry.md)。
[SPEC-0861：L21 的直接名义 Display 进程入口](0861-nominal-result-display.md)。
[SPEC-0862：内建 Result 的原生错误传播](0862-result-propagation-native.md)。
[SPEC-0860：嵌套 Copyable 枚举的结构等值](0860-nested-enum-equality.md)。
[SPEC-0863：八种整数的 Map 键](0863-integer-map-keys.md)。
[SPEC-0865：结构化 value class 的 Map 键](0865-structural-map-keys.md)。
[SPEC-0864：`kovenc run` 转发失败时保留子进程退出状态](0864-run-child-exit-forwarding.md)。
[SPEC-0857：Map 中缀包含性检查](0857-map-membership.md)。
[SPEC-0866：Result 传播 Copyable 名义错误值](0866-copyable-nominal-result-error.md)。
[SPEC-0867：Result 后缀传播的标量和拥有型枚举错误](0867-result-propagation-payloads.md)。
[SPEC-0868：整数 Range 的 Map 键](0868-integer-range-map-keys.md)。
[SPEC-0869：浮点顺序容器与 Map 值的原生存储](0869-floating-container-storage.md)。
[SPEC-0870：Map 可空标量的非终止访问](0870-nullable-scalar-map-values.md)。
[SPEC-0873：Copyable 顺序容器 getOrNull](0873-copyable-container-get-or-null.md)。
[SPEC-0874：顺序容器 getOrNull 的 Unit 与 Copyable 枚举](0874-copyable-get-or-null-unit-enum.md)。
[SPEC-0876：顺序容器 getOrNull 下标中的 Result 传播](0876-result-propagation-in-container-index.md)。
[SPEC-0877：Float 与 Double 的 Display 文本](0877-float-display.md)。
[SPEC-0878：无库缓冲的 stderr 写入与刷新](0878-unbuffered-stderr.md)。
[SPEC-0879：基础数学 koven.math](0879-basic-math.md)。
[SPEC-0880：constructor 类型实参先读 expected type](0880-construction-expected-first.md)。
[SPEC-0881：Float 与 Double 常量](0881-float-constants.md)。
[SPEC-0882：浮点与整数的显式转换](0882-float-integer-conversions.md)。
[SPEC-0883：Char 码点](0883-char-code-points.md)。
[SPEC-0884：Guide v0.54–v0.60 新能力的 conformance 探针](0884-v2-feature-probes.md)。
[SPEC-0885：整数字面量随对侧定型](0885-literal-operand-typing.md)。
[SPEC-0886：koven.text 字节级查询与 parseInt](0886-text-queries.md)。
[SPEC-0887：Box 访问面与 case 类型测试措辞同步](0887-guide-box-case-sync.md)。
[SPEC-0888：tour 数值与文本示例及 README 实测校正](0888-tour-numbers-text.md)。
[SPEC-0890：已有主体诊断时保留 deferred 成员根因](0890-deferred-member-diagnostic.md)。
[SPEC-0889：thread 结果类型统一为 T](0889-thread-result-type.md)。
[SPEC-0895：受限线程 API 归入 koven.concurrent](0895-koven-concurrent-package.md)。
[SPEC-0896：Equatable 泛型上界](0896-equatable-bound.md)。
[SPEC-0897：相等运算的 Equatable 准入](0897-equality-capability.md)。
[SPEC-0898：project manifest 语言版本字段](0898-project-language-version.md)。
[SPEC-0899：教程补充 Equatable 上界与语言版本字段](0899-tour-equatable-bound.md)。
[SPEC-0900：Comparable 泛型上界](0900-comparable-bound.md)。
[SPEC-0901：更新 fresh publication 回滚测试的不支持见证](0901-fresh-publication-witness.md)。
[SPEC-0906：koven.text trim 系列](0906-text-trim.md)。
[SPEC-0907：koven.text toCharArray](0907-text-to-char-array.md)。
[SPEC-0911：编译管线运行在固定大栈线程](0911-compiler-thread-stack.md)。
[SPEC-0908：Rc 载荷 String 字段作为拼接操作数](0908-rc-payload-string-operand.md)。
[SPEC-0909：`?` 失败边结束待定调用借用与活动视图](0909-propagation-pending-call-loans-and-views.md)。
[SPEC-0910：V1 验收程序源对齐现行 Guide](0910-v1-program-source-alignment.md)。
[SPEC-0912：lambda 与 callable view 的 inout 参数](0912-inout-lambda-parameters.md)。
[SPEC-0913：koven.text StringBuilder 与 buildString](0913-string-builder.md)。
[SPEC-0941：借入数组写入与活动 Result 字段的 Refine 支持](0941-refine-array-write-result-field.md)。
[SPEC-0952：多层成员路径字段赋值的 Refine 支持](0952-nested-field-assignment.md)。
[SPEC-0947：object 成员调用与后缀 `?` 同处一个函数的 Refine 支持](0947-try-on-object-member-call.md)。
[SPEC-0914：无参 lambda 尾值参与泛型推导](0914-lambda-tail-inference.md)。
[SPEC-0927：NET0 socket owner、release token 与平台适配层](0927-net0-socket-owner-adapter.md)。
[SPEC-0971：NET1 同步 TCP 流](0971-net1-tcp-stream.md)。
[SPEC-0992：NET2 同步未连接 UDP](0992-net2-udp-datagram.md)。
[SPEC-1031：NET3 已连接 UDP 与区间读写](1031-net3-udp-connect-range-write.md)。
[SPEC-1032：NET3 主机名解析](1032-net3-host-resolution.md)。
[SPEC-1033：NET3 带 scope 的 IPv6 地址](1033-net3-scoped-ipv6.md)。
[SPEC-1034：NET3 socket 超时运行时](1034-net3-timeouts-runtime.md)。
[SPEC-0931：安全调用 `?.`（Copyable 结果切片）](0931-safe-member.md)。
[SPEC-0935：MoveOnly enum 的消费式匹配](0935-enum-payload-consume.md)。
[SPEC-0937：tour 补齐安全调用、文件读写与线程 channel](0937-tour-refresh.md)。
[SPEC-0938：标准错误类型实现 Display](0938-std-errors-display.md)。
[SPEC-0944：可实测的已知限制页](0944-known-limitations.md)。
[SPEC-0942：koven.io.stdin.readLine](0942-stdin-read-line.md)。
[SPEC-0966：可信扩展声明统一基底](0966-trusted-extensions.md)。
[SPEC-0967：lambda 结果参与泛型推导（S2）](0967-lambda-result-inference.md)。
[SPEC-0968：非空 mapOf / mutableMapOf（S6）](0968-non-empty-map-of.md)。
[SPEC-0969：koven.system.exitProcess](0969-exit-process.md)。
[SPEC-0980：owned 集合算法 S3 批次 A](0980-collection-algorithms-batch-a.md)。

[SPEC-0973：顺序容器包含性 in / !in（F7）](0973-sequential-container-membership.md)。

[SPEC-0974：koven.math 的 pow 可信扩展](0974-math-pow-extensions.md)。
[SPEC-0972：forEach 与集合高层基础 API（L16）](0972-foreach-high-level-api.md)。
[SPEC-0894：F6 codegen 内核与 v1 刷新分支语义对齐](0894-f6-codegen-kernel-refresh-alignment.md)。
[SPEC-0892：普通泛型 class 的 MutableList 字段布局](0892-generic-mutable-list-field-layout.md)。
[SPEC-0893：Char 主体的 when 原生等值匹配](0893-char-when.md)。
[SPEC-0902：范围算法教程对齐双入口标准库加载](0902-range-tour-cli-import.md)。
[SPEC-0903：String 与整数 checkedPlus 的同名分派](0903-text-checked-plus-collision.md)。
[SPEC-0905：Result 可空标量成功值的传播](0905-nullable-result-success.md)。
[SPEC-0681：Box.value 的只读前端投影](0681-box-value-place.md)。
[SPEC-0682：借用容器字段的 Copyable getOrNull](0682-projected-copyable-get-or-null.md)。
[SPEC-0685：自有 Box 的原生只读载荷](0685-box-native-payload.md)。
[SPEC-0691：Box 载荷读取与共享借用教程](0691-box-payload-tour.md)。
[SPEC-0693：Rc 内联资源载荷的共享字段读取](0693-rc-inline-payload-projection.md)。
[SPEC-0700：包装具体错误值的可执行教程](0700-parse-setting-tour.md)。
[SPEC-0727：Result 后缀传播的顺序容器成功值](0727-result-sequence-success.md)。
[SPEC-0719：Inout 接收者的 MutableList 字段追加](0719-inout-mutable-list-field-append.md)。
[SPEC-0722：Preview 卸载失败后的版本一致性](0722-preview-uninstall-consistency.md)。
[SPEC-0731：公开 String 文本分段与十进制解析](0731-public-text-segmentation.md)。
[SPEC-0732：校正 Result 入口探针的 Unit 值](0732-result-entry-oracle-unit.md)。
[SPEC-0737：公开文本分段与数字记录教程](0737-text-records-tour.md)。
[SPEC-0740：Result 后缀传播的 Copyable 值类成功值](0740-copyable-value-class-result-success.md)。
[SPEC-0741：标准库 Result 丢弃诊断教程](0741-result-must-use-tour.md)。
[SPEC-0733：Preview 管理根首次初始化失败后可重试](0733-preview-manager-initialization.md)。
[SPEC-0752：Copyable 值类的浮点字段投影](0752-refined-floating-value-field-projection.md)。
[SPEC-0742：Result 组合中的内联可空值类字段](0742-inline-nullable-value-class-result-field.md)。
[SPEC-0745：Preview 本地版本管理生命周期证据](0745-preview-management-lifecycle-evidence.md)。
[SPEC-0746：活动 Result 字符串字段的显式复制](0746-active-result-string-clone.md)。
[SPEC-0747：内建 Boolean 和 Char 的可空等值](0747-inline-nullable-boolean-char-equality.md)。
[SPEC-0749：直接读取 Result 传播后的值类字段](0749-direct-result-value-field-projection.md)。
[SPEC-0750：正式 v1 发布回执要求双宿主版本管理证据](0750-formal-release-lifecycle-gate.md)。
[SPEC-0751：活动 Result 错误载荷的名义 Display 插值](0751-active-nominal-payload-display.md)。
[SPEC-0756：Result 后缀传播的非泛型 Copyable 枚举成功值](0756-copyable-enum-result-success.md)。
[SPEC-0764：Refine 复用普通类的可空自引用字段布局](0764-recursive-class-refine-storage.md)。
[SPEC-0758：具名可空标量的 Elvis 与插值](0758-named-nullable-scalar-elvis.md)。
[SPEC-0760：Map 标量查询直接接 Elvis](0760-copyable-map-lookup-elvis.md)。
[SPEC-0766：Preview 安装的归档快照路径](0766-preview-archive-snapshot-path.md)。
[SPEC-0770：Preview 安装包和版本清单的失败诊断](0770-preview-malformed-package-diagnostics.md)。
[SPEC-0778：Unit 的可空存储交付](0778-unit-nullable-storage.md)。
[SPEC-0779：具名普通类所有者的可空借用实参](0779-borrowed-nullable-class-argument.md)。
[SPEC-0781：Result 可空 Unit 成功值的传播](0781-nullable-unit-result-success.md)。
[SPEC-0784：Result 构造成功字段接收裸 Unit](0784-result-nullable-unit-construction.md)。
[SPEC-0785：Result 可空 String 成功值的传播](0785-nullable-string-result-success.md)。
[SPEC-0788：浮点局部变量的复合赋值](0788-floating-local-compound-assignment.md)。
[SPEC-0789：可空 String 的 Result 传播沿用既有错误准入](0789-nullable-string-result-error-identity.md)。
[SPEC-0797：复制 Result 的可空 Unit 成功值](0797-copyable-nullable-unit-result.md)。
[SPEC-0805：接通双宿主 Preview 归档离线验收](0805-preview-offline-verification.md)。
[SPEC-0807：Conformance 离线回执绑定入口命令](0807-conformance-entry-command-evidence.md)。
[SPEC-0808：Conformance 离线回执重建项目变换](0808-conformance-project-transform-evidence.md)。
[SPEC-0809：在 Conformance 主干核验预期 Abort 输出](0809-conformance-abort-oracle.md)。
[SPEC-0820：Conformance 核对前端主诊断位置](0820-conformance-primary-diagnostic-ranges.md)。
[SPEC-0821：Copyable 枚举的 Map 键](0821-copyable-enum-map-keys.md)。
[SPEC-0822：Result 的一层嵌套与具体泛型枚举](0822-nested-and-concrete-enum-result.md)。
[SPEC-0823：含 String 载荷的枚举 Map 键](0823-string-enum-map-keys.md)。
[SPEC-0824：活动 Result 字段的 Display 插值](0824-result-payload-display-interpolation.md)。
[SPEC-0825：活动 Result 分支返回原载体](0825-active-result-carrier-return.md)。
[SPEC-0826：枚举活动值类字段的 Display 插值](0826-enum-value-display-interpolation.md)。
[SPEC-0827：含结构值类的 MoveOnly 枚举 Map 键](0827-move-only-enum-value-map-keys.md)。
[SPEC-0828：读取值类中的 Copyable 枚举字段](0828-copyable-enum-value-class-field.md)。
[SPEC-0829：含值类的 Copyable 枚举 Map 键](0829-copyable-enum-inline-value-map-keys.md)。
[SPEC-0830：格式化活动 Result 的原错误字段](0830-active-result-error-display.md)。
[SPEC-0831：标准 Path.join 词法拼接](0831-path-join.md)。
[SPEC-0832：标准 Pair 与中缀构造](0832-standard-pair-to.md)。
[SPEC-0833：含 Copyable 枚举字段的值类 Map 键](0833-value-class-enum-map-keys.md)。
[SPEC-0834：Copyable 枚举与含枚举字段值类的普通等值](0834-copyable-enum-value-equality.md)。
[SPEC-0836：含内联值类载荷的 Copyable 枚举等值](0836-inline-value-payload-equality.md)。
[SPEC-0837：无接收者的顶层普通函数引用](0837-unbound-top-level-function-reference.md)。
[SPEC-0838：活动 Result.Ok 字段的顺序借用迭代](0838-result-success-sequential-iteration.md)。
[SPEC-0839：自有可空 String 经判空早退后的继续读取](0839-owned-nullable-string-continuation.md)。
[SPEC-0840：顺序迭代元素直接 String 字段的同步共享实参](0840-sequential-element-string-field-borrow.md)。
[SPEC-0841：顺序容器 Copyable 聚合的 Elvis 回退](0841-aggregate-get-or-null-elvis.md)。
[SPEC-0842：无库缓冲的 stdout 写入与刷新](0842-unbuffered-stdout.md)。
[SPEC-0843：Map 整数 Range 查询接 Elvis](0843-map-range-elvis.md)。
[SPEC-0844：闭合 Copyable 泛型值类作 Map 键](0844-concrete-generic-value-map-key.md)。
[SPEC-0845：Map 的 Copyable 值类和枚举查询接 Elvis](0845-map-nominal-elvis.md)。
[SPEC-0846：进程入口显示内建标量错误](0846-scalar-result-process-entry.md)。
[SPEC-0847：含闭合泛型字段的非泛型 Map 键](0847-composed-generic-value-map-key.md)。
[SPEC-0848：闭合泛型 Copyable 枚举 Map 键](0848-concrete-generic-enum-map-key.md)。
[SPEC-0850：V1 程序 sanitizer 见证绑定入口布局](0850-program-sanitizer-witness-layout.md)。
[SPEC-0851：Preview 归档拒绝文件与父目录冲突](0851-preview-archive-file-parent.md)。
[SPEC-0852：具名泛型类的列表字段作为共享调用实参](0852-concrete-list-field-call-borrow.md)。
[SPEC-0853：Preview 验收命令记录实际环境](0853-preview-command-environment-evidence.md)。
[SPEC-0854：Linux 程序证据核对导出测试命令](0854-program-sanitizer-export-command.md)。
[SPEC-0855：值类字段的直接 Display 调用](0855-value-class-field-direct-display.md)。
[SPEC-0856：Preview 依赖安装先核对支持的 Ubuntu 版本](0856-preview-bootstrap-platform-admission.md)。
[SPEC-0811：接通正式候选离线证据门禁](0811-offline-release-evidence.md)。
[SPEC-0812：核对 Linux ASan/LSan 的 V1 程序归档](0812-linux-program-sanitizer-evidence.md)。
[SPEC-0813：核对正式发布的 Actions 来源](0813-actions-release-provenance.md)。
[SPEC-0814：Copyable value class 结构等值](0814-copyable-value-class-equality.md)。
[SPEC-0815：内联可空整数等值](0815-inline-nullable-integer-equality.md)。
[SPEC-0816：Result 的异成功类型传播教程](0816-result-propagation-tour.md)。
[SPEC-0817：八种整数的不终止转换](0817-integer-convert-or-null.md)。
[SPEC-0819：八种整数的 checked 运算](0819-checked-integer-arithmetic.md)。
[SPEC-0871：V3 原始预期 Abort 探针的 sanitizer 验收](0871-v3-expected-abort-sanitizers.md)。
[SPEC-0872：V3 原始正常返回探针的批量 sanitizer 验收](0872-v1-run-ok-probe-batches.md)。
[SPEC-0875：v1 正常返回探针批次的发布证据](0875-v1-run-ok-release-evidence.md)。
[SPEC-0891：Copyable 可空标量参数的 Elvis 原生交付](0891-copyable-parameter-elvis.md)。
[SPEC-0904：顺序容器 Copyable 标量的 Elvis 回退](0904-copyable-get-or-null-elvis.md)。
[SPEC-0689：Box.unbox 的所有权入口](0689-box-unbox-ownership.md)。
[SPEC-0701：非空自有 Box.unbox 的原生交付](0701-box-unbox-ssa.md)。

当前191份 active（历史已归档 F6 见下）：[0678 F6 `lang-codegen-kernel/loan_mutation_contract` `LoanMutate`/`LoanReplace` 互斥、`SharedReborrow` 字符串 Niche 与 `Consume`/`Drop` 契约双轨证明](0678-f6-codegen-loan-mutation-contract-machine-proof.md)、[0677 F6 `lang-codegen-kernel/container_access_contract` 顺序容器长度、元素投影独占限制与可变替换契约双轨证明](0677-f6-codegen-container-access-contract-machine-proof.md)、[0676 F6 `lang-codegen-kernel/integer_fits_bound` 整数位宽适配无溢出边界、位运算宽度与 `Int` 规范宽度双轨证明](0676-f6-codegen-integer-fits-bound-machine-proof.md)、[0675 F6 `lang-codegen-kernel/closure_escape_gate` 闭包逃逸写入覆写/单调性、结果类型上界与投影 Place 门禁双轨证明](0675-f6-codegen-closure-escape-gate-machine-proof.md)、[0674 F6 `lang-codegen-kernel/exclusive_loan_conflict` 独占 Place 借用冲突、可空借用分支优先级与回写守卫双轨证明](0674-f6-codegen-exclusive-loan-conflict-machine-proof.md)、[0673 F6 `lang-codegen-kernel/ownership_consume_gate` 值消费错误优先级、线性跨块 live-in 支配与退出借用保留双轨证明](0673-f6-codegen-ownership-consume-gate-machine-proof.md)、[0672 F6 `lang-codegen-kernel/rhs_join_gate` RHS 局部所有权汇合签名、菱形拓扑与终结序列双轨证明](0672-f6-codegen-rhs-join-gate-machine-proof.md)、[0671 F6 `lang-codegen-kernel/nested_carrier_gate` 嵌套封闭载体签名、调用洁净度与三分支完备门禁双轨证明](0671-f6-codegen-nested-carrier-gate-machine-proof.md)、[0670 F6 `lang-codegen-kernel/invariant_loop_phase` 不变游标循环四块拓扑与退役阶段状态机双轨证明](0670-f6-codegen-invariant-loop-phase-machine-proof.md)、[0669 F6 `lang-codegen-kernel/provider_lease_gate` Map 游标租约校验、入口定义可用性与不动点预算双轨证明](0669-f6-codegen-provider-lease-gate-machine-proof.md)、[0668 F6 `lang-codegen-kernel/function_header_gate` 函数头、非返回约束与非空边证明封闭性门禁双轨证明](0668-f6-codegen-function-header-gate-machine-proof.md)、[0667 F6 `lang-codegen-kernel/abi_boundary_binding` KovenNative 返回终结符与调用参数角色绑定双轨证明](0667-f6-codegen-abi-boundary-binding-machine-proof.md)、[0666 F6 `lang-codegen-kernel/text_op_contract` 字符串字面量、标量转串与字符串二元视图契约双轨证明](0666-f6-codegen-text-op-contract-machine-proof.md)、[0665 F6 `lang-codegen-kernel/storage_op_contract` 存储交换、元素交换与可空借用存在性契约双轨证明](0665-f6-codegen-storage-op-contract-machine-proof.md)、[0664 F6 `lang-codegen-kernel/scalar_op_contract` 浮点、比较、二元与检查算术操作契约双轨证明](0664-f6-codegen-scalar-op-contract-machine-proof.md)、[0663 F6 `lang-codegen-kernel/runtime_drop_glue_gate` LLVM 运行时析构胶水类型分类与 `free` 依赖双轨证明](0663-f6-codegen-runtime-drop-glue-machine-proof.md)、[0662 F6 `lang-codegen-kernel/scoped_worker_gate` 作用域可调用包打包形态与 Worker 签名头准入双轨证明](0662-f6-codegen-scoped-worker-gate-machine-proof.md)、[0661 F6 `lang-codegen-kernel/borrow_return_gate` `BorrowReturn` 预检优先级与借用调用参数门禁双轨证明](0661-f6-codegen-borrow-return-gate-machine-proof.md)、[0660 F6 `lang-codegen-kernel/closure_root_take_gate` 闭包 `RootPlaceTake` 就绪优先级与共享捕获准入双轨证明](0660-f6-codegen-closure-root-take-machine-proof.md)、[0659 F6 `lang-codegen-kernel/root_exchange_gate` 根交换精确来源、字段交换冲突与操作数不相交双轨证明](0659-f6-codegen-root-exchange-gate-machine-proof.md)、[0658 F6 `lang-codegen-kernel/receiver_field_gate` 接收者字段读取、堆字段借用预检与交换来源双轨证明](0658-f6-codegen-receiver-field-gate-machine-proof.md)、[0657 F6 `lang-codegen-kernel/element_swap_gate` 元素投影提供者、借用冲突与 `ProjectedSwap` 准入双轨证明](0657-f6-codegen-element-swap-gate-machine-proof.md)、[0656 F6 `lang-codegen-kernel/reborrow_end_gate` 借用结束优先级裁决与唯一来源等价性双轨证明](0656-f6-codegen-reborrow-end-gate-machine-proof.md)、[0655 F6 `lang-codegen-kernel/direct_field_disjoint` 直接字段/元素不相交性与常量取反折叠双轨证明](0655-f6-codegen-direct-field-disjoint-machine-proof.md)、[0654 F6 `lang-codegen-kernel/string_ownership_operand` String 视图操作数可用性与独占借用冲突双轨证明](../../archive/specs/0654-f6-codegen-string-ownership-operand-machine-proof.md)、[0653 F6 `lang-codegen-kernel/range_view_admission` `RangeView` 嵌入槽位禁用与源列表准入双轨证明](../../archive/specs/0653-f6-codegen-range-view-admission-machine-proof.md)、[0652 F6 `lang-codegen-kernel/ssa_aggregate_union_gate` SSA 聚合与标签联合所有权推导双轨证明](../../archive/specs/0652-f6-codegen-ssa-aggregate-union-gate-machine-proof.md)、[0651 F6 `lang-codegen-kernel/carry_column_dedup` Carry 列与单前沿槽位复用/追加双轨证明](../../archive/specs/0651-f6-codegen-carry-column-dedup-machine-proof.md)、[0650 F6 `lang-codegen-kernel/dominance_order_gate` SSA 定义先于使用与 CFG 支配关系裁决双轨证明](../../archive/specs/0650-f6-codegen-dominance-order-gate-machine-proof.md)、[0649 F6 `lang-codegen-kernel/scoped_effect_gate` 作用域可调用包单退出门禁与无环遍历双轨证明](../../archive/specs/0649-f6-codegen-scoped-effect-gate-machine-proof.md)、[0648 F6 `lang-codegen-kernel/inout_alias_disjointness` `inout` 独占借用不相交性与写回激活门禁双轨证明](../../archive/specs/0648-f6-codegen-inout-alias-disjointness-machine-proof.md)、[0647 F6 `lang-codegen-kernel/map_container_admission` Map 值存储、可空 Map 互斥与 NullableHandle 准入双轨证明](../../archive/specs/0647-f6-codegen-map-container-admission-machine-proof.md)、[0646 F6 `lang-codegen-kernel/decimal_buffer_bound` LLVM 十进制格式化缓冲区上界与位数计数双轨证明](../../archive/specs/0646-f6-codegen-decimal-buffer-bound-machine-proof.md)、[0645 F6 `lang-codegen-kernel/closure_capture_slots` 具体闭包捕获与环境聚合槽位匹配双轨证明](../../archive/specs/0645-f6-codegen-closure-capture-slots-machine-proof.md)、[0644 F6 `lang-codegen-kernel/named_type_identity` 命名 SSA 类型身份与索引一致性双轨证明](../../archive/specs/0644-f6-codegen-named-type-identity-machine-proof.md)、[0643 F6 `lang-codegen-kernel/callable_view_admission` `CallableView` 参数、返回与存储槽位准入双轨证明](../../archive/specs/0643-f6-codegen-callable-view-admission-machine-proof.md)、[0642 F6 `lang-codegen-kernel/deinit_signature_gate` `deinit` 析构签名与入口参数门禁双轨证明](../../archive/specs/0642-f6-codegen-deinit-signature-gate-machine-proof.md)、[0641 F6 `lang-codegen-kernel/e2_occurrence_bounds` E2 双源出现基数与键映射双射双轨证明](../../archive/specs/0641-f6-codegen-e2-occurrence-bounds-machine-proof.md)、[0640 F6 `lang-codegen-kernel/tagged_union_storage` Tagged Union 底层存储单元计数双轨证明](../../archive/specs/0640-f6-codegen-tagged-union-storage-machine-proof.md)、[0639 F6 `lang-codegen-kernel/llvm_int_width` LLVM 后端整数位宽分类双射双轨证明](../../archive/specs/0639-f6-codegen-llvm-int-width-machine-proof.md)、[0638 F6 `lang-codegen-kernel/ssa_verify_type_rules` SSA 类型校验位宽、签名返回与 Map 键门禁双轨证明](../../archive/specs/0638-f6-codegen-verify-type-rules-machine-proof.md)、[0637 F6 `lang-codegen-kernel/target_layout_align` 目标布局对齐、无符号位宽上限与字段累加双轨证明](../../archive/specs/0637-f6-codegen-layout-align-machine-proof.md)、[0636 F6 `lang-codegen-kernel/call_abi_arity` 调用 ABI 结果位次与借用槽边界双轨证明](../../archive/specs/0636-f6-codegen-call-abi-machine-proof.md)、[0635 F6 `lang-codegen-kernel/ssa_type_ownership` 聚合类型所有权格合并律双轨证明](../../archive/specs/0635-f6-codegen-type-ownership-machine-proof.md)、[0634 F6 `lang-codegen-kernel/inline_nullable_niche` 内联空指针优化与整数范围类型端点双轨证明](../../archive/specs/0634-f6-codegen-inline-nullable-machine-proof.md)、[0633 F6 `lang-cli-kernel/d10_admission_failure` 实验 D10 所有权准入失败诊断与延迟分流双轨证明](../../archive/specs/0633-f6-cli-d10-admission-failure-machine-proof.md)、[0632 F6 `lang-cli-kernel/package_component_match` 单文件包段路径组件匹配与逻辑段计数双轨证明](../../archive/specs/0632-f6-cli-package-component-machine-proof.md)、[0631 F6 `lang-cli-kernel/selector_segments_guard` 项目入口选择器点分段非空与全合法校验双轨证明](../../archive/specs/0631-f6-cli-selector-guard-machine-proof.md)、[0630 F6 `lang-cli-kernel/physical_root_overlap` 项目物理源码根对称前缀重叠判定双轨证明](../../archive/specs/0630-f6-cli-physical-root-overlap-machine-proof.md)、[0629 F6 `lang-cli-kernel/project_ko_output_guard` 项目 `.ko` 输出重入源码发现守卫双轨证明](../../archive/specs/0629-f6-cli-project-ko-guard-machine-proof.md)、[0628 F6 `lang-cli-kernel/d10_output_locator` 实验 D10 对象输出路径初始预检与规范化定位双轨证明](../../archive/specs/0628-f6-cli-d10-output-locator-machine-proof.md)、[0627 F6 `lang-cli-kernel/build_cleanup_exit_status` 构建暂存清理失败状态码升级双轨证明](../../archive/specs/0627-f6-cli-build-cleanup-status-machine-proof.md)、[0626 F6 `lang-cli-kernel/native_single_run_args` 单文件 `kovenc run` 参数形态分类双轨证明](../../archive/specs/0626-f6-cli-native-run-args-machine-proof.md)、[0625 F6 `lang-cli-kernel/native_single_build_args` 单文件 `kovenc build` 参数形态分类双轨证明](../../archive/specs/0625-f6-cli-native-build-args-machine-proof.md)、[0624 F6 `lang-cli-kernel/stage_reserve_retry` 私有构建暂存目录有界碰撞重试状态机双轨证明](../../archive/specs/0624-f6-cli-stage-reserve-retry-machine-proof.md)、[0623 F6 `lang-cli-kernel/parent_dir_fallback` 空父路径回退当前目录 `.` 与幂等长度双轨证明](../../archive/specs/0623-f6-cli-parent-dir-fallback-machine-proof.md)、[0622 F6 `lang-cli-kernel/debug_bundle_guard` macOS `.dSYM` 调试包条目校验与后缀长度双轨证明](../../archive/specs/0622-f6-cli-debug-bundle-machine-proof.md)、[0621 F6 `lang-cli-kernel/standard_register_retry` 标准源码重名避让鸽笼界与有界重试双轨证明](../../archive/specs/0621-f6-cli-standard-register-retry-machine-proof.md)、[0620 F6 `lang-cli-kernel/linker_driver_args` 宿主原生链接驱动路径与 `-lm` 标志选择双轨证明](../../archive/specs/0620-f6-cli-linker-driver-args-machine-proof.md)、[0619 F6 `lang-cli-kernel/output_preflight` 项目构建输出路径预检优先级双轨证明](../../archive/specs/0619-f6-cli-output-preflight-machine-proof.md)、[0618 F6 `lang-cli-kernel/temp_dir_retry` 运行临时目录有界碰撞重试状态机双轨证明](../../archive/specs/0618-f6-cli-temp-dir-retry-machine-proof.md)、[0617 F6 `lang-cli-kernel/source_root_segment_guard` 源码根路径段元数据校验优先级双轨证明](../../archive/specs/0617-f6-cli-root-segment-guard-machine-proof.md)、[0616 F6 `lang-cli-kernel/signal_exit_status` POSIX 信号取消退出码映射与单射性双轨证明](../../archive/specs/0616-f6-cli-signal-exit-status-machine-proof.md)、[0615 F6 `lang-cli-kernel/stderr_newline_join` 标准错误换行拼接判定与长度边界双轨证明](../../archive/specs/0615-f6-cli-stderr-join-machine-proof.md)、[0614 F6 `lang-cli-kernel/doc_param_mode` 文档 API 参数传递模式标签双射与 Schema 版本双轨证明](../../archive/specs/0614-f6-cli-doc-param-mode-machine-proof.md)、[0613 F6 `lang-cli-kernel/manifest_header` 项目清单元数据版本与源码根非空优先级校验双轨证明](../../archive/specs/0613-f6-cli-manifest-header-machine-proof.md)、[0612 F6 `lang-cli-kernel/resource_intake_policy` 跨文件资源细化准入对称性与单调用方约束双轨证明](../../archive/specs/0612-f6-cli-resource-intake-machine-proof.md)、[0611 F6 `lang-cli-kernel/experimental_d10_split` 双源码对象拆分命令参数分类与源路径去重双轨证明](../../archive/specs/0611-f6-cli-experimental-d10-split-machine-proof.md)、[0610 F6 `lang-cli-kernel/subcommand_dispatch` CLI 顶层子命令路由与实验特性门禁双轨证明](../../archive/specs/0610-f6-cli-subcommand-dispatch-machine-proof.md)、[0609 F6 `lang-cli-kernel/unit_intake_gate` 编译单元密封资源细化准入与 Display 补全门禁双轨证明](../../archive/specs/0609-f6-cli-unit-intake-gate-machine-proof.md)、[0608 F6 `lang-cli-kernel/machine_diagnostic_schema` ADR-0014 机器诊断版本与标签双射双轨证明](../../archive/specs/0608-f6-cli-machine-diag-machine-proof.md)、[0607 F6 `lang-cli-kernel/discovery_entry_filter` 项目源码发现目录项路由与根约束守卫双轨证明](../../archive/specs/0607-f6-cli-discovery-filter-machine-proof.md)、[0606 F6 `lang-cli-kernel/project_path_guard` 项目输出路径重叠/重入保护与双文件用户对判定双轨证明](../../archive/specs/0606-f6-cli-project-path-guard-machine-proof.md)、[0605 F6 `lang-cli-kernel/experimental_d10_args` 实验对象命令参数分类、输出路径守卫与退出码双轨证明](../../archive/specs/0605-f6-cli-experimental-d10-machine-proof.md)、[0604 F6 `lang-cli-kernel/unit_entry_selection` 单文件与项目编译单元入口选择多阶段优先级双轨证明](../../archive/specs/0604-f6-cli-unit-entry-selection-machine-proof.md)、[0603 F6 `lang-cli-kernel/artifact_staging` 私有 staging 归属校验与防误删清理决策双轨证明](../../archive/specs/0603-f6-cli-artifact-staging-machine-proof.md)、[0602 F6 `lang-cli-kernel/linker_outcome` 链接器取消优先与退出结果判定双轨证明](../../archive/specs/0602-f6-cli-linker-outcome-machine-proof.md)、[0601 F6 `lang-cli-kernel/build_plan_args` 单文件构建/运行参数分类与项目委派优先级双轨证明](../../archive/specs/0601-f6-cli-build-plan-args-machine-proof.md)、[0600 F6 `lang-cli-kernel/standard_root` 标准源根名称避让鸽巢上界与首个空闲后缀选择双轨证明](../../archive/specs/0600-f6-cli-standard-root-machine-proof.md)、[0599 F6 `lang-cli-kernel/bootstrap_paths` 单文件三路路径互斥与产物预检优先级双轨证明](../../archive/specs/0599-f6-cli-bootstrap-paths-machine-proof.md)、[0598 F6 `lang-cli-kernel/root_overlap` 源码根逻辑祖先严格长度递增、反自反与对称重叠双轨证明](../../archive/specs/0598-f6-cli-root-overlap-machine-proof.md)、[0597 F6 `lang-lsp/server` 同步模式能力、全量变更守卫、单元通知路由与定义响应形态双轨证明](../../archive/specs/0597-f6-lsp-server-machine-proof.md)、[0596 F6 `lang-lsp/unit_session` Overlay 生命周期门禁与已关闭文档磁盘新鲜度路由双轨证明](../../archive/specs/0596-f6-lsp-unit-session-machine-proof.md)、[0595 F6 `lang-lsp/completion` Snippet 插入决策、成员与顶层可见性门禁及补全种类映射双轨证明](../../archive/specs/0595-f6-lsp-completion-machine-proof.md)、[0594 F6 `lang-lsp/ide_features` 范围包含端点、类型格式化深度截断与声明头扫描状态机双轨证明](../../archive/specs/0594-f6-lsp-ide-features-machine-proof.md)、[0593 F6 `lang-lsp/navigation_extras` 折叠尾行裁剪、连续行注释归并与最内层表达式偏序双轨证明](../../archive/specs/0593-f6-lsp-navigation-extras-machine-proof.md)、[0592 F6 `lang-lsp/definition` 半开/右边界匹配互斥、重命名基数门禁与引用声明过滤双轨证明](../../archive/specs/0592-f6-lsp-definition-machine-proof.md)、[0591 F6 `lang-cli-kernel/doc_and_source_set` 文档导出与 source-set 参数分类及 ADR-0021 路径守卫双轨证明](../../archive/specs/0591-f6-cli-doc-source-set-machine-proof.md)、[0590 F6 `lang-cli-kernel/project_args` 项目构建/运行固定参数分类与清理状态守卫双轨证明](../../archive/specs/0590-f6-cli-project-args-machine-proof.md)、[0589 F6 `lang-cli-kernel/native_args` 单文件子进程退出码映射与清理状态守卫双轨证明](../../archive/specs/0589-f6-cli-native-args-machine-proof.md)、[0588 F6 `lang-cli-kernel/check_args` 检查子命令参数分类与退出码双射双轨证明](../../archive/specs/0588-f6-cli-check-args-machine-proof.md)、[0587 F6 `lang-cli-kernel/format_args` 格式化子命令参数分类与 `--check`/输出退出码决策双轨证明](../../archive/specs/0587-f6-cli-format-args-machine-proof.md)、[0586 F6 `lang-cli-kernel/project_manifest` 项目名字符集、Windows 盘符前缀与源码根校验双轨证明](../../archive/specs/0586-f6-cli-project-manifest-machine-proof.md)、[0585 F6 `lang-cli-kernel/run_control` 取消信号位编码、SIGKILL 升级与 PGID 保护回收门禁双轨证明](../../archive/specs/0585-f6-cli-run-control-machine-proof.md)、[0584 F6 `lang-cli-kernel/diagnostic_escape` 源码名单行转义长度上下界与严重度标签双轨证明](../../archive/specs/0584-f6-cli-diagnostic-escape-machine-proof.md)、[0583 F6 轨道 C 首片 `lang-cli-kernel/cli_args` 零 LLVM 子 Crate 拆分与全局选项/退出码双轨证明](../../archive/specs/0583-f6-cli-args-machine-proof.md)、[0576 F6 第七十四片 `lang-lsp/code_actions` 区间重叠代数、头部导入插入偏移与未使用导入整行删除边界双轨证明](../../archive/specs/0576-f6-lsp-code-actions-machine-proof.md)、[0575 F6 第七十三片 `lang-lsp/scope_query` 表达式最佳候选严格偏序、边界守卫与尖括号反向步进双轨证明](../../archive/specs/0575-f6-lsp-scope-query-machine-proof.md)、[0574 F6 第七十二片 `lang-lsp/symbols` 声明命名空间去重、外层成员 Span 偏序与符号种类双射双轨证明](../../archive/specs/0574-f6-lsp-symbols-machine-proof.md)、[0573 F6 第七十一片 `lang-lsp/source_set` ADR-0021 头部元数据优先级、路径段校验与逻辑路径结构守卫双轨证明](../../archive/specs/0573-f6-lsp-source-set-machine-proof.md)、[0572 F6 第七十片 `lang-lsp/workspace_manifest` 十六进制解码、TOML 注释裁剪与 URI 字节分类双轨证明](../../archive/specs/0572-f6-lsp-workspace-manifest-machine-proof.md)、[0571 F6 第六十九片 `lang-lsp/signature_help` 反向定界符扫描、未闭合括号恢复计数与调用前缀判定双轨证明](../../archive/specs/0571-f6-lsp-signature-help-machine-proof.md)、[0578 F6 第六十八片 `lang-lsp/diagnostic_adapter` 严重度双射、源码片段准入与关联标签路由双轨证明](../../archive/specs/0578-f6-lsp-diagnostic-adapter-machine-proof.md)、[0569 F6 第六十七片 `lang-lsp/rename` 偏移平移短路、编辑区间非重叠与切片边界双轨证明](../../archive/specs/0569-f6-lsp-rename-machine-proof.md)、[0568 F6 第六十六片 `lang-lsp/semantic_tokens` 增量 Delta 编码、差异窗口缩放与符号分类双轨证明](../../archive/specs/0568-f6-lsp-semantic-tokens-machine-proof.md)与[0577 F6 第六十五片 `lang-lsp/position_adapter` 行边界扫描、UTF-16 列步进与变更范围双轨证明](../../archive/specs/0577-f6-lsp-position-adapter-machine-proof.md)为 in-progress；[0528 DWARF `String` 调试类型与参数/局部变量信息](../../archive/specs/0528-dwarf-string-variables.md)已按 PR #505 双宿主 CI（run `46240049113`）验收归档；[0562](../../archive/specs/0562-f6-cleanup-condition-machine-proof.md)–[0566](../../archive/specs/0566-f6-declaration-index-machine-proof.md)（F6 第六十至六十四片，轨道 A 收尾，已按 PR #511 双平台 CI 与合并 `main@5d979638` 复验归档）及[0529](../../archive/specs/0529-f6-when-compound-machine-proof.md)–[0561](../../archive/specs/0561-f6-canonical-table-machine-proof.md)（F6 第二十七至五十九片，已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档，累计 64 片 / 390 定理 / 185 harness）；[0527 DWARF 函数参数与局部变量调试信息](../../archive/specs/0527-dwarf-local-variables-and-parameters.md)已按 PR #504 双宿主 CI 验收归档；[0526 F6 第二十六片 `boundary` 起始集层级、`NameContext` 停止一致性与修饰符/恢复映射双轨证明](../../archive/specs/0526-f6-boundary-machine-proof.md)、[0525 F6 第二十五片 `core` 递归守卫、逆向有效词法扫描与上下文传播双轨证明](../../archive/specs/0525-f6-core-machine-proof.md)、[0524 F6 第二十四片 `class` 分类器策略、成员上下文规则、名称/枚举边界与非法前缀双轨证明](../../archive/specs/0524-f6-class-machine-proof.md)、[0523 F6 第二十三片 `expression` 前缀运算符、`when` 条件分派、`return` 守卫、括号分组尾与字符串闭合双轨证明](../../archive/specs/0523-f6-expression-machine-proof.md)、[0522 F6 第二十二片 `operator` 非法相邻运算符、表达式/类型起始、毒化层级与中缀规则表双轨证明](../../archive/specs/0522-f6-operator-machine-proof.md)、[0521 F6 第二十一片 `declaration` 常量恢复、函数返回分派、参数模式前瞻与值参数守卫双轨证明](../../archive/specs/0521-f6-declaration-machine-proof.md)、[0520 F6 第二十片 `borrow_result` 与 `declaration_head` 借用返回、局部借用守卫与扩展接收者前瞻双轨证明](../../archive/specs/0520-f6-borrow-result-and-head-machine-proof.md)与[0519 F6 第十九片 `lambda` 块体循环分派、分号跳过、缺失闭合与 `const val` 守卫双轨证明](../../archive/specs/0519-f6-lambda-body-machine-proof.md)已随 PR #499 验收合入并归档（26 片 / 162 定理 / 71 harness）；[0518 F6 第十八片 `type_ref` 函数类型起始、扩展接收者点号停止、`proven_type_closer` 守卫与字符串毒化扫描双轨证明](../../archive/specs/0518-f6-type-ref-machine-proof.md)、[0517 F6 第十七片 `destructuring` 局部解构起始、绑定循环防重报状态机与边界初始化器守卫双轨证明](../../archive/specs/0517-f6-destructuring-machine-proof.md)、[0516 F6 第十六片 `file` 声明修饰符顺序状态机与文件头/顶层分隔符双轨证明](../../archive/specs/0516-f6-file-modifiers-machine-proof.md)与[0515 F6 第十五片 `postfix` 后缀起始、带类型调用延续、实参边界与 callee 尾逆向扫描双轨证明](../../archive/specs/0515-f6-postfix-boundary-machine-proof.md)已随 PR #496 验收合入并归档（18 片 / 121 定理 / 47 harness）；[0514 F6 第十四片 `block` 块语句分隔符、换行边界、显式 `block {` 与缺失块根扫描双轨证明](../../archive/specs/0514-f6-block-boundary-machine-proof.md)已随 PR #491 验收合入并归档（14 片 / 95 定理 / 35 harness）；[0513 F6 第十三片 `supertypes` 委托边界、`deinit` 后缀决策与 Lambda 尾扫描双轨证明](../../archive/specs/0513-f6-supertypes-boundary-machine-proof.md)已随 PR #490 验收合入并归档（13 片 / 88 定理 / 32 harness）；[0512 F6 第十二片 `WhenEntryBody` / `SelectorScanState` 换行新选择器与 `if`/`else` 平衡双轨证明](../../archive/specs/0512-f6-when-boundary-machine-proof.md)已随 PR #486 归档（合并树 12 片 / 82 定理 / 29 harness）；[0511 `lang-lsp` 显式工作区 manifest 加载与诊断源码片段上下文](0511-lsp-workspace-manifest-and-diagnostic-context.md)为 in-progress，本地单测/clippy/OpenIDEA 实测通过、待 PR CI 验收；[0510 F6 第十一片词法 owner 栈与构造双轨证明](../../archive/specs/0510-f6-lexical-owner-events-machine-proof.md)已按 PR #483 双轨 CI 验收归档；[0503 正式 CI 切换 D10 目录身份与 Scalar Owner 门禁为唯一产物锁多核执行器](../../archive/specs/0503-d10-and-scalar-multicore-ci-gate.md)已按 PR #476 正式双宿主 CI 验收归档；[0502 双宿主 `Targeted Tests` 统一启用有限调试符号（`debug=1`）与独立缓存前缀](../../archive/specs/0502-macos-limited-debug-ci.md)已按 PR #468 验收归档；[0501 收口 `editors/tree-sitter` 块与 Lambda 同行无分隔符语句漂移（TS-05 闭环）](../../archive/specs/0501-ts05-block-separator-closure.md)已随 PR #470 合入并归档；[0500 F6 第五片 Pratt 运算符优先级、结合律与非结合链检出双轨证明](../../archive/specs/0500-f6-pratt-precedence-machine-proof.md)、[0499 F6 第四片 `ElsePoisonTail` 缓存可靠与同行花括号保留双轨证明](../../archive/specs/0499-f6-adjacent-poison-machine-proof.md)、[0498 F6 第三片 `GroupOwners` 词法深度与 `terminal_owner_events` 栈平衡双轨证明](../../archive/specs/0498-f6-group-owners-machine-proof.md)与[0490 F6 首片 `angle_group_closers` 双轨机器证明（Lean 4 + Kani）与路径触发轻量 CI](../../archive/specs/0490-f6-angle-group-machine-proof.md)已按 PR #477 全量 F6 双轨 CI（10 片 / 64 定理 / 24 harness）验收归档；[0497 正式 CI `Targeted Tests` 按独立套件拆分为并行矩阵作业](../../archive/specs/0497-parallel-targeted-tests-ci.md)已按 PR #466 验收归档；[0496 正式 CI 切换 E2 Replay 与 E2 两源 Unit 为唯一产物锁多核执行器](../../archive/specs/0496-formal-e2-ci-gate-switch.md)已按 PR #465 验收归档；[0495 E2 两源 Unit CI 门禁的可撤回影子试点与双宿主 A/B 对账](../../archive/specs/0495-e2-two-source-ci-shadow-pilot.md)已按 PR #463 验收归档；[0494 F5 表面语法增量门禁脚本化校验与单测](../../archive/specs/0494-f5-syntax-gate-script.md)、[0493 F4b 完整文件 Tree-sitter 差分路径触发轻量 CI 接入](../../archive/specs/0493-f4b-tree-sitter-difftest-ci.md)、[0492 F6 第二片 `OrdinaryGroups` 栈计数不变量与 `GroupClosers::confirmed_closer` 水位单调性双轨证明](../../archive/specs/0492-f6-ordinary-groups-machine-proof.md)与[0491 Tree-sitter 剩余已知文法漂移收口（TS-01/TS-02/TS-04）](../../archive/specs/0491-tree-sitter-remaining-drift-closure.md)已按 PR #461 CI 验收归档；[0489 F2a 窄普通括号恢复原型评估与停止/反例契约见证](../../archive/specs/0489-f2a-paired-paren-recovery-prototype.md)、[0488 Tree-sitter 已知文法漂移收口（TS-03/TS-05/TS-07）](../../archive/specs/0488-tree-sitter-drift-closure.md)与[0487 F4c Formatter 往返全量 AST 投影差分扩展](../../archive/specs/0487-f4c-formatter-roundtrip-expansion.md)已随 PR #458 合入并归档；[0486 四入口统一观察适配器与恢复/边界契约矩阵（F0b）](../../archive/specs/0486-parser-observation-adapter.md)、[0485 F3c 18 级表达式运算符层级独立参考解析差分（F3c→F4a）](../../archive/specs/0485-f3c-expression-difftest.md)、[0484 F3e 声明、类族与完整文件独立参考解析差分（F3e→F4a）](../../archive/specs/0484-f3e-file-difftest.md)、[0482 独立参考词法机差分验证（F3b）](../../archive/specs/0482-lexer-reference-difftest.md)与[0481 Tree-sitter 与 Rust 完整文件差分测试首片（F4b）](../../archive/specs/0481-tree-sitter-difftest.md)已随 PR #456 / #457 合入并归档；[0480 新表面语法增量门禁接入提案与 Spec 模板（F5）](../../archive/specs/0480-surface-syntax-incremental-gate.md)已按 PR #477 F5 CI 验收归档；[0479 显式词法块 `block { ... }` 与带括号调用跨行尾 lambda 附着](../../archive/specs/0479-explicit-block-and-crossline-lambda.md)已验收归档；[0478 普通块表达式离线差分](../../archive/specs/0478-independent-block-difftest.md)与[0477 Parser 与 Formatter 往返差分首片](../../archive/specs/0477-parser-formatter-difftest.md)已随 PR #450 合入并经 PR #477 双宿主主 CI 复验归档；[0392 编译器分层复审与前端合同修复](0392-compiler-layered-review.md)为in-progress，R0–R5逐层验收，已确认问题不等于对应阶段已关闭；[0391 Codegen 测试诊断落盘与有界失败摘要](0391-codegen-test-diagnostics.md)、[0390 预置 Linux CI 工具链镜像](0390-prebuilt-ci-toolchain.md)、[0371 整数、区间与文本原语迁入细化层](../../archive/specs/0371-refine-integer-range-text.md)与[0370 lambda 体与局部 callable 迁入细化层](../../archive/specs/0370-refine-lambda-bodies.md)为in-progress；[0368 文本字节基础](0368-text-byte-foundation.md)为in-progress、合同已建立，生产实现待验；[0360 String when refinement 消费](0360-string-when-refinement.md)为in-progress、官方CI待验；[0357 String when Unit 清理事实](0357-string-when-ownership-facts.md)为in-progress，首核事实实现待CI验收；[0291](0291-readonly-map-construction.md)保持有界交付待项；[0333静态Map返回调用](0333-static-map-callers.md)为approved、未实施，原源与失败保留；[0341统一Unit管线](0341-shared-lowering-core.md)为in-progress，终态为单文件/project 共用 compilation-unit 检查和代码生成；规范启用、实现切换及通用 lowering 对账分别记账。[0455 owned pointer-like nullable when 迁入细化层](../../archive/specs/0455-refine-owned-nullable-when.md)已归档；[0389 具名函数引用、共享闭包捕获、可调用视图借用与顺序容器元素操作旧路径退役](../../archive/specs/0389-refine-known-function-shared-capture-container-element-retirement.md)已归档；[0382 Map 剩余单步操作、通用值类型与 Unit 根原语迁入细化层及旧路径退休](../../archive/specs/0382-refine-map-ops-and-primitive-retirement.md)已归档；[0356 E3 `when` 家族](../../archive/specs/0356-refine-when-family.md)三步完成并归档；[0358 E3 赋值与 `Inout`](../../archive/specs/0358-refine-assignment-inout.md)、[0359 E3 `Rc`](../../archive/specs/0359-refine-rc.md)与[0361 E3 泛型实例与 value class](../../archive/specs/0361-refine-generic-value-class.md)、[0362 E3 待交付实参](../../archive/specs/0362-refine-pending-arguments.md)、[0363 closure scope 逃逸](../../archive/specs/0363-closure-scope-escape.md)、[0364 E3 闭包家族](../../archive/specs/0364-refine-closures.md)、[0365 闭包返回来源事实](../../archive/specs/0365-closure-return-facts.md)已归档；0331有限验收已归档，最终PR交付状态见[近期交付](../README.md#近期交付)。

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
