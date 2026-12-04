# SPEC-0825：活动 Result 分支返回原载体

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护内建 Result 分支的普通 return 时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 候选基点 | `a541b15b4ef9bb5a01eeefc0b75cecb7da3d3a63` |
| 所属 Phase | 4、5 |
| 前置 Spec | [SPEC-0595](0595-result-propagation-native.md)、[SPEC-0594](0594-nominal-result-display.md) |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力)、[L21](../../roadmap/by-stage.md#p4-文本与-io) |
| 语言规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 13 Result 入口](../../guide/13-program-runtime-standard-library.md#conventional-main) |

## 合同

活动分支中的内建 Result 具名引用，其窄化变体的根类型、绑定的声明类型与当前 callable
返回类型一致时，可沿普通 return 返回整个载体。透明括号的每一层均须与同一个载体一致。
返回沿既有 ControlTransfer 清理分支和外层局部值，流程继续消费原 carrier。
Copyable 载体遵守正常读取规则，MoveOnly 载体由持有者移交。共享借用的 MoveOnly 载体仍
由 Phase 3 拒绝。用户声明的普通枚举不借用本准入。

## 验收

- 当前固定 Linux 基线的活动分支原样输入 check 正常，两个入口的 native run 均报告
  UnsupportedNode。同来源载体移到 when 之后返回时，两入口均输出原错误并退出 1。
- 固定 Linux 的原生进程回归通过单文件和项目两入口。Ok 与 Err 依序释放分支、外层局部
  守卫。Err 随后由入口格式化、写 stderr 并释放原错误 owner。Copyable Borrow 对照在每次
  返回后继续读取调用方的原载体。SSA 核对两条返回边的局部清理和同一载体 ABI，验证 LLVM。
- 分支内调用拥有型错误字段的 formatter 仍是独立原生边界。将 return 移到 when 后，
  该调用在父候选与本候选都报 InvalidModel。正式双宿主 CI 待验。
