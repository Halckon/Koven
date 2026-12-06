# SPEC-0764：Refine 复用普通类的可空自引用字段布局

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护普通类的可空字段与链式节点布局 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 当前基点 | `47b3ef0cee6daa69e98afb75e0f50b631892bf7e` 的 v1 合流树 |
| 历史基点 | `38fe8c6777b50ef1fd0dc6169819e17f5f546e5b` |
| 路线图 | N03 |
| 语言规范 | [Guide 08](../../guide/08-class-family-members.md)、[Guide 11](../../guide/11-copyability-layout-construction.md) |
| 表示合同 | [ADR-0017](../../adr/accepted/0017-nullable-handle-ssa-abi.md) |

## 交付

Refine 的存储检查接受非泛型普通类的直接可空自引用字段，例如 `Node.next: Node?`。只在字段类型
精确指回当前名义类的可空句柄时结束该次递归检查。其余字段沿原存储检查。构造、字段交换及析构复用
既有 Phase 2、3 事实与 Unit 已定义的堆布局。

## 验收

- 历史基线中，裸节点构造可以执行。加入字段读取、写入或 Inout 字段交换后两入口报
  `UnsupportedNode`。固定 Linux 旧回执 SHA-256 为
  `d08ddb6f8ba499a877d02c0cf485c9535c85b702a270e4f0fcf87d272cb31020`。
- 历史 macOS 与固定 Linux 相同七份输入在两入口验证原 push 的 `size 5`、字段交换和节点析构顺序。
  双宿主回执 SHA-256 为 `4de21adcf7b73160bd56e27d9f5042af1d0ffe9f599efcd6894bec58ad3489ec`。
  原生定向用例为 `recursive_class_handle_keeps_stack_pushes_and_drops_the_chain_in_order`。
  SSA 定向用例核对 `HeapReceiverFieldExchange` 返回精确指回已定义节点类型的 `NullableHandle`。
- 当前合流候选在 macOS arm64 与固定 Linux x86_64 各通过上述原生及 SSA 定向用例。原始
  [p25b](../../../conformance/probes/p25b_linked_recursive.ko) 的调用交付见
  [SPEC-0779](0779-borrowed-nullable-class-argument.md)。原探针的借用字段读取仍由 E3 跟踪。
