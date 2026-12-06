# SPEC-0857：Map 中缀包含性检查

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对 Map 中缀查询时 · **唯一真源**：本片交付及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `481f24c454843f85d03d644674e87710d1166e88` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量)、[V1](../../roadmap/by-stage.md#p5-验收与发布) |
| 语言规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

Guide v0.48 明确 Map 中缀 `in` 和 `!in` 先求值键，再求值 Map，各一次。`!in`
反转同次查询的结果。`.contains(key)` 保持普通调用先求值接收者。
类型判定和原生 lowering 复用 Map 包含查询。已求值的键在右侧提前退出时按既有控制转移清理。

## 独立主干候选验收

从 `481f24c4` 只重放本片代码和已批准的 Guide。原始 `word_count` 的 macOS arm64
及固定 Linux x86_64 单文件和项目入口均通过 `check` 和 `run`。
四次运行均退出 0，stderr 为空，stdout 与原始 187 字节 oracle 逐字节一致。
源码 SHA-256 为 `e0acd2673ee5ce051246067fb593f7fd4bb6da759aa60ccd0e031629149fb5de`，
输出 SHA-256 为 `3b1a26f04983fb6bb189548492f1e9e766ed3de2b03f2a658e4f7a3f1c780adc`。
账本登记 `word_count` 为可运行，原始源码和预期输出保持原样。
Linux 正式 sanitizer 登记本程序的 `countWords` 见证。正式同次 CI 待验。

## 主干刷新

本片自独立候选 `8a927d10` 重放到 `main@6e018a89`。主干 #639 已把 0609 用于 F6 Spec，
本片改号为 0857 并重新生成库存、依赖图和路线图，合同正文不变。
候选登记 `word_count` 可运行后，检测脚本和审计自测的固定计数随之更新：
N02 阻塞程序由 4 降为 3，P2 预计可运行程序由 2 升为 3，P4 阻塞程序由 8 降为 7。
检测脚本自测的伪造函数名也改用导出器实际的 `f<N>.koven[.app].<方法>` 形态。
`test_ci_toolchain_image` 的坏载荷用例依赖 Linux `sha256sum`，在 macOS 的主干上同样失败，与本片无关。
