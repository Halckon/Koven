# SPEC-0826：枚举活动值类字段的 Display 插值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护枚举内联值类布局及活动字段的名义插值时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 候选基点 | `a541b15b4ef9bb5a01eeefc0b75cecb7da3d3a63` |
| 所属 Phase | 4、5 |
| 前置 Spec | [SPEC-0756](0756-copyable-enum-result-success.md)、[SPEC-0824](0824-result-payload-display-interpolation.md) |
| 路线图 | [L2](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 04 表达式与运算符](../../guide/04-expressions-operators.md)、[Guide 11 条件 Copyable 与布局](../../guide/11-copyability-layout-construction.md#条件-copyable布局与结构化解构) |

## 合同

闭合非泛型 Copyable 枚举可内联含现有 Unit、标量或整数 Range 叶存储的非泛型 Copyable
值类字段。活动变体仍按声明选择生产布局。非泛型 Copyable 值类的可用布局沿既有结构定义。
已选到 Display 时，活动字段先经普通复制投影求值一次，再走现有同步 Display 调用借用。
一般的泛型或枚举与值类交替递归布局仍由各自准入处理。

## 验收

- 固定 Linux 基线在普通枚举构造、活动字段直接插值、先绑定及显式 Display 调用上，两个
  入口均 check 正常，native run 报 UnsupportedNode。
- 最终独立 Linux 候选通过普通枚举和标准 Result 的两项 CLI 回归。八个原样对照用同一
  源码摘要前后各执行 32 条公开命令。新构造及三种读取、格式化均转绿。邻接三项已支持的
  形态保持原输出，独立 MoveOnly 模式的原生限制维持既有诊断。
- 正式双宿主 CI 待验。
