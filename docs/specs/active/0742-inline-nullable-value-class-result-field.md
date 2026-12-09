# SPEC-0742：Result 组合中的内联可空值类字段

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对具名 Copyable 值类的原生可空标量字段读取 · **唯一真源**：本片范围和验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 当前基点 | v1 候选树 `5f880038ac0b04860d9d921d95f7b40519657763`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 历史基点 | `6c54720616bfd6d5936f198bc7d61dd856d9f0b8` 的 v1 合流候选 |
| 所属 Phase | 4 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0905](0905-nullable-result-success.md)、[SPEC-0740](0740-copyable-value-class-result-success.md) |
| 语言规范 | [Guide 08](../../guide/08-class-family-members.md#value-class)、[Guide 09](../../guide/09-nullability-errors.md) |

## 交付

具名 Copyable 值类的字段投影接入既有内联可空标量分类。Refine 使用已验证的字段身份、声明类型与布局，
交付带存在位的完整字段。具名默认 Borrow 参数沿现有子 loan 读取。依赖非空见证窄化的可空接收者保留现有边界。
活动 Ok 上先绑定传播取得的值类，再将其字段包装为目标 Result。Err 沿既有退出
清理及精确错误身份交付。分组传播表达式上的直接字段读取由后继交付。

## 验收

- 历史 `plain-wrap-read.ko` 无 postfix，双入口仍在字段读取和 Result 再包装时报
  UnsupportedNode。改为通过独立帮助函数包装的 `separate-helper.ko` 后，基点两入口通过。
  同源对照回执 SHA-256 为 `053c1996fca77bcfcae22c6def69fc3684c069fb1cbffe695d8618d17c336fd0`。
- 历史原生输入包含缺失值、存在的零和宽 Long、原 Err 与每路一次清理。输入 SHA-256 为
  `de3a966c04bd9827857edb4f9ce21ef96cb0989d173dfba0b58f20b9e4a70a72`。
  macOS 的原生红、绿回执分别为 `45a574acfb36907638543d73a50aeb27a2bfc0add2323e5cdeae4e4017d5b17e`
  和 `87fc0640c06ea9e64ba7c0d47e06586efcfbadd6512a9dc04afcae140ebc76cc`。
- 本候选沿用原生回归及 SSA/LLVM 检查。SSA 核对 Ok 边按声明索引读取完整 `Long?`
  并在目标 Ok 复用相同 SSA 值。固定 Linux 定向原生通过，普通 Borrow 的空值、零和宽整数通过。
  窄化的可空 Borrow 接收者在无字段读取的对照仍有独立原生边界。定向 SSA 验证完整存在位及读取结果，正式双宿主 CI 待验。
