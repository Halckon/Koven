# SPEC-1407：可空与非空 `String` 的 `?.length`、`?.isEmpty()` 与 `IntRange`/`LongRange` 的 `?.size`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `String?.length`（UTF-8 字节数）、`String?.isEmpty()`、`IntRange?.size` 与 `LongRange?.size` 的前端定型、SSA/LLVM 降级及 Guide 同步时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@cb193bbb1` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md)（保持 `v0.99`，不升级版本） |

## 目标与边界

复用 SPEC-1405/1406 的 `UnitSafeSizeKind` / `UnitSafeSizeDescriptor` 安全成员框架并新增 `Operation::IntegerRangeSize`，打通四组安全成员访问及其与 Elvis 的组合：

- `String?.length` / 非空 `String?.length`：返回 `Int?`（UTF-8 字节数，与 `koven.text.byteLength()` 一致）。
- `String?.isEmpty()` / 非空 `String?.isEmpty()`：返回 `Boolean?`（`byteLength == 0`）。
- `IntRange?.size` / 非空 `IntRange?.size`：返回 `Int?`（空区间返回 `0`；非空区间按无符号差值 `last - first >= i32::MAX` 时 abort `"integer overflow in range size"`，否则返回 `span + 1`）。
- `LongRange?.size` / 非空 `LongRange?.size`：返回 `Long?`（语义同上，按 `i64::MAX` 检查溢出）。

### 改动清单

- **前端 (`lang-frontend`)**：
  - `safe_member.rs`：`UnitSafeSizeKind` 扩展 `StringLength`、`StringIsEmpty`、`IntegerRange(BuiltinType)`。
  - `checker/safe_member.rs`：`check_safe_size` 覆盖 `String?.length`、`IntRange?.size`、`LongRange?.size`；新增 `check_safe_string_is_empty` 与 `record_safe_size`。
  - `checker/calls/safe_call.rs` 与 `checker/calls.rs`：新增 `SafeMemberCandidates::Intrinsic(ExpressionCheck)`，在检查 receiver 后拦截 `String?.isEmpty()`。
  - `final_admission/walk.rs`：在 closed `String` 成员缺省报错 `L0080` 中放行 `*safe && matches!(name, "length" | "isEmpty")`。
  - `final_admission/adapters.rs`：`Unit::selection` 登记 `safe_size` 描述符，使 `String?.isEmpty()` 调用满足已选描述符门禁。
- **SSA (`lang-codegen`)**：
  - 新增 `Operation::IntegerRangeSize { range: ValueId }`（`model/operation.rs`、`render.rs`、`verify_operation.rs`、`verify_ownership/operation.rs`、`verify_ownership/root_exchange.rs`、`refine/body.rs`、`refine/body/operands.rs`、`refine/emit.rs`）。
  - `refine/subset/safe_member.rs` 与 `refine/build/safe_member.rs`：放行并降级 `StringLength`、`StringIsEmpty`、`IntegerRange`。
- **LLVM (`lang-codegen`)**：
  - `llvm/adapter/instruction.rs`、`llvm/adapter/instruction/scalar.rs`、`llvm/adapter/call.rs`：实现 `lower_integer_range_size`，并修正 `abort_if` 后的 continuation 基本块作为 PHI 前驱。
- **测试 (`lang-cli`)**：
  - `tests/native_cli/nullable_container_safe_size.rs`：新增 `nullable_string_safe_length_and_is_empty` 与 `nullable_integer_range_safe_size`（双入口 `assert_both_native_entries`）。
- **Guide 文档（保持 `v0.99`）**：
  - `docs/guide/09-nullability-errors.md`：在 `### 安全调用` 补充 `String?.length`、`String?.isEmpty()`、`IntRange?.size`、`LongRange?.size` 与容器/Map `?.size`。
  - `docs/guide/12-collections-destructuring.md`：补充区分非空 `String.isEmpty()` 扩展（仍非目标）与内建安全成员 `String?.isEmpty()`。

### 显式边界（未纳入本片）

- 调用点非空 `List<T>` / `Map<K, V>` 到 `List<T>?` / `Map<K, V>?` 的隐式拓宽尚未覆盖。
- 判空后的借用递归字段读取仍待 E3。
- 非空普通成员 `String.length`、`String.isEmpty()`、`IntRange.size` 与 `LongRange.size` 由 [SPEC-1326](1326-v1-n03-core-readonly-members.md) 补齐。

## 验收

- 单文件与项目双入口编译运行通过：
  - `nullable_string_safe_length_and_is_empty` 输出 `2\n0\n3\n-1\nfalse\ntrue\ntrue\n2\n0\n3\n-1\n-1\nfalse\ntrue\ntrue\ntrue\n3\ntrue\nfalse\n`。
  - `nullable_integer_range_safe_size` 输出 `5\n4\n0\n-1\n4\n3\n0\n-1\n5\n0\n-1\n4\n0\n-1\n3\n`。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli -- nullable_container_safe_size` | `5 passed; 0 failed`（`6.42s`） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings`（`2m 09s`） |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
