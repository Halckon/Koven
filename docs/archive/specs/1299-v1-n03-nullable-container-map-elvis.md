# SPEC-1299：非资源顺序容器与 Map 的可空 owned Elvis 汇合

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `List<T>?` / `MutableList<T>?` / `Array<T>?` / `Map<K, V>?` / `MutableMap<K, V>?` 的可空存储与 owned Elvis 汇合准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@cb193bbb1` |
| 所属 Phase | 3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 目标与边界

打通非资源顺序容器（`List` / `MutableList` / `Array`）与 `Map` / `MutableMap` 的可空存储及 owned Elvis 汇合（形参、局部 `val` 与发散调用临时值）：

- `crates/lang-codegen/src/ssa/unit_lower/type_lower.rs`：在 `is_inline_nullable_inner` 中补入 `IntrinsicTypeConstructor::Array | List | MutableList`（复用既有 `ssa/types.rs` 对 `SequentialContainer` 的 `NichePointerOwner` 空指针 niche 可空分类；`Map`/`MutableMap` 已在 `is_supported_nullable_inner` 中）。
- `crates/lang-codegen/src/ssa/refine/elvis.rs`：在 `owned_join_payload` 中允许非资源的 `List` / `MutableList` / `Array` / `Map` / `MutableMap`。
- `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：在 `owned_diverging_call_elvis` 中允许非资源的 `List` / `MutableList` / `Array` / `Map` / `MutableMap`。
- `crates/lang-cli/tests/native_cli/nullable_container_elvis.rs`（并在 `crates/lang-cli/tests/native_cli.rs` 注册）：新增 `nullable_container_and_map_owned_elvis`，覆盖 `List<Int>?` / `Map<String, Int>?` 形参、局部 `val` 与发散调用 `maybeList(flag) ?: return -1`。

## 验收

- 非资源顺序容器与 Map 的可空形参、局部与发散调用临时值 Elvis 在单文件与项目双入口编译运行通过。
- 输出符合预期（`2|3|1|2\n1|3|1|2|-1|2\n`）。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli -- nullable_container_elvis` | `1 passed; 0 failed`（`4.97s`） |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings`（`52.22s`） |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
