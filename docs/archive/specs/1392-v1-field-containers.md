# SPEC-1392：class 字段里的容器作接收者

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `this.m[k] = v`、`h.m[k] ?: 0`、`push(&this.xs, 3)`、`this.xs.removeLastOrNull()` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `b82fee2cb` |
| 所属 Phase | 4 |
| 路线图 | [S3、L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 08](../../guide/08-class-family-members.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义，前端早已接受这些写法 |

## 目标与边界

`owner.field` 是稳定的字段位置时，字段里的容器可以直接作接收者。`owner` 可以是 `this`、局部绑定、
形参，也可以是它们的多层字段：

- 写 Map：`put`、`m[k] = v`、`remove`。旧值与被移除的值各析构一次；值求值中途 `return` 时不写入，已求值的键随之析构。
- 读 Map：`m[k]`、`in`、`!in`、`contains`、`withValue`，以及嵌套回退 `this.m[a] ?: this.m[b] ?: 3`。键先求值，之后才借用 Map。
- `inout` 实参：`&this.xs`、`&h.xs`、`&h.i.xs`；兄弟字段可以同时借出，如 `two(&this.xs, &this.ys)`、`mark(&h.m, h.s)`。
- 顺序容器：`removeLastOrNull` 等可空变异 API、`sort`、`getOrNull` 的绑定与 Elvis。
- Map 的键可以直接取自对象字段：`m[c.name]`、`this.m.remove(c.name)`，只借用，不移走。

只有接收者可独占时才能变异。只读方法、借用形参与 `val` 字段仍报 `L0134`，同一字段既借出又读取仍报 `L0135`。

SSA 校验随之放宽两处：Map 的就地写入与 MoveOnly `inout` 实参，除 `inout` 形参的借用外，也接受
`ExclusiveHeapFieldLoan` 产生的借用。它直接指向堆对象内的存储，没有需要写回的局部快照。形成借用时须
独占父对象且与活动借用不重叠，使用时须仍活跃、没有活动的再借用，实参之间须互不相交，这些检查都不变。

### 显式边界（未纳入本片）

以下写法报 `UnsupportedNode`：

- 多层字段作 `inout` 实参时，同一次调用还借用同一根对象的其他非复制字段：`two(&this.i.xs, &this.i.ys)`、`text(&this.i.xs, this.s)`。实参是 `Int` 等可复制字段时可用。
- `requireValue` 的接收者是借用形参或 `this` 的 Map 字段；可用 `withValue`。
- Map 位于容器元素的字段、枚举载荷或临时对象里。

## 验收

`native_cli field_containers`（7 例，正例均跑两个原生入口）覆盖上述写法的结果、析构次序与拒绝；
`container_operation_tests::field_loans` 覆盖共享、已结束、有再借用、重叠、父对象只读及局部容器的借用仍被 SSA 校验拒绝。

## 本地实测

macOS arm64，LLVM 21.1.8；只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-cli --test native_cli`：`field_containers map inout or_null narrowed element_fields` | 249 过，0 败，1 忽略（原有） |
| `lang-codegen --lib`：SSA 校验、容器操作、Map、`inout`、`refine_subset` 相关 | 444 过，0 败 |
| 写入、移除、`inout` 实参、中途 `return` 等程序的堆检查与 `leaks` | 输出一致，0 泄漏 |
| `lang-codegen`、`lang-cli` 的 clippy | 通过 |
