# Koven Specs

> **性质**：变更合同索引 · **状态**：current · **读取时机**：计划、实施或验收一项具体变更时 · **唯一真源**：各 Spec 正文；本轮收尾清单与当前交付见本页，演进实施账本仅保留历史基线

Spec 定义一次可独立验证的 Goal；路线图或 proposal 不会自动批准 Spec。
文档归档只关闭各 Spec 的有界合同，不代表全部语言演进或候选能力完成。

[0344 独立门户内容同步](../archive/specs/0344-site-content-sync.md)维护站点消费主仓库内容与重建通知边界。

[0346 TextMate 语境与插值恢复](../archive/specs/0346-textmate-contexts.md)已按 PR129 双宿主完整 CI 验收归档；归档 head 与合并另验。

[0351 LLVM安装等待边界](../archive/specs/0351-llvm-install-bounds.md)已完成PR双平台验收；归档提交与合并后联动另验。

[0352 CLI source-set 导出](../archive/specs/0352-source-set-export.md)已按 PR138 完整双宿主实现 CI 验收归档；最终 head 与合并后 CI 另验。

[0353 LSP 全文格式化适配](../archive/specs/0353-lsp-formatting.md)已按 PR150 双宿主实现 CI 验收归档；最终 head 与实际 main CI 另验。

## 当前入口

### Active

- PR #477 的 F5/F6 [SPEC-0504–0509](../archive/specs/README.md)已按实现提交的双宿主 CI 和独立证明作业验收归档。

