# SPEC-1210：非空字符串 when 支持纯字面量拼接候选

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对非空 String 主体 when 中纯字面量 `+` 拼接比较候选的清理与 lowering 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 分支基点 `920eb1251`（[SPEC-1209](1209-v1-non-null-string-when-borrowed-candidate.md)），代码提交 `294450667` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 目标与边界

将非空 `String` 主体 `when` 的临时字符串字面量比较候选从单一纯文本字面量扩展到递归的纯文本字面量 `+` 拼接（例如 `"a" + "b"`、`("c" + "d") + "e"`），并可与共享 `String` 形参及字面量候选混用。

- `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs`：新增 `is_plain_string_literal_concat`，在 `!nullable` 且为纯文本字面量递归 `+` 拼接时按 `StringWhenCandidate::Literal` 在 `WhenComparisonCompleted` 释放。
- `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs`：新增 `is_plain_string_literal_concat`，在 `string_when_candidate` 的 `!nullable` 分支放行同类 `+` 拼接表达式。
- 不改变既有拒例契约（如插值候选、局部 `val` 候选、调用候选和发散候选仍按既有测试保持 deferred）。

## 验收

- 非空 `String` 主体 `when` 正确匹配纯字面量 `+` 拼接及嵌套括号拼接，并与共享 `String` 形参及单字面量混用。
- 比较不转移也不释放调用方持有的主体或共享形参所有权。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 前端清理契约 | `cargo test -p lang-frontend --test basic_unit_ownership string_when::` | **20 passed; 0 failed**（0.04s）。 |
| 原生双入口回归（新增） | `cargo test -p lang-cli --test native_cli nullable_subject_join::non_null_string_when_supports_literal_concat_candidates` | **1 passed; 0 failed**（2.46s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 warnings**（54.33s）。 |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 未在本次环境中运行。
