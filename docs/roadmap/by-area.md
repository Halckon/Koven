# Koven v1 Roadmap：按领域

> **性质**：生成视图 · **状态**：current（生成自 [v1.json](v1.json)） · **读取时机**：查看某一语言或工程领域的 v1 完成度时 · **唯一真源**：[v1.json](v1.json)；语义归 Guide，验收证据归各 Spec

<!-- 生成文件：请编辑 docs/roadmap/v1.json 后运行 python3 scripts/gen_roadmap.py，不要手改本页。 -->

基线：358a87e98 · Guide v0.99 · 更新：2026-12-20 · 其他视图：[按阶段](by-stage.md) · [按 Phase](by-phase.md) · 维护规则见 [README](README.md)

## 总览

| 领域（仅 v1 范围） | ✅ 已交付 | ◐ 部分 | ▶ 进行中 | ☐ 未开始 | ❓ 待决策 | ⏸ 延后 | 合计 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 词法与语法 | 1 | 0 | 0 | 0 | 0 | 0 | 1 |
| 类型、泛型与声明 | 11 | 1 | 0 | 0 | 0 | 0 | 12 |
| 控制流 | 4 | 1 | 0 | 0 | 0 | 0 | 5 |
| 类、接口与成员 | 3 | 0 | 0 | 0 | 0 | 0 | 3 |
| 空安全与错误值 | 2 | 3 | 0 | 0 | 0 | 0 | 5 |
| 所有权、借用与析构 | 8 | 0 | 0 | 1 | 0 | 0 | 9 |
| 函数类型与闭包 | 1 | 1 | 0 | 0 | 0 | 0 | 2 |
| 集合与迭代 | 8 | 1 | 0 | 0 | 0 | 0 | 9 |
| 文本与 IO | 6 | 0 | 0 | 0 | 0 | 0 | 6 |
| 标准库与运行时 | 7 | 0 | 0 | 0 | 0 | 0 | 7 |
| 编译器结构 | 4 | 0 | 3 | 0 | 0 | 0 | 7 |
| 工具链 | 4 | 0 | 0 | 0 | 0 | 0 | 4 |
| 安全验证 | 2 | 0 | 0 | 1 | 0 | 0 | 3 |
| 验收、发布与文档 | 9 | 2 | 0 | 0 | 0 | 0 | 11 |

## 词法与语法

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B02 | Lexer/Parser 与错误恢复：完整文件组合、换行分句与续行、上下文 TypeRef | S0 已交付基线 | v1 必做 | 已定义 | 1 | [0231](../archive/specs/0231-contextual-type-ref-trials.md) [0234](../archive/specs/0234-block-newline-continuation.md) [0242](../archive/specs/0242-automatic-borrow-call-migration.md) |

