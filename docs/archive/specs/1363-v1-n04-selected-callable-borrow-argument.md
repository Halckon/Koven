# SPEC-1363：运行时选出的函数引用直接作 Borrow 回调实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `apply(if (p) ::add else ::sub)` 或 `xs.map(selected)` 的规划与准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6b71f2fe2`（`feature/v1-batch23-closures`） |
| 所属 Phase | 3、4 |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)（保持 `v0.99`，不升级版本）、[ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) |

## 目标与边界

选出的函数值没有唯一来源，规划端此前只接受各臂都是工厂调用的 `if`/无主体 `when`。本片把同一规则扩展到函数引用臂、带主体的 `when`，以及持有这种汇合的不可变局部名字。规划端不为该实参冻结具体函数；函数引用本身已由取地址规划，具体布局是否一致仍由细化层裁决。

### 改动清单

- `ssa/unit_plan/callable_instances/join_argument.rs`（新增）：由 `callable_instances.rs` 中的 `is_direct_factory_join` 移出并扩展为 `is_planned_callable_join`；局部名字只追到其 `val` 初始化式，初始化式本身须满足同一规则。
- `ssa/unit_plan/callable_instances.rs`：改用上述判断（文件由 994 行降至 922 行）。
- 细化层、verifier 与 LLVM 均未改动。

### 显式边界（未纳入本片）

- `var` 名字、字段中的函数值、以及各臂为不同 lambda 的汇合：来源不明或布局不同，仍报 `UnsupportedNode`；既有单测 `original_unknown_join_remains_rejected_at_the_selected_operand` 继续钉住该边界。
- 就地实参中含 `return` 等离开的臂。
- `own` 函数形参、字段与容器存储函数值（ADR-0034 §4 推迟）。

## 验收

- `selected_function_reference_is_lent_to_a_callback_parameter`：就地 `if`/`when`、绑定后多次借出、交给标准 `map`。
- `selection_runs_in_argument_order`：选择条件按实参次序只求值一次。
- `lending_a_joined_closure_keeps_its_single_cleanup`：两次借出之间环境不析构，MoveOnly 捕获在返回前析构一次。
- `arms_with_different_layouts_are_not_lent`：就地与经局部名字两种布局不同的汇合均拒绝。

## 本地实测

macOS arm64，LLVM 21.1.8。三个正例在基点二进制上均报 `UnsupportedNode`。

| 验收项 | 命令与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口 | `cargo test --locked --offline -p lang-cli --test native_cli -- --test-threads 4 callable_join_argument` | `4 passed; 0 failed` |
| 相关原生回归 | 同一目标，过滤 `callback closure lambda function_reference collection_algorithms sequential`（四片合并后一次运行） | 连同四片新测试共 `116 passed; 0 failed; 932 filtered out` |
| 相关 SSA 单测 | `cargo test --locked --offline -p lang-codegen --lib -- --test-threads 4 closure capture callable callback lambda known_function nested_formal unit_plan_tests when_join`（四片合并后一次运行） | `509 passed; 0 failed; 8 ignored`（ignored 均为仓库标注的 CI-only 用例，未运行） |
| 静态检查 | `cargo clippy --locked --offline -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings`（四片合并后一次运行） | 退出码 0，无警告 |

合入前复审补充：多层选择共用同一局部时，汇合检查原来每层翻倍（18 层选择链编译 15.5 秒）。现按表达式缓存结果，
30 层为 2.1 秒；`shared_selection_locals_are_checked_once_each` 断言检查次数随层数线性增长。

## 未运行项

- 全仓 `cargo test`、远端 CI（含 Linux 宿主）、ASan/LSan 与 `/usr/bin/leaks` 检查均未运行。
- 四片在同一工作树中一起验证后分别提交；没有对每个中间提交单独构建或测试。
