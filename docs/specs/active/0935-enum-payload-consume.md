# SPEC-0935：MoveOnly enum 的消费式匹配

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：实现或维护 enum payload 移出、subject 整体消费与其 lowering 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 3（所有权）、4（SSA/native） |
| 语言规范 | [Guide v0.77](../../guide/10-ownership-borrowing-drop.md#enum-payload-的消费式匹配)，[启用账本](../../archive/migrations/v0.77-enablement.md) |
| 路线图 | L7 |

## 用户决定（2026-12-12）

选择“Kotlin 表面 + 整体消费”：

- 不新增语法。subject 为 owned 局部或临时值时，在 `is` 分支读取 MoveOnly payload 即整体消费 subject。
  - 被读取的 payload 交给消费者。
  - 该 case 的其余 payload 立即 drop。
- 各分支独立判定。任一分支消费后，subject 在 `when` 之后处于 maybe-moved，再使用报 L0131。
- subject 为借用形参、字段或元素时，仍只能借用读取（L0132/L0133）。

```koven
enum class Msg { Text(val body: String), Quit }
fun handle(own m: Msg): String = when (m) { is Msg.Text -> m.body; is Msg.Quit -> "quit" }
```

**临时 subject 的说明**：Koven 没有 `when (val x = ...)`。按 Guide 06，只有稳定 place（局部、形参、`this`）的 subject 才把 case 事实绑定到名字，临时 subject 的 payload 无法具名读取。因此“临时 subject”在当前语法下没有可写形式，本切片的实际范围是 owned 局部 `val`/`var` 与 `own` 形参。

## 实施前现状（main b7e6df64a）

- 上例报 L0132：`consume_place` 对任何带字段路径的 place 一律按部分移动拒绝。
- 借用读取（`println(m.body)`）和 Copyable payload 读取已可原生运行。

## 已落地（本分支）

- **所有权**：`dataflow/place_access.rs::consumes_narrowed_case_subject`。
  - 条件：单层字段 place；根为局部或形参；投影的 receiver 类型为 `EnumCase`。
  - 满足时按整个 root 做 Move 冲突检查（兄弟 payload 上的 loan 同样阻止），再把 root 记为 moved，不报 L0132。
  - 非 owned 根在此之前已被 L0133 拒绝，`this` 根仍走 L0132。
- **drop 计划**：`drop_planner/expression.rs` 对同一形态的 MoveOnly 消费执行 `take_named`，subject 不再在该路径上另行 drop。
- **refine subset**（`subset/tagged.rs::enum_projection`）：
  - MoveOnly payload 仅在以下条件同时满足时准入：
    - receiver 为具名 owned 局部或 `Value` 形参；
    - 根为 MoveOnly enum（`box_enum_type`）；
    - receiver 不经 `this` 或借用 case。
- **refine build**（`build/case_payload_take.rs::take_case_payload`，由 `build/tagged.rs::enum_projection` 调用），依次执行：
  - 对同一 owner 重做精确 tag 测试，假边 `Abort(UnmatchedWhen)`。原因：verifier 要求 `TaggedTake` 来自正边，`!is` 提前离开的流事实不直接给出该边。
  - `TaggedTake` 取出 payload 聚合，再用 `AggregateExplode` 拆成各分量。
  - 返回目标分量，其余 MoveOnly 分量当场 `Drop`；Copyable 分量不 drop，否则 verifier 报 DropCopyable。

## 已知边界（不在本切片）

- 分支内移动“资源类型 owner”（含 deinit 的 class 或包含它的 enum）在 main 上已是 deferred（`ResourceLifetime`）。整体移出 `m`（`keepM(m)`）与移出其 payload 同样受此限制。
  - `!is` 提前离开后在直线代码中取出资源 payload 可以原生运行，并能观测到其余 payload 当场析构。
- 多层 payload 路径（`m.inner.x`）与 `this` subject 的移出仍报 L0132。

## 验收

| 项 | 证据 | 结果 |
|---|---|---|
| 前端：owned 形参/局部、`if`/`when` 各分支取出 | `lang-frontend/tests/ownership_structural/enum_payload_consume.rs` | 实现前 L0132（红），实现后通过 |
| 前端：`when` 后 maybe-moved L0131；同 case 二次取出 L0131 | 同上 | 通过 |
| 前端：Copyable payload 读取不消费；借用形参仍 L0133 | 同上 | 通过 |
| 前端：兄弟 payload 仍被 `borrow val` 借用时取出报 L0135（冲突按整个 root 检查） | 同上 | 自审发现，修复前无诊断（红），修复后通过 |
| 原生：`when` 分支取出与未消费分支释放 | `lang-cli/tests/native_cli/enum_payload_consume.rs`（单文件 + 项目） | 实现前 L0132（红），实现后通过 |
| 原生：`if (is)`、`!is` 提前返回、Copyable 先读 | 同上 | 通过 |
| 原生：资源 payload 其余分量当场析构（`drop b` 先于后续语句） | 同上 | 通过 |
| 回归 | fmt、clippy `-D warnings`、尺寸护栏、`lang-frontend`/`lang-codegen`/`lang-cli` 全量（合入 main 前） | 通过 |
| 回归（合入 main 700af36db 后） | 本切片定向测试（前端 6、native 3）；`check_docs`；conformance 门禁 181/182、程序 10/10、regression 0 | 通过 |
| CI 栈溢出修复 | Linux Targeted Tests 的 run_ok probe sanitizer 导出在 `z06_text_lines_split` 栈溢出。原因有两层：导出器测试二进制由脚本直接执行，读不到 `.cargo/config.toml` 的 8 MiB 测试线程栈，只有默认 2 MiB；本分支在递归的 drop planner 表达式遍历里新增的临时值又增大了 -O0 栈帧。本机实测 z06 所需栈：main 700af36db 在 2048–2080 KiB 之间，本分支修复前超过 2048 KiB 且在 2304 KiB 内，把新增判定拆为 `#[inline(never)]` 的 `takes_narrowed_case_payload` / `consume_case_subject` 后回到与 main 相同的区间。`check_native_sanitizers.run` 默认设置 `RUST_MIN_STACK=8388608`（显式 env 仍可覆盖），新增单测先红后绿；不设外部变量时经 `run()` 导出 CI 的 133 个 probe 共 266 例全部完成 | 通过 |
| 脚本单测 | `unittest discover scripts/tests`：1194 项 | 1 失败 1 错误，均不涉及本分支改动：`test_ci_disk_usage` 单独运行通过（负载下偶发）；`test_ci_toolchain_image` 断言 sha256 校验输出，本机 macOS 为空，未在 main 复核 |
