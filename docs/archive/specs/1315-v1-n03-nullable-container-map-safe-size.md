# SPEC-1315：顺序容器与 Map 的安全成员访问 `?.size`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `List` / `MutableList` / `Array` / `Map` / `MutableMap` 的 `?.size` 安全访问与准入边界时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@cb193bbb1` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 目标与边界

打通顺序容器（`List` / `MutableList` / `Array`）与 `Map` / `MutableMap` 的安全成员访问 `?.size`（返回 `Int?`）及其在 Elvis 中的组合：

- `crates/lang-frontend/src/type_checking/compilation_unit/bodies/safe_member.rs` 与 `nullable.rs`：新增 `UnitSafeSizeKind`、`UnitSafeSizeDescriptor` 及 `safe_sizes()` / `safe_size()` 查询。
- `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/safe_member.rs` 与 `members.rs`：新增 `check_safe_size` 并在 `safe && !receiver_pending` 时接线。
- `crates/lang-codegen/src/ssa/refine/subset/expression.rs` 与 `safe_member.rs`：接线 `safe_size` 准入，当前仅限 owned 绑定（局部/`Value` 形参）或非空 `Borrow` 形参。
- `crates/lang-codegen/src/ssa/refine/build/safe_member.rs`：通过 `RTerm::NullBranch`、`ROp::ContainerLength` / `ROp::MapSize`、`ROp::BorrowEnd` 与 `wrap_safe_result` / `ROp::NullableNull` 降级 `safe_size`。
- `crates/lang-codegen/src/ssa/refine/elvis.rs` 与 `elvis/position.rs`：在 Elvis 准入检查中补入 `inputs.typed.safe_size(...)`。
- `crates/lang-cli/tests/native_cli/nullable_container_safe_size.rs`（并在 `crates/lang-cli/tests/native_cli.rs` 注册）：新增 `nullable_container_and_map_safe_size` 与 `nullable_container_and_map_local_safe_size`，覆盖五类容器/Map 可空局部、非空 `Borrow` 形参 `nonNullListSize` 与条件可空局部 `localSafeSizes`。

### 显式边界（未纳入本片）

- 可空 `Borrow` 形参（如 `xs: List<Int>?` / `m: Map<K, V>?`）上的 `?.size` 暂不准入：顺序容器可空表示为 `InlineNullable`，Map 可空表示为 `$nullable.map.t<index>` 聚合，二者尚未被 `verify_non_null_edge` 的 `NullableLoanBranch` 支持。
- 调用点非空 `List<T>` 到 `List<T>?` 的隐式拓宽尚未在本片覆盖。

## 验收

- 单文件与项目双入口编译运行通过：`nullable_container_and_map_safe_size` 输出 `3\n-1\n2\n-1\n4\n-1\n1\n-1\n2\n-1\n3\n`，`nullable_container_and_map_local_safe_size` 输出 `5\n0\n`。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli -- nullable_container_safe_size nullable_char_code` | `3 passed; 0 failed`（`4.09s`；本片含 2 项） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings`（`2m 03s`） |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
