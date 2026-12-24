---
domd-id: 80ae36c0-35f1-4791-a166-f429c5616c2c
---

# v1 Spec → Conformance 验收索引

> **性质**：非规范验收索引 · **状态**：in-progress（静态对账） · **语义真源**：[Guide v0.99](../docs/guide/README.md)

固定对账快照：main `769de5c30673e9f06264bdff1c2cdbaffc0742be`（#979，tree `703d46e6e7e705cf9837a8a7d9b085f3dc777625`）。本页承接此前未入主干的首轮静态索引 `febc13a9`（当时基线 `a093d10e`），不继承其未重新核对的实现状态或运行计数。该固定快照仅从仓库源码、路线图和归档 Spec 核对，未运行编译器、测试、路由 census 或 CI；后继本地定向实测见下节，仍与固定快照分账。

## 三个分母分别记账

| 口径 | 当前登记值 | 不代表 |
|---|---|---|
| [v1 路线图](../docs/roadmap/v1.json) 的工作项 | 共 96 项，其中 `priority: must` 75 项（64 done、8 partial、3 active）。路线图自身仍标注更新于 2026-12-20、基线 358a87e98。 | 75 个独立 Spec、测试数量、64 项组合验收完毕或当前路由覆盖率。 |
| [冻结及增量行为语料](README.md) | 199 个 probe（171 run_ok、24 compile_fail、4 runtime_abort），13 个 run_ok 程序；[已知未实现清单](known_unimplemented.json) 当前为空。70 个 probe 登记 spec_refs（46 个不同 Spec ID），程序没有 spec_refs；均是登记期望，不是本快照实跑。 | 所有已启用 Guide 组合完整、真实多文件 Project 路由或当前 CI 全绿。原 154 个历史 probe 继续冻结。 |
| 实际 lowering 路由 | 普通单源 Unit 已有 opt-in [census](../crates/lang-codegen/src/ssa/unit_lower/compatibility_census.rs)；[所有权](ownership-contracts/coverage-checklist.md)、[扩展 Refine](refine-extended/coverage-checklist.md) 和 [D10](../docs/architecture/unit-retirement-blockers.md) 另存范围明确的历史实测。 | 未运行当前完整树时不得填零；函数级 Refine、Compatibility、legacy-no-refine-entry、未归类及拒绝必须分列。真实 Project 路由未由普通 Unit 观察器证明。 |

## 必做工作项与证据入口

| 路线图状态 | 数量与 ID | 本轮核对范围 |
|---|---|---|
| partial，语言合同 | 6：N02、N03、N04、N08、L1、L20 | 下表保留证据入口并登记最近 Spec 增量。 |
| partial，非语言探针 | 2：V5、V6 | 文档与发布物单列，不纳入函数路由分母。 |
| active，内部交付 | 3：E2、E3、E5 | 复用上述 E2/E3/D10 账本及各自 Spec；不重复维护局部开发状态。 |
| done | 64：B01、B02、B03、B04、B05、B06、B07、B08、B09、B10、B11、B12、B13、B14、B15、B16、B17、B18、B18d、B19、B20、B21、B22、E1、E1b、E4、L10、L12、V0、G46、N01、N05、N06、N07、N09、N10、L2、L3、L3b、L4、L7、L8、L9a、L9b、L11、L13、L13b、L15、L16、L17、L18、L19、L14、S1、L5、L6、L21、T1、L6b、V1、V2、V3、CI390、TEST391 | 尚未逐条完成组合及路由审计；不得按 done 自动计覆盖。 |

