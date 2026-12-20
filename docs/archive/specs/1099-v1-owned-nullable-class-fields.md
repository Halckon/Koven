# SPEC-1099：自有可空类主体在非空分支读取字段

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对可空普通类的分支读取和所有权时 · **唯一真源**：本片范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@358a87e98`，接续 `27eda7af4` 中的 [SPEC-1082](../../archive/specs/1082-v1-borrowed-nullable-class-when.md) |
| 所属 Phase | 4、5 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 目标与边界

现有前端在 `when (x) { null -> -1; else -> x.value }` 中证明 `x` 非空。
当 `x` 为自有的普通类可空局部或 `own` 形参时，允许在该分支直接读取可复制字段。
沿用已有的投影检查和当前分支的主体证明，不扩展到字段写入、别名、独占形参或无证明的移出。

## 实现

[字段读取](../../../crates/lang-codegen/src/ssa/refine/subset/nullable_when.rs)
与[调用实参](../../../crates/lang-codegen/src/ssa/refine/build/expression/nullable_argument.rs)
共用[非空臂检查](../../../crates/lang-codegen/src/ssa/refine/nullable_when.rs)。
核对当前控制流、主体、符号、赋值代次、类型和分支身份后，仅登记投影已验证的这一次名称引用。
自有根沿用 `NullableBranch` 给出的共享视图，原有借入形参继续要求共享权限。
前端、SSA 指令、析构规则和 LLVM ABI 未改动。

## 验收

在 macOS arm64 对照 `27eda7af4` 与本片。两个入口均使用 `kovenc check` 与 `kovenc run`，
项目入口带 `--project` 并在运行时指定 `--entry main`。

| 验收项 | 稳定来源或过滤器 | 结果 |
|---|---|---|
| 基点失败与只读对照 | 同一可空局部的 `x.value` 与 `read(x)` | 两个入口均通过检查。直接读在基点报 UnsupportedNode，单文件退出 2、项目退出 1。修复后与只读函数输出相同，首次读取和随后复用均为 7。 |
| 末次使用和退出 | [SSA 用例](../../../crates/lang-codegen/src/ssa/refine_subset_tests/owned_nullable_root_identity.rs) | `own` 表达式体和局部显式返回均通过 SSA 与 LLVM 验证。纯内存主体的非空臂按次序读取、结束借用和清理，两个分支各有一次同根清理，无取出或保留。 |
| 资源析构与移交 | [原生计数](../../../crates/lang-codegen/src/native_nullable_when_tests/borrowed_results.rs) | 空值无析构。三次分配按 1、0、2 的身份各释放一次，分别发生于局部替换、整个可空根移交及同臂读取后的非空值移交。 |
| 赋值失效 | [代次回归](../../../crates/lang-codegen/src/native_nullable_when_tests/generation.rs) | 首次读取成功，赋空后的第二次读取在该字段报 L0165。 |
| 相邻能力 | `cargo test --offline --locked -p lang-codegen --lib` 的定向过滤器 | 共 38 项通过，含新增的 `owned_nullable_class_when_field` 三项、共享与独占形参、原 17 份边界、重赋值、借用与取出、原生 class / Box / Rc 程序。 |
| 双入口对照 | 39 份源码逐份比较基点与本片的退出码、标准输出及诊断 | 78 次检查结果不变。22 份从两个入口构建失败转为运行成功，含嵌套同类型双根、重赋值后再次判空、Boolean 与 Int? 字段。另两份运行成功的对照及 15 份拒绝结果原样保留。 |

拒绝样本中，错误主体、空臂、合流后或替换后缺失证明、移动后使用及部分移出共六份，
保留 L0165、L0131 或 L0132。独占形参、借用别名、字段写入及同臂读取后再替换根的
六份程序仍报 UnsupportedNode。本片只覆盖主体在读取时保持稳定且其余操作已能生成代码的路径。
另三份含 `deinit` 的类在表达式体内把非空值交给 `own` 形参并返回调用结果，
基点和本片均在检查时报告 `ownership analysis contains deferred codegen facts`。
把字段读取替换为常量仍复现，去掉 `deinit` 或改为共享调用则可运行。

与 SPEC-1096、1100 在 `6cec3a71d` 上合流后，代码生成 23 项、原生 9 项定向回归通过。
三个相关 crate 的 `cargo clippy --all-targets -- -D warnings` 通过。未执行本地全量或跨平台验收。

合流编译器 `4a49f6326` 的四份组合同源程序分别在单文件和项目中检查并运行。
其中一份（源码 SHA-256 前缀 `24820448748b`）对 `String?` 主体先判空，再与共享形参比较。
命中时读取自有可空类的字段，未命中时在下标表达式中返回。两入口都输出 `-1 9 7`，
且原字符串仍可读取。改用 Elvis 的对照保持相同结果。另外两份对照读取分组和未分组的字段，
结果均为 `27 28 29`。这四份在 `6cec3a71d` 上均通过前端检查，构建时报 UnsupportedNode。
