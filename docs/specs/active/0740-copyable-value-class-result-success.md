# SPEC-0740：Result 后缀传播的 Copyable 值类成功值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护非泛型值类的 Result 成功载荷 · **唯一真源**：本片范围及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 当前基点 | v1 候选树 `7b64c4074ba9718aa4089781689e7e1c05768147`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 历史基点 | `2c84731f66147e5201668ac6975da8e7181c12aa` 的 v1 合流候选 |
| 所属 Phase | 2 和 4，沿用 Phase 3 的载体交付与退出事实 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0862](0862-result-propagation-native.md)、[SPEC-0866](0866-copyable-nominal-result-error.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 交付

内建 `Result` 的成功载荷为非泛型 Copyable 值类时，Phase 2 发布既有后缀传播描述符。
Phase 4 在活动 Ok 的声明字段复制值类，沿用既有值类布局检查。Copyable 源载体可继续使用。
拥有型载体由传播消费。异载体 Err 交付原错误后执行普通返回清理。
当该 Copyable 成功载荷搭配非泛型 Copyable 值类错误时，Err 字段复用 SPEC-0866 的布局检查。
可空字段投影组合与后缀表达式上的直接投影各自验收。

## 验收

- 历史基线在两个入口对同源测试分别于两处传播报 L0165。历史 Linux 和 macOS 修订版的
  双入口均逐字节验证字段值、原 Copyable 载体复用、原错误及每路一次清理。输入 SHA-256 为
  `3dd663002081d4ed56ed0974bdede734180a21d8251b6622d7e9797ded8ff8ca`。
  macOS 与固定 Linux 绿回执 SHA-256 分别为
  `0d5b05c62f133e3b69564caf185c22ea90764283104ab2fd534a59629444ae7d` 和
  `f679c94b2589c23287a3bcec21b30ac5bc0b15660a99b3fe5ae16dca130ba3f0`。
- 本候选复用原生回归 `copyable_value_class_result_preserves_fields_carrier_and_original_error`。
  固定 Linux 定向原生通过，SPEC-0866 邻接回归通过。原样值类成功载荷、Int 错误和显式无后缀构造在两入口通过。MoveOnly 值类成功载荷仍报 L0165，同形异名错误仍报 L0084。正式双宿主 CI 待验。
