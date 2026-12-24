# SPEC-1406：顺序容器与 Map 的可空 Borrow 形参安全成员访问 `?.size`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `xs: List<Int>?` / `MutableList<Int>?` / `Array<Int>?` / `m: Map<K, V>?` / `MutableMap<K, V>?` 等可空借用形参上的 `?.size` 与 `NullableLoanBranch` 准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@cb193bbb1` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 目标与边界

打通可空 `Borrow` 形参上的顺序容器（`List` / `MutableList` / `Array`）与 `Map` / `MutableMap` 安全成员访问 `?.size`（返回 `Int?`）及其与 Elvis 的组合：

- `crates/lang-codegen/src/ssa/verify.rs`：在 `verify_non_null_edge` 中为 `EntityType::Loan { kind: LoanKind::Shared, target }` 放行两类已有物理空值表示：
  1. `module.inline_nullable(target)` 且 `niche == true`、内层为 `SsaTypeKind::SequentialContainer { .. }`；
  2. `module.nullable_map_inner(target)`（`$nullable.map.t<index>` 聚合）。
- `crates/lang-codegen/src/llvm/adapter/map.rs`：`nullable_loan_view_pointer` 改为使用 `self.module.presence_payload_type(ty)`，使 `$nullable.map.t<index>` 在非空边上 GEP 字段 1。
- `crates/lang-codegen/src/llvm/adapter/module_lowering.rs`：`nullable_loan_is_null` 改为使用 `self.module.presence_payload_type(ty)`，使 `$nullable.map.t<index>` 判空读取字段 0 存在位；`InlineNullable` 顺序容器复用既有 niche 判空分支。
- `crates/lang-codegen/src/ssa/refine/subset/safe_member.rs`：`safe_size` 准入允许 `ParameterMode::Borrow` 在可空与非空两种接收者形态下进入细化层。
- `crates/lang-cli/tests/native_cli/nullable_container_safe_size.rs`：新增 `nullable_container_and_map_borrowed_param_safe_size`，覆盖五类容器/Map 的可空 `Borrow` 形参（非空实参、可空 `null` 局部与直接 `null` 字面量）。

### 显式边界（未纳入本片）

- 调用点非空 `List<T>` / `Map<K, V>` 到 `List<T>?` / `Map<K, V>?` 的隐式拓宽尚未在本片覆盖。
- 判空后的借用递归字段读取仍待 E3。
- `String?.length`、`String?.isEmpty()` 与 `IntRange?.size` / `LongRange?.size` 不在现行 v1 Guide 中，未作为本片目标。

## 验收

- 单文件与项目双入口编译运行通过：`nullable_container_and_map_borrowed_param_safe_size` 输出 `3\n-1\n-1\n2\n-1\n4\n-1\n1\n-1\n-1\n2\n-1\n`。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli -- nullable_container_safe_size` | `3 passed; 0 failed`（`3.52s`） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings`（`51.17s`） |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