## 类型、泛型与声明

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B03 | 名称与类型事实：单文件与 compilation-unit、package/import、名义/泛型/interface、单态化 | S0 已交付基线 | v1 必做 | 已定义 | 2 | [0197](../archive/specs/0197-multifile-type-checking.md) [0247](../archive/specs/0247-multifile-baseline.md) [names-and-types](../architecture/names-and-types.md) |
| ✅ 已交付 | B06 | const val 封闭求值、数值字面量（radix/下划线）与整数具名位运算 | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0226](../archive/specs/0226-unit-constant-materialization-ownership.md) [0227](../archive/specs/0227-unit-constant-native-lowering.md) [0229](../archive/specs/0229-extended-numeric-literal-values.md) [0240](../archive/specs/0240-integer-bitwise-execution.md) |
| ✅ 已交付 | L10 | 顶层声明收窄：只允许 const val；顶层运行时 val/var 结构化拒绝（D4） | P0 止血 | v1 必做 | 需新增 | 2 | [0343](../archive/specs/0343-top-level-const-only.md) [global-and-static-state](../proposals/global-and-static-state.md) |
| ✅ 已交付 | N05 | Double/Float 运算与 Char 比较的 native 支持 | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 4 | [0392](../specs/active/0392-compiler-layered-review.md) [0869](../archive/specs/0869-floating-container-storage.md) [0752](../archive/specs/0752-refined-floating-value-field-projection.md) [0788](../archive/specs/0788-floating-local-compound-assignment.md) |
| ◐ 部分 | L1 | 值语义协议 Equatable/Hashable/Display（Comparable 只给内建数值、Char、String）；value class/enum 自动推导相等与哈希；Map 键 K : Equatable + Hashable（D1） | P3 语言增量 | v1 必做 | 已定义 | 2,4,5 | [0860](../archive/specs/0860-nested-enum-equality.md) [0863](../archive/specs/0863-integer-map-keys.md) [0865](../archive/specs/0865-structural-map-keys.md) [0868](../archive/specs/0868-integer-range-map-keys.md) [0747](../archive/specs/0747-inline-nullable-boolean-char-equality.md) [0814](../archive/specs/0814-copyable-value-class-equality.md) [0815](../archive/specs/0815-inline-nullable-integer-equality.md) [0821](../archive/specs/0821-copyable-enum-map-keys.md) [0823](../archive/specs/0823-string-enum-map-keys.md) [0827](../archive/specs/0827-move-only-enum-value-map-keys.md) [0828](../archive/specs/0828-copyable-enum-value-class-field.md) [0829](../archive/specs/0829-copyable-enum-inline-value-map-keys.md) [0833](../archive/specs/0833-value-class-enum-map-keys.md) [0834](../archive/specs/0834-copyable-enum-value-equality.md) [0836](../archive/specs/0836-inline-value-payload-equality.md) [0844](../archive/specs/0844-concrete-generic-value-map-key.md) [0847](../archive/specs/0847-composed-generic-value-map-key.md) [0848](../archive/specs/0848-concrete-generic-enum-map-key.md) [0855](../archive/specs/0855-value-class-field-direct-display.md) [0877](../archive/specs/0877-float-display.md) [0962](../archive/specs/0962-comparable-char-float-string.md) [1047](../archive/specs/1047-v1-value-and-io.md) [1055](../archive/specs/1055-v1-structural-equality.md) [1069](../archive/specs/1069-v1-concrete-enum-field-equality.md) [1075](../archive/specs/1075-v1-optional-equatable-fields.md) [v1-freeze-decisions](../proposals/v1-freeze-decisions.md) |
| ✅ 已交付 | L3 | 八种整数之间的 checked 转换（越界 Abort） | P3 语言增量 | v1 必做 | 已定义 | 2,3,4 | [0327](../archive/specs/0327-checked-integer-conversions.md) |
| ✅ 已交付 | L3b | 转换族其余部分：OrNull 变体、浮点↔整数 checked、Char 码点 | P3 语言增量 | v1 必做 | 已定义 | 2,4 | [0817](../archive/specs/0817-integer-convert-or-null.md) [0882](../archive/specs/0882-float-integer-conversions.md) [0883](../archive/specs/0883-char-code-points.md) |
| ✅ 已交付 | L9b | 简单变量普通赋值的类型、Unit 结果与收窄事实失效 | P3 语言增量 | v1 必做 | 已定义 | 2 | [0325](../archive/specs/0325-simple-variable-assignment-types.md) |
| ✅ 已交付 | L9c | is E.Case 从 subject 推断类型实参与期望类型诊断对齐 | P3 语言增量 | v1 建议 | 需新增 | 2 | [0349](../archive/specs/0349-builtin-result-and-check.md) [0887](../archive/specs/0887-guide-box-case-sync.md) |
| ✅ 已交付 | L18 | value class 局部解构按字段名匹配（D15） | P3 语言增量 | v1 必做 | 已定义 | 1,2 | [0392](../specs/active/0392-compiler-layered-review.md) [12-collections-destructuring](../guide/12-collections-destructuring.md#解构与-componentn) |
| ✅ 已交付 | S2 | 泛型推导读取 lambda 返回值（两段式） | P3 语言增量 | v1 建议 | 已定义 | 2 | [0967](../archive/specs/0967-lambda-result-inference.md) |
| ✅ 已交付 | S4 | 无后缀整数字面量在二元运算中随对侧整数类型定型 | P3 语言增量 | v1 建议 | 已定义 | 2 | [0885](../archive/specs/0885-literal-operand-typing.md) |
| ⏸ 延后 | X06 | 静态不可变存储（顶层 static val，G2） | X v1 之外 | v1.x | 需新增 | 2,3,4 | [global-and-static-state](../proposals/global-and-static-state.md) |
| ⏸ 延后 | X11 | 泛型多 bound、where、associated type、扩展函数；const 泛型；默认参数/vararg/data class | X v1 之外 | v2 | 需新增 | 1,2 | [restricted-extension-functions](../proposals/restricted-extension-functions.md) |

## 控制流

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | E1b | 声明/函数终止性：val 初始化全分支 return 与 L0088 入口一致 | P0 止血 | v1 必做 | 已定义 | 2 | [0326](../archive/specs/0326-closed-control-branch-join.md) [0923](../archive/specs/0923-destructuring-nothing-source.md) [0924](../archive/specs/0924-componentless-destructuring-sources.md) |
| ◐ 部分 | N02 | when：Int/String/Char/MoveOnly enum subject、enum 方法内 when (this)、project 模式 enum case 条件 | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 2,3,4 | [0241](../archive/specs/0241-return-control-operands.md) [0320](../archive/specs/0320-enum-case-borrow-categories.md) [0326](../archive/specs/0326-closed-control-branch-join.md) [0356](../archive/specs/0356-refine-when-family.md) [0357](../archive/specs/0357-string-when-ownership-facts.md) [0360](../archive/specs/0360-string-when-refinement.md) [0379](../archive/specs/0379-refine-reassignment-and-move-enum-when.md) [0893](../archive/specs/0893-char-when.md) [0954](../archive/specs/0954-nullable-when-and-temporary-safe-member.md) [1051](../archive/specs/1051-nullable-string-when.md) [1057](../archive/specs/1057-v1-nullable-string-narrowing.md) |
| ✅ 已交付 | L7 | MoveOnly enum 的消费式匹配：owned subject 分支获得 payload owned 绑定 | P3 语言增量 | v1 必做 | 需新增 | 2,3,4 | [0935](../specs/active/0935-enum-payload-consume.md) |
| ✅ 已交付 | L9a | 封闭 if/when 结果 join：不再合并到 Any（D3） | P3 语言增量 | v1 必做 | 已定义 | 2 | [0326](../archive/specs/0326-closed-control-branch-join.md) |
| ✅ 已交付 | L15 | while 保守流事实：条件为真的 body 事实与写入/回边/break 失效 | P3 语言增量 | v1 必做 | 已定义 | 2 | [0330](../archive/specs/0330-while-conservative-flow.md) |
| ⏸ 延后 | S5 | while/for 循环标签 | X v1 之外 | v1.x | 需新增 | 1,2,4 | — |

## 类、接口与成员

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | N06 | interface bound 泛型调用、companion 函数调用、interface 实现与默认方法（单文件） | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 2,3,4 | [0323](../archive/specs/0323-final-admission-static-recovery.md) [0392](../specs/active/0392-compiler-layered-review.md) [0818](../archive/specs/0818-static-companion-native.md) [0951](../archive/specs/0951-generic-companion-factory.md) [1052](../archive/specs/1052-v1-member-receivers.md) |
| ✅ 已交付 | N10 | 单文件独有缺口：普通 class 方法、泛型 value class 方法、class inout 方法、if 作值 | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 4 | [0316](../archive/specs/0316-single-readonly-value-methods.md) |
| ✅ 已交付 | L19 | companion 语法改为 `companion { }`，语义不变（不产生对象）（D13） | P3 语言增量 | v1 必做 | 需新增 | 1,2 | [0342](../archive/specs/0342-companion-block-syntax.md) |
| ⏸ 延后 | X07 | dyn/interface 值、匿名对象 | X v1 之外 | v2 | 需新增 | 2,3,4 | [v2-interface-values-and-dynamic-dispatch](../proposals/v2-interface-values-and-dynamic-dispatch.md) |

## 空安全与错误值

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | L12 | error()/!!/越界/溢出 abort 时向 stderr 打印消息与源码位置（D12） | P0 止血 | v1 必做 | 已定义 | 4,5 | [0355](../archive/specs/0355-abort-output.md) |
| ◐ 部分 | N03 | nullable 全路径：标量 T?、nullable 参数、Elvis、?.、!! | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 2,3,4 | [0220](../archive/specs/0220-compilation-unit-pointer-nullable-storage-lowering.md) [0296](../archive/specs/0296-owned-null-comparison-cleanup.md) [0891](../archive/specs/0891-copyable-parameter-elvis.md) [0758](../archive/specs/0758-named-nullable-scalar-elvis.md) [0760](../archive/specs/0760-copyable-map-lookup-elvis.md) [0764](../archive/specs/0764-recursive-class-refine-storage.md) [0778](../archive/specs/0778-unit-nullable-storage.md) [0779](../archive/specs/0779-borrowed-nullable-class-argument.md) [0839](../archive/specs/0839-owned-nullable-string-continuation.md) [0843](../archive/specs/0843-map-range-elvis.md) [0845](../archive/specs/0845-map-nominal-elvis.md) [0920](../archive/specs/0920-owned-nullable-elvis-join.md) [0921](../archive/specs/0921-call-temporary-elvis-join.md) [0922](../archive/specs/0922-nested-owned-elvis-join.md) [0931](../archive/specs/0931-safe-member.md) [0946](../archive/specs/0946-nullable-scalar-class-field.md) [0964](../archive/specs/0964-elvis-value-delivery.md) [0954](../archive/specs/0954-nullable-when-and-temporary-safe-member.md) [1052](../archive/specs/1052-v1-member-receivers.md) [1059](../archive/specs/1059-v1-temporary-parent-field.md) [1063](../archive/specs/1063-v1-nullable-box-fields.md) [1072](../archive/specs/1072-v1-nullable-unit-element-writes.md) [1071](../archive/specs/1071-v1-nested-scalar-elvis.md) [1076](../archive/specs/1076-v1-optional-value-projection.md) |
| ◐ 部分 | N08 | Result + 后缀 ? 的 Int 与 String payload 全路径 | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 2,3,4 | [0862](../archive/specs/0862-result-propagation-native.md) [0866](../archive/specs/0866-copyable-nominal-result-error.md) [0867](../archive/specs/0867-result-propagation-payloads.md) [0876](../archive/specs/0876-result-propagation-in-container-index.md) [0905](../archive/specs/0905-nullable-result-success.md) [0727](../archive/specs/0727-result-sequence-success.md) [0740](../archive/specs/0740-copyable-value-class-result-success.md) [0742](../archive/specs/0742-inline-nullable-value-class-result-field.md) [0749](../archive/specs/0749-direct-result-value-field-projection.md) [0781](../archive/specs/0781-nullable-unit-result-success.md) [0784](../archive/specs/0784-result-nullable-unit-construction.md) [0785](../archive/specs/0785-nullable-string-result-success.md) [0789](../archive/specs/0789-nullable-string-result-error-identity.md) [0797](../archive/specs/0797-copyable-nullable-unit-result.md) [0756](../archive/specs/0756-copyable-enum-result-success.md) [0822](../archive/specs/0822-nested-and-concrete-enum-result.md) [0825](../archive/specs/0825-active-result-carrier-return.md) [0838](../archive/specs/0838-result-success-sequential-iteration.md) [0840](../archive/specs/0840-sequential-element-string-field-borrow.md) [0961](../archive/specs/0961-element-place-internal-errors.md) [0945](../archive/specs/0945-result-nullable-string-payload-test.md) [0947](../archive/specs/0947-try-on-object-member-call.md) [1053](../archive/specs/1053-v1-fallible-expressions.md) [1056](../archive/specs/1056-v1-result-exits.md) [1065](../archive/specs/1065-v1-method-result-arguments.md) [09-nullability-errors](../guide/09-nullability-errors.md) |
| ✅ 已交付 | L17 | 丢弃 Result 返回值报诊断（must-use）（D14） | P3 语言增量 | v1 必做 | 已定义 | 2 | [0570](../archive/specs/0570-result-must-use.md) |
| ◐ 部分 | L20 | 可能 abort 的标准 API 必须提供不 abort 版本：getOrNull、checked 运算（返回 T?）等 | P3 语言增量 | v1 必做 | 已定义 | 2,4,5 | [0870](../archive/specs/0870-nullable-scalar-map-values.md) [0873](../archive/specs/0873-copyable-container-get-or-null.md) [0874](../archive/specs/0874-copyable-get-or-null-unit-enum.md) [0876](../archive/specs/0876-result-propagation-in-container-index.md) [0904](../archive/specs/0904-copyable-get-or-null-elvis.md) [0682](../archive/specs/0682-projected-copyable-get-or-null.md) [0817](../archive/specs/0817-integer-convert-or-null.md) [0819](../archive/specs/0819-checked-integer-arithmetic.md) [0841](../archive/specs/0841-aggregate-get-or-null-elvis.md) [1053](../archive/specs/1053-v1-fallible-expressions.md) [1060](../archive/specs/1060-v1-nullable-conversion-elvis.md) [1071](../archive/specs/1071-v1-nested-scalar-elvis.md) [v0.46-language-decisions](../proposals/v0.46-language-decisions.md) |

## 所有权、借用与析构

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B04 | 所有权事实：move/loan/drop/capture、结构移动、容器 element place、跨文件所有权 | S0 已交付基线 | v1 必做 | 已定义 | 3 | [ownership](../architecture/ownership.md) |
| ✅ 已交付 | B08 | replace/swap：owned root 与一级字段 | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0232](../archive/specs/0232-ownership-primitive-type-facts.md) [0244](../archive/specs/0244-root-ownership-primitives.md) [0246](../archive/specs/0246-direct-field-replace.md) |
| ✅ 已交付 | B09 | deinit 双轨析构：body→字段逆序、控制退出与唯一回收 | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0245](../archive/specs/0245-resource-deinit.md) [0273](../archive/specs/0273-control-body-resource-cleanup.md) [resource-deinit](../architecture/resource-deinit.md) |
| ✅ 已交付 | B10 | receiver 两阶段借用 | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0243](../archive/specs/0243-receiver-two-phase-borrows.md) [receiver-borrows](../architecture/receiver-borrows.md) |
| ✅ 已交付 | B13 | M2B 普通借用返回：borrow T from param、多参数、混合 Value、同步 Borrow 实参、value class 字段/只读方法 | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0305](../archive/specs/0305-multi-parameter-borrow-result.md) [0306](../archive/specs/0306-mixed-value-borrow-result.md) [0307](../archive/specs/0307-synchronous-borrow-result-arguments.md) [0309](../archive/specs/0309-borrow-value-class-fields.md) [0316](../archive/specs/0316-single-readonly-value-methods.md) |
| ✅ 已交付 | N01 | 赋值与可变性：字段赋值 obj.f = v、inout 标量参数赋值、inout class 参数、泛型 class 的 inout 方法 | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 2,3,4 | [0325](../archive/specs/0325-simple-variable-assignment-types.md) [0358](../archive/specs/0358-refine-assignment-inout.md) [0372](../archive/specs/0372-refine-generic-class-enum.md) [0378](../archive/specs/0378-refine-class-fields-rc-and-null-views.md) [0379](../archive/specs/0379-refine-reassignment-and-move-enum-when.md) [0892](../archive/specs/0892-generic-mutable-list-field-layout.md) [0719](../archive/specs/0719-inout-mutable-list-field-append.md) [0788](../archive/specs/0788-floating-local-compound-assignment.md) [0952](../archive/specs/0952-nested-field-assignment.md) [1052](../archive/specs/1052-v1-member-receivers.md) |
| ✅ 已交付 | N09 | borrow T from this（泛型类 receiver 来源） | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 2,3,4 | — |
| ✅ 已交付 | L11 | 泛型体内未约束 T 的析构轨道（按资源轨道词法作用域析构） | P3 语言增量 | v1 必做 | 已定义 | 2,3 | [0963](../archive/specs/0963-l11-p27-reconcile.md) |
| ☐ 未开始 | S7 | 只读 borrow var 游标（链表/树的迭代遍历） | P3 语言增量 | v1 建议 | 需新增 | 2,3 | — |
| ⏸ 延后 | X08 | 统一非逃逸类型：可存储/条件/多来源借用、inout 返回、用户迭代协议、Str/StringView 与切片 | X v1 之外 | v2 | 需新增 | 2,3,4 | — |

