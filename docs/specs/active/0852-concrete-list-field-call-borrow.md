# SPEC-0852：具名泛型类的列表字段作为共享调用实参

> **性质**：实施合同和验收账本 · **状态**：in-progress · **读取时机**：维护具名泛型类单层列表字段的普通共享调用时 · **唯一真源**：本片实施及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0837](0837-unbound-top-level-function-reference.md) |
| 路线图 | [N04](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

普通函数可同步共享读取具名自有泛型类的直接 MutableList 字段。Phase 4 按实际
调用、实参、根绑定、字段和具体存储类型核对前端已经登记的 Shared Place 借用。
借用在调用返回后结束，原 owner 仍可继续使用。调用 ABI、声明选择和前端所有权路径
均沿已有实现。直接调用的实参不得在同一求值边上提前退出。

## 验收

先用冻结候选复验原 query_pipeline。macOS 与 Linux 的单文件及项目入口通过前端检查，
原生构建均报 UnsupportedNode。最小对照只把列表持有类改成布局相同的非泛型类后可执行。
新增双入口回归保留原程序的函数引用与 Bucket<Int> 字段调用，并在调用后复读同一字段。

新增用例在 macOS 与固定 Linux 两入口通过。Linux 的 8 项函数引用回归全部通过。完整
query_pipeline 仍报 UnsupportedNode。单独插值 Double 即复现。保留委托与泛型聚合
并直接比较聚合结果的对照可运行。浮点输出合同由 L1 跟踪。
