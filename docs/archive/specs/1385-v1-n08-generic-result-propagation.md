# SPEC-1385：泛型函数内的 `Result` 传播与构造推断

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对泛型函数内 `Result<T, E>` 的 `?`，或 `return Ok(x)` 的 L0144 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | SPEC-1383 |
| 所属 Phase | 2 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 11](../../guide/11-copyability-layout-construction.md)；不改语言语义 |

## 目标与边界

- 泛型函数与泛型类方法内，后缀 `?` 的成功侧与错误侧都接受类型参数载荷：`Result<T, E>`、`Result<T, String>`。原先的 L0165 是实现缺口：Guide 09 只要求错误类型精确相同、最近的 callable 返回 `Result`。
- `T` 不要求 `Copyable`。泛型体按可移动但不可复制规划，传播只移动载荷；每个实例再按具体类型核对。
- 泛型体内 `return Ok(x)`、`Opt.Some(x)` 可由返回标注取得类型实参。原先的 L0144 也是实现缺口：返回标注里的 `T` 属于当前 callable，在其体内已经确定，符合 Guide 11 推导第 1 步的输入条件。

前身是未合入分支上的 SPEC-0644，只支持成功值为 `T: Copyable`。本片按现行 Guide 重做并放宽，移植其测试。

### 显式边界（未纳入本片）

- 载荷中嵌套类型参数（`Result<List<T>, E>`、`Result<T?, E>`）的 `?` 仍报 `L0165`。这类类型即使不用 `?`，native 也还不能实例化。
- 调用泛型函数时，被调方尚未推导的类型参数仍不参与实参的构造推断：`id(Ok(x))` 仍报 L0144。

## 验收

本机 macOS arm64 实测，单文件与项目两种入口。

- `native_cli result_generic_propagation`（4 例）：
  - 移植的 SPEC-0644 用例：同类型与跨类型载体都交付原错误，局部先清理。
  - 资源 class、`Rc`、`Box` 与标量经泛型函数、多层泛型传播和泛型类方法，成功侧与错误侧各析构一次。
  - `Ok(x)`、`Err(x)` 与自定义泛型枚举在泛型体内由返回标注推断。
- 相邻负例：借用的载体报 `L0133`，错误类型不同与非 `Result` 返回报 `L0084`，重复移动报 `L0131`，`id(Ok(x))` 报 `L0144`，`Result<List<T>, E>` 报 `L0165`。
- 前端定向：`multifile_type_checking` 的构造与泛型用例 43 例通过。