| 工作项 | Guide、代表性既有行为入口 | 继续核销的边界 |
|---|---|---|
| N02 when | [Guide 06](../docs/guide/06-blocks-control-flow.md)；[p08](probes/p08_when_int.ko)、[p41](probes/p41_when_string.ko)、[p50](probes/p50_enum_method.ko)、[z39](probes/z39_move_enum_consume.ko)、[z43](probes/z43_when_resource_custody.ko)；[可空 / String 主语](../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs)、[多文件活动载荷借用](../crates/lang-cli/tests/project_cli/enum_case_borrow.rs)。 | #973 已添加曾未覆盖的 String 候选形态；不由简单等值或语法探针推定活动资源、复合候选或实际路由完整。 |
| N03 Nullable | [Guide 09](../docs/guide/09-nullability-errors.md)、[Guide 10](../docs/guide/10-ownership-borrowing-drop.md)；[p14c](probes/p14c_nullable_int.ko)、[p15](probes/p15_elvis.ko)、[z27](probes/z27_safe_call.ko)、[z37](probes/z37_nullable_scalar_field.ko)、[递归借用字段](../crates/lang-cli/tests/native_cli/recursive_class_refine.rs)。 | 区分可空字段布局、早退后窄化、借用递归字段与链式调用；某一词法正分支不证明所有组合。 |
| N04 闭包 | [Guide 07](../docs/guide/07-calls-lambdas-closures.md)；[p17](probes/p17_lambda.ko)、[p18](probes/p18_move_closure.ko)、[q02](probes/q02_lambda_arg_inline.ko)、[q03](probes/q03_fn_ref.ko)、[z02](probes/z02_neg_move_closure_borrow_capture.ko)、[query_pipeline](programs/query_pipeline/main.ko)、[同步回调](../crates/lang-cli/tests/project_cli/generic_mutating_callback.rs)。 | 同步一跳、返回、字段存储和广义 Value 交付不同；普通借用闭包逃逸 L0137 保留。按实际 worker/thunk 分别归类。 |
| N08 Result / ? | [Guide 09](../docs/guide/09-nullability-errors.md)；[p16](probes/p16_result_q.ko)、[p16b](probes/p16b_result_string.ko)、[q07](probes/q07_result_when_int.ko)、[config_parse](programs/config_parse/main.ko)、[expr_eval](programs/expr_eval/main.ko)、[varint_codec](programs/varint_codec/main.ko)、[传播清理](../crates/lang-cli/tests/native_cli/propagation_operands.rs)。 | #979 增加 inout receiver 传播、具名活动载荷字符串插值；独立借用绑定、其他源形状仍需逐条对齐 Guide。 |
| L1 值语义 | [Guide 03](../docs/guide/03-types-generics.md)、[Guide 12](../docs/guide/12-collections-destructuring.md)；[p35](probes/p35_value_eq.ko)、[z29](probes/z29_equatable_bound.ko)、[z30](probes/z30_neg_equatable_ordinary_class.ko)、[结构 Map 键](../crates/lang-cli/tests/native_cli/structural_map_keys.rs)、[Display](../crates/lang-cli/tests/native_cli/display_interpolation.rs)。 | Equatable、Hashable、Display 各自独立；不将已闭合结构键的特定载荷边界扩写为所有泛型或浮点键已合法。 |
| L20 非 abort API | [Guide 04](../docs/guide/04-expressions-operators.md)、[Guide 09](../docs/guide/09-nullability-errors.md)、[Guide 12](../docs/guide/12-collections-destructuring.md)；[getOrNull](../crates/lang-cli/tests/native_cli/container_get_or_null.rs)、[八种整数类型 / 四种位宽](../crates/lang-cli/tests/native_cli/checked_integer_arithmetic.rs)、[checked 运算组合](../crates/lang-cli/tests/native_cli/checked_integer_composition.rs)、[Elvis](../crates/lang-cli/tests/native_cli/nullable_elvis.rs)。 | 五种 checked 成员已有直接正负边界，不增同义探针；组合短路、发散右侧、Map 读写与清理按精确 Spec 和 oracle 核对。 |

## 最近已登记的 Spec × 预期行为

以下每行均有归档 Spec 和当前源文件中已登记的双入口原生测试（注册本身不等于成功运行）。stdout 取现有 `assert_both_native_entries` 的原样期望或其关键语义，`\n` 表示换行。各归档的验收记录仅归属于其记载的历史范围；本快照未重新执行，**各行在此固定快照的实际 Unit / Project route 均未核验；后继本地 N08 原样 Unit 实测另记**。前端负控仅在独立已有测试明确断言时列出，不能从正例反推其他形态。

### #973 · N02 String when 增量

