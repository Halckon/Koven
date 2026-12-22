# SPEC-1194：owned Elvis 左侧直接调用支持借用 `String` / `String?` 实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `ssa::refine::elvis` 左侧调用实参准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@d44eb19cd`（`feature/v1-n03-batch8`，接续 SPEC-1193） |
| 提交 | `449c4f2c1` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `shared_string_argument`（镜像既有 `shared_class_argument`）：允许 owned Elvis 左侧直接调用接收单个具名 `String` 或 `String?` 根的 `ParameterMode::Borrow` 实参（支持 `String` 向 `String?` 适配，并验证 `has_shared_call_place`）。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `owned_call_temporary_join` 中接入 `position::shared_string_argument(inputs, source).is_some()`，使 `cloneOpt(a) ?: "x"` 可直接复用既有 `owned_call_temporary_elvis_join` lowering。
3. 在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `owned_elvis_accepts_borrowed_string_call_argument`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli elvis_value_delivery::` | **9/9 通过**（4.38s），含新增 `owned_elvis_accepts_borrowed_string_call_argument`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（30.13s）。 |
| 行数检查 | `wc -l`（改动 Rust 文件） | `elvis.rs` 944 行、`elvis/position.rs` 761 行、`elvis_value_delivery.rs` 368 行（全部 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

## N03 收尾说明

- `SPEC-1190..1194` 已依次收口可空标量 Elvis 调用实参、Copyable 标量 `?.toString()`、`String?.clone()`、插值操作数内 owned `String` Elvis（纯文本前缀后）以及 Elvis 左侧借用 `String`/`String?` 调用实参。
- 其余已知拒绝形态（`b?.v = 5` `L0165`、`a ?: b` 可空 RHS `L0084`、`b!!.v` MoveOnly `L0133`）均为既定语言/诊断边界；同一插值字符串内第二个 Elvis 操作数仍保留在 `SPEC-1193` 前缀约束之外。
