# SPEC-1110：下标条件调用在实参内退出

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查短路条件或无主体 when 条件中的下标借用 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `fix/spec-1110`，`793254d9d`，接续 SPEC-1107 |
| 所属 Phase | 4，原生验证覆盖 5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

已支持的顺序容器字段读取中，`h.xs[if (b && pred(return take(h))) 1 else 0]!!`
只有进入右侧条件调用的路径会交付父对象。核对 `&&`、`||` 右侧及无主体
`when` 后续条件的同类调用。沿用前端表达式及实际调用事实，仅在进入求值且实参退出使
调用无法分派的路径归还待放弃的下标投影借用。短路路径保留原投影和真实越界检查。
不改短路选择、调用实参顺序、前端所有权检查、正常路径的换根或内层循环边界。

## 路径与约束

- [条件入口](../../../crates/lang-codegen/src/ssa/refine/build/condition.rs)和
  [短路链的必求值操作数](../../../crates/lang-codegen/src/ssa/refine/build/condition/logical.rs)
  共用同一判断。只有存在下标投影借用、条件调用及外层分组或逻辑非均有
  `expression_falls_through == Some(false)`、前端确认 `call_site_was_entered`
  且 `call_may_dispatch == Some(false)` 才处理。缺少事实时沿用原求值路径。
- [退出臂清理](../../../crates/lang-codegen/src/ssa/refine/build/condition/entry_drops.rs)
  只结束本层被放弃的连续元素读投影，仍按原表达式执行，核验没有产生后继值。
  同一投影保留到另一条路径的元素访问之后。内层循环的 `break` 仍可到达外层读取。

## 验收

基点 `793254d9d` 的单文件和项目 `check` 均接受三种条件，`run` 分别以 2、1
报告 `InvalidModel`。新增原生和 SSA 测试均先复现失败。初版仅覆盖普通条件，
补测 `true && !(pred(...))` 和 `pred(...) && true` 所在的嵌套短路链后再次复现，
遂把同一判断接入左右必求值操作数。候选二进制 SHA-256 前缀为 `e273a1c13b15`，
基线为 `6a9e415c434f`。Cargo 使用 `--offline --locked`、两构建任务和两测试线程。

| 验收项 | 命令或过滤器 | 结果 |
|---|---|---|
| [SSA 与 LLVM](../../../crates/lang-codegen/src/ssa/refine_subset_tests/routing/nullable_scalar_field.rs) | `cargo test -p lang-codegen --lib -- routing::nullable_scalar_field:: logical_short_circuit_dead_isolation_and_early_exit skipped_short_circuit nullable_join_return_and_short_circuit_proof` | 12 通过。单次投影传给两条边，交付前、正常读取后各结束一次，未分派谓词 |
| [原生两入口](../../../crates/lang-cli/tests/native_cli/element_place_internal_errors/field_index_branch.rs) | `cargo test -p lang-cli --test native_cli -- field_index_predicate field_index_branch::nested_loop field_index_branch::owner_moves grouped_short_circuit_chains_keep_cleanup_order short_circuit_loop_exits_end_borrows by_value_unit_arguments_short_circuit_before_dispatch` | 8 通过。实参顺序、父对象析构一次、跳过时正常读、越界退出 134、`L0135` 和内层循环对照均符合预期 |
| 静态检查 | `cargo clippy -p lang-codegen --lib -p lang-cli --test native_cli -- -D warnings`、改动文件 `rustfmt --edition 2024 --check --config skip_children=true`、`git diff --check` | 通过 |
| 尺寸 | `python3 scripts/check_rust_sizes.py --base HEAD` | 通过，4 个修改文件最长 983 行。4,365 个手写文件中 5 个既有超限文件均未改动 |

另用冻结候选对 27 份程序分别执行单文件与项目 `check`、`run`，共 108 次。
24 份覆盖三类原例、普通返回对照、分组、逻辑非、常量与嵌套短路、较早实参、
正常分派和内层 `break`，两入口均成功且输出一致。1 份较早实参仍借用父对象，
四次均以 `L0135` 拒绝。另 2 份为范围外对照，内层循环中交付父对象再返回、
换根后仍继续索引均保留基线的 `check` 成功及原生 `InvalidModel`。
本片仅执行定向验收，未跑全量或 CI。

独立复核对照 19 份单文件程序。10 份从 InvalidModel 转为预期输出，6 份正常行为保持，
两份真实借用冲突仍报 L0135。另有 `b && (pred(return take(h)) == true)`，
条件调用包在比较表达式内，两版仍报 InvalidModel。本片只处理直接条件调用、分组和逻辑非。

与 [SPEC-1109](1109-synchronous-list-callback-captures.md) 合流后，复跑 9 份程序、36 次双入口检查与运行。
其中 8 份把短路或普通条件中的 Unit 元素交给可空构造字段或插入位置，验证存在位和 null 保留。
组合程序（源码 SHA-256 前缀 `d18c7b328681`）先把视图里的 2、3 映射为 4、6，同时更新两个同初值局部。
元素个数和总和分别为 2 和 5。据此选择一次交付退出和一次正常读取，前者不调用条件函数，
后者仅求下标一次，两次各析构一个父对象。只有回调改动时该程序报 InvalidModel，
只有条件改动时仍报 UnsupportedNode。
