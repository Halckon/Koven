# SPEC-1107：顺序容器字段下标的部分分支退出

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查下标部分路径退出时的字段借用 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `fix/spec-1107`，`18e7674f9`，接续 SPEC-1102 |
| 所属 Phase | 4，原生验证覆盖 5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

`h.xs[if (b) { consume(h); return } else 0]!!` 有一条下标正常完成的路径。
[前端](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/container.rs)
先求接收者位置和下标，仅在正常路径检查元素访问。Phase 4 对已支持的顺序容器字段读取，
按 `if`、`when` 的实际分支及已支持的 Elvis 空值边处理本次字段投影的借用。
提前结束借用必须有前端无正常后继的事实，
不提前释放无关的外层借用。正常分支按原顺序完成下标、越界检查和读取。
保留调用期借用、MoveOnly 移出诊断、原有字段与布局限制，不修改语言规则、ABI 或运行时。

## 复现与修复

基线的单文件和项目检查通过，原生运行分别以 2、1 退出并报 InvalidModel。
单独删除下标访问后，退出臂可以交付父对象。原因是原来只在整个下标无后继时提前归还字段借用。
若另一臂能正常到达读取，退出臂中的调用或替换先于最后的跳转，跳转清理来不及归还借用。

- [下标求值](../../../crates/lang-codegen/src/ssa/refine/build.rs)仅为前端确认下标和访问均可正常完成的元素读取
  登记本次借用起点。接收者先求值，保持原来的字段投影。
- [分支入口](../../../crates/lang-codegen/src/ssa/refine/build/condition/entry_drops.rs)与
  [准入检查](../../../crates/lang-codegen/src/ssa/refine/subset/scalar_text/control.rs)共用
  [语句的前端事实](../../../crates/lang-codegen/src/ssa/refine/input_proofs.rs)。
  分支本身或顺序执行的表达式、局部变量初始化、循环有明确无后继事实时，
  仅逆序结束本次退出所放弃的连续下标读取借用。遇到另一种接收者或内层循环入口即停止。
  若分支实际产生后继则拒绝本次构造。另一个分支仍从原投影读取，由既有验证器核查借用。
- 独立复核发现显式 `block` 内退出和 `h.xs[n ?: return take(h)]!!` 在第二版仍报 InvalidModel。
  分支检查只沿普通块与控制块查找已证明的顺序退出，跳过闭包体，循环只查自身终止事实。
  [Elvis 的标量与自有临时值路径](../../../crates/lang-codegen/src/ssa/refine/build/expression/elvis.rs)
  利用[现有的右侧无后继证明](../../../crates/lang-codegen/src/ssa/refine/elvis/position.rs)，
  仅在左值为空时归还下标借用并求值右侧，非空路径仍用原投影读取。
  [自有调用临时值的另一条准入](../../../crates/lang-codegen/src/ssa/refine/elvis.rs)同样要求右侧无后继。
  空值边保留原有的空包装清理顺序，再结束下标投影借用，非空边仍只交付一次载荷。

## 验收

macOS arm64。基线和第五版候选编译器的 SHA-256 前缀为 `60988b56bb5f` 和 `7d2a534a8b44`。
第一至第四版依次为 `ed3ebba62134`、`132c845fd165`、`e7a71618164a`、`01cbf07d5590`。Cargo 测试均用
`--offline --locked` 和 `--test-threads=2`。

