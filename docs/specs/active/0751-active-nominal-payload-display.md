# SPEC-0751：活动 Result 错误载荷的名义 Display 插值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对活动错误载荷的静态 Display 插值 · **唯一真源**：本片实施与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0830](0830-active-result-error-display.md)、[SPEC-0839](0839-owned-nullable-string-continuation.md) |
| 路线图 | [L2](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 04](../../guide/04-expressions-operators.md) |

对具名自有标准 Result 的活动 Err，按真实变体和直接载荷字段身份复用已有共享借用，
把该借用交给已绑定的 Display 方法，结束借用后使用返回的 String 完成拼接。
活跃的错误载体保留原所有权。普通类字段和 Copyable Result 字段沿用原路径。

## 验收

三个目标用例在冻结父候选的 macOS 单文件及项目入口通过类型检查。原生回归覆盖同一错误
的重复插值、普通类字段以及日志派生程序。派生程序使用常量 formatter 隔离插值路径，
保留原判空和批次逻辑。新增三项及原 Copyable Result 字段回归在 macOS arm64 和固定
Linux x86_64 的单文件及项目入口均通过。完整日志程序的借用枚举判别仍在 E3 跟踪。

原生回执来自同批验证树。交付补丁移除了另一个 Map Elvis 早退切片，保留本片的实现和测试。正式 CI 待验。
