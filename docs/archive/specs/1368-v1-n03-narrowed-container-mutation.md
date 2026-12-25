# SPEC-1368：判空后原地改写容器

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `MutableList<T>?`、`Array<T>?`、`MutableMap<K, V>?` 判空后的改写，或判空视图的重新取得时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch26` |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义，前端早已接受这些写法 |

## 目标与边界

自有的可空 `var` 容器判空后可以直接改写，改写后仍按非空读取：

- `MutableList` 的 `add`、`insertAt`、`removeAt`、`removeFirst`、`removeLast`、`clear`、`swap`，以及 `xs[i] = v`、`xs[i] += v`；`Array` 的下标写入与 `swap`。
- `MutableMap` 的 `put`、`remove` 与 `m[k] = v`。
- `getOrNull` 可以读取判空后的来源。
- 改写可以只发生在一条分支里，也可以在循环体内；`while` 条件与循环后的代码都读到改写后的值。

实现方式是取出载荷、执行原有改写、放回原绑定，再重新取得判空视图。分支汇合或循环使旧视图结束，而前端的非空证明仍然成立时，下一次读取按需重新取得视图。重新取得时仍检查空值：只有前端证明有误才会走到空值边，此时中止而不是读取空载荷。

### 显式边界（未纳入本片）

- `inout` 形参（含 `removeAtOrNull` 等 `inout` 扩展接收者）收到判空后的容器，仍无法编译。
- `when (x) { null -> …; else -> x.add(…) }` 的分支内改写由 [SPEC-1376](1376-v1-n03-nullable-when-arms.md) 交付。
- `y?.size ?: x.size` 这类以容器属性作回退由 [SPEC-1369](1369-v1-n03-read-only-elvis-fallback.md) 交付。

## 验收

`native_cli narrowed_container_mutation`（5 例）：每种改写对后续读取可见、只在一条分支改写、循环内每次改写后重新读取、改写后移走或置空、资源元素各析构一次。

## 本地实测

macOS arm64，LLVM 21.1.8；1365–1369 与 1375–1379 并入 Guide v0.100 主干后一起运行，只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-cli` 定向：`conditional_ownership_cli` 全部；`native_cli` 的判空、汇合临时值、元素、字段读取用例 | 13 过；142 过，0 败（其中 1 条锁定旧限制的断言改为正例后复跑通过） |
| `lang-codegen` 定向：`refine_subset_tests`、`nullable_when` | 393 过，0 败 |
| `lang-frontend` 定向：元素读取、析构规划、字段读取 | 573 过，0 败 |
| 合流前后二进制对照 826 个程序 | 523 个输出一致，6 个由拒绝变为可用，无回归 |
| 三个 crate 的 clippy | 通过 |