## 函数类型与闭包

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ◐ 部分 | N04 | 闭包：lambda 直接作实参、函数引用 ::f、move 闭包返回与存储 | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 2,3,4 | [0278](../archive/specs/0278-borrowed-closure-escape-verification.md) [0363](../archive/specs/0363-closure-scope-escape.md) [0364](../archive/specs/0364-refine-closures.md) [0365](../archive/specs/0365-closure-return-facts.md) [0370](../archive/specs/0370-refine-lambda-bodies.md) [0837](../archive/specs/0837-unbound-top-level-function-reference.md) [0852](../archive/specs/0852-concrete-list-field-call-borrow.md) [1062](../archive/specs/1062-v1-unit-map-input.md) [1077](../archive/specs/1077-v1-unit-by-value-call.md) [borrowed-closure-escape](../architecture/borrowed-closure-escape.md) [0034-refine-closures-and-callable-views](../adr/accepted/0034-refine-closures-and-callable-views.md) |
| ✅ 已交付 | S1 | 非逃逸闭包以 exclusive loan 可变捕获 var（D7） | P3 语言增量 | v1 必做 | 需新增 | 2,3,4 | — |

## 集合与迭代

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B14 | Array/List/MutableList：构造、索引、Borrow 遍历、add/clear/removeAt/insert 等 | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0182](../archive/specs/0182-sequential-for-lowering.md) [0279](../archive/specs/0279-runtime-length-container-native.md) [0280](../archive/specs/0280-mutable-list-add.md) [0281](../archive/specs/0281-mutable-list-clear.md) [0282](../archive/specs/0282-mutable-list-remove-at.md) [0283](../archive/specs/0283-mutable-list-remove-last.md) [0284](../archive/specs/0284-mutable-list-remove-first.md) [0285](../archive/specs/0285-mutable-list-insert-at.md) [0321](../archive/specs/0321-mutable-list-element-delivery.md) |
| ✅ 已交付 | B15 | Map/MutableMap 基础：put/get/remove、scoped 借用访问、条件 break/continue/return | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0287](../archive/specs/0287-m2b-and-map-type-system.md) [0288](../archive/specs/0288-map-native-execution.md) [0294](../archive/specs/0294-map-put-control-exit.md) [0297](../archive/specs/0297-map-key-return-cleanup.md) [0299](../archive/specs/0299-owned-map-result-borrow.md) [0300](../archive/specs/0300-single-map-loop-owner-carry.md) [0310](../archive/specs/0310-single-map-conditional-break.md) [0311](../archive/specs/0311-single-map-conditional-continue.md) [0313](../archive/specs/0313-single-map-conditional-return.md) [0318](../archive/specs/0318-map-return-operand-last-use.md) [map-native-execution](../architecture/map-native-execution.md) |
| ✅ 已交付 | B16 | N1a 连续范围 carrier：take/drop/dropLast 与范围绑定局部控制流 | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0289](../archive/specs/0289-n1a-range-carrier.md) [0298](../archive/specs/0298-range-binding-local-control-flow.md) [0315](../archive/specs/0315-range-int-comparisons.md) [0317](../archive/specs/0317-range-normal-short-circuit.md) |
| ✅ 已交付 | L4 | IntRange/LongRange 可存储 Copyable 值、in / not in、升序基本 for | P3 语言增量 | v1 必做 | 已定义 | 2,3,4 | [0328](../archive/specs/0328-integer-range-values.md) [0329](../archive/specs/0329-integer-range-iteration.md) |
| ✅ 已交付 | L13 | Map 插入序借用遍历（D8） | P3 语言增量 | v1 必做 | 已定义 | 2,3,4 | [0331](../archive/specs/0331-map-borrowed-iteration.md) |
| ✅ 已交付 | L13b | MutableMap.consume 整体移交为只读 Map | P3 语言增量 | v1 必做 | 已定义 | 2,3,4 | [0291](../archive/specs/0291-readonly-map-construction.md) |
| ✅ 已交付 | L16 | 同步、非逃逸 Borrow 回调的 forEach 与 List/Map 高层基础 API | P3 语言增量 | v1 必做 | 已定义 | 2,3,4,5 | [0972](../archive/specs/0972-foreach-high-level-api.md) [collection-api-followups](../proposals/collection-api-followups.md) [v1-freeze-decisions](../proposals/v1-freeze-decisions.md) |
| ◐ 部分 | S3 | 集合算法 map、fold、contains、indexOf、reverse 与后续原地算法 | P3 语言增量 | v1 建议 | 已定义 | 2,3,4,5 | [0980](../archive/specs/0980-collection-algorithms-batch-a.md) [0973](../archive/specs/0973-sequential-container-membership.md) [1050](../archive/specs/1050-view-map-initializer.md) [1062](../archive/specs/1062-v1-unit-map-input.md) [1072](../archive/specs/1072-v1-nullable-unit-element-writes.md) [collection-algorithm-ownership-r3](../proposals/collection-algorithm-ownership-r3.md) [v1-freeze-decisions](../proposals/v1-freeze-decisions.md) |
| ✅ 已交付 | S6 | Map 带初值构造 mapOf("a" to 1) | P3 语言增量 | v1 建议 | 已定义 | 2,3,4 | [0832](../archive/specs/0832-standard-pair-to.md) [0968](../archive/specs/0968-non-empty-map-of.md) |
| ⏸ 延后 | X04 | N1b、filter 视图、consume 链；step/downTo 与反向迭代 | X v1 之外 | v1.x | 需新增 | 2,3,4 | [0292](../specs/drafts/v0.43/0292-immediate-consuming-sequence.md) |

