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

## 函数尾资源分支补充

- 对函数块最后一条直接的 Unit `when`，若具名资源 subject 仅在部分正常继续边存活，所有继续边均能对应到显式分支，且该 subject 是存活边按逆声明顺序应最先释放的 owner，普通 Unit planner 在相应 `BranchExit` 释放它。
- 只使用实际分支的具名 owner 状态与现有 drop 事实。已消费边不再释放该 subject；仍持有的分支照常按活动 tag 析构。这里不把没有读取 payload 当作无需释放的证明。
- 不改变选择器合流、控制转移、借用检查或后端 ABI；存活边的待处理借用、临时值、闭包、替换等不由本切片处理。

## 非尾资源分支的直线后续

- 对已经具备两条真实继续边、具名 owned 枚举形参和同一词法出口的有序后声明资源清理事实的 `when`，后续允许一条或多条静态文本输出。逐句复用 C1 的类型、调用正常派发和实参完成证明，按源码顺序登记调用身份；不根据函数拼写放行。
- 仍用同一个可空 owner 和原词法退出点。所有输出先执行，再释放后声明资源，最后仅在保留边释放枚举；不在汇合处提前析构。中间插入未证明调用、局部声明、跳转、已移动根的使用或没有输出时，均不授予该证据。
- 回归入口：`when_resource_provenance_seals_the_entire_ordered_output_suffix`、`when_resource_provenance_rejects_reuse_or_unaccounted_suffix` 与双入口 `joined_resource_when_runs_every_effect_before_lexical_cleanup_in_both_entries`；单资源直线输出序列已通过 macOS 定向验证，见 `dee943473`。

多资源前缀只覆盖在选择前已分别由直接文字实参构造的不可变资源。两条继续边须保留相同的来源、身份和声明序列；合流后仍只有上述静态输出。实际退出前逐条核对逆声明顺序的原始事实、不同的物理槽和析构位置；普通析构仍由原发射器负责，随后只清理一个条件 owner。macOS 原生定向组 10/10 通过，覆盖三资源的单文件/项目双入口；原始 Socket a2_when 的两个入口都退出 0。事实损坏和槽位冲突的独立测试及 Linux CI 仍待验证。

### NET1 使用方的活动 Result 分支跟进

对应 [SPEC-0971 §9](../../archive/specs/0971-net1-tcp-stream.md#9-未决问题) 的两项 A2 形状：对确切活动 `Result.Ok` 使用 `if/else` 取出资源，以及从具名局部 owned Result 的非尾 `when` 取出资源后继续执行已证明的后续。必须核对实际 subject、活动 tag、消费边与保留边。消费边不再析构已交付载荷；保留边按确切借用结束和词法清理次序释放；不能因为出现后续语句就在合流处提前析构。仍拒绝未证明的后续、非活动载荷、部分移动和非法复用；不推广到任意分支、循环或容器。

验收计划：同一候选在单文件和项目入口重跑固定语料中的两个 `a2_when` 路径（同字节别名不重复执行）、`x2`、`x4`、`x4w`、`y1` 及其原有对照，并核对输出、失败边、析构次序及现有拒绝对照；固定语料及 Linux fd 证据口径见 [SPEC-0943](../../archive/specs/0943-conditional-resource-observation.md#net1-使用方的条件资源编译跟进)。不改 Socket API、运行时、Guide 或 C4/C9；候选证据未齐前不将此项标作已完成。

## 已知边界（不在本切片）

- 若 `when` 后尚有操作，或另有后声明的资源需先析构，本切片不提前清理；没有独立清理证明的部分消费仍 deferred（`ResourceLifetime`）。
  - `!is` 提前离开后在直线代码中取出资源 payload 可以原生运行，并能观测到其余 payload 当场析构。
- 多层 payload 路径（`m.inner.x`）与 `this` subject 的移出仍报 L0132。

## 验收

| 项 | 证据 | 结果 |
|---|---|---|
| 函数尾资源 subject 部分消费、未消费分支与较早资源的逆序析构；后续副作用或后声明资源不提前释放 | `lang-cli/tests/native_cli/enum_payload_consume.rs` | macOS 双入口原生正例、单文件 check 两条拒绝通过；Linux 待验 |
| 独立测试入口与未调用的资源 when 消费者同处一个测试源 | `independent_test_root_plans_unreached_resource_when_consumer` | 修复前能发现测试，但原生发射报 MissingFact；修复后只执行所选入口，macOS 定向原生组 11/11，原始 a2_when 单文件/项目入口均通过 |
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
| 事实损坏与槽位冲突复验（2026-12-17，macOS arm64 + LLVM 21） | `lang-frontend --lib "when_resource::tests"`（7 项，含 6 维事实损坏 `when_resource_provenance_requires_every_prior_drop_in_reverse_order`）、`lang-frontend --test ownership_structural "enum_payload_consume"`（6 项）、`lang-codegen --lib "when_resource_"`（2 项，含槽位冲突 `when_resource_prior_slots_exclude_aliases_and_duplicate_origins` 与 `when_resource_bound_result_requires_both_real_inner_exits`）、`lang-cli --test native_cli "enum_payload_consume"`（17 项，含单文件与项目双入口） | **32/32 全通过**；非 socket 编译器层事实损坏与槽位冲突守卫已落地并实证通过，仍保持 `in-progress` 待双宿主 CI 与 NET1 socket 语料复验 |

## 双宿主补验

逐名核对[主干 c073a0695 的两个宿主](0567-v1-release-evidence.md#主干-c073a0695-联合核验)。
每端均有 `when_resource::tests::` 7 项、`enum_payload_consume::` 23 项（前端 6 项和原生 17 项），
以及 `when_resource_prior_slots_exclude_aliases_and_duplicate_origins` 与
`when_resource_bound_result_requires_both_real_inner_exits`，共 32 项通过。
尚未恢复 NET1 原外部 A2 输入的同字节身份，保留该专项未验。
