# SPEC-1092：可空标量回退链中的顺序容器查询

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护嵌套 Elvis 中的 getOrNull 时 · **唯一真源**：本片范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@358a87e98`，复用本地合流 `aec2fc574` |
| 所属 Phase | 3、4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

在 SPEC-1071 的同型标量 Elvis 回退链中，允许内层查询具名顺序容器。
复用已有的内建 `getOrNull` 描述符、接收者共享借用和索引检查。
只有前一项缺失时才执行下一次查询，索引只求值一次。
若备用查询是容器最后一次使用，命中首选值的路径也必须释放容器。
沿用标量读取及直接调用的限制，保留会写入、移出外部资源的索引边界和原有提前退出行为。
不修改语言规则、聚合布局或运行时接口。

## 分支清理

[Phase 3](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/elvis.rs)
在左侧恰为 `T?`、结果为可复制的 `T`、且右侧去括号后仍是 Elvis 时，
复用[已有分支出口清理](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/expression.rs)。
例如 `step(x) ?: x.checkedDiv(0) ?: items.getOrNull(i) ?: 7` 的前两层都能跳过容器的末次借用。
只检查直接下一项是否为查询会漏掉最外层。逐层使用现有活性事实，也能覆盖具化前的
`T : Copyable`，无需在每层扫描后续整条链。

[Phase 4](../../../crates/lang-codegen/src/ssa/refine/elvis/position.rs)仍限定同型标量回退。
借用目标必须是与查询容器类型相同的具名根。索引复用现有标量读取和直接调用限制。
普通查询继续核对接收者共享借用、容器类型和结果类型，复用已有的越界检查及取值边。

## 本地验收

macOS arm64，Cargo 定向检查均使用 `--locked --offline`，测试线程数为 2。

| 验收项 | 测试目标或输入 | 实际结果 |
|---|---|---|
| 基点复现 | `items.getOrNull(i) ?: items.getOrNull(j) ?: 7`、局部容器、具名索引调用及 `checkedDiv` 组合 | 四组同源双入口均通过检查，原生构建报 UnsupportedNode，单文件退出 2、项目退出 1。单次查询对照双入口输出 `0 2 7`。两项新增原生正例在基点也因 UnsupportedNode 失败 |
| 末次借用 | [所有权测试](../../../crates/lang-frontend/tests/ownership_iteration/elvis_continuations.rs)，`lang-frontend` 的 `ownership_iteration`、`ownership_unit_flow_liveness`、`ownership_nested_elvis_escape` 按 `elvis` 过滤 | 仅放宽 Phase 4 时，局部容器在双入口报 InvalidModel，前端回归只观察到一条释放事实。修复后 17 项通过。查询、无查询的标量调用和可复制值类均在跳过边 BranchExit 或末次借用 CallReturn 释放一次。合流后仍有读取时只在后续调用释放 |
| 条件求值 | [SSA 回归](../../../crates/lang-codegen/src/ssa/checked_integer_conversion_tests.rs)，`lang-codegen --lib -- elvis nested_get_or_null` | 17 项通过。浮点转整数失败时才调用索引，查询缺失时才调用回退，逐一核对被调函数和执行块。SSA verifier 和 LLVM 生成通过 |
| 原生回归 | [双入口测试](../../../crates/lang-cli/tests/native_cli/nullable_elvis.rs)，`lang-cli --test native_cli -- nullable_elvis:: container_get_or_null` | 48 项通过。零值、空元素、负下标、上界、分组、可变列表复用、无查询的标量链和原有值类、枚举、整数 Range 单查询均符合预期 |
| 同源补验 | 28 组程序分别执行单文件和项目 `check`、`run` | 两入口各有 20 组正常运行，覆盖同根前序借用、嵌套下标、循环、泛型具化到 Int、提前返回、Boolean 及局部析构。三层回退输出 `5 2 7`。5 组保留 UnsupportedNode，包括临时接收者、写入或移出实参和嵌套值类。3 组保留 L0136、L0084、L0135 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --lib --test ownership_iteration --test native_cli -- -D warnings`，改动文件 `rustfmt --check` 和 `git diff --check` | 通过 |

与 SPEC-1091 合流后，定向复跑 `elvis_continuations` 11 项、SSA 4 项及原生 17 项通过。
两份[可执行教程](../../tutorials/koven-tour.md#numbers-and-text)在合流前分别复现 L0161 与
UnsupportedNode，合流后经 `check_tutorial.py` 校验构建、产物及运行输出，并通过同源项目检查和运行。
带参数的 `reading` 用越界和空列表区分有效零值与最后的默认值。教程脚本单测另有 13 项通过。

未运行本地全量测试、Linux 或远端 CI。