## 文本与 IO

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B07 | String：字面量、拼接、内容比较、String.clone、println(String) | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0189](../archive/specs/0189-standard-println-output.md) [0236](../archive/specs/0236-explicit-string-clone.md) [string-clone](../architecture/string-clone.md) |
| ✅ 已交付 | B22 | argv 词频程序（Map 版）与 main(args) | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4,6 | [0274](../archive/specs/0274-argv-word-frequency.md) [0295](../archive/specs/0295-map-argv-word-frequency.md) |
| ✅ 已交付 | L2 | 字符串插值降级："${x}" 要求 x : Display（D2） | P3 语言增量 | v1 必做 | 已定义 | 2,4 | [0824](../archive/specs/0824-result-payload-display-interpolation.md) [0826](../archive/specs/0826-enum-value-display-interpolation.md) [0751](../archive/specs/0751-active-nominal-payload-display.md) [1053](../archive/specs/1053-v1-fallible-expressions.md) |
| ✅ 已交付 | L5 | 文本 API：已启用字节长度、复制/严格UTF-8、字节切片、split/lines、parseLong、checkedPlus、字节级查询、trim系列、toCharArray与StringBuilder | P4 文本与 IO | v1 必做 | 已定义 | 2,4,5 | [0903](../archive/specs/0903-text-checked-plus-collision.md) [0731](../archive/specs/0731-public-text-segmentation.md) [0746](../archive/specs/0746-active-result-string-clone.md) [0886](../archive/specs/0886-text-queries.md) [0906](../archive/specs/0906-text-trim.md) [0907](../archive/specs/0907-text-to-char-array.md) [0913](../archive/specs/0913-string-builder.md) [13-program-runtime-standard-library](../guide/13-program-runtime-standard-library.md) [text-input-and-io](../proposals/text-input-and-io.md) |
| ✅ 已交付 | L6 | 同步 IO 的文件读写、目录路径、标准流错误与 exitProcess（D9） | P4 文本与 IO | v1 必做 | 已定义 | 2,4,5 | [0831](../archive/specs/0831-path-join.md) [0842](../archive/specs/0842-unbuffered-stdout.md) [0878](../archive/specs/0878-unbuffered-stderr.md) [0926](../archive/specs/0926-file-io.md) [0942](../archive/specs/0942-stdin-read-line.md) [0965](../archive/specs/0965-directory-list.md) [0969](../archive/specs/0969-exit-process.md) [1047](../archive/specs/1047-v1-value-and-io.md) [13-program-runtime-standard-library](../guide/13-program-runtime-standard-library.md) [text-input-and-io](../proposals/text-input-and-io.md) [v1-freeze-decisions](../proposals/v1-freeze-decisions.md) |
| ✅ 已交付 | L21 | main 可返回 Result<Unit, E>（E : Display）：Err 时 stderr 输出 `error: …`，退出码 1（D9） | P4 文本与 IO | v1 必做 | 已定义 | 2,4,5 | [0858](../archive/specs/0858-unit-result-carrier.md) [0859](../archive/specs/0859-result-process-entry.md) [0861](../archive/specs/0861-nominal-result-display.md) [0864](../archive/specs/0864-run-child-exit-forwarding.md) [0732](../archive/specs/0732-result-entry-oracle-unit.md) [0830](../archive/specs/0830-active-result-error-display.md) [0846](../archive/specs/0846-scalar-result-process-entry.md) [0938](../archive/specs/0938-std-errors-display.md) [1047](../archive/specs/1047-v1-value-and-io.md) [v1-freeze-decisions](../proposals/v1-freeze-decisions.md) |

