# 顺序容器索引后复制字段读取

> **性质**：当前实现及扩展边界 · **状态**：字段读取、就地借用与写入已实现，其余形状仍由 `IndexPlace` 暂缓 · **读取时机**：核对普通 Unit 的索引字段读取、释放顺序或 IndexPlace 边界时 · **唯一真源**：对应前端所有权、Refine 降级与源码回归；不改变 Guide、旧 Single 或兼容 lowering

## 当前范围

[SPEC-1375](../archive/specs/1375-v1-n03-everyday-reads.md) 之后，命名容器的 `xs[i].字段` 可以读取任意可复制字段，下标可以是计算表达式，使用位置不再限于直接 `return`。事实由 `dataflow/element_field_read.rs` 产生：地址求值一次，按整个元素检查访问冲突，容器存活到复制完成。

[SPEC-1380](../archive/specs/1380-v1-element-field-access.md) 之后，同一登记也覆盖字段作借用操作数与写入目标：

- 前端把借用、独占访问都登记在**整个元素**的 place 上；`UnitOwnershipPlace` 仍不能在下标之后追加字段。
- 后端用 `refine/element_field_path.rs` 从表达式还原「容器 → 下标 → 字段」路径。读取沿共享借用链投影；写入由 `build/element_field.rs` 先求下标并检查边界，再求右侧，最后逐层独占借用并替换叶字段。
- SSA 校验器不按「类型 + 字段」推断元素内部的两处不相交，只看最外层元素：常量下标不同的两个元素，其内部也不相交（[SPEC-1563](../archive/specs/1563-v1-place-and-temporary-operands.md)）。

元素字段是容器或 Map 时，下标读取、查询与 `in` 就地借用该字段（[SPEC-1523](../archive/specs/1523-v1-accepted-source-lowering.md)）。
元素之内的容器与对象可以改写、作独占接收者或 `inout` 实参，也可继续嵌套元素（[SPEC-1574](../archive/specs/1574-v1-element-inner-containers.md)），
也可作 `replace`、`swap` 的操作数或共享接收者，值类字段可作独占位置（[SPEC-1575](../archive/specs/1575-v1-nullable-value-places.md)）；
访问范围仍是最外层元素；`ps[1].xs[i] = v` 的下标与右值求值期间，前端拒绝改写 `ps`。
临时容器的元素字段报 L0164，对它按下标写入仍由 `IndexPlace` 暂缓。
下标可含 `return`、`break`、`continue`（[SPEC-1563](../archive/specs/1563-v1-place-and-temporary-operands.md)），退出前先归还为求下标而持有的借用；含 `?` 的下标仍不支持。

下文记录首个切片的合同；其中「仅支持……」的限制以本节为准。

## 已支持的首个切片

```kotlin
class Holder(val n: Int)
fun read(own xs: List<Holder>, i: Int): Int {
    return xs[i].n
}
```

仅支持无自定义析构的普通堆 class 实例、命名的未重绑 owned List 形参、单层索引，以及主构造器中的 Copyable Int 字段。索引限整数常量或只读 Int 形参；函数体只含一条显式 return，字段只作为该 return 的直接值读取，不创建可逃逸借用，不移动整个元素，也不授权写入、交换或重借。容器、元素、字段类型须为本次 Unit 已解析且完成检查的实例。临时根、复合 receiver、计算/跳转索引、循环与其它使用位置仍走原来的拒绝或暂缓。这里的限制用于先闭合前端与后端合同，不构成语言规则。

## 前端：凭据必须来自实际地址求值和冲突检查