| Spec / 工作项 | 已有测试源与选择器 | 原测试行为期望及边界 |
|---|---|---|
| [1262](../docs/archive/specs/1262-v1-n02-string-when-concat-candidates.md) / N02 | [nullable_when_copyable.rs](../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs) · `string_when_supports_non_literal_concat_candidates_on_both_entries` | 非字面量拼接及候选副作用顺序；命中 `1 2 3 0`，可空 `-1 1 2 0`。 |
| [1263](../docs/archive/specs/1263-v1-n02-string-when-local-val-candidates.md) / N02 | [nullable_when_copyable.rs](../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs) · `string_when_supports_local_val_candidates_on_both_entries` | 具名 `val` 比较后可继续读；`k-a` 三次、`1 2 0`、`-1 2 0`。 |
| [1264](../docs/archive/specs/1264-v1-n02-string-when-if-when-candidates.md) / N02 | [nullable_when_copyable.rs](../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs) · `string_when_supports_if_and_when_expr_candidates_on_both_entries` | if / when 表达式候选；`1 2 2 3 0`、`-1 2 2 0`。 |
| [1265](../docs/archive/specs/1265-v1-n02-string-when-elvis-candidates.md) / N02 | [nullable_when_copyable.rs](../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs) · `string_when_supports_elvis_and_if_diverging_candidates_on_both_entries` | Elvis fallback 和未选发散臂不执行；`1 2 2 3 0`、`-1 2 2 0`。 |
| [1266](../docs/archive/specs/1266-v1-n02-string-when-diverging-candidates.md) / N02 | [nullable_when_copyable.rs](../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs) · `string_when_supports_direct_diverging_candidates_on_both_entries` | 直接 return 候选绕过后续分支；`1 9`、`-1 2 7`。 |

### #979 · L20 / N08 / L1 增量

