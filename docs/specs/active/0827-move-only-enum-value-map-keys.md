# SPEC-0827：含结构值类的 MoveOnly 枚举 Map 键

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护混合枚举和结构值类的 Map 键时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 候选基点 | `a541b15b4ef9bb5a01eeefc0b75cecb7da3d3a63` |
| 所属 Phase | 2，复用既有 Phase 4、5 |
| 前置 Spec | [SPEC-0865](0865-structural-map-keys.md)、[SPEC-0821](0821-copyable-enum-map-keys.md)、[SPEC-0823](0823-string-enum-map-keys.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力) |

## 合同

签名与函数体的 Hashable 查询复用现有 Copyable 判定。非泛型 MoveOnly 枚举可经过已有布局
承载非泛型结构值类，结构值类的每个字段按现有键规则递归检查。String 可以来自其他变体，
也可以是嵌套值类内部字段。Map 使用现有整键借用、活动变体哈希与等值及槽位析构。
值类包含枚举、普通 Copyable 枚举携带值类作键和通用借入枚举参数的投影另有交付边界。

## 验收

- 同一正式源码在固定 Linux 基线的单文件和项目入口各报两条 L0161，stdout 为空。
  去掉 Map 后，原构造、整值借用及拥有者活动字段读取在两入口均通过。
- macOS arm64 候选通过 29 项前端、3 项后端、9 项原生 CLI。正式原样两入口输出
  `mixed keys\n`。String 来自另一变体或只在值类内部的独立样本都输出 `owned mixed key\n`。
  正常分配身份计数确认八个 String 与一个 Map 桶分别释放一次，Range 和空载荷回归通过。
- 固定 Linux 联合候选通过原生回归。三份原样混合键与一份现有 Hashable 拒例在两入口
  与已验 macOS 候选逐条一致。正式双宿主 CI 与 Linux sanitizer 待验。
