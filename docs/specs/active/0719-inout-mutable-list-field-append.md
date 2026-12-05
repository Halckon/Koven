# SPEC-0719：Inout 接收者的 MutableList 字段追加

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护普通 class 的 MutableList 字段变更 · **唯一真源**：本片实现与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 当前基点 | `9c124027283f89b0d5bc1a3dd6e274f7e8b892ab` 的 v1 合流树 |
| 历史基点 | `939ffc7dd63328e7cc5319fd5533d7e65c8adbcd` |
| 路线图 | N01、V2 |
| 前置 Spec | [SPEC-0639](0639-generic-mutable-list-field-layout.md) |
| 语言规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 交付

普通 class 的 Inout 方法可以向当前接收者的直接可变 `MutableList` 字段追加元素。Refine 核对同一调用
的字段投影、具体字段布局和已发布的独占接收者预约。元素完成求值后按激活点建立独占字段借用，
使用 `ContainerAppendInout` 写回同一字段的容器头，再结束借用。SSA 对该操作核对来源为直接接收者
字段或已支持的 Inout 形参，并继续检查借用活跃状态和派生借用冲突。

## 验收

- 历史候选在 macOS arm64 和固定 Linux x86_64 的两个公开入口运行原
  [p40](../../../conformance/probes/p40_nested_generic_class.ko)，逐字节输出 `stack\n`，stderr 为空。
  原始源码 SHA-256 为 `14c59512f54ed7bcf38ec0e92d5a103ed73d5d70a9289022cb9e690d51724bb1`。
  双宿主对账 SHA-256 为 `ec1e85e4ae575b68b4eb9c0505fea9e09a748dc6593fc6800bb4b6cd6ddbdfc9`。
- 历史候选覆盖隐式与显式 `this`、MoveOnly String 增长、实参共享读取与提前 return。
  Borrow 方法或 `val` 字段的四种拒绝对照保留 `L0134`。macOS 回执 SHA-256 为
  `f88a052e9165b58ff435bbe4677da84032c7a10ed5bb8cfe4e8905c0e64004c0`。
- 当前合流候选在 macOS arm64 与固定 Linux x86_64 通过写回和实参顺序回归。
  原始探针的两入口均输出 `stack\n`，stderr 为空，证据包通过双宿主对账。
  当前候选以同一 Linux exporter 单独验证原始探针的两个入口。ASan 与独立 LSan
  共四次均匹配原输出，两个布局均有实际插桩见证。正式双宿主 CI 待验。