| Spec / 工作项 | 已有测试源与选择器 | 原测试行为期望及边界 |
|---|---|---|
| [1281](../docs/archive/specs/1281-v1-l20-signed-literal-elvis-if-when-fallbacks.md) / L20 | [checked_integer_composition.rs](../crates/lang-cli/tests/native_cli/checked_integer_composition.rs) · `l20_fallbacks_support_signed_literals_in_if_and_when_on_both_entries` | getOrNull、checkedDiv、toIntOrNull 的带符号 fallback：`20 99 0\n5 -1 -2\n5 -1\n42 -1 -2\n42 -9\n`。 |
| [1282](../docs/archive/specs/1282-v1-l20-nested-elvis-scalar-expression-operands.md) / L20 | [checked_integer_composition.rs](../crates/lang-cli/tests/native_cli/checked_integer_composition.rs) · `l20_nested_elvis_supports_scalar_expression_operands_on_both_entries` | 纯标量计算作为嵌套操作数：`2147483641 7\n12 6\n20 -1\n42 7\n20\n42\n`。发散 RHS 属 1285。 |
| [1283](../docs/archive/specs/1283-v1-n08-inout-receiver-result-propagation.md) / N08 | [propagation_operands.rs](../crates/lang-cli/tests/native_cli/propagation_operands.rs) · `inout_method_propagation_ends_borrowed_string_args_before_drop` | 单/双前序 String 与链式传播；成功先打印消息再 `drop log`、`ok 6`；失败只 `drop log` 后输出原 `neg` / `bad label`。后继原样 Unit 路由与清理诊断见下节。 |
| [1284](../docs/archive/specs/1284-v1-n08-enum-case-string-field-interpolation.md) / N08 | [propagation_operands.rs](../crates/lang-cli/tests/native_cli/propagation_operands.rs) · `result_and_enum_string_field_interpolation_on_both_entries` | 活动 String 字段重复插值：`err neg\nagain neg\nok 7\nok pos\nerr -3\ninfo hello\n`。 |
| [1285](../docs/archive/specs/1285-v1-l20-nested-elvis-diverging-rhs.md) / L20 | [checked_integer_composition.rs](../crates/lang-cli/tests/native_cli/checked_integer_composition.rs) · `l20_nested_elvis_supports_diverging_rhs_on_both_entries` | 内层右侧 return 与 loop break：`2147483641 -99 7\n-6 -77\n20 -1\n42 -5\n30\n`；continue 独立行为探针的后继本地实测见下节。 |
| [1286](../docs/archive/specs/1286-v1-l1-value-class-string-display.md) / L1 | [display_interpolation.rs](../crates/lang-cli/tests/native_cli/display_interpolation.rs) · `value_class_string_field_interpolation_and_generic_display_on_both_entries` | 直接/this String 字段与 Display 特化：`alpha\nSBox(alpha)\nExplicit(beta)\nBox(gamma)\nBox(42)\n`。 |
| [1287](../docs/archive/specs/1287-v1-l1-generic-value-string-map-keys.md) / L1 | [structural_map_keys.rs](../crates/lang-cli/tests/native_cli/structural_map_keys.rs) · `concrete_generic_value_keys_with_string_payloads_work_on_both_entries` | 闭合值类 String 键与复合 Outer；`11 20 -1\n20 -1\n7 8\n`。[Hashable 前端正负控](../crates/lang-frontend/tests/type_map/generic_value_keys.rs) 保留浮点、可空、开放类型等 L0161。 |
| [1288](../docs/archive/specs/1288-v1-l1-generic-enum-string-map-keys.md) / L1 | [structural_map_keys.rs](../crates/lang-cli/tests/native_cli/structural_map_keys.rs) · `concrete_generic_enum_keys_with_string_payloads_work_on_both_entries` | 闭合根枚举 String 键的覆盖、Empty、删除和失败；`11 20 30 -1\n20 -1\n`。[枚举前端边界](../crates/lang-frontend/tests/type_map/generic_enum_keys.rs) 保留 L0161。 |
| [1289](../docs/archive/specs/1289-v1-l20-map-remove-elvis.md) / L20 | [structural_map_keys.rs](../crates/lang-cli/tests/native_cli/structural_map_keys.rs) · `map_remove_elvis_works_in_val_and_interpolation_on_both_entries` | Int/String/Wrap<String> 键删除后回退；`10 -2\n20 -9\n30 -9\n40 -9\n`。 |
| [1290](../docs/archive/specs/1290-v1-l1-generic-enum-value-payload-map-keys.md) / L1 | [structural_map_keys.rs](../crates/lang-cli/tests/native_cli/structural_map_keys.rs) · `concrete_generic_enum_keys_with_value_class_payloads_work_on_both_entries` | 闭合根枚举含非泛型 Copyable 值类 Tag；`11 20 30 -1\n20 -1\n`。[枚举负控](../crates/lang-frontend/tests/type_map/generic_enum_keys.rs) 保留未支持载荷 L0161。 |
| [1291](../docs/archive/specs/1291-v1-l20-chained-map-remove-elvis.md) / L20 | [structural_map_keys.rs](../crates/lang-cli/tests/native_cli/structural_map_keys.rs) · `chained_map_remove_elvis_works_on_both_entries` | 链式删除/查询与加括号组合：`20 30 -3\n40 -5\n`。 |
| [1292](../docs/archive/specs/1292-v1-l20-inout-mutable-map-put-remove-elvis.md) / L20 | [structural_map_keys.rs](../crates/lang-cli/tests/native_cli/structural_map_keys.rs) · `inout_mutable_map_put_and_remove_elvis_work_on_both_entries` | inout Map put/remove 后调用方看到正确 size 与失败 fallback：`10 -1 20 0\n42 -9 0\n`。原 error 回退示例仅命中测试，不把未执行 abort 写成新验收。 |
| [1293](../docs/archive/specs/1293-v1-l20-inout-mutable-map-read-ops-subscript-write.md) / L20 | [structural_map_keys.rs](../crates/lang-cli/tests/native_cli/structural_map_keys.rs) · `inout_mutable_map_read_ops_and_subscript_write_work_on_both_entries` | 具名 inout Map size、in/!in、get、下标写读：`21 1125 1018 2\n122 -1\n`；不含 Map consume。 |
| [1294](../docs/archive/specs/1294-v1-l1-generic-enum-range-map-keys.md) / L1 | [structural_map_keys.rs](../crates/lang-cli/tests/native_cli/structural_map_keys.rs) · `concrete_generic_range_map_keys_work_on_both_entries` | 整数 Range 泛型结构键；闭/半开等价键覆盖、Empty、未命中：`2 11 20 -1\n2 31 40 -1\n`。 |

### 后继本地定向证据（2026-12-24，未交付 main）

