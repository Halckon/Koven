# SPEC-0818：静态 companion 函数的原生调用

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：推进 N06 已选关联函数的原生生成 · **唯一真源**：本切片验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 4 |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5`，父候选树 `0f52a94398a6399cf455166ad5b6441948d51da7`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 路线图 | [N06](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0323](../../archive/specs/0323-final-admission-static-recovery.md) |
| 语言规范 | [Guide 08](../../guide/08-class-family-members.md#companion-与关联成员) |

## 交付范围

编译单元用真实关联函数符号注册模板，并沿现有无接收者路径调用。名义 owner 区分不同类的同名关联函数。
已有类型需求分析识别并跳过静态限定符，继续检查实际参数、运行时接收者与已选实例的布局。

## 验收

- 原始 `p28_companion` 的源码及目标输出保持。固定 Linux x86_64 的公开单文件和项目检查、运行均
  返回 0，stdout 为 `companion\n` 且 stderr 为空。
- 固定 Linux 的泛型定向用例验证不同名义 owner 的同名函数，且泛型 owner 的关联函数分别以 Int 和 Long
  实例化。macOS arm64 的单文件原 p28/p16 按 human 与 JSON 两种模式通过成功和清理检查。
- 正式同次双宿主 CI 待验。