## 标准库与运行时

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B11 | 非泛型递归 Box enum 的构造、运输与析构 | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | [0230](../archive/specs/0230-recursive-boxed-enum-native.md) |
| ✅ 已交付 | B17 | Rc<T> 核心路径与 Koven prelude（error、Pair、Result 源码） | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4 | — |
| ✅ 已交付 | E4 | Result/Ok/Err 注入内建环境（单文件与 project 相同）；kovenc check 与 --help | P0 止血 | v1 必做 | 已定义 | 5,6 | [0349](../archive/specs/0349-builtin-result-and-check.md) |
| ✅ 已交付 | N07 | Box.value / unbox() 与 Rc.value 字段投影 | P2 补齐现有 Guide 能力 | v1 必做 | 已定义 | 2,3,4 | [0359](../archive/specs/0359-refine-rc.md) [0681](../archive/specs/0681-box-value-place.md) [0685](../archive/specs/0685-box-native-payload.md) [0689](../archive/specs/0689-box-unbox-ownership.md) [0693](../archive/specs/0693-rc-inline-payload-projection.md) [0701](../archive/specs/0701-box-unbox-ssa.md) [1052](../archive/specs/1052-v1-member-receivers.md) |
| ✅ 已交付 | L8 | Box 访问面措辞修正：box.value 为只读 projection place、unbox(): T | P3 语言增量 | v1 必做 | 需新增 | 2 | [0681](../archive/specs/0681-box-value-place.md) [0685](../archive/specs/0685-box-native-payload.md) [0887](../archive/specs/0887-guide-box-case-sync.md) |
| ✅ 已交付 | T1 | 受限线程：thread(move { }) : Thread<T>、join()、channel（多生产者单消费者）；drop 时隐式 join；worker abort 即进程 abort；只转移所有权（D5） | P4 文本与 IO | v1 必做 | 已定义 | 2,3,4,5 | [0915](../archive/specs/0915-thread-frontend.md) [0917](../archive/specs/0917-channel-frontend.md) [0918](../archive/specs/0918-thread-lowering.md) [0919](../archive/specs/0919-channel-lowering.md) [thread-transfer](../proposals/thread-transfer.md) [v1-freeze-decisions](../proposals/v1-freeze-decisions.md) |
| ✅ 已交付 | L6b | time/sleep/math 基础 API | P4 文本与 IO | v1 必做 | 已定义 | 2,4,5 | [0879](../archive/specs/0879-basic-math.md) [text-input-and-io](../proposals/text-input-and-io.md) [v1-freeze-decisions](../proposals/v1-freeze-decisions.md) |
| ⏸ 延后 | X05 | Weak<T> 与 Rc 环处理；Copyable 显式 opt-in/opt-out | X v1 之外 | v1.x | 需新增 | 2,5 | — |
| ⏸ 延后 | X09 | Shareable、Arc/Mutex/原子、scoped threads；Lazy 与共享可变全局（G3/G4） | X v1 之外 | v2 | 需新增 | 2,3,4,5 | [global-and-static-state](../proposals/global-and-static-state.md) |
| ⏸ 延后 | X10 | unsafe、RawPtr、extern "C"、标准库自写（D6） | X v1 之外 | v2 | 需新增 | 1,2,4,5 | — |

