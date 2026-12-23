# SPEC-1309：可空 MoveOnly 枚举两分支 when 支持

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对可空 MoveOnly `enum class?` 两分支 `null`/`else` 的 `when` lowering 与 N02 收尾时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 分支基点 `6ac593797`（[SPEC-1308](1308-v1-l1-nullable-move-enum-construction.md)），代码提交 `5c09847ed` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 目标与边界

在 [SPEC-1308](1308-v1-l1-nullable-move-enum-construction.md) 接通可空 MoveOnly `enum class?` 构造、判空与 `!!` 解包的基础上，放开细化层 `nullable_when()` 准入，支持两分支 `null`/`else` 的 `when` 匹配与 `else` 分支窄化借用。

- `crates/lang-codegen/src/ssa/refine/subset/nullable_when.rs`：在 `nullable_when()` 与 `nullable_when_abandons_lender()` 准入条件中加入 `|| self.box_enum_type(inner)`，保持两者对称，使可空 MoveOnly `enum class?` 进入既有的两分支 `null`/`else` lowering 与提前转移放弃 lender 路径。
- `crates/lang-cli/tests/native_cli/nullable_move_only_enum.rs`：新增 `nullable_move_only_enum_two_arm_when_narrows_and_borrows` 与 `nullable_move_only_enum_boxed_payload_and_early_return`，覆盖局部 `Msg?`（`null`、`Msg.Text`、`Msg.Num`、`class Boxed` 载荷 `Msg.Wrapped`）、`own m: Msg?` 形参、`else` 分支窄化后借用给 `fun tagOf(borrow m: Msg)` 进行 `when (m)` 分派、语句位置两分支 `return` 早退，以及调用临时值 `when (make(flag)) { null -> 0; else -> 1 }`。
- 不改变既有拒例契约：按 `named_route/when.rs` 与 [SPEC-1190](1190-v1-string-when-interpolated-and-borrowed-candidates.md)/[SPEC-1191](1191-v1-string-when-call-candidates.md)，`String`/`String?` `when` 已支持插值字符串、借用形参与函数/方法调用候选；仍保持 deferred 的边界为局部 `val` `String` 候选、非纯字面量 `+` 拼接候选、发散候选、`borrow` 可空 MoveOnly `enum class?` 形参（`refine/nullable_when.rs` 仅接通 `String`/`Rc`/`class` 的 `BorrowRoot`），以及可空 MoveOnly `enum class?` 多分支 `null`/`is` 混用（当前报 `UnsupportedNode`）。

## 验收

- 可空 MoveOnly `enum class?` 主体支持两分支 `when (x) { null -> ...; else -> ... }`，涵盖具名局部、`own` 形参与调用临时值主体。
- `else` 分支内窄化后的值可安全借用给接受 `borrow` 参数的辅助函数并执行 `when (m)` 变体分派，不发生提前释放或双重释放。
- 既有 N02 关键探针 `conformance/probes/q08_enum_string_payload.ko`（输出 `hi\nquit`）与 `conformance/probes/p41_when_string.ko`（输出 `when-str`）均正常运行。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli nullable_move_only_enum` | **3 passed; 0 failed**（2.14s）。 |
| 前端 String when 清理契约 | `cargo test -p lang-frontend --test basic_unit_ownership string_when::` | **20 passed; 0 failed**（0.03s）。 |
| CLI 探针实测 | `kovenc build` / 运行 `/tmp/n02_probe_enum_opt2.ko` 与 `/tmp/n02_probe_enum_opt_rich.ko` | 输出 `0 1 1` 及 `0 10 20\n0 10 20\n0 1`。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 warnings**（33.06s）。 |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。