- [Active 合同](active/README.md)：当前本树48份；[0528 DWARF `String` 调试类型与参数/局部变量信息](../archive/specs/0528-dwarf-string-variables.md)已按 PR #505 双宿主 CI（run `46240049113`）验收归档；[0566 F6 第六十四片 `declaration_index` 顶层普通函数准入、函数形态投影与签名终点短路解析双轨证明](active/0566-f6-declaration-index-machine-proof.md)、[0565 F6 第六十三片 `type_checking/map_iteration` 与 `map_iteration_validation` 构造器双射、来源一致性及分量校验双轨证明](active/0565-f6-map-iteration-machine-proof.md)、[0564 F6 第六十二片 `type_checking/constant_evaluation` 逻辑二元短路、负整数字面量直通与求值步进分流双轨证明](active/0564-f6-constant-evaluation-machine-proof.md)、[0563 F6 第六十一片 `ownership_checking/callable_provenance/graph` 平坦来源半格、高度界与均匀合并折叠双轨证明](active/0563-f6-callable-provenance-machine-proof.md)、[0562 F6 第六十片 `ownership_checking/cleanup_condition` 多路决策 DAG 代数化简、均匀折叠与分支边界双轨证明](active/0562-f6-cleanup-condition-machine-proof.md)、[0561 F6 第五十九片 `type_checking/canonical` 规范化类型表槽位规划、后缀截断计数与索引边界双轨证明](active/0561-f6-canonical-table-machine-proof.md)、[0560 F6 第五十八片 `analysis/unit_recovery` 与 `unit_basic_ownership` 恢复分流及短路门禁双轨证明](active/0560-f6-unit-recovery-machine-proof.md)、[0559 F6 第五十七片 `type_checking/range_type_uses` N1a 使用位置门禁与短路求值双轨证明](active/0559-f6-range-type-uses-machine-proof.md)、[0558 F6 第五十六片 `analysis/unit_display_completion` 隐式 Display 补全身份门、资格门与调用派发过滤双轨证明](active/0558-f6-display-completion-machine-proof.md)、[0557 F6 第五十五片 `type_checking/final_admission` 与 `check_ownership` 入口身份门及阻断错误扫描双轨证明](active/0557-f6-final-admission-machine-proof.md)、[0556 F6 第五十四片 `type_checking/range_extension` 与 `text_extension` 宿主授权绑定与文本签名矩阵双轨证明](active/0556-f6-extension-binding-machine-proof.md)、[0555 F6 第五十三片 `ownership_checking/element_index` 有符号 `i128` 索引折叠与溢出拒绝双轨证明](active/0555-f6-element-index-machine-proof.md)、[0554 F6 第五十二片 `ownership_checking/borrow_last_use` 借用存活闭包、死绑定划分与直线表达式过滤双轨证明](active/0554-f6-borrow-last-use-machine-proof.md)、[0553 F6 第五十一片 `ownership_checking/loop_no_carry` 8 阶段生命周期状态机与锁存双轨证明](active/0553-f6-loop-no-carry-machine-proof.md)、[0552 F6 第五十片 `type_checking/constant_graph` SCC 循环过滤与短路自环检测双轨证明](active/0552-f6-constant-graph-machine-proof.md)、[0551 F6 第四十九片 `ownership_checking/handoff` 与 `const_handoff` 交接身份门双轨证明](active/0551-f6-handoff-gate-machine-proof.md)、[0550 F6 第四十八片 `type_checking/result_source` 与 `declaration_frontier` 载体来源准入与声明前沿双轨证明](active/0550-f6-result-source-machine-proof.md)、[0549 F6 第四十七片 `type_checking/flow_effects`（`when_prefix` 与 `syntactic_jumps`）前缀扫描与语法必停双轨证明](active/0549-f6-when-prefix-jumps-machine-proof.md)、[0548 F6 第四十六片 `type_checking/nullable_when` 与 `control_body` 域互斥与尾表达式解包双轨证明](active/0548-f6-nullable-when-machine-proof.md)、[0547 F6 第四十五片 `type_checking/flow_effects` 布尔抽象代数、反向需求与流版本恢复双轨证明](active/0547-f6-flow-effects-machine-proof.md)、[0546 F6 第四十四片 `type_checking/source_authority`、`rc` 与 `string` 来源授权与内建所有权模式双轨证明](active/0546-f6-source-authority-machine-proof.md)、[0545 F6 第四十三片 `type_checking/expression_use` 表达式语境与 `inout` 存储解包双轨证明](active/0545-f6-expression-use-machine-proof.md)、[0544 F6 第四十二片 `ownership_checking/loan_conflict` 借用冲突矩阵与访问降级双轨证明](active/0544-f6-loan-conflict-machine-proof.md)、[0543 F6 第四十一片 `type_checking/borrow_result` 借用返回来源与文本存储原语签名双轨证明](active/0543-f6-borrow-return-machine-proof.md)、[0542 F6 第四十片 `ownership_checking/place_overlap` 逻辑 Place 重叠与元素索引别名双轨证明](active/0542-f6-place-overlap-machine-proof.md)、[0541 F6 第三十九片 `type_checking/constant_value` 常量整数运算与字符串长度不变量双轨证明](active/0541-f6-constant-value-machine-proof.md)、[0540 F6 第三十八片 `type_checking/integer_range` 整数内建与范围运算派发双轨证明](active/0540-f6-integer-range-machine-proof.md)、[0539 F6 第三十七片 `ownership_checking/capture_rules` 闭包捕获作用域、源码包含与传递能力半格双轨证明](active/0539-f6-capture-rules-machine-proof.md)、[0538 F6 第三十六片 `type_checking/literal_value` 整数字面量幅值解码双轨证明](active/0538-f6-literal-value-machine-proof.md)、[0537 F6 第三十五片 `type_checking/argument_mapping` 实参映射与参数模式兼容性双轨证明](active/0537-f6-argument-mapping-machine-proof.md)、[0536 F6 第三十四片 `name_resolution` 作用域链、插入重载与引用优先级双轨证明](active/0536-f6-name-resolution-machine-proof.md)、[0535 F6 第三十三片 `diagnostic` 错误码解析、单行文本校验、目录去重与排序秩双轨证明](active/0535-f6-diagnostic-machine-proof.md)、[0534 F6 第三十二片 `formatting` 保守格式化分隔符栈、缩进与水平空白规则双轨证明](active/0534-f6-formatting-machine-proof.md)、[0533 F6 第三十一片 `source` 行索引、换行查询、列检查点与 UTF-16 偏移双轨证明](active/0533-f6-source-index-machine-proof.md)、[0532 F6 第三十片 `lexer/numeric_and_words` 数字下划线状态机、数值后缀、标识符字节与最长匹配符号/词表双轨证明](active/0532-f6-lexer-numeric-words-machine-proof.md)、[0531 F6 第二十九片 `lexer` 模式栈、插值花括号深度、转义分类与字符字面量闭合双轨证明](active/0531-f6-lexer-modes-machine-proof.md)、[0530 F6 第二十八片 `recovery` 声明主恢复循环与 `trial/recovery` 类型列表闭合双轨证明](active/0530-f6-declaration-recovery-machine-proof.md)与[0529 F6 第二十七片 `when_boundary/compound` 复合选择器栈扫描、分组延续与元素动作双轨证明](active/0529-f6-when-compound-machine-proof.md)为 in-progress；[0527 DWARF 函数参数与局部变量调试信息](../archive/specs/0527-dwarf-local-variables-and-parameters.md)已按 PR #504 双宿主 CI 验收归档；[0526 F6 第二十六片 `boundary` 起始集层级、`NameContext` 停止一致性与修饰符/恢复映射双轨证明](../archive/specs/0526-f6-boundary-machine-proof.md)、[0525](../archive/specs/0525-f6-core-machine-proof.md)、[0524](../archive/specs/0524-f6-class-machine-proof.md)、[0523](../archive/specs/0523-f6-expression-machine-proof.md)、[0522](../archive/specs/0522-f6-operator-machine-proof.md)、[0521](../archive/specs/0521-f6-declaration-machine-proof.md)、[0520](../archive/specs/0520-f6-borrow-result-and-head-machine-proof.md)与[0519 F6 第十九片 `lambda` 块体循环分派、分号跳过、缺失闭合与 `const val` 守卫双轨证明](../archive/specs/0519-f6-lambda-body-machine-proof.md)（F6 第十九至二十六片）已随 PR #499 验收合入并归档；[0518](../archive/specs/0518-f6-type-ref-machine-proof.md)、[0517](../archive/specs/0517-f6-destructuring-machine-proof.md)、[0516](../archive/specs/0516-f6-file-modifiers-machine-proof.md)与[0515](../archive/specs/0515-f6-postfix-boundary-machine-proof.md)（F6 第十五至十八片）已随 PR #496 验收合入并归档；[0514 F6 第十四片 `block` 块语句分隔符、换行边界、显式 `block {` 与缺失块根扫描双轨证明](../archive/specs/0514-f6-block-boundary-machine-proof.md)已随 PR #491 验收合入并归档；[0513 F6 第十三片 `supertypes` 委托边界、`deinit` 后缀决策与 Lambda 尾扫描双轨证明](../archive/specs/0513-f6-supertypes-boundary-machine-proof.md)已随 PR #490 验收合入并归档；[0512 F6 第十二片 `WhenEntryBody` / `SelectorScanState` 换行新选择器与 `if`/`else` 平衡双轨证明](../archive/specs/0512-f6-when-boundary-machine-proof.md)已随 PR #486 归档；[0511 `lang-lsp` 显式工作区 manifest 加载与诊断源码片段上下文](active/0511-lsp-workspace-manifest-and-diagnostic-context.md)为 in-progress；[0510 F6 第十一片词法 owner 栈与构造双轨证明](../archive/specs/0510-f6-lexical-owner-events-machine-proof.md)已按 PR #483 双轨 CI 验收归档；[0503 正式 CI 切换 D10 目录身份与 Scalar Owner 门禁为唯一产物锁多核执行器](../archive/specs/0503-d10-and-scalar-multicore-ci-gate.md)已按 PR #476 正式双宿主 CI 验收归档；[0502 双宿主 `Targeted Tests` 统一启用有限调试符号（`debug=1`）与独立缓存前缀](../archive/specs/0502-macos-limited-debug-ci.md)已按 PR #468 双宿主正式 `ci.yml`（run `45628362539`）验收并归档；[0501 收口 `editors/tree-sitter` 块与 Lambda 同行无分隔符语句漂移（TS-05 闭环）](../archive/specs/0501-ts05-block-separator-closure.md)已随 PR #470 合入并归档；[0500 F6 第五片 Pratt 运算符优先级、结合律与非结合链检出双轨证明](../archive/specs/0500-f6-pratt-precedence-machine-proof.md)、[0499 F6 第四片 `ElsePoisonTail` 缓存可靠与同行花括号保留双轨证明](../archive/specs/0499-f6-adjacent-poison-machine-proof.md)、[0498 F6 第三片 `GroupOwners` 词法深度与 `terminal_owner_events` 栈平衡双轨证明](../archive/specs/0498-f6-group-owners-machine-proof.md)与[0490 F6 首片 `angle_group_closers` 双轨机器证明（Lean 4 + Kani）与路径触发轻量 CI](../archive/specs/0490-f6-angle-group-machine-proof.md)已按 PR #477 全量 F6 双轨 CI（10 片 / 64 定理 / 24 harness）验收归档；[0497 正式 CI `Targeted Tests` 按独立套件拆分为并行矩阵作业](../archive/specs/0497-parallel-targeted-tests-ci.md)已按 PR #466 双宿主正式 `ci.yml`（run `45611921974`）验收并归档；[0496 正式 CI 切换 E2 Replay 与 E2 两源 Unit 为唯一产物锁多核执行器](../archive/specs/0496-formal-e2-ci-gate-switch.md)已按 PR #465 双宿主正式 `ci.yml`（run `45582820903`）验收并归档；[0495 E2 两源 Unit CI 门禁的可撤回影子试点与双宿主 A/B 对账](../archive/specs/0495-e2-two-source-ci-shadow-pilot.md)已按 PR #463 双宿主冷/热 A/B 与 8 项 P2 审阅修复验收并归档；[0494 F5 表面语法增量门禁脚本化校验与单测](../archive/specs/0494-f5-syntax-gate-script.md)、[0493 F4b 完整文件 Tree-sitter 差分路径触发轻量 CI 接入](../archive/specs/0493-f4b-tree-sitter-difftest-ci.md)、[0492 F6 第二片 `OrdinaryGroups` 栈计数不变量与 `GroupClosers::confirmed_closer` 水位单调性双轨证明](../archive/specs/0492-f6-ordinary-groups-machine-proof.md)与[0491 Tree-sitter 剩余已知文法漂移收口（TS-01/TS-02/TS-04）](../archive/specs/0491-tree-sitter-remaining-drift-closure.md)已按 PR #461 CI 全绿验收并归档；[0489 F2a 窄普通括号恢复原型评估与停止/反例契约见证](../archive/specs/0489-f2a-paired-paren-recovery-prototype.md)、[0488 Tree-sitter 已知文法漂移收口（TS-03/TS-05/TS-07）](../archive/specs/0488-tree-sitter-drift-closure.md)与[0487 F4c Formatter 往返全量 AST 投影差分扩展](../archive/specs/0487-f4c-formatter-roundtrip-expansion.md)已随 PR #458 合入并归档；[0486 四入口统一观察适配器与恢复/边界契约矩阵（F0b）](../archive/specs/0486-parser-observation-adapter.md)、[0485 F3c 18 级表达式运算符层级独立参考解析差分（F3c→F4a）](../archive/specs/0485-f3c-expression-difftest.md)、[0484 F3e 声明、类族与完整文件独立参考解析差分（F3e→F4a）](../archive/specs/0484-f3e-file-difftest.md)、[0482 独立参考词法机差分验证（F3b）](../archive/specs/0482-lexer-reference-difftest.md)与[0481 Tree-sitter 与 Rust 完整文件差分测试首片（F4b）](../archive/specs/0481-tree-sitter-difftest.md)已随 PR #456 / #457 合入并归档；[0480 新表面语法增量门禁接入提案与 Spec 模板（F5）](../archive/specs/0480-surface-syntax-incremental-gate.md)已按 PR #477 F5 CI 验收归档；[0479 显式词法块 `block { ... }` 与带括号调用跨行尾 lambda 附着](../archive/specs/0479-explicit-block-and-crossline-lambda.md)已验收归档；[0478 普通块表达式离线差分](../archive/specs/0478-independent-block-difftest.md)与[0477 Parser 与 Formatter 往返差分首片](../archive/specs/0477-parser-formatter-difftest.md)已随 PR #450 合入并经 PR #477 双宿主主 CI 复验归档；[0392 编译器分层复审与前端合同修复](active/0392-compiler-layered-review.md)已启动，阶段与发现按实证结项；[0380 deinit 析构体、多层字段借用、通用 Box 载荷与 MoveOnly 接收者迁入细化层](../archive/specs/0380-refine-deinit-nested-fields-and-box-payloads.md)、[0379 MoveOnly 局部可变重赋值与 MoveOnly 枚举 when 迁入细化层](../archive/specs/0379-refine-reassignment-and-move-enum-when.md)、[0378 复合 class 字段、通用 Rc 负载与智能窄化接收者迁入细化层](../archive/specs/0378-refine-class-fields-rc-and-null-views.md)、[0377 Box、递归装箱枚举与 Map 核心操作迁入细化层](../archive/specs/0377-refine-box-map.md)、[0376 顺序容器 for 遍历与运行时长度构造迁入细化层](../archive/specs/0376-refine-container-for-generate.md)、[0375 顺序容器迁入细化层](../archive/specs/0375-refine-sequential-containers.md)、[0374 所有权原语与 const val 物化迁入细化层](../archive/specs/0374-refine-ownership-primitives-const.md)、[0373 局部解构与整数区间 for 迁入细化层](../archive/specs/0373-refine-destructuring-range-for.md)、[0372 泛型 class 与泛型 Copyable enum 迁入细化层](../archive/specs/0372-refine-generic-class-enum.md)、[0371 整数、区间与文本原语迁入细化层](../archive/specs/0371-refine-integer-range-text.md)与[0370 lambda 体与局部 callable 迁入细化层](../archive/specs/0370-refine-lambda-bodies.md)为in-progress；[0368 文本字节基础](active/0368-text-byte-foundation.md)为in-progress、生产实现待验；[0360 String when refinement 消费](active/0360-string-when-refinement.md)为in-progress、官方CI待验；[0357 String when Unit 清理事实](active/0357-string-when-ownership-facts.md)为in-progress、CI待验；[0356 E3 `when` 家族](../archive/specs/0356-refine-when-family.md)已完成三步并归档；[0358 E3 赋值与 `Inout`](../archive/specs/0358-refine-assignment-inout.md)、[0359 E3 `Rc`](../archive/specs/0359-refine-rc.md)与[0361 E3 泛型实例与 value class](../archive/specs/0361-refine-generic-value-class.md)、[0362 E3 待交付实参](../archive/specs/0362-refine-pending-arguments.md)、[0363 closure scope 逃逸](../archive/specs/0363-closure-scope-escape.md)、[0364 E3 闭包家族](../archive/specs/0364-refine-closures.md)、[0365 闭包返回来源事实](../archive/specs/0365-closure-return-facts.md)已归档；[0291](active/0291-readonly-map-construction.md)保留有界交付待项；[0333静态Map调用](active/0333-static-map-callers.md)为approved、未实施；[0341统一Unit管线](active/0341-shared-lowering-core.md)为in-progress，按 Guide v0.46 推进单文件/project 共用 compilation-unit 检查和代码生成；helper 抽取只作迁移步骤，能力差异与通用 lowering 对账仍开放。Map双分量借用遍历已按[0331有限合同](../archive/specs/0331-map-borrowed-iteration.md)验收归档，原调用/ABI前置分别保留。
- owned source单条件Continue与Return已分别由0312/0314有界验收；更宽控制流保持独立边界。
- [当前实现边界](../architecture/README.md)：Map 的代表场景、证据层级与未评估组合见 [Map 场景矩阵](../architecture/map-native-execution.md#编号场景与保留边界)。

### 本轮 M2B 实用化收尾

2026-10-14 从 actual-main `16b4464f4d012eb4813e264b480de4198520aeee`
（tree `45ab7de3c9dee1996a108ff9d3d1b748e7c84621`）冻结的三片现已完成有界交付。
最终整合输入为 actual-main `b43a475b46c677295254f77d640051dd8edae828`
（tree `57a237d13b1deeab0d5d82ff7bf84800828e2a29`）。以下只关闭本轮有限清单，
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

- [v0.40](drafts/v0.40/README.md)：v0.40 已继承的三项规则实施入口；v0.41引入并由现行版本继承的 move literal 澄清由 SPEC-0279 验收
- [v0.36](drafts/v0.36/README.md)：常量 Phase 2/3/4 已完成
- [v0.37](drafts/v0.37/README.md)：0179/0211/0212 已归档；0182本机补强证据按需从archive追溯
- [完成 Spec Archive](../archive/specs/README.md)：443 份 `done`/`superseded`，只在追溯时读取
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
