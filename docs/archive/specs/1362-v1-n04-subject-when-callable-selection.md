# SPEC-1362：带主体的 `when` 选择函数引用

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `val f = when (op) { '+' -> ::add ... }` 的准入条件时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6b71f2fe2`（`feature/v1-batch23-closures`） |
| 所属 Phase | 3、4 |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)（保持 `v0.99`，不升级版本）、[ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) |

## 目标与边界

无主体的 `when` 与 `if` 已能在各臂间选择同一具体布局的函数值，带主体的 `when` 则在准入端被拒绝。本片让带主体的 `when` 复用原有主体、选择器与臂规则，并要求所有继续执行的臂具有同一个具体布局（ADR-0034 §4）。同时修正 `if`/`when` 三种形式共有的一处准入遗漏：以 `return` 等离开的臂不产生函数值，不应按函数值检查。

### 改动清单

- `ssa/refine/subset/callable/joins.rs`：`callable_value_expr` 接受带主体的 `when`；不会继续执行的臂按普通语句检查。
- `ssa/refine/subset/named_route/when.rs`：结果为函数类型时，臂尾按函数值形成规则检查。
- 构造端、verifier 与 LLVM 均未改动。

### 显式边界（未纳入本片）

- 各臂捕获不同环境、或混用函数引用与 lambda：布局不同，仍报 `UnsupportedNode`，不做类型擦除。
- 可空主体的拥有型 `when`（另有专用路线）。
- 函数从多个分支**返回**不同函数引用：前端只发布单一返回来源。

## 验收

- `subject_when_selects_a_function_reference`：字符、字符串（含多选择器）与枚举主体，绑定后多次调用。
- `subject_is_evaluated_once_and_only_the_selected_arm_runs`：主体只求值一次，选择器自上而下，未选中的臂不执行，`return` 臂提前离开。
- `arms_with_different_closure_layouts_stay_rejected`：布局不同仍拒绝。

## 本地实测

macOS arm64，LLVM 21.1.8。两个正例在基点二进制上均报 `UnsupportedNode`。

| 验收项 | 命令与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口 | `cargo test --locked --offline -p lang-cli --test native_cli -- --test-threads 4 callable_when_subject` | `3 passed; 0 failed` |
| 相关原生回归 | 同一目标，过滤 `callback closure lambda function_reference collection_algorithms sequential`（四片合并后一次运行） | 连同四片新测试共 `116 passed; 0 failed; 932 filtered out` |
| 相关 SSA 单测 | `cargo test --locked --offline -p lang-codegen --lib -- --test-threads 4 closure capture callable callback lambda known_function nested_formal unit_plan_tests when_join`（四片合并后一次运行） | `509 passed; 0 failed; 8 ignored`（ignored 均为仓库标注的 CI-only 用例，未运行） |
| `when` 与细化子集回归 | `cargo test --locked --offline -p lang-codegen --lib -- --test-threads 4 refine_subset_tests refine_when when_tests` | `389 passed; 0 failed` |
| 原生 `when` 回归 | `cargo test --locked --offline -p lang-cli --test native_cli -- --test-threads 4 when safe_member resource_member` | `150 passed; 0 failed` |
| 静态检查 | `cargo clippy --locked --offline -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings`（四片合并后一次运行） | 退出码 0，无警告 |

## 未运行项

- 全仓 `cargo test`、远端 CI（含 Linux 宿主）、ASan/LSan 与 `/usr/bin/leaks` 检查均未运行。
- 四片在同一工作树中一起验证后分别提交；没有对每个中间提交单独构建或测试。
