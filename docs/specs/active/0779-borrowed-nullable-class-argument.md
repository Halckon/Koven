# SPEC-0779：具名普通类所有者的可空借用实参

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护非空类所有者到同步 Borrow 可空形参的原生交接 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 当前基点 | `47b3ef0cee6daa69e98afb75e0f50b631892bf7e` 的 v1 合流树 |
| 历史基点 | `bed6b7d4809d0565b0db8af14f097cae179dd818` |
| 路线图 | N03 |
| 前置 Spec | [SPEC-0764](0764-recursive-class-refine-storage.md) |
| 语言规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |
| 表示合同 | [ADR-0016](../../adr/accepted/0016-interprocedural-borrow-abi.md)、[ADR-0017](../../adr/accepted/0017-nullable-handle-ssa-abi.md) |

## 交付

一个已经完成实参求值且正常派发的同步具名一参调用，可以把具名自有非泛型普通类借给同一名义类型
的可空 Borrow 形参。Refine 核对同源调用、共享实参合同、原根 Place 和同 token 的唯一
`CallReturn` 结束事实。它先借用原根，再用 `SharedReborrow` 交付指向同一句柄槽的可空借用。
正常返回依次结束子借用及父借用。原所有者保留节点清理。

SSA 的这个适配要求来源为已共享借入的普通 `HeapOwner`，结果为精确指回该类型的
`NullableHandle` Shared loan。直接 SSA 回归覆盖同名类型，并独立拒绝另一名义类型、Exclusive
来源和同类型的 Box 来源。

## 验收

- 历史基线的具名 `Node` 实参对照通过前端，原生报 `MissingFact`。显式 `Node?` 同源对照正常执行。
  基线回执 SHA-256 为 `1d575fbb12d60797d5df85db9a426b1d70f572adb4d7f295b1881d35b84f9b51`。
  实参、共享 Place、结束 token 和保留原根析构的核对 SHA-256 为
  `3ae5735e756eb2aad47d7a66c23524c09403725af2b7a27d8ac892d3d59077f8`。
- 历史双宿主各 36 条同源公开命令逐项一致。定向用例从同一个具名根借两次，另查空形参，
  随后读取仍存活的原根并观察两个节点各析构一次。macOS 回执 SHA-256 为
  `7af768c5d738ee2210c6ba1c5402e94afc9e12c6df8d53f955572beecc4b8ca7`，固定 Linux 为
  `08221cdb41045cc4670fb74c769c9397818c86b09527a10be5aa2557bd7fb0de`。
- 历史固定 Linux 的地址及 sanitizer 复核同时观察两次借用原根、空值与唯一释放。原
  [p25b](../../../conformance/probes/p25b_linked_recursive.ko) 的两个公开入口仍报 `UnsupportedNode`。
  回执 SHA-256 为 `29a5ca329b6fd5e76193f025e9498cc57fdb5440876d2714b938f09a1d2c382c`。
  判空后读取 Borrow `Node?` 的字段由 E3 跟踪。
- 当前合流候选在 macOS arm64 与固定 Linux x86_64 各通过上述原生调用和 SSA 限定回归。