1. `dataflow/indexed_copy_field.rs` 从当前 member 及其直接 receiver 取得完全匹配的 `UnitAggregateProjectionDescriptor` 和 `qualified_element_address`。要求 member、element、index 和命名根属于当前函数源单元；字段声明可来自同一类型分析中的另一个单元，不能把它的符号转为当前单元的局部编号。确认 typed receiver 是当前下标表达式，投影是已解析的普通字段，结果类型与真实字段一致，且确为 Copyable Int。保留旧 `UnitOwnershipPlace::push_field` 的门禁；不要把索引后的字段塞进旧的字段前缀。
2. 在 `dataflow/traversal/expression_ast.rs` 的当前 `MemberPlaceRoute::IndexedFieldNeedsProof` 分支，验证使用位置后，只求值一次 receiver-Place 和 index-Read。优先从 `dataflow/container.rs` 复用现有地址求值；只有无新诊断的正常边可继续。对该次索引产生的已解析元素 place 调用现有 `access_place(Read)`，由 canonical place 判断活动独占借用冲突。以整个元素作保守重叠范围，不声称能证明元素内两个字段不相交。不能用普通元素 Read 代替：它会把读取字段误当作读取整个 MoveOnly 元素。
3. 成功后生成仅针对这个表达式的一条候选读取记录：以完整 `UnitExpressionId` 关联 member 与命名根，不使用局部表达式编号。其余身份不重复存储，由同一次 typed analysis 中的实际索引和字段描述重新校验。记录生成不等于签发 loan 或 drop；在舍弃表达式/函数的正常结果、所有权诊断或同一 callable 仍有未解决暂缓时撤回。接入 `dataflow.rs` 的 per-source 提交/全局撤销和 `compilation_unit/product.rs` 的验证，匹配当前 typed analysis 身份。缺失、重复、跨 callable 或前后不一致均不得发布；回滚应清除同一事件的一切候选记录，而不影响之前独立且已完成的事件。仅在 planner 已完成下述匹配后，此成员才不再产生 `IndexPlace`。

## 活跃性、清理与 Refine

- `dataflow/liveness.rs` 只凭本次实际读取记录，把根保活至 member 结果物化，同时保留 index 的活跃性。不能复用 Named member 的快速路径来跳过索引；不能因 index 自身就是 receiver 的末次读而提前释放根。
- `dataflow/drop_planner/expression.rs` 在已匹配的专用 member 分支用 Place 语义推进 receiver，确认实际 index 的正常边，然后保留该次消费的根，按现有 ASAP 规则在 `AfterExpression(member)` 才允许释放。若最后使用需要在这里释放，则仅有一个目标为该根的真实 Drop，且 `AfterExpression(index/element)` 和 Return 边不重复释放。需要在其它位置保活时仍由原计划管理；首个切片不接受有额外 owner/loan 操作且未核对的 cleanup 计划。
- Refine subset 与 builder 要独立复核同一 row、根的实际 ABI 值、字段与具体堆实例布局、正常边 cleanup。复用现有指令顺序：已求值的 index → `ContainerElementPlace`（有界检查）→ 真实元素 place 上的 Shared `BorrowBegin` → `HeapFieldRead`（复制字段）→ `BorrowEnd` → 正常 `finish_expression(member)` 消费 Drop → Return。禁止生成整个 Holder 的 `ReadPlace`。现有 `HeapFieldRead` verifier 要求结果 Copyable；LLVM 通过 loan 从元素槽加载类句柄再定位字段。越界走已有 Abort，不能到达字段读取、借用结束或新造的析构/展开路径。后端不能使用临时推导或伪造记录替代前端凭据，缺项时已有门禁继续生效。
- 上述生产者、清理与 Refine 消费要作为一个可运行切片落地。允许先独立对验证器/后端手工组合进行测试，但不能先扩大前端 validated ownership 的生产准入，也不公开没有实际消费者的事实。

## 验收

Mac 已通过普通 Unit 双布局源码到 native 回归，覆盖借用式 Int 形参、实际返回值、清理顺序、计算索引仍暂缓和布尔索引 L0128。独立后端用例覆盖越界 Abort 与析构顺序。下表也保留尚待扩大覆盖的相邻边界，不表示均已跑过。

| 用例 | 实际观察 |
| --- | --- |
| 双布局：同一 Unit 输入分别用 memory 与 rooted 两种组织方式；另测字段在同一 Unit 的独立源文件且有局部 ID 碰撞 | 事实只能命中该 member 和其实际声明；前端、SSA 都产生独立可观察的确切凭据 |
| 合法动态 Int 与常量索引，使用有区别的两个 Holder | 仅一次 index/address lowering；非空 SSA 中有一次借用、读取、结束，再释放根；native 返回实际对应 Int，容器及其拥有的元素各只释放一次 |
| 运行时越界 | 真实 bounds 失败；不进入字段加载，不为 Abort 合成清理；检查控制流以及普通成功边的 cleanup 不混用 |
| 非 Int 索引、MoveOnly 字段、字段或 owner 不匹配、活动独占借用冲突、不同源的同编号事实 | 保留相应诊断或 `IndexPlace`，不发布可消费的读取与 Drop 组合；命名根或元素被移走也不能读取 |
| 纯边界之外：索引提前 Return、有副作用的索引/receiver、临时或复合根、嵌套路径、借用或写入字段 | 不走新读取合同；保留既有路线，未证明的情况明确暂缓。后续只有相应求值与清理证明到位再扩展 |
