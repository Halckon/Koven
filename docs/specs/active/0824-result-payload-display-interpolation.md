# SPEC-0824：活动 Result 字段的 Display 插值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护内建 Result 活动字段的插值时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 候选基点 | `27c0664eaf7e436ac965486c290bc7df9542a870` |
| 所属 Phase | Phase 4、5 |
| 前置 Spec | [SPEC-0867](0867-result-propagation-payloads.md)、[SPEC-0756](0756-copyable-enum-result-success.md) |
| 路线图 | [L2](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 04 表达式与运算符](../../guide/04-expressions-operators.md)、[Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力) |

## 合同

现有类型阶段已选择 Display 调用时，只有已窄化到活动变体的标准库 `Result`、已确认 Copyable
的载体和名义字段才走本路径。字段通过普通活动载荷投影求值一次。其复制值建立现有同步 Display
调用使用的短共享借用，调用返回先结束借用，再拼接字符串并按既有规则清理。
普通用户枚举、MoveOnly 载体及分组传播作为插值操作数的新形态由各自路径跟踪。

## 验收

- 固定 Linux 基线在两入口均通过类型检查，执行在原生阶段报告 UnsupportedNode。同源临时绑定
  对照已产生正确格式化内容和退出顺序。
- 独立固定 Linux 的新增双入口用例与 5 项相邻原生回归通过。历史 0604 的固定源码两入口
  均输出 `L[count=7]`。组合候选通过新增回归，确认 Ok/Err 字段、前后求值顺序、一次
  formatter 调用及一次作用域析构。正式双宿主 CI 待验。
