# SPEC-1226：内建 `toString()` 安全调用（`x?.toString()`）

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护安全调用（`?.`）在内建 `builtin_display_call`（`Int?`/`Long?`/`Boolean?`/`Char?`/`Float?`/`Double?`/`String?` 及不可空接收者）上的 SSA 准入与降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n03-batch12`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. SSA 子集准入（`crates/lang-codegen/src/ssa/refine/subset/expression.rs`、`refine/subset/safe_call.rs`）：跳过安全调用（callee 为 `Expression::Member { safe: true, .. }`）对普通 `builtin_display_call` 的前置短路，统一经 `safe_call` 准入，并在 `safe_call` 中对 `builtin_display_call` 豁免 `dispatch_key` 查找（同时保留 `safe_call_receiver` 与存储类型校验，使 `String?` 借用形参走同一安全接收者路径）。
2. SSA 构建（`crates/lang-codegen/src/ssa/refine/build/safe_call.rs`）：在 `safe_call` 入口分派 `builtin_display_call` 至 `safe_builtin_display_call`：
   - 不可空接收者：`String` 直接按 `borrowed_string_loan` / `narrowed_view` / `RootPlace` -> `BorrowBegin` -> `StringClone` 生成 `EntityType::Value(return_ssa)` 后再 `wrap_safe_result`（避免 `clone_borrowed_string` 误用可空结果类型 `String?`）；Copyable 标量直接 `StringFromScalar` 后包装。
   - 可空接收者：单次求值 receiver，经 `NullBranch` 分流，非空边在 `present` 中对 `String` 执行 `StringClone`、对 Copyable 标量执行 `ReadLoan` + `StringFromScalar`，随后 `BorrowEnd` 并包装为 `String?`；空边交付 `NullableNull`；汇合块统一释放 `CallReturn` 与 receiver 析构点。
3. 回归测试（`crates/lang-cli/tests/native_cli/safe_member.rs`）：新增 `safe_builtin_to_string_calls_run_on_both_entries`，覆盖 `Int?`/`Long?`/`Boolean?`/`Char?`/`Float?`/`Double?`/`String?`（含空值与非空值、借用 `String?` 使用后保持可用）、不可空 `Int`/`String` 接收者以及 `x?.toLong()?.toString()` 链式调用。
4. 已知未覆盖边界（本片未改动）：`println(intText(42) ?: "null")` 形态（在调用实参位置直接对自有 `String?` 调用临时值做 Elvis）当前仍返回 `UnsupportedNode`；先绑定 `val a = intText(42); println(a ?: "null")` 已通过。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli safe_member::` | **26/26 通过**（16.18s），含新增 `safe_builtin_to_string_calls_run_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 44s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