| 验收项 | 命令或过滤器 | 结果 |
|---|---|---|
| [新增双入口回归](../../../crates/lang-cli/tests/native_cli/element_place_internal_errors/field_index_branch.rs) | `cargo test -p lang-cli --test native_cli -- field_index_branch` | 基线在交付、反向替换、循环跳转、嵌套下标和 Unit 插入报 InvalidModel。第一至四版分别重现局部初始化、显式块、标量 Elvis、自有调用临时值的退出失败。新增项核对越界 134、清理顺序、Unit 存在位和原 null，保留 L0131、L0135、L0136。 |
| [SSA 和 LLVM](../../../crates/lang-codegen/src/ssa/refine_subset_tests/routing/nullable_scalar_field.rs) | `cargo test -p lang-codegen --lib -- routing::nullable_scalar_field:: nullable_functions_inside_the_subset_are_routed indexed_copy_field_uses_checked_element_and_releases_owner_after_read borrowed_field_comparison_keeps_result_across_array_for nullable_string_multi_arm_when ordinary_owned_elvis_cleanup_visits_only_exact_return_rows` | 新增项基线报 InvalidModel。第五版 14 项通过。分流前仅建一次投影，退出臂先归还再调用，正常臂完成受检读取后归还。两边经块参数追溯到同一借用，SSA 通过验证并渲染 LLVM。 |
| 双入口补测 | `kovenc check src/main.ko`、`kovenc run src/main.ko`、`kovenc check --project project.toml`、`kovenc run --project project.toml --entry main` | 第二版 20 份程序各 4 次，15 份正常，1 份中止 134，2 份报 L0131、L0135，另 2 份保留以下基线边界。第四版复测显式块和标量 Elvis 共 15 份，14 份正常，1 份越界 134，带副作用的左操作数每次只执行一次。第五版对自有调用、局部接收、字符串、资源载荷及对照共 7 份程序执行 28 次，均正常完成，空值时不调用索引函数，非空时只析构一次资源载荷。 |
| 相关原生回归 | `cargo test -p lang-cli --test native_cli -- field_index_branch move_only_element_index nullable_element_assertion nullable_unit_element_early_return container_get_or_null_releases_index_borrows_on_result_propagation copyable_get_or_null_elvis_keeps_the_index_return_and_skips_fallback copyable_integer_elvis_keeps_an_operand_return_before_the_fallback nested_scalar_elvis_short_circuits_each_nullable_call_in_source_order owned_call_temporary_elvis_joins_string_and_class_fallbacks` | 第五版 25 项通过，含新增 11 项和原有全路径退出、Unit 写入、getOrNull 传播、Elvis 短路与临时值交付。 |
| 差量检查 | `cargo clippy -p lang-codegen --lib -p lang-cli --test native_cli -- -D warnings`、变更文件的 `rustfmt --edition 2024 --check --config skip_children=true`、`git diff --check` | 第五版通过。未运行全量测试和跨宿主 CI。 |

独立复核提出的显式块、标量与自有可空值 Elvis 均已复验。第五版共核查 43 个用例入口、
82 次执行。33 项正常运行，4 项保留 L0135，2 项因越界退出 134，4 项维持既有 InvalidModel。

与 [SPEC-1108](../../archive/specs/1108-v1-enum-floating-payload-equality.md) 合流复验时，
8 份 Unit 下标交付程序分别覆盖构造与插入、父对象交付、替换、普通返回和全分支返回。
另有 4 份浮点枚举与整数对照，合计 48 次单文件和项目检查与运行。组合源码 SHA-256 前缀
`c5d81a798988` 在只有枚举修复时运行报 InvalidModel，在只有字段退出修复时检查报 L0161。
合流后两个入口均输出 take、drop、index、ok、drop，各行顺序一致。退出臂没有读取元素。

## 既有边界

以下程序检查通过，运行报 InvalidModel，单文件退出 2、项目退出 1。

- 在正常完成的下标臂内重写父对象并给出有效下标，如 `if (b) { h = other; 0 } else 0`。
  该路径仍会读取元素，不能据此结束原借用。
- 下标内另开 `while`，在此内层循环中的 `if` 分支交付父对象再 `return`。
  仅凭当前分支无后继，不能排除跳转后仍继续下标的内层循环出口。
  本片保留循环入口已有借用，内层 `break` 后继续读元素的对照用例通过。

另以单文件验证下标内的 `if (b && pred(return take(h))) 1 else 0`、对应的 `||`
及无主体 `when` 的条件调用。交付父对象发生在条件的实参内，基线与第五版仍报 InvalidModel。
第五版中改为 `pred(return 3)` 的对照均成功。这些条件尚未进入本片处理的分支体。
