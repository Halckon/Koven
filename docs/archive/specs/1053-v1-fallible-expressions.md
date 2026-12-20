# SPEC-1053：v1 可恢复表达式的短路与清理

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护插值中 Result 传播与可空标准成员的 Elvis 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463` |
| 所属 Phase | 3、4、5 |
| 路线图 | [N08、L2、L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

- N08、L2 让插值有前缀时的 `Result` 后缀 `?` 复用已有载荷与 Display 准入，重点验收 Int 和 String。成功时继续，
  失败时原样交付错误、停止后续片段求值，按已有退出合同清理前缀及活动局部。
- L20 让已启用的 Copyable 索引查询、五个整数检查成员与整数间 `toXxxOrNull` 的可空结果直接参与 Elvis。
  保留存在的零值和惰性回退，避免重新求值。仅复用现有类型事实与可空表示。

## 验收

同源单文件与项目入口分别检查前端、原生输出、退出与清理。保留未接入的边界和拒绝对照。

### 传播与资源

主干的 `config_parse` 和 `text_log_summary` 原程序已在单文件及项目入口重验，输出与各自
`expected.txt` 逐字节一致。实际缺口是 `"value=${get(fail)?}"`。移除前缀或先将结果绑定到
局部就能执行。基点上保留前缀的两入口都能通过检查，原生构建报 `UnsupportedNode`。

- [插值原生回归](../../../crates/lang-cli/tests/native_cli/display_interpolation.rs)在嵌套插值中覆盖
  Int、String、跳过分支、原样错误和局部资源。发生错误后没有后缀输出，Guard 正反路径均只析构一次。
- [细化层回归](../../../crates/lang-codegen/src/ssa/refine_subset_tests/result_class_propagation.rs)
  沿边参数追踪两个动态前缀，核查同载体和跨载体的退出。失败时从内到外释放，成功时继续拼接。
  前缀不依赖成功载荷类型。Long 对照、Boolean、显式 Display、资源错误和整数错误也已在两入口实跑。
- macOS arm64 的 `lang-codegen --lib` 定向 6 项及分配计数与可空回归 3 项、`native_cli` 9 项通过。
  17 组同源对照中 13 组从原生构建失败转为按预期运行，未实现 Display 的 L0085、
  传播错误类型不符的 L0084、无前缀正例和已有循环清理边界保持原状。
  外层调用同时借用前一个 `text(mode)?` 临时结果并在后一个实参传播时仍可能报告
  `UnsupportedNode`，去掉插值前缀也会复现。先将借用来源绑定到局部的两入口对照可运行。

### 整数与索引

- [双入口原生回归](../../../crates/lang-cli/tests/native_cli/nullable_elvis.rs)覆盖负下标、负字面量回退、
  命名下标、标量回退实参求值、合法零值、带符号最小值除以 -1、除零、取余和窄化溢出。
  [SSA 回归](../../../crates/lang-codegen/src/ssa/unit_lower_nullable_tests.rs)确认只在存在边提取。
- 五个原始失败样例在基点均能通过检查，原生单文件退出 2、项目退出 1。修复后两入口输出一致且
  stderr 为空，命名下标两次查询只求值两次，缺失时才回退。八种整数宽度均经两入口复验。
  `lang-codegen --lib` 定向 5 项及 `native_cli` 11 项通过。独审发现整数成员的实参直接退出时仍被拒绝。
  新增 `observed(i).checkedPlus(return 4) ?: observed(3)` 先红后绿，只观察到左侧和返回值 4。
- 移动外部资源或传入 `inout` 的回退未开放，未扩展浮点转换、任意索引或新的布局。
  MoveOnly 元素、类型不匹配及非空 Elvis 左侧的对照分别保留 L0136、L0084、L0085。
  本片不声称覆盖所有传播位置，未跑本地全量测试。

### 组合复验

使用本片 CLI 与 `scripts/conformance_gate.py`，p16、p16b、q07、s04、v11、v12、v17、z16、
z24、z41 共 10 项及 `config_parse`、`text_log_summary` 两个完整程序均通过双入口比对。
其中 s04 按预期报 L0085，v12 按预期中止，其余均运行成功。两入口无错误输出或结果差异。
