# SPEC-1181：可空 `String?` / `Int?` 安全调用不存在内建成员时报 `L0080`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `final_admission` 中 `?.` 对闭合内建接收者缺失成员的诊断行为时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@e136763fd`（`feature/v1-1175-batch`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/final_admission/walk.rs` 的 `Expression::Member` 闭合缺失检查中，当 `safe == true` 且接收者为 `Shape::Nullable(inner)` 时解包至 `inner` 判断 `String`（除 `clone`）与 `Int`（除 `inv` 及 `integer_member` 已注册操作）的缺失成员，改为报 `L0080: receiver has no such member`，避免泄漏兜底 `L0165`。
2. `Int?` 上真实存在的内建整数操作（如 `x?.toLong()`）不误报为 `L0080`，保留 `L0165` 直至安全整数操作调用链在前端与 codegen 补齐。
3. 在 `crates/lang-cli/tests/check_cli.rs` 新增 `safe_call_missing_builtin_member_reports_l0080_instead_of_l0165`（覆盖 `s?.length`、`s?.len()`、`x?.missing` 报 `L0080` 以及 `x?.toLong()` 保留 `L0165`）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| CLI 诊断回归 | `cargo test -p lang-cli --test check_cli safe_call_missing_builtin_member_reports_l0080_instead_of_l0165` | **1/1 通过**（1.46s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 02s）；`walk.rs` 990 行、`check_cli.rs` 856 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
