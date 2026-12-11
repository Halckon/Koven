# SPEC-0838：活动 Result.Ok 字段的顺序借用迭代

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护活动成功值的顺序迭代 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0727](0727-result-sequence-success.md) |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 12 source loan、退出清理与冲突](../../guide/12-collections-destructuring.md#source-loan退出清理与冲突) · [IR/Phase 交接与非目标](../../guide/12-collections-destructuring.md#irphase-交接与非目标) |

## 合同

本片接续 [Guide 12 IR/Phase 交接与非目标](../../guide/12-collections-destructuring.md#irphase-交接与非目标)的首轮原生交付。Phase 4 消费既有迭代所有权计划与类型投影。提供者来源必须是具名自有标准
`Result` 已缩窄到 `Ok` 后的唯一直接成功字段。活动载荷只建立一个共享 loan，
交给现有顺序提供者。提供者在退出时关闭该 loan，外层 Result owner 按既有事实清理。
`Inout` 来源和一般字段来源继续沿原交付边界。

## 验收要求

- 用同源单文件和项目验证活动字段在循环中的读取，以及耗尽、break、continue 和提前 return。
- 元素包含 MoveOnly 析构见证时，核对 body 局部 owner、容器元素及外层 owner 的退出顺序。
- 保持原样 `config_parse` 和原预期输出，定位字段循环之后的首个实际失败。

## 本地双宿主回执

macOS arm64 与固定 Linux x86_64 的顺序容器定向测试各通过 4 项。
新用例覆盖 Array、List 与 MutableList 的借用迭代、两种通常循环控制退出、
退出后重读容器大小，以及提前 return 的析构顺序。原样 `config_parse` 的
两入口通过 check，原生仍报 `UnsupportedNode`。macOS 缩小对照使用原来的容器
和常量循环体，成功迭代原数据中的四项。原格式化路径可在借用 MoveOnly 枚举的
`when(this)` 复现，保留原结构且各分支只返回常量仍失败。另一个独立对照将
循环体替换为 `println(entry.key)`，两入口均在原生阶段失败。

正式候选 CI 与 sanitizer 待验。
