# SPEC-1101：后续实参提前退出时归还 clone 结果的借用

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：检查已完成的临时 String 交付与提前退出 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 主干 `358a87e98`，实际开发输入 `6cec3a71d` |
| 所属 Phase | 3、4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 13](../../guide/13-program-runtime-standard-library.md) |

## 范围

在普通函数调用中，已完成的 `String.clone()` 结果可以借给共享形参。
若后续实参直接或经条件离开调用，原字符串、clone 的接收者借用和结果的实参借用有各自的结束点。
核对实际的调用身份与清理顺序。仅复用已有共享实参事实，不通过函数拼写或额外猜测扩大作用域。

## 实现

Phase 3 在已记录的 `ControlTransfer` 和 `EndCallLoan` 上识别外层普通调用。
剥离括号只用于查找内层 `StringOperationKind::Clone` 的 Value 结果。共享参数契约、
已完成的实参和临时 owner 仍按原始外层表达式核对，借用和析构顺序沿用该退出点的动作。
接收者的 `string_clone_loan_ends()` 仍在内层调用返回时记录。Phase 4 与 5 复用原有校验和清理路径。

## 验收

基点中 `call("held".clone(), return)` 与条件返回的两种入口均检查通过，运行报 UnsupportedNode，
退出 2 或 1。前序实参换成字面量或具名工厂返回值时均能正常退出。无跳转的 clone 对照运行成功。
核对正常派发、跳过派发、调用者所有权、结果释放次数及后续实参中 Result 提前传播的对照。

在相同的 `Result<String, String>` 使用方中，第二实参为 `probe(stop)?`。
第一实参采用 `s.clone()`、`((s.clone()))` 或 `"held".clone()` 的三份程序在基点均检查成功，
单文件和项目运行分别退出 2、1。换成 `produce(s)` 返回相同的 clone，或直接借用 `s`，
两入口均按预期在失败时跳过派发、成功时输出 `held=7`，最后仍能输出原字符串。

### 本地定向回归

实际输入为 `6cec3a71d` 加本片改动。新增前端用例在修复前缺少外层调用的结束记录，
SSA 和原生计数用例在修复前均报 `UnsupportedNode`。修复后运行以下定向检查。

- 前端 `unit_direct_call_loan_ends` 10 项、`string_clone` 19 项、`builtin_result` 5 项通过。
  分组结果在 `return`、`break` 和 `continue` 处分别归还实际借用，两种源入口都保留
  接收者的独立返回点，退出和派发各自只释放一次结果。用户同名方法仍走普通调用。
- `lang-codegen --lib` 5 项通过。`result_exit_ends_the_clone_argument_before_dropping_its_owner`
  核对 SSA 在 Ok 边依次派发、结束实参借用、释放副本，在 Err 边仅执行后两步。
  `clone_argument_frees_each_copy_before_the_original_on_returns_and_loop_exits` 实际链接运行，
  直接返回、条件双边及循环两种退出共分配五份副本，五次尝试仅派发一次。
  分配身份按 `[1, 2, 3, 4, 5, 0]` 各释放一次，原串最后释放。
- `lang-cli --test native_cli` 的 `clone_argument_survives_until_dispatch_or_later_propagation`
  及已有前序传播实参对照均通过。单文件与项目均按字节核对输出，两次调用各清理一次 Guard。
- 手动复跑上述五份缺陷程序、工厂和直接借用对照，再加无跳转及内外两层调用分别借入
  同一来源的两个副本，共九份程序。单文件和项目入口的 `check`、`run` 共 36 次均退出 0，
  输出匹配。嵌套退出时两层都不派发，正常分支先内后外，调用者仍可打印原字符串。

在本地合流输入 `d9ae747d5` 及两份增量上，`call("held".clone(), xs[return]!!)` 经两个入口
先通过检查，再输出 `drop` 与 `after`，不派发调用。将列表元素分别换成可复制的 Int?、
借入或按值交付的 String? 均保持该结果。后者同时依赖在下标处终止的 MoveOnly 访问处理。
三种 clone 形状、工厂和直接借入的传播对照在两入口都先输出失败消息，再输出 `held=7` 和原串。
未运行本地全量或 Linux 门禁。
