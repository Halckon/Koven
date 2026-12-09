# SPEC-0828：读取值类中的 Copyable 枚举字段

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护值类投影的原生布局准入时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 候选基点 | `d51190a0866aa6cfe25fa4186ebf6603fd3d12e3` |
| 所属 Phase | 4、5 |
| 前置 Spec | [SPEC-0756](0756-copyable-enum-result-success.md)、[SPEC-0826](0826-enum-value-display-interpolation.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 10 所有权与借用](../../guide/10-ownership-borrowing-drop.md)、[Guide 11 Copyable 与布局](../../guide/11-copyability-layout-construction.md#条件-copyable布局与结构化解构) |

## 合同

Phase 4 以现有 Copyable 枚举布局检查验证值类字段。投影沿已验证字段声明、接收者类型和
索引取得完整带标签值。拥有的外层值沿用结构投影；借入的外层值沿用字段共享借用，复制
字段后结束该借用。具名 Inout 外层值经现有共享重借用读取字段，并按逆序结束两个借用。
Copyable 与 MoveOnly 外层值都可读取已有布局支持的 Copyable 字段。
MoveOnly 枚举字段的共享转交沿现有准入边界。

## 验收

- 固定 Linux 基线上原构造在两入口均输出 `constructed`。具名借入及拥有值的保持型读取
  已通过前端，原生停止于 UnsupportedNode。
- 合流后固定 Linux 两项原生测试通过。双入口验证拥有值、Borrow 及具名 Inout 读取，后者继续读取原 String。
  SSA 核对字段索引、完整枚举读取及借用结束次序。MoveOnly 枚举字段对照保留 UnsupportedNode。
- 正式双宿主 CI 与 Linux sanitizer 待验。
