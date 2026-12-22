# SPEC-1209：非空字符串 when 复用共享 String 形参候选

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对非空 String 主体 when 与共享形参候选的清理及 lowering 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 主干 `d44eb19cd`，代码提交 `1718b143e` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 目标与边界

将 [SPEC-1096](1096-v1-named-string-selector.md) 已接通的共享 `String` 形参比较候选规则扩展到非空 `String` 主体的 `when` 表达式（`when (s) { expected -> ...; else -> ... }`），允许直接名称形式的借用 `String` 参数作为比较候选。

- `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs`：移除 `Expression::Name` 分支中 `StringWhenCandidate::Borrowed(candidate)` 的 `nullable &&` 守卫。
- `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs`：移除 `string_when_candidate` 中 `Expression::Name` 分支的 `if nullable` 守卫。
- 不扩展计算临时 `String` 候选（如 `"a" + "b"`）或调用临时 `String` 候选（如 `k()`），这些边界继续保留为 N02 后续切片。

## 验收

- 非空 `String` 主体 `when` 接受共享 `String` 形参候选（含与字面量候选混用）并在 `else` 兜底。
- 比较不转移也不释放调用方持有的参数或主体所有权。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生回归（新增） | `cargo test -p lang-cli --test native_cli nullable_subject_join::non_null_string_when_reuses_shared_parameter_selectors` | **1 passed; 0 failed**（2.65s）。 |
| 原生回归（已有） | `cargo test -p lang-cli --test native_cli nullable_subject_join::` | **16/17 passed**；唯一失败为 `nullable_string_when_releases_dynamic_values_on_both_entries`（macOS SIP/沙盒限制 `/usr/bin/leaks` 无法获取进程 task port）。 |
| 基线探针 | `kovenc build /tmp/n02_p7_string_var_cand.kvn` | 退出码 0，输出 `1 2 3`。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 warnings**（2m 03s）。 |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