共同基线仍为上列 main。L20 / M09 在本地
`3167093de089f9bbe58f64995cea7407eb9b83a4`（tree `12a4902b0f37d54d97e135f9b7553edd5a2ef549`）
各 exact **1/1、EXIT 0**（macOS，`e23-future-3167093d.9lnyjxbo/01.log`、`02.log`）：

- SPEC-1285：历史 tests-only 候选 `33bf7efa2aa3ab799a69f647ed138e6d9445bb5a` 的
  `checked_integer_composition::l20_nested_elvis_continue_skips_only_missed_rounds_on_both_entries`
  已在上述合流祖先实测原样双入口，只有两次查询均未命中时跳过当前轮，stdout `40 3\n`。
  行为通过不代表实际 Unit / Project 路由均已核验。
- [M09 所有权清单](ownership-contracts/coverage-checklist.md)：`nullable_map_values::map_tuple_string_presence_inner_while_continue_preserves_outer_provider`
  原样双入口通过。非空 key 1 / 3 各命中两次，continue 跳过第一次命中的 inner-tail、第二次命中才打印；
  四个外层 key 均继续 visit / tail，最终 size 4。仅补同分量 presence 与内层 continue 的行为证据，
  未新增借用权限，未测实际 Unit / Project 路由。

SPEC-1283 的 [同源 Unit 诊断](../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/n08_inout_propagation.rs)
`original_inout_result_propagation_reports_actual_route_and_chained_exit_loans`
在 tests-only 后继 `b4b332e15ec0318b8d704d0b9617c23eba94ac59`
（tree `a43162ad345709b05cb6194e076ec86bcc79d009`）实际 **1/1、EXIT 0**
（`e23-future-3167093d.9lnyjxbo/b4b332e1-n08.log`）；原样 native fixture 的历史行为记录不重复执行。
含真实 std 源的两种 rooted Unit 布局（single / src）中，普通入口 verifier 后实际 main 仍为 **Compatibility**，
single / two / chained / Log.record / label / step 六个函数均为 **Refine**。严格物理断言核对实际 receiver
Exclusive、String / Int32 Shared ABI 及三条有效 Return 路径：label Err 无 activation，step Err 的同前缀
Shared end 先于实参与 Log 清理，成功先形成实参再 activation / call / end / drop；
防御性 Abort（原传播表达式 span 970..980）由相同实际 Result producer 的两个 tag 判定 false / false 独立认证，
没有被误算为正常语言 Err 或第四条 Return。该诊断不等于真实 CLI Project lowering 路由。

不同树证据分别记账：L20 / M09 两行为结果只归属于 3167093d，未在后继纯 N08 测试修正树重跑；
中间 N08 失败日志 `03.log`、`0f062964-n08.log`、`4d4bc108-n08.log` 保留原结果，不改记通过。
同一确切 `b4b332e1` 源码树后续实际本地门禁（macOS，同一日志目录）：
`cargo check --locked --offline --workspace --all-targets`（`b4-workspace-check.log`）及
`cargo clippy --locked --offline -p lang-codegen -p lang-cli --all-targets -- -D warnings`
（`b4-strict-clippy.log`）均 EXIT 0；Clippy 范围仅上述两 crate，并非全工作区。
未执行其余全量门禁、全语料或双宿主 CI，不视为主干交付或全局 Compatibility 退役。

### SPEC-1283 后继 caller-owned Result 临时借用的窄迁移（本地）

共同基线同上。保留 `b4b332e1` 的六函数 Refine 与 main Compatibility 作为历史观察，不将其改写为后继结果。
以下日志均在 `e23-future-3167093d.9lnyjxbo/`（macOS），不同树分别记账：

- `bbf3eca729afa1049e4ba9b03bbaf60cb14803a5`（tree `7af91b0a485e606d96bc9e72bc54442677c88814`）：
  `bbf3eca7-n08-main.log` EXIT 101，实际原 `show(single(5))` 已有唯一 Shared 临时 loan 和单一 drop，但同一 CallReturn 的直接 LoanEnd 为零，不能从前两项推断完整清理事实；更早 `f2c647e0-n08-main.log` 亦失败，保留原记录。
