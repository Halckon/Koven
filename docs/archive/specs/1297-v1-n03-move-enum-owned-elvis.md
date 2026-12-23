# SPEC-1297：MoveOnly `enum class` 的 owned Elvis 汇合

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对非泛型非资源 MoveOnly `enum class` 可空类型及 owned Elvis 汇合准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@cb193bbb1` |
| 所属 Phase | 3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 目标与边界

打通非泛型、非资源的 MoveOnly `enum class` 可空存储（`InlineNullable { inner: TaggedUnion, niche: false }`）及 owned Elvis 汇合（形参、局部 `val` 与发散调用临时值）：

- `crates/lang-codegen/src/ssa/unit_lower/type_lower.rs`：在 `is_inline_nullable_inner` 中放开非泛型、非资源的 MoveOnly `NominalKind::EnumClass`（复用既有 `lang_codegen_kernel::inline_nullable_niche` 对 `TaggedUnion` 返回 `Some(false)` 的存在位分类）。
- `crates/lang-codegen/src/ssa/refine/subset/heap.rs`：在 `view_inner_seen` 中补入 `self.box_enum_type_seen(ty, active)`，使可空 MoveOnly 枚举通过 `storage_type_seen` 与视图准入。
- `crates/lang-codegen/src/ssa/refine/elvis.rs`：在 `owned_join_payload` 中同时允许 `NominalKind::Class | NominalKind::EnumClass`。
- `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：在 `owned_diverging_call_elvis` 中同时允许 `NominalKind::Class | NominalKind::EnumClass`。
- `crates/lang-cli/tests/native_cli/nullable_enum_move_elvis.rs`（并在 `crates/lang-cli/tests/native_cli.rs` 注册）：新增 `nullable_move_only_enum_owned_elvis`，覆盖 `own e: Msg?` 表达式体、块体 `return`、局部 `val m: Msg?` 与发散调用 `maybeMsg(flag) ?: return "miss"`。

## 验收

- MoveOnly `enum class` 可空形参、局部与发散调用临时值 Elvis 在单文件与项目双入口编译运行通过。
- 输出符合预期（`text:fallback|code:42|code:7|text:hi\ncode:9|text:ok|miss|text:hit\n`）。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli -- nullable_range_elvis nullable_enum_move_elvis` | `3 passed; 0 failed`（`2.22s`） |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings`（`26.50s`） |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