## 编译器结构

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B01 | Cargo workspace、索引式 AST、诊断与 fixture 骨架 | S0 已交付基线 | v1 必做 | — | 0 | [pipeline-and-workspace](../architecture/pipeline-and-workspace.md) |
| ✅ 已交付 | B05 | typed SSA → LLVM → 本机可执行文件；AArch64 macOS 与 x86_64 Linux glibc 双宿主 | S0 已交付基线 | v1 必做 | — | 4 | [0228](../archive/specs/0228-linux-x86-64-native-host.md) [0239](../archive/specs/0239-linux-ci-gates.md) [ssa-codegen-runtime](../architecture/ssa-codegen-runtime.md) |
| ✅ 已交付 | B12 | M1A 多文件程序贯通：跨文件字段可变性、直接字段 Borrow、unit for | S0 已交付基线 | v1 必做 | 已定义 | 2,3,4,6 | [0263](../archive/specs/0263-unit-field-mutability.md) [0264](../archive/specs/0264-unit-direct-field-borrow.md) [0265](../archive/specs/0265-unit-iteration-facts.md) [0268](../archive/specs/0268-unit-iteration-native.md) |
| ✅ 已交付 | E1 | 前端硬门禁：Deferred/Error 不进入所有权与 codegen；未知成员报诊断；内部错误结构化；L0165 用户措辞 | P0 止血 | v1 必做 | — | 2 | [0319](../archive/specs/0319-final-type-admission-diagnostics.md) [0323](../archive/specs/0323-final-admission-static-recovery.md) [0324](../archive/specs/0324-final-admission-user-messages.md) |
| ▶ 进行中 | E5 | 编译器分层独立复审：先 R0–R3 前端与交接，再结构收口全链路及发布复审 | P1 结构 | v1 必做 | — | 0,1,2,3,4,5,6 | [0392](../specs/active/0392-compiler-layered-review.md) [1067](../archive/specs/1067-v1-thread-capture-shadow.md) |
| ▶ 进行中 | E2 | 管线合并：单文件走 compilation-unit 管线，删除重复的 checker/lower_frontend（D10） | P1 结构 | v1 必做 | — | 2,3,4 | [0341](../specs/active/0341-shared-lowering-core.md) |
| ▶ 进行中 | E3 | 通用所有权细化层：typed + ownership facts → 显式 move/drop/loan 指令 + CFG → SSA（D10） | P1 结构 | v1 必做 | — | 3,4 | [0350](../archive/specs/0350-ownership-refinement-nullable-pilot.md) [0356](../archive/specs/0356-refine-when-family.md) [0358](../archive/specs/0358-refine-assignment-inout.md) [0359](../archive/specs/0359-refine-rc.md) [0357](../archive/specs/0357-string-when-ownership-facts.md) [0360](../archive/specs/0360-string-when-refinement.md) [0361](../archive/specs/0361-refine-generic-value-class.md) [0362](../archive/specs/0362-refine-pending-arguments.md) [0364](../archive/specs/0364-refine-closures.md) [0370](../archive/specs/0370-refine-lambda-bodies.md) [0371](../archive/specs/0371-refine-integer-range-text.md) [0372](../archive/specs/0372-refine-generic-class-enum.md) [0373](../archive/specs/0373-refine-destructuring-range-for.md) [0374](../archive/specs/0374-refine-ownership-primitives-const.md) [0375](../archive/specs/0375-refine-sequential-containers.md) [0376](../archive/specs/0376-refine-container-for-generate.md) [0377](../archive/specs/0377-refine-box-map.md) [0378](../archive/specs/0378-refine-class-fields-rc-and-null-views.md) [0379](../archive/specs/0379-refine-reassignment-and-move-enum-when.md) [0380](../archive/specs/0380-refine-deinit-nested-fields-and-box-payloads.md) [0381](../archive/specs/0381-refine-default-routing-and-legacy-retirement.md) [0382](../archive/specs/0382-refine-map-ops-and-primitive-retirement.md) [0383](../archive/specs/0383-refine-final-legacy-retirement.md) [0384](../archive/specs/0384-refine-legacy-module-retirement.md) [0385](../archive/specs/0385-refine-deinit-borrow-heap-nullable-if-string-field-retirement.md) [0386](../archive/specs/0386-refine-inout-delegation-object-destructuring-retirement.md) [0387](../archive/specs/0387-refine-string-clone-box-value-field-when-retirement.md) [0388](../archive/specs/0388-refine-numeric-for-runtime-container-map-get-consume-retirement.md) [0389](../archive/specs/0389-refine-known-function-shared-capture-container-element-retirement.md) [0393](../archive/specs/0393-refine-range-borrow-result-rc-closure-retirement.md) [0394](../archive/specs/0394-refine-string-clone-retirement.md) [0395](../archive/specs/0395-refine-nullable-while-retirement.md) [0396](../archive/specs/0396-refine-map-iteration-retirement.md) [0397](../archive/specs/0397-refine-nullable-map-and-closure-retirement.md) [0455](../archive/specs/0455-refine-owned-nullable-when.md) [0451](../archive/specs/0451-cross-parent-leaf-test-shells-batch-retirement.md) [0452](../archive/specs/0452-lang-codegen-non-ssa-leaf-and-sibling-shells-batch-retirement.md) [0453](../archive/specs/0453-lang-codegen-remaining-leaf-and-llvm-shells-batch-retirement.md) [0454](../archive/specs/0454-refine-untriggered-linear-scalars.md) [0456](../archive/specs/0456-runtime-buffer-responsibility-and-size-debt.md) [0457](../archive/specs/0457-native-entry-tests-and-size-debt.md) [0458](../archive/specs/0458-ssa-verifier-responsibility-and-size-debt.md) [0459](../archive/specs/0459-ssa-domain-tests-and-size-debt.md) [0460](../archive/specs/0460-verifier-borrowed-call-and-place-tests.md) [0461](../archive/specs/0461-model-error-and-numeric-source-identity.md) [0462](../archive/specs/0462-refine-call-and-control-merge-responsibility.md) [0463](../archive/specs/0463-ownership-operation-and-lowering-domains.md) [0464](../archive/specs/0464-native-interface-and-receiver-test-domains.md) [0465](../archive/specs/0465-llvm-instruction-dispatch-families.md) [0466](../archive/specs/0466-name-resolver-expression-domain.md) [0467](../archive/specs/0467-type-container-and-lambda-domains.md) [0468](../archive/specs/0468-lexer-and-call-recovery-test-domains.md) [0469](../archive/specs/0469-expression-and-resource-exchange-test-domains.md) [0470](../archive/specs/0470-type-table-and-typed-file-domains.md) [0471](../archive/specs/0471-unit-signature-types-and-body-product.md) [0472](../archive/specs/0472-unit-canonical-delegation-and-ownership-product.md) [0473](../archive/specs/0473-drop-expression-and-unit-place-access.md) [0474](../archive/specs/0474-single-ownership-lifecycle-and-declarations.md) [0475](../archive/specs/0475-fixture-discovery-execution-and-contracts.md) [0476](../archive/specs/0476-conditional-leaf-instance-replay-domain.md) |
| ⏸ 延后 | X12 | 协程/async 与自举 | X v1 之外 | v3+ | 需新增 | — | — |

