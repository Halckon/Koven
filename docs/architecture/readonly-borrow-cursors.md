# 只读 `borrow var` 游标

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改游标声明、换绑、结束点或归根 lowering 时 · **唯一真源**：frontend/codegen 实现与定向测试

语义见 [Guide 10「只读游标」](../guide/10-ownership-borrowing-drop.md#只读游标)，交付范围见
[SPEC-1381](../archive/specs/1381-readonly-borrow-var-cursor.md)。

## 语法与类型

`VariableKind::BorrowVar(Span)` 是独立的声明类别，`borrow_marker()` 同时覆盖 `borrow val` 与 `borrow var`。
类型检查把游标登记为可换绑绑定，窄化事实按 `var` 处理。Phase 2 拒绝复合赋值（L0134）与需要将非空值包装为可空值的换绑（L0162）。
既有可空槽经窄化后仍可换绑。Phase 3 检查同根与可写性，`&cur` 报 L0134。

## 所有权

- 声明与换绑在 `ownership_checking/compilation_unit/dataflow/borrow_cursor.rs`。声明沿用 `borrow val` 的来源检查，
  再把 loan 放宽到整根；根是 receiver 的字段时放宽到整个 receiver。换绑只核对同根，不改变流状态，因此合流和回边
  不需要固定点。
- `BorrowBindingFact::is_cursor()` 标记游标，`BorrowRebindFact` 按赋值表达式排序发布每次换绑。
- 由游标取得的 `borrow val` 继承同一整根来源，换绑后仍保护根。
- 结束点：作用域直接声明了 `borrow var` 时，`borrow_last_use.rs` 把 `while`、`if` 等语句整体算作一次使用，最后一次使用
  所在的语句之后结束。作用域内出现 lambda 时持有到作用域退出。只声明 `borrow val` 的作用域规则不变。
- 作用域退出按 loan 的持有者清理，不只看 `borrow_bindings`：两个 `break` 之间声明的借用局部在跳出边合流后只剩 loan，
  以前会泄漏到循环之后。
- 旧单文件检查器只作测试见证，不识别换绑，对游标赋值仍报 L0134。

## 影子对照

`kernel_projection/borrow_cursor.rs` 把声明投影为整根 `BorrowOpen`，换绑投影为 `BorrowRebind`。以未跟踪的借用形参或
Copyable 局部为根时，为每个根建一个不可变代理槽，否则不同根会被静默接受。以 receiver 为根、需要转换或没有稳定
来源的形状报告范围外。

## lowering

- 预检 `ssa/provider/borrow_result/cursor.rs` 让游标及其直接别名跳过旧的整函数控制流边界；旧 lowering 见到游标即报告未支持。
- `ssa/refine/build/borrow_cursor.rs` 为每个游标保存一个根 loan。每次声明或换绑先从来源投影，用
  `SharedLoanRebase { root, source }` 归到根，再由子到父结束投影链和旧游标，所以循环不形成无界的父链。由游标直接取得的
  借用局部也归根。
- 根已有共享 loan 时直接使用；`Inout` 形参和 receiver 先做 `SharedReborrow`；自有局部先 `BorrowBegin`。后两种根 loan 随游标
  结束。
- `RefineInputs::lends_shared_storage` 让直接借自既有存储的借用局部与共享借用形参使用同一套判空视图。
- 判空后的游标整体写回另一个可空游标时，再借原来的可空 loan，不经非空视图。
- 借用调用作来源、换绑时仍有不能归根的依赖借用，以及各持根 loan 的两个游标互相换绑，报 `UnsupportedNode`；清单见
  SPEC-1381 §6.5。
