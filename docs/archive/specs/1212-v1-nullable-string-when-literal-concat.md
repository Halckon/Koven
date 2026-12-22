# SPEC-1212：可空字符串 when 支持纯字面量拼接候选

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对可空 String? 主体 when 中纯字面量 `+` 拼接比较候选的清理与 lowering 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 分支基点 `e7252f5cf`（[SPEC-1211](1211-v1-nullable-string-when-arm-narrowing.md)），代码提交 `713903e53` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 目标与边界

将 [SPEC-1210](1210-v1-non-null-string-when-literal-concat.md) 的递归纯文本字面量 `+` 拼接比较候选规则对称扩展到可空 `String?` 主体的 `when` 表达式，使其可与 `null`、共享 `String` 形参及 `null` 之后的非空分支窄化混用。

- `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs`：移除 `is_plain_string_literal_concat` 调用分支上的 `!nullable &&` 守卫。
- `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs`：移除 `string_when_candidate` 中 `BinaryOperator::Add` 分支上的 `!nullable &&` 守卫。
- 不改变既有拒例契约（局部 `val` 名称、调用候选、插值候选、发散候选仍按既有测试保持 deferred）。

## 验收

- 可空 `String?` 主体 `when` 正确匹配 `null`、纯字面量 `+` 拼接、嵌套括号拼接、共享 `String` 形参及 `else` 分支窄化借用。
- 比较不转移也不释放调用方持有的主体或共享形参所有权。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 前端清理契约 | `cargo test -p lang-frontend --test basic_unit_ownership string_when::` | **20 passed; 0 failed**（0.07s）。 |
| 原生双入口回归（新增） | `cargo test -p lang-cli --test native_cli nullable_subject_join::nullable_string_when_supports_literal_concat_candidates` | **1 passed; 0 failed**（5.05s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 warnings**（1m 32s）。 |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
