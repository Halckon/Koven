# SPEC-1351：已收窄枚举载荷 Map 的 `.size` 借用与键查询的明确拒绝

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `r.success.size`（载荷为 `Map`/`MutableMap`）的降级或同一载荷上键查询的拒绝边界时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch23-fuzz@6b71f2fe2` |
| 所属 Phase | 4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)（不变） |

## 目标与边界

[SPEC-1350](1350-v1-v4-generated-general-lowering.md) 的随机程序发现：`when` 收窄后读取 Map 载荷的 `.size`
会把载荷当成独立 owner，产生无效 SSA（`InvalidModel`）。最小复现：

```koven
fun t(): Result<Map<String, Int>, String> { return Ok(mapOf("a" to 1)) }
fun main(): Unit {
    val r = t()
    when (r) {
        is Ok -> println("${r.success.size}")
        is Err -> println("e")
    }
}
```

### 改动清单

- `refine/build/map.rs`：`map_size` 的 receiver 是枚举 case 投影时，复用现有字段借用路径取得 Map 的 shared loan，
  读取后结束借用；原 `Result`/枚举仍是唯一 owner。用户枚举的 Map 载荷走同一路径。
- `refine/subset/map.rs`：同一载荷上的 `contains`、`in`、`[]`、`get` 尚无借用降级，此前同样产生 `InvalidModel`，
  现在明确报 `UnsupportedNode`。
- `tests/native_cli/result_payload_composition.rs`：新增两个测试。

### 显式边界（未纳入本片）

- 载荷 Map 的键查询与 `for` 遍历、借用 `Result` 形参的载荷 `.size`、类字段 Map 的 `.size` 仍未实现。

## 验收

- 单文件与项目双入口：读取 `.size` 后，资源元素在循环 `continue`、`break` 与正常离开时各析构一次。
- 四种键查询均以退出码 2 报 `UnsupportedNode`。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生回归 | `cargo test -p lang-cli --test native_cli -- result_payload_composition` | `14 passed; 1 failed`，失败项见下 |
| 原生 Map 回归 | `cargo test -p lang-cli --test native_cli -- map` | `125 passed; 0 failed; 1 ignored`（`107.25s`） |
| codegen Map 回归 | `cargo test -p lang-codegen --lib -- map` | `762 passed; 0 failed`（`760.15s`） |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings`；`cargo fmt -- --check` | 通过 |
| 随机程序 | 见 SPEC-1350 | 修复前默认规模 21 缺陷，修复后 0 |

失败项 `canonical_result_does_not_use_generic_enum_success_admission` 只运行 `kovenc check`，断言
`Result<Int?, Int>` 载荷不能传播；基点提交 `6b71f2fe2` 已放开该载荷，断言随之过期。批次合流分支的
`843e46cd5` 已更新此断言，本片不重复修改。

## 未运行项

- 全仓 `cargo test`、Linux CI、ASan/LSan 与 `/usr/bin/leaks` 未在本片运行。