## 工具链

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B18 | kovenc build/run、本地 project、JSON Lines 诊断、LSP、formatter、TextMate 与 Tree-sitter | S0 已交付基线 | v1 必做 | 已定义 | 6 | [0187](../archive/specs/0187-multifile-lsp-diagnostics-definition.md) [0251](../archive/specs/0251-lsp-unit-name-snapshot.md) [0267](../archive/specs/0267-editor-corpus-gate.md) [tooling](../architecture/tooling.md) |
| ✅ 已交付 | B18d | CLI 最终调试产物与双宿主源码断点 | P0 止血 | v1 必做 | 已定义 | 4,6 | [0369](../archive/specs/0369-final-debug-artifacts.md) |
| ✅ 已交付 | CI390 | 预置 Linux CI 工具链镜像与分阶段切换 | P0 止血 | v1 必做 | — | 0 | [0390](../archive/specs/0390-prebuilt-ci-toolchain.md) |
| ✅ 已交付 | TEST391 | Codegen 测试诊断落盘与有界失败摘要 | P0 止血 | v1 必做 | — | 0 | [0391](../archive/specs/0391-codegen-test-diagnostics.md) |

## 安全验证

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B20 | Linux ASan/LSan 有界接线与资源程序随机生成首片（M4b） | S0 已交付基线 | v1 必做 | — | 4 | [0266](../archive/specs/0266-native-sanitizer-wiring.md) [0269](../archive/specs/0269-generated-resource-programs.md) |
| ✅ 已交付 | V3 | Linux ASan/LSan 覆盖当前矩阵及验收程序，预期中止单独核验 | P5 验收与发布 | v1 必做 | — | 4 | [0266](../archive/specs/0266-native-sanitizer-wiring.md) [0871](../archive/specs/0871-v3-expected-abort-sanitizers.md) [0872](../archive/specs/0872-v1-run-ok-probe-batches.md) [0875](../archive/specs/0875-v1-run-ok-release-evidence.md) [0812](../archive/specs/0812-linux-program-sanitizer-evidence.md) [0850](../archive/specs/0850-program-sanitizer-witness-layout.md) [0854](../archive/specs/0854-program-sanitizer-export-command.md) [0925](../archive/specs/0925-v1-program-sanitizers.md) [0953](../archive/specs/0953-sanitizer-all-run-ok.md) [0567](../specs/active/0567-v1-release-evidence.md) |
| ☐ 未开始 | V4 | M4b 随机生成扩展到 E3 之后的通用 lowering | P5 验收与发布 | v1 建议 | — | 4 | [0269](../archive/specs/0269-generated-resource-programs.md) [native-safety-validation](../proposals/native-safety-validation.md) |
| ⏸ 延后 | X02 | macOS 动态检测、UBSan、外部审计（M4 其余） | X v1 之外 | v1.x | — | 4 | — |

## 验收、发布与文档

