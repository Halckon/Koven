# SPEC-1096：可空字符串匹配中的具名比较值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对可空字符串与具名候选的比较及清理时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 主干 `358a87e98`，开发输入 `27eda7af4` 的 [SPEC-1051](../../archive/specs/1051-nullable-string-when.md) 和 [SPEC-1057](../../archive/specs/1057-v1-nullable-string-narrowing.md) |
| 所属 Phase | 3、4、5 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 目标与边界

让 `when (x) { y -> ...; null -> ...; else -> ... }` 可以用已有的非空字符串作比较值。
主体为 `String?`，首先覆盖共享形参 `y: String` 和透明分组。区分借来的值与字面量临时值，
只在真实清理点释放所有者。比较完成不会结束调用方的所有权。
沿用当前的字符串相等、空值和源顺序规则。不扩展任意调用、插值候选或未获证明的窄化。

## 验收

在 `27eda7af4` 上，直接形参和加括号的形参均通过单文件与项目检查，
原生运行分别退出 2 和 1，报 `UnsupportedNode`。改用字面量的对照在两个入口依次输出
`nil`、`hit`、`other`、`miss`。核对候选失配、空值、同组备选、提前命中、
匹配后的再次借用和临时主体的释放。未调用的不支持形状仍应允许合法入口运行。

## 本地实测

输入为 `27eda7af4` 加本片改动，macOS arm64，Rust 1.96，LLVM 21。以下测试使用
`cargo test --offline --locked`，按目标串行执行。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 形参和同组字面量的清理 | [basic_unit_ownership](../../../crates/lang-frontend/tests/basic_unit_ownership/string_when.rs) 的 `string_when::` | 20 项通过。原先混入形参会令整组缺失比较清理。现在两种源顺序下仅字面量有比较完成清理，每条命中边各清理一次主体。非可空 String 的原拒例保持。 |
| 借用、窄化和实际分配 | [nullable_when](../../../crates/lang-codegen/src/ssa/refine_subset_tests/nullable_when.rs)、[refine_string_when_tests](../../../crates/lang-codegen/src/ssa/nullable_map_consume_fixture_tests.rs)、`scalar::string_borrow_binary::` 和 `string_when_with_bounded_tail_temporary_borrow_refines` | 23 项通过。直接名称和分组均由 `StringEqual` 读取两个形参借用，无复制、释放或提前结束借用。提前命中、具名命中和落空共三次临时主体求值，加上调用方候选，原生计数为四次分配、四次释放。 |
| 单文件及项目原生运行 | [native_cli](../../../crates/lang-cli/tests/native_cli/nullable_subject_join.rs) 的 `nullable_subject_join::` | 沙箱内 16 项通过，`leaks` 无法取得进程端口，退出 255。宿主单独重跑第 17 项通过，新旧两个程序的两种入口均为 0 泄漏、0 字节。 |

原正例及其分组写法在两种入口均通过检查和运行，输出与字面量对照一致。
直接拒例中的调用、插值、`own`、`inout`、可空形参和窄化后的其他根均保持
`UnsupportedNode`。未调用的形参、调用和插值候选并存时两个入口正常输出 `ok`。
自有局部的末次使用、提前跳过、已被外层调用借用及后续仍有读取四组对照仍拒绝。
这类候选需要逐条未命中边上的独立存活与释放证据，本片只接入原有共享形参的借用。

定向 Clippy 覆盖三个相关 crate 的库和上述两个集成测试目标，`-D warnings` 通过。
未运行全量或 Linux 测试。

独立复核按两个共享形参、字面量和 null 的 24 种排列生成 120 次调用，
覆盖逗号分组、嵌套括号和最终 else 借用。基点的单文件及跨文件项目原生运行均报 UnsupportedNode，
本片在两个入口输出均符合预期。同名局部、窄化形参和泛型参数没有扩大准入。

以 `6cec3a71d` 为共同合流输入，叠加本片和断言操作数退出修复，定向复跑
前端 20 项、代码生成 22 项及原生 CLI 19 项通过。macOS 宿主另跑
`nullable_string_when_releases_dynamic_values_on_both_entries` 通过，原例和新增路径共用现有的泄漏检查。
