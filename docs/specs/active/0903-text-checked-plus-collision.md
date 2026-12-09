# SPEC-0903：String 与整数 checkedPlus 的同名分派

> **性质**：交付合同及验收账本 · **状态**：in-progress · **读取时机**：维护文本扩展与内建整数同名成员时 · **唯一真源**：本片交付范围和验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2 |
| 移植基点 | 候选树 `ea6ae697257d89b9aaa2e03a592c1ece47a8442c`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`489d7119ce`](https://github.com/Halckon/Koven/commit/489d7119ce9ddd0a0494d309e51f6e86ddfd92b2) 入库） |
| 路线图 | [L5](../../roadmap/by-stage.md#p4-文本与-io) |
| 前置 Spec | [SPEC-0731](0731-public-text-segmentation.md)、[SPEC-0819](0819-checked-integer-arithmetic.md) |
| 语言规范 | [Guide 13 文本字节与严格解析](../../guide/13-program-runtime-standard-library.md#文本字节与严格解析) |

## 交付范围

两个类型检查入口先确认接收者的内建类型。遇到已定型的 String 接收者和文本扩展同名的
`checkedPlus` 时，整数候选把调用交回普通成员查找。文本调用沿已有显式导入、受信
签名身份和接收者匹配规则选定。八种内建整数沿同型 checked 运算处理，用户声明的同名
成员沿普通名义分派。

## 历史证据

- macOS arm64 旧基点 `16b6ca37b7da789a2bb8cb1a4c9ff1518547c4d1` 的混合文本／整数
  样本在两入口报 L0080。历史候选在两入口通过 check、build 和 run，stdout 为
  `api:ok\n42\n`、stderr 为空，覆盖活动 Result 的 String 字段、整数正常加法及溢出。
  候选回执 SHA-256 为 `d6175474a6da9143091b5cb973f2d095ec357117128e5447111245ae7f21fae7`。
- 历史提取的原日志 `parseColumns` 和 UTF-8 检查在两入口由 L0080 推进到
  Phase 4 `UnsupportedNode`，输入 SHA-256 为
  `cf5f8c4e86c7322096a4ac05a54ad0a154a3257c61da16c09e83d0b58b1f0c28`。
  历史完整日志当时仍受公开文本导入约束。本轮使用已更新 Unit 写法的原程序。

## 当前移植验收

- 混合回归 `public_checked_plus_distinguishes_text_and_integer_receivers` 逐字节复用
  历史源码，SHA-256 为 `a8eee66b8225918d8a3b90325f8cae5adfc27eef8a3a1071939114ad1100427f`。
  文本扩展授权回归核对未导入的 String 调用报 L0080。已有 checked 整数诊断回归含用户
  声明的同名成员。
- 当前固定 Linux 两入口通过混合用例的 check、build 和 run。显式导入授权、内建整数与同名名义成员的
  定向诊断也通过。内存与目录两种编译单元均验证了条件类型错误的 String 接收者
  不发布外层调用。普通扩展分派继续使用探测接收者前记录的诊断窗口。正式双宿主 CI 待验。
- 原始 `text_log_summary` 的第 41 行 String 调用在基线两入口报 L0080，当前两入口通过 check，
  原生仍报 Phase 4 `UnsupportedNode`。原源码 SHA-256 为
  `875aacbb16e75339af9e72e885aca9b2f45507e632dba01ee94301c8f5bc7ef6`。借用枚举的 Display 判别
  和可空 String 的拥有值跨分支续流继续跟踪。
