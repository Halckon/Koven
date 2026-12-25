# SPEC-1361：普通闭包以共享借用捕获当前接收者

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对成员函数内的回调读取 `this` 或无前缀字段时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6b71f2fe2`（`feature/v1-batch23-closures`） |
| 所属 Phase | 3、4 |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)（保持 `v0.99`，不升级版本）、[ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) |

## 目标与边界

Guide 07 规定普通 closure 可 shared capture `this`，无前缀字段引用规范化为同一个 `this` capture。前端已发布该捕获，原生端此前一律报 `UnsupportedNode`，因此 `ages.map { it + bonus }` 之类的成员函数无法编译。本片对 **Borrow 接收者**打通该捕获，覆盖普通 `class`、泛型 `class` 与 `value class`。

### 改动清单

- `ssa/unit_lower/closure/receiver_capture.rs`（新增）：以类声明符号标识环境中的接收者槽，并为 thunk 还原 Borrow 接收者。
- `ssa/unit_lower/closure/layout.rs`：捕获循环接受 `UnitClosureCaptureSource::This`，按共享借用登记。
- `ssa/unit_lower/orchestrate.rs`：thunk 输入携带还原出的接收者。
- `ssa/refine/input_proofs.rs`、`ssa/refine/subset/callable/capture.rs`：识别接收者槽，只在本体接收者为 Borrow 且类型一致时准入。
- `ssa/refine/build/callable.rs`：形成闭包时转借接收者 loan；thunk 入口把该槽绑定为接收者。
- verifier 与 LLVM 均未改动。

### 显式边界（未纳入本片）

- `own` 与 `inout` 接收者的捕获仍报 `UnsupportedNode`：前者带有自己的清理义务，后者的独占借用规则需要单独证明。
- 接口默认方法中的 `this`；同一闭包既读 `this` 又写捕获的 `var`。
- `move` 闭包直接捕获 `this` 或字段仍按 Guide 报 L0138。

## 验收

- `callback_reads_fields_and_methods_of_the_current_receiver`：无前缀字段、`this.field`、`this.method()`、与其他捕获混用、字符串字段。
- `collection_callbacks_read_the_receiver`：`count`/`fold`/`map`，`value class` 与泛型类。
- `receiver_capture_keeps_caller_cleanup_and_argument_order`：接收者只析构一次，实参先于回调求值。
- `owned_and_exclusive_receiver_captures_stay_rejected`：L0138 与两种 `UnsupportedNode` 边界。

## 本地实测

macOS arm64，LLVM 21.1.8。三个正例在基点二进制上均报 `UnsupportedNode`。

| 验收项 | 命令与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口 | `cargo test --locked --offline -p lang-cli --test native_cli -- --test-threads 4 receiver_capture_closure` | `4 passed; 0 failed` |
| 相关原生回归 | 同一目标，过滤 `callback closure lambda function_reference collection_algorithms sequential`（四片合并后一次运行） | 连同四片新测试共 `116 passed; 0 failed; 932 filtered out` |
| 相关 SSA 单测 | `cargo test --locked --offline -p lang-codegen --lib -- --test-threads 4 closure capture callable callback lambda known_function nested_formal unit_plan_tests when_join`（四片合并后一次运行） | `509 passed; 0 failed; 8 ignored`（ignored 均为仓库标注的 CI-only 用例，未运行） |
| 静态检查 | `cargo clippy --locked --offline -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings`（四片合并后一次运行） | 退出码 0，无警告 |

## 未运行项

- 全仓 `cargo test`、远端 CI（含 Linux 宿主）、ASan/LSan 与 `/usr/bin/leaks` 检查均未运行。
- 四片在同一工作树中一起验证后分别提交；没有对每个中间提交单独构建或测试。
