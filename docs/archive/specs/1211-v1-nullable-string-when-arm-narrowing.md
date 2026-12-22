# SPEC-1211：可空 String? when 在非空值比较分支内窄化借用

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对可空 String? 多分支 when 在 null 之后的比较分支与 else 中窄化借用给普通调用时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 分支基点 `eb07454ff`（[SPEC-1210](1210-v1-non-null-string-when-literal-concat.md)），代码提交 `d5a62fe66` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 目标与边界

将 [SPEC-1057](1057-v1-nullable-string-narrowing.md) 的可空 `String?` `when` 窄化借用从仅 `else` 分支扩展到 `null` 分支之后的任意非空值比较分支（如 `when (x) { null -> 0; "ab" -> take(x); "c" -> take(x); else -> take(x) }`）。

- `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/when.rs`：移除 `push_string_when_frame` 上的 `&& entry.else_span.is_some()` 限制（仍严格保留 `body_domain.is_non_null()` 守卫）。
- `crates/lang-codegen/src/ssa/refine/nullable_when.rs`：在 `StringWhenBorrow` 中增加 `narrowed_arms: Vec<usize>`，扫描 `null` 分支之后的全部后续分支并仅收集携带有效 `string_when_subject` 窄化事实的直接共享借用实参。
- `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs`：不再仅在 `entry.else_span.is_some()` 时收集 `string_when_arguments`。
- `crates/lang-codegen/src/ssa/refine/build/when.rs`：在 `narrowed_arms` 分支的匹配边上保留 `string_view` loan（不再提前发出 `ROp::BorrowEnd`），并在进入对应分支体时激活该 `View`。

## 验收

- 可空 `String?` 主体在显式排除 `null` 后的字面量比较分支和 `else` 分支中，均可将 `x` 作为共享 `String` 借用传给普通调用。
- `null` 分支及未纳入 `narrowed_arms` 的分支仍保持原有生命周期管理。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归（新增） | `cargo test -p lang-cli --test native_cli nullable_subject_join::nullable_string_when_narrows_in_non_null_comparison_arms` | **1 passed; 0 failed**（3.38s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 warnings**（1m 09s）。 |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
