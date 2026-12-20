# SPEC-1052：v1 成员接收者的原生读取与调用

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护字段投影的安全读取与静态成员调用时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463` |
| 所属 Phase | 2、3、4、5 |
| 路线图 | [N01、N03、N06、N07](../../roadmap/by-stage.md) |
| 规范 | [Guide 08](../../guide/08-class-family-members.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

对已启用成员按实际前端事实和可复现的原生缺口交付。复用现有共享借用与静态分派，
不增加动态分发、标准库接口或新的所有权表示。

- N01 复验已交付的字段替换、标量和类的 inout、泛型类原地更新，不新增赋值形式。
- N03 让普通类字段作为 `?.` 接收者时能借用读取 Copyable 成员。保持具名根可继续使用，
  null 路径不读取载荷，非空路径只借用一次，不引入部分移动。具名普通类作为同步共享实参时，
  允许将调用返回的 Copyable 可空结果直接交给 Elvis。继续拒绝经安全读取移出 MoveOnly 字段。
- N06 复用静态方法选择和字段共享借用，覆盖接口默认方法转入实现后用 `println` 读取
  当前普通类的 String 字段。保留用户声明的同步函数实参和非法字段移出对照。
- N07 支持通过共享形参 `Box<T>` 为普通 Borrow 形参提供 `value` 和复制 Copyable 载荷。
  不允许从借用的 Box 移出 MoveOnly 值。保留原有 owned 拆箱与 Rc 投影路径。

## 验收

同源单文件与项目入口分别核对检查结果、原生输出、清理顺序和相邻的拒绝对照。
对照 `h.user?.read()`，基点的 `h.user?.score` 前端检查均通过，原生构建均报 `UnsupportedNode`。

### 可追溯结果

macOS arm64 使用基点加本片代码（`2458a38f8`、`03b066702`、`005598fcb`）。
[安全读取](../../../crates/lang-cli/tests/native_cli/safe_member.rs)、
[接口调用](../../../crates/lang-cli/tests/native_cli/borrowed_class_field_argument.rs)及
[Box 载荷](../../../crates/lang-codegen/src/native_boxed_enum_tests.rs)均在相应修改前复现失败。

| 条目 | 本地双入口实测 |
|---|---|
| N01 | 泛型 `Cell<T>.set` 的 Int、String 和有析构的 Item 三组对照分别输出 `7`、`b` 和 `drop 1 / 2 / drop 2`。直接替换与 inout 调用复验见下。 |
| N03 | 具名根、共享形参、括号、多级字段按已有投影借用。`this` 与省略写法都可读，替换前已归还。读取可空叶保留 0。返回可空结果的顶层调用接受一个普通类具名根的同步借用，唯一实参可用名称指定。回退仅在空边执行，独审发现的命名实参问题已先红后绿并复核。 |
| N06 | 泛型 companion 调用默认方法两次，再读原字段，输出 `item / end / item / end / item`。读取字段转交给 own 仍报 L0132。 |
| N07 | 共享形参支持整个载荷复制或同步共享转借，覆盖分组、具体泛型、两次借入和枚举。三个子借用源自对应形参，回归只打印一次 `drop`。载荷移出、借入拆箱和可变投影分别保留 L0132、L0133 和 L0134。 |

- `scripts/conformance_gate.py --no-programs` 对 p11、p12、p12b、p12c、p21、p22、p28、p29、
  q04、q09、q12、q16、z08、z28、z38 逐项运行，15/15 通过，入口差异与错误输出均为零。
- `cargo test --locked --offline` 按名称过滤。`lang-frontend --test type_checking` 的
  `safe_member` 5 项、`lang-codegen --lib` 的 Box、Rc、共享字段、Elvis 相邻 25 项、
  `lang-cli --test native_cli` 的安全调用、Elvis、接口与字段相邻 58 项通过。
  追加命名实参后重跑对应 CLI 用例与定向 Clippy 通过。未运行本地全量测试。

### 保留边界

经 `?.` 移出 MoveOnly 字段仍由 L0175 拒绝。临时父对象的 `make().user?.score`、
直接跟读 `boxed.value.n`、仅打印多级字段或值类字段的已测样例仍为 `UnsupportedNode`。
`val copy = boxed.value` 后再读 Copyable 字段可运行。N03 全路径继续跟踪。
