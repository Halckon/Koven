# SPEC-0932：MoveOnly Result 传播与借用 class 字段实参的 Refine 支持

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Result 传播或字段共享重借的 Unit 准入时 · **唯一真源**：本实现切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（类型准入），4（Unit → typed SSA Refine） |
| 语言规范 | [Guide Result](../../guide/09-nullability-errors.md)、[Guide 所有权](../../guide/10-ownership-borrowing-drop.md) |
| 前置 Spec | [SPEC-0862](0862-result-propagation-native.md)、[SPEC-0380](../../archive/specs/0380-refine-deinit-nested-fields-and-box-payloads.md) |
| 语言语义变更 | 否 |

## 范围

- C7：内建 `Result` 的成功载荷是非泛型 MoveOnly class 或非泛型 MoveOnly value class 时，允许 `?` 按现有合同消费整个载体。普通 Refine 复用活动 tag、载荷取出和解包，失败沿既有错误传播清理。禁止再次使用已消费载体（L0131），禁止把 `success` 当成可挖出的 MoveOnly 字段（L0132）。
- C8：根为 Borrow class 形参或当前 Borrow `this`，且前端确认证据恰好匹配直接字段和 Borrow 实参时，使用已有共享字段重借；结束子 loan 而不结束传入的父 loan。保持局部自有 class 字段行为，不让该实参路径交付给 `own`。
- C8 扩展：非泛型 MoveOnly 资源 value class 的 Borrow `this` 可将直接字段交给普通 Borrow 形参。须匹配声明字段、投影类型和本次调用的共享借用证据；仅结束本次子借用，父借用可继续使用。

## 非目标

不改语言语义、Guide、Socket runtime、IO2、条件关闭清理、String 字段插值或任意 value class 转借；不放宽任意字段部分移动或借用逃逸。

## 验收

| 项目 | 定向测试或断言 |
|---|---|
| C7 真实载荷与双出口析构 | `cargo test -p lang-cli --test native_cli owned_result_class_propagation`，单文件／项目、L0131/L0132 |
| C7 真实 Refine 路由 | `cargo test -p lang-codegen --lib owned_result_class_propagation_refines_with_tagged_take_and_explode` |
| C8 父借用可重复使用，拒绝 Own | `cargo test -p lang-cli --test native_cli borrowed_class_field_argument`，单文件／项目 |
| C8 精确子 loan 与结束顺序 | `cargo test -p lang-codegen --lib ordinary_borrowed_class_field_argument_closes_only_the_child` |
| C7 value class 双出口、重复消费与 Refine | `owned_result_value_class_success`（native_cli 与 lang-codegen），载体和成功值均不得重复消费 |
| C8 资源 value class 直接字段 | `resource_value_receiver_field`（native_cli 与 lang-codegen），核对父子 loan、重复调用及 Own 拒绝 |

当前候选基线 `7ad3f5b` 的 Linux 独立验证通过：4 项 typed SSA 与 8 项原生 CLI 用例，覆盖原 class 和新增 value class 路径，含单文件／项目、重复消费及 Own 拒绝对照。完整双平台合入门禁待完成。下述为历史 class 基线证据。

以 `459bba2bf` 为基线的独立 Linux 候选（不含 C1 与 #816）在普通默认入口通过 4 项原生 CLI 用例（单文件与项目布局）及 2 项 typed SSA 断言。macOS 与合并候选双平台 CI 待验。
