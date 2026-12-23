# SPEC-1314：可空与非空 `Char` 的安全成员访问 `?.code`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `Char?.code` / `Char.code` 安全成员访问准入与原生降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@cb193bbb1` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 09](../../guide/09-nullability-errors.md) |

## 目标与边界

打通 `Char?` 与 `Char` 的安全成员访问 `?.code`（返回 `Int?`）及其与 Elvis 的组合：

- `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/char_code.rs`：放行 `safe == true` 下的 `Char` 与 `Char?` 接收者，返回 `Int?` 并通过 `.with_safe(safe)` 标记。
- `crates/lang-codegen/src/ssa/refine/subset/scalar_text.rs`：在 `integer_operation` 中允许 `descriptor.safe()` 进入细化层。
- `crates/lang-cli/tests/native_cli/nullable_char_code.rs`（并在 `crates/lang-cli/tests/native_cli.rs` 注册）：新增 `nullable_char_safe_code_and_elvis`，覆盖可空形参 `c: Char?`、非空形参 `c: Char` 与局部可空 `val c: Char?` 的 `c?.code ?: -1`。

## 验收

- 单文件与项目双入口编译运行通过，输出为 `65\n-1\n97\n90\n-1\n`。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli -- nullable_container_safe_size nullable_char_code` | `3 passed; 0 failed`（`4.09s`；本片含 `nullable_char_safe_code_and_elvis`） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings`（`2m 03s`） |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