- `38d760b52279e25b0f58a8ee9a3b80cbc9a302ee`（tree `3a5cf22d4da461e9d330650c3735915263b3dd26`）：
  `38d760b5-01–03.log` 三个 exact selector 各 **1/1、EXIT 0**。其中 01、02 为前端
  `scalar_string_result_temporary_receipts_keep_exact_loan_and_drop`、`owned_result_temporary_loan_end_requires_completed_positional_scalar_literals`；
  03 为真实 std 源的 [原样 main Unit 验证](../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/n08_main_temporary.rs)
  `original_n08_main_authenticates_result_temporary_call_returns`。single / src 各七个调用，共十四个实际源资格唯一直接 LoanEnd，与原临时 drop 及实际 SSA 清理顺序相符；这时两布局 `koven.main.d43` span 1138..1317 仍为 **Compatibility**。
- `8841c2e0eda536d3ca43017ea70a6e59f3608f0b`（tree `a3137a2dbeb300e389f6ff257a68a72cc826fa8d`），
  `8841c2e0-01–04.log` 实际 **4/4**，每个 exact selector 1/1、EXIT 0：
  - 01 原样 main 的两布局相同 source callable、span 1138..1317 均实际 **Refine**；十四个临时 Owner→RootPlace→Shared BorrowBegin→直接 consumer→BorrowEnd→唯一 Drop 的真实 SSA 实体、调用身份和顺序均有断言，源资格 LoanEnd 仍唯一，非仅路由或运行结果对账。
  - 02 `boolean_string_result_temporary_refines_the_same_physical_cleanup`：相邻 `Result<Boolean, String>` 两布局的 `koven.main.d38`、span 266..336 均实际 Refine，同一物理清理合同通过。
  - 03 `scalar_string_result_unproven_producer_operands_stay_compatibility`：computed / named / effectful 实参各两布局保持正常 verifier、原临时借用及 drop，未获新增直接 LoanEnd 准入；目标 main 实际仍 Compatibility。
  - 04 原 `owned_result_temporary_borrows_refine_and_end_before_their_origin_drops` 回归通过，保留既有 Result temporary 正负边界。
  同一确切 `8841c2e0` 树 `8841-workspace-check.log` 的 `cargo check --locked --offline --workspace --all-targets`
  与 `8841-strict-clippy.log` 的 `cargo clippy --locked --offline -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings` 实际均 EXIT 0。
  Clippy 限上述三 crate，不是全工作区 Clippy。

仅销上述实际普通 Unit caller 临时借用范围，不外推到所有 payload、任意 producer 表达式或 Project 路由。
L20/M09 双入口行为仍是 3167093d 的历史证据，b4 的链式清理及防御 Abort 证据不改归于 8841；
未重复运行其余测试，未做全语料、双宿主 CI 或全局 Compatibility 退役验收，亦非 PR/main 交付。

## 后续验收方法

1. 以 Guide 现行合同为语义真源，先找对应 Spec 和原 test / probe；复用有精确 oracle 的现成源。仅能写出无重复且具体正负预期的新组合才进入增量语料或定向测试，不将无规范功能扩为 v1 门槛。
2. 行为证据绑定提交、源摘要、入口、宿主与原样 stdout/stderr/诊断、退出码。固定 corpus 的 Project 是包装单文件；模块身份依赖另复用真实多文件 CLI 测试。主干 CI 与本地历史不同树分账。
3. 在同一实际普通 Unit 源上用既有 census 记录真实完成的路由与 verifier 结果。当前内部记录使用名称及 span；若来源身份无法匹配则记未归类。行为正确不等于 Refine，前端正常拒绝不进应发射函数的路由分母。
4. 实际 Project 发射路由目前无完整同一 object 证据；保留未知，不恢复未获授权的观察接口，不新增公共 API 或扩大默认诊断来取数。
5. [SPEC-0341](../docs/specs/active/0341-shared-lowering-core.md) 终态退役另评审：固定与扩展 corpus、已启用必做条款的实际合法入口均须行为和路由闭合。Compatibility / legacy-no-refine-entry / 未归类的零值必须由实际观察获得，不得把未运行、取消或缺观察当零。关闭旧路径前保留共用设施与有效拒绝对照；双平台发布、sanitizer、Socket FD 分别有独立门禁。
