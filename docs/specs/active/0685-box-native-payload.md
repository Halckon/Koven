# SPEC-0685：自有 Box 的原生只读载荷

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对自有 Box 的原生复制、共享借用及清理 · **唯一真源**：本片范围及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `7af9d2a828535a4f8a2a589b580b6a7d88ea18a1`，复用既有 SPEC-0685 实现 |
| 所属 Phase | 4 |
| 路线图 | [N07](../../roadmap/by-stage.md#p2-补齐现有-guide-能力)、[L8](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0681](0681-box-value-place.md) |
| 语言规范 | [Guide 11](../../guide/11-copyability-layout-construction.md) |

## 交付范围

具名自有或直接构造的临时 `Box<T>` 可通过 `.value` 读取 Copyable 载荷，也可把原载荷借给同步共享调用。
Phase 4 使用 `HeapPayloadPlace` 以及已验证的 Box 所有者和共享 loan。分组保留实际临时所有者身份。
调用结束时先关闭 loan，再消费 `CallReturn` 的析构事实。借用 MoveOnly 枚举中的 Box 字段、跨调用持有载荷借用
及外层调用在借用活跃时提前退出分别由各自交接跟踪。

## 验收

- 旧切片的 macOS 与固定 Linux 原生证据覆盖具名读取、分组临时读取、重复共享调用和递归载荷。
  定向回归 `box_value_copy_and_synchronous_borrow_preserve_payload_and_release_order` 核对六处 payload place、四个共享 loan
  和七次分配的原始释放顺序 `0, 1, 2, 3, 5, 4, 6`，该回归在第二候选的 macOS 通过。
  以相同函数体做公开入口对照，macOS 与固定 Linux 的单文件和项目均匹配原 stdout。
- 原始 `p21_box_enum` 的借用 MoveOnly 枚举 `when (e)` 仍有 N02/E3 原生缺口。
  `expr_eval` 与 `dag_refcount` 的借用枚举来源及活动载荷读取按同一边界交接；见 [SPEC-0681](0681-box-value-place.md) 的上一候选公开记录。
