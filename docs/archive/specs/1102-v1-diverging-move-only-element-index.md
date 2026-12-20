# SPEC-1102：下标提前退出时保留 MoveOnly 元素

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查顺序容器下标提前退出时的原生行为 · **唯一真源**：本片范围和验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `fix/spec-1102`，`c399bd29b`，接续 SPEC-1100 |
| 所属 Phase | 4，原生验证覆盖 5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

顺序容器先求值接收者和下标。[Phase 3](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/container.rs)
在下标没有正常后继时直接交付退出流。此时 `xs[return]!!`、裸读和判空均未取得元素。
Phase 4 使用同一来源的下标描述和正常继续事实，保留已有接收者、布局和下标类型检查，
沿真实转移点清理，禁止形成元素位置、复制或提取载荷。正常后继仍按原有所有权规则检查。
不新增临时容器或 Map 支持，不改前端、ABI 和运行时。

## 复现与修复

基线在单文件和项目两入口均通过 `check`，`run` 分别以 2、1 退出。具名
`List<String?>` 的断言、裸读及判空均报 MissingFact，分组借入和资源列表报 UnsupportedNode。
换成 `xs[0]!!` 或 `xs[if (b) return else 0]!!`，两入口检查和运行均在前端报 L0136。

[Refine 下标检查](../../../crates/lang-codegen/src/ssa/refine/subset/container.rs)对 MoveOnly 只接受
下标与完整元素表达式都明确没有正常后继的情况。[构造器](../../../crates/lang-codegen/src/ssa/refine/build/container.rs)
复用分派时取得的描述，先处理接收者，沿原路径求下标并清理退出边。若实际得到下标值，
构造元素位置前再次确认元素可复制。此时可空字符串的判空已经通过，但带析构的
`Item?` 在 `null != (xs[return])` 仍报 UnsupportedNode。
[通用判空](../../../crates/lang-codegen/src/ssa/refine/subset/map.rs)复用相同判断，
对没有产生元素的路径免查临时结果的析构记录，仍检查操作数本身。

独立复核还发现，`h.xs[if (true) { consume(h); return } else return]!!` 与在下标内替换
`h` 的版本均报 InvalidModel。原因是字段投影的共享借用跨过了下标内的交付或替换。
修订版[先求接收者](../../../crates/lang-codegen/src/ssa/refine/build/container.rs)，
[核对两处无后继事实](../../../crates/lang-codegen/src/ssa/refine/input_proofs.rs)后，
在[下标求值前](../../../crates/lang-codegen/src/ssa/refine/build.rs)逆序结束本次字段投影产生的借用，
保留外层借用与实际控制转移的清理。若该下标意外产值，立即拒绝生成元素位置。
同样的限制适用于 `Int?`。可能正常完成的下标继续保留接收者借用。

## 验收

macOS arm64，首版和修订版编译器的 SHA-256 前缀分别为 `2c07de387d5f`、`617549361fbd`。Cargo 测试均用
`--offline --locked` 和 `--test-threads=2`。

| 验收项 | 命令或过滤器 | 结果 |
|---|---|---|
| [单文件及项目](../../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs) | `cargo test -p lang-cli --test native_cli -- move_only_element_index copyable_element_assertion nullable_element_assertion non_null_assertion_respects_loop_exits container_get_or_null_borrows_stable_and_active_result_fields container_get_or_null_releases_index_borrows_on_result_propagation` | 初测 4 个正例失败，L0136 对照通过。补充带析构的反向判空后再次复现失败。字段转交与替换在首版报 InvalidModel。修订版 13 项通过，局部 Guard 析构一次，列表跳过 null 并逆序析构，旧父对象在替换时析构，新父对象在作用域退出时析构。 |
| [SSA 终止边及 LLVM](../../../crates/lang-codegen/src/ssa/refine_subset_tests/routing/nullable_scalar_field.rs) | `cargo test -p lang-codegen --lib -- move_only_element_index diverging_field_index nullable_element_assertion nullable_unit_assertion temporary_string_field_presence_only_checks_exact_drop_rows map_remove_temporary_null_comparison_inspects_real_drop_facts nullable_value_parameter_and_null_comparison_value indexed_copy_field_uses_checked_element_and_releases_owner_after_read unit_field_swap_reads_a_disjoint_sibling_before_a_later_index_exits` | 初测列表形参报 UnsupportedNode，首版字段转交报 InvalidModel。修订版 9 项通过。单源和跨文件均未生成元素位置、读取、判空或提取，字段投影借用在交付父对象前结束，通过 SSA 验证与 LLVM 渲染。 |
| 首版原例和边界 | `kovenc check src/main.ko`、`kovenc run src/main.ko`、`kovenc check --project project.toml`、`kovenc run --project project.toml --entry main` | 23 份程序各 4 次。18 份成功，含全分支返回、break、continue、字段和 `inout Array` 接收者。1 份下标主动中止，两入口均退出 134 并定位到下标。3 份可达的 MoveOnly 取值均以 L0136 拒绝。临时列表 `listOf<String?>("a")[return]!!` 保留既有 UnsupportedNode，单文件退出 2、项目退出 1。 |
| 修订版字段与分组 | 同上四条命令 | 24 份字段程序双入口均符合预期，含 String?、Int? 的断言及裸读，覆盖交付、替换、嵌套字段、循环、借入和下标中止。另对照基线及修订版，普通 `if (b) return else 0` 的 Int? 字段下标可读且正确清理，String? 仍报 L0136。 |
| 差量检查 | `cargo clippy --offline --locked -p lang-codegen --lib -p lang-cli --test native_cli -- -D warnings`、变更 Rust 文件的 `rustfmt --edition 2024 --check --config skip_children=true`、`git diff --check` | 通过。未运行全量测试及跨宿主门禁。 |

独立复核在修订版执行 57 份程序、170 次命令。覆盖多级字段、具名接收者、父对象交付与替换、可达移动拒绝及越界。对照基线的 18 份中，16 份输出与退出码一致，两份非可空 Int 字段下标由 InvalidModel 恢复为正常退出。

仍有正常后继的 `List<Int?>` 字段下标 `h.xs[if (b) { consume(h); return } else 0]!!`
需按分支处理父根的交付与元素读取。此例在基线与修订版均通过检查，运行仍报 InvalidModel，
单文件退出 2、项目退出 1。它没有本片要求的无后继事实。
