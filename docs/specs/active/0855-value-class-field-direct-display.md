# SPEC-0855：值类字段的直接 Display 调用

> **性质**：实施合同与验收账本 · **状态**：in-progress · **读取时机**：维护值类字段的显式 Display 调用时 · **唯一真源**：本片实施及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0830](0830-active-result-error-display.md)、[SPEC-0840](0840-sequential-element-string-field-borrow.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 08 成员声明](../../guide/08-class-family-members.md) |

直接调用 `entry.setting.toString()` 可同步共享借用具名非泛型值类的单层字段，
字段类型是非泛型 MoveOnly 名义类型。Phase 4 核对同一调用的接收者表达式和具体类型，
借用事实必须是 Shared Place，根绑定和唯一字段须与已定型投影的身份一致。调用目标须匹配
预声明 Display 的要求或该具体类型的 override 见证。

字段借用复用普通字段投影和既有成员调用的清理路径。调用返回后，按逆序结束本次创建的借用，
再执行原有清理。调用得到独立的 String，原值类字段仍可读取。具名值类字段的这条路径排除
多级路径、下标路径、临时根和泛型接收者。原 `config_parse` 的 `Setting.toString` 在 Borrow
枚举接收者上作 `when` 判别，需另行验收。

## 验收

- 冻结基线 `be12ed65289b4a40ea8a8040a5f00c3fd4528c0c` 的 macOS arm64 编译器
  （SHA-256 `ab3d1c5e26409b9df6111024386214cc24af7a3f4a880ad5cb2e9ad89f5bc9bc)。
  最小显式调用与插值对照均通过单文件 `check`。显式调用原生构建返回 `InvalidModel`。
  同一借用字段用插值可执行。SSA verifier 报 `MoveOnlyPlaceRead` 和 `MissingOwnedExit`。
  借用事实中已有具名循环绑定、单字段路径，并且实际选择了具体 override。
- 新增 `explicit_display_reuses_the_borrowed_value_class_field`，按单文件和项目入口分别
  构建并执行同一源码。用例直接调用分组字段，然后读取同一值类的兄弟字段并插值原字段，
  期望依次输出 `formatted`、`x`、`formatted`，退出码 0，stderr 为空。
- macOS arm64 和固定 Linux x86_64 各通过 7 项定向回归，包括新用例、已有活动 Err
  显式 Display 与普通字段插值。两宿主的单文件和项目入口均运行隔离对照，保留原配置解析，
  使用常量 formatter 并显式格式化原字段；全部输出字节与 oracle 一致。
  完整原 `config_parse` 在两宿主的两个入口仍报 UnsupportedNode。