| 状态 | ID | 内容 | 阶段 | 优先级 | Guide | Phase | Spec / 依据 |
|---|---|---|---|---|---|---|---|
| ✅ 已交付 | B19 | 可执行 tour 与 Guide Litmus 门禁 | S0 已交付基线 | v1 必做 | — | 6 | [0238](../archive/specs/0238-guide-litmus-gate.md) [0262](../archive/specs/0262-current-tutorial-plan-coverage.md) [0271](../archive/specs/0271-tour-combination-coverage.md) [README](../tutorials/README.md) |
| ✅ 已交付 | B21 | 双宿主 preview 包与独立安装验收 | S0 已交付基线 | v1 必做 | — | 6 | [0272](../archive/specs/0272-preview-candidate-package.md) [0322](../archive/specs/0322-preview-libxml2-host-compatibility.md) |
| ✅ 已交付 | B25 | Guide 拆分首片：Compiler Contracts 独立真源（D11） | S0 已交付基线 | v1 建议 | — | — | [0233](../archive/specs/0233-parser-compiler-contracts.md) |
| ✅ 已交付 | V0 | 154 个 probe 与六个验收程序源码入库，作为 conformance 种子与切换门槛的固定集合 | P0 止血 | v1 必做 | — | 6 | [0354](../archive/specs/0354-conformance-corpus.md) |
| ✅ 已交付 | G46 | Guide v0.46 决策批：E4、D1、D2、D4、D7、D9、D12–D15、L14 与错误模型 | P0 止血 | v1 必做 | 需新增 | — | [v0.46-language-decisions](../proposals/v0.46-language-decisions.md) |
| ✅ 已交付 | L14 | 按 D6 将 unsafe、extern 与 RawPtr 草图移出 Guide（D6） | P3 语言增量 | v1 必做 | 已定义 | — | [13-program-runtime-standard-library](../guide/13-program-runtime-standard-library.md#受控底层能力的边界) [unsafe-and-ffi-boundary](../proposals/unsafe-and-ffi-boundary.md) |
| ✅ 已交付 | V1 | 十个 V1 验收程序（词频、配置解析、表达式求值、RAII 状态机、二进制编解码、链表/栈、文本日志汇总、泛型查询管道、共享 DAG 析构、受限并发管道）双宿主运行正确且 ASan/LSan 干净 | P5 验收与发布 | v1 必做 | — | 6 | [0567](../specs/active/0567-v1-release-evidence.md) [0857](../archive/specs/0857-map-membership.md) [0925](../archive/specs/0925-v1-program-sanitizers.md) |
| ✅ 已交付 | V2 | Conformance 矩阵：按 Guide 每章正反例，合法 100% 运行、非法 100% 前端诊断、0 ICE | P5 验收与发布 | v1 必做 | — | 2,3,4 | [0567](../specs/active/0567-v1-release-evidence.md) [0807](../archive/specs/0807-conformance-entry-command-evidence.md) [0808](../archive/specs/0808-conformance-project-transform-evidence.md) [0809](../archive/specs/0809-conformance-abort-oracle.md) [0820](../archive/specs/0820-conformance-primary-diagnostic-ranges.md) [0884](../archive/specs/0884-v2-feature-probes.md) [v1-freeze-decisions](../proposals/v1-freeze-decisions.md) |
| ◐ 部分 | V5 | README、教程、Architecture 按实测能力重写；Guide 不含“当前实现到哪一步”的句子 | P5 验收与发布 | v1 必做 | — | — | [0902](../archive/specs/0902-range-tour-cli-import.md) [0691](../archive/specs/0691-box-payload-tour.md) [0700](../archive/specs/0700-parse-setting-tour.md) [0737](../archive/specs/0737-text-records-tour.md) [0741](../archive/specs/0741-result-must-use-tour.md) [0816](../archive/specs/0816-result-propagation-tour.md) [0888](../archive/specs/0888-tour-numbers-text.md) [0937](../archive/specs/0937-tour-refresh.md) [1050](../archive/specs/1050-view-map-initializer.md) [1055](../archive/specs/1055-v1-structural-equality.md) [1060](../archive/specs/1060-v1-nullable-conversion-elvis.md) |
| ◐ 部分 | V6 | v1.0 发行：双宿主安装包、使用材料与已知限制 | P5 验收与发布 | v1 必做 | — | 6 | [0272](../archive/specs/0272-preview-candidate-package.md) [0722](../archive/specs/0722-preview-uninstall-consistency.md) [0733](../archive/specs/0733-preview-manager-initialization.md) [0745](../archive/specs/0745-preview-management-lifecycle-evidence.md) [0750](../archive/specs/0750-formal-release-lifecycle-gate.md) [0766](../archive/specs/0766-preview-archive-snapshot-path.md) [0770](../archive/specs/0770-preview-malformed-package-diagnostics.md) [0805](../archive/specs/0805-preview-offline-verification.md) [0811](../archive/specs/0811-offline-release-evidence.md) [0812](../archive/specs/0812-linux-program-sanitizer-evidence.md) [0813](../archive/specs/0813-actions-release-provenance.md) [0850](../archive/specs/0850-program-sanitizer-witness-layout.md) [0851](../archive/specs/0851-preview-archive-file-parent.md) [0853](../archive/specs/0853-preview-command-environment-evidence.md) [0854](../archive/specs/0854-program-sanitizer-export-command.md) [0856](../archive/specs/0856-preview-bootstrap-platform-admission.md) [0944](../archive/specs/0944-known-limitations.md) [measurement-distribution](../proposals/measurement-distribution.md) [v1-freeze-decisions](../proposals/v1-freeze-decisions.md) |
| ✅ 已交付 | V7 | 用户程序编译与运行成本基线（手动报告） | P5 验收与发布 | v1 建议 | — | 6 | [0929](../archive/specs/0929-program-performance-baseline.md) [0948](../archive/specs/0948-bench-measurement.md) [0949](../archive/specs/0949-bench-evidence.md) [0950](../archive/specs/0950-check-only.md) |
| ⏸ 延后 | X03 | 正式分发及 M5 其余测量 | X v1 之外 | v1.x | — | — | [measurement-distribution](../proposals/measurement-distribution.md) |
