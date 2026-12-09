# SPEC-0887：Box 访问面与 case 类型测试措辞同步

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `box.value`/`unbox()` 或 `is E.Case` 实参规则 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、3、4 |
| 语言规范 | [Guide 11 Box](../../guide/11-copyability-layout-construction.md)、[Guide 06 case 类型](../../guide/06-blocks-control-flow.md) |
| 启用账本 | [v0.63](../../archive/migrations/v0.63-enablement.md) |
| 路线图 | L8、L9c |

## 范围

只把既有实现（SPEC-0681/0685/0689/0701 的 Box 访问，SPEC-0349 的 case 实参推断）已交付的边界写进 Guide，
不改编译器：

- Guide 11：`box.value` 为类型 `T` 的只读投影 place，赋值或 `&` 目标报 L0134；`box.unbox(): T` 消费 Box，
  其后使用报 L0131；删除“lower/codegen 属后续计划”的实现进度注记（V5：Guide 不写实现进度）。
- Guide 06：泛型 enum 的 `is E.Case` 无实参时取 subject 的实参，显式实参须逐一相同，否则 L0106。

## 非目标

借用 MoveOnly 枚举活动载荷（N07/E3）、Box 解构展开。

## 验收

- `native_cli guide_box_case` 2 项：双入口运行只读投影与拆箱、无实参/显式实参 case 测试；`check` 断言
  `box.value = ...` 与 `&box.value` 报 L0134、拆箱后使用报 L0131、`is Ok<Long, String>` 对 `Result<Int, String>` 报 L0106。
- 回归：不改编译器；lang-cli clippy、check_docs、conformance 脚本测试 64 项、尺寸门禁通过。全量 Rust 测试未重跑。
