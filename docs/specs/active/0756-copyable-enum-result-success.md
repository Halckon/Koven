# SPEC-0756：Result 后缀传播的非泛型 Copyable 枚举成功值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对 Copyable 枚举从活动 Ok 交付到后续表达式 · **唯一真源**：本片实施范围与验收结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `7f7739a7e13898bdbf1e2105f2344402bd047713`，父候选树 `571249a5b449ce3dccec72b2489426a3a48d6f59`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 所属 Phase | 2，贯通既有 Phase 3 与 Phase 4 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0862](0862-result-propagation-native.md)、[SPEC-0867](0867-result-propagation-payloads.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 交付

内建 Result 的成功载荷是能力已确定的非泛型 Copyable 枚举时，Phase 2 发布已有的
后缀传播描述符。Copyable 载体从活动 Ok 字段复制完整枚举；拥有型载体从拆解后的
活动载荷取得同一个枚举类型。后续代码读取原变体与字段。同载体 Err 交付原载体，
异载体 Err 沿用同一错误类型及既有资源清理。

## 验收

- 历史回执验证同型和异型载体、活动变体与整数载荷。当前候选从真实内建 Result 的活动 Ok 交付
  非泛型 Copyable 枚举。macOS arm64 与固定 Linux x86_64 各通过一项原生回归，覆盖单文件与
  项目入口。macOS 另有一项活跃标签载荷类型的 SSA 回归通过。正式双宿主 CI 待验。
- 泛型枚举成功载荷仍需确认具体实例与布局的交接。语料和既有探针登记保持原样。
